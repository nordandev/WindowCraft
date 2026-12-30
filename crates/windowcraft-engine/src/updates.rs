// Made by Nordan
//! Windows Update policy modes.

use crate::error::{EngineError, Result};
use crate::executor::Engine;
use crate::registry::{RegPath, resolve_value};
use crate::snapshot::{Change, SessionState};
use crate::{cleaner, tasks};
use std::path::PathBuf;
use windowcraft_config::{DISPLAY_VERSION_TOKEN, ServiceRule, StartupType, UpdateMode};

pub const AU_POLICY: &str = r"HKLM\SOFTWARE\Policies\Microsoft\Windows\WindowsUpdate\AU";
pub const SETUP_KEY: &str = r"HKLM\SYSTEM\Setup";
pub const OOBE_PAUSE_MARKER: &str = "WindowCraftOobePause";

// Windows switches BITS between demand start and delayed automatic start
// while transfers are active. Both are valid when updates are enabled.
fn accepts_startup(rule: &ServiceRule, actual: StartupType) -> bool {
    actual == rule.startup
        || (rule.name.eq_ignore_ascii_case("BITS")
            && rule.startup == StartupType::Manual
            && actual == StartupType::AutomaticDelayedStart)
}

impl Engine {
    pub fn apply_update_mode(&self, mode: &UpdateMode) -> Result<u64> {
        self.apply_update_mode_with_cancel(mode, &crate::CancelToken::new())
    }

    pub fn apply_update_mode_with_cancel(&self, mode: &UpdateMode, cancel: &crate::CancelToken) -> Result<u64> {
        cancel.check()?;
        let owner = format!("update-mode-{}", mode.id);
        let session = self.store.begin_session(&format!("Windows Updates: {}", mode.name))?;
        let outcome = self.update_mode_inner(session, &owner, mode, cancel);
        if let Err(error) = outcome {
            let rollback = self.store.changes(session).and_then(|records| self.revert_records(session, &records));
            self.store.finish_session(session, SessionState::Failed)?;
            if let Err(rollback) = rollback {
                return Err(EngineError::Message(format!("{error}. Could not restore all update settings: {rollback}")));
            }
            return Err(error);
        }
        self.store.finish_session(session, SessionState::Committed)?;
        Ok(session)
    }

    fn update_mode_inner(&self, session: u64, owner: &str, mode: &UpdateMode, cancel: &crate::CancelToken) -> Result<()> {
        let targets: Vec<_> = mode
            .registry
            .iter()
            .map(|entry| match entry.value.as_deref() {
                Some(DISPLAY_VERSION_TOKEN) => resolve_value(entry, Some(&self.display_version()?), self.ram_kb),
                text => resolve_value(entry, text, self.ram_kb),
            })
            .collect::<Result<_>>()?;

        let mut service_changes = Vec::new();
        for rule in &mode.services {
            crate::services::guard_change(&rule.name, rule.startup)?;
            let Some(info) = self.services.query(&rule.name)? else {
                if rule.optional {
                    continue;
                }
                return Err(EngineError::NotFound(format!("service {}", rule.name)));
            };
            if rule.startup == StartupType::Disabled || !accepts_startup(rule, info.startup) {
                service_changes.push((rule, info.startup));
            }
        }
        let system = self.scope == crate::registry::RegistryScope::System;
        let cache = if system && mode.purge_software_distribution {
            let root = std::env::var("SystemRoot").unwrap_or_else(|_| r"C:\Windows".to_owned());
            let path = PathBuf::from(root).join("SoftwareDistribution");
            if path.try_exists().map_err(|error| EngineError::io(path.display().to_string(), error))?
                && !cleaner::plain_root(&path)
            {
                return Err(EngineError::Invalid(format!("Unsafe update cache: {}", path.display())));
            }
            Some(path)
        } else {
            None
        };
        self.write_targets(session, owner, &targets, &[], cancel)?;
        for (rule, before) in service_changes {
            cancel.check()?;
            self.store.record(session, owner, &[Change::Service {
                name: rule.name.clone(), before: Some(before), after: rule.startup,
            }])?;
            self.services.set_startup(&rule.name, rule.startup)?;
            if rule.startup == StartupType::Disabled {
                self.services.stop(&rule.name)?;
            }
        }
        if system {
            for folder in &mode.task_folders {
                cancel.check()?;
                for task in tasks::list_folder(&folder.path)?.into_iter().filter(|task| task.enabled != folder.enabled) {
                    cancel.check()?;
                    let record = Change::Task { path: task.path.clone(), before: task.enabled, after: folder.enabled };
                    let indices = self.store.record(session, owner, &[record])?;
                    // Windows locks some built-in tasks. A refused write has no state to undo.
                    if tasks::set_enabled(&task.path, folder.enabled).is_err() {
                        self.store.mark_rolled_back(session, &indices)?;
                    }
                }
            }
        }
        // ChangeServiceConfigW can succeed while Windows Update Medic puts
        // wuauserv or BITS back at once, so the result is read back.
        let mut reverted = Vec::new();
        for rule in &mode.services {
            if let Some(info) = self.services.query(&rule.name)?
                && !accepts_startup(rule, info.startup)
            {
                reverted.push(rule.name.as_str());
            }
        }
        if !reverted.is_empty() {
            return Err(EngineError::Message(format!(
                "Windows changed the startup mode of {} immediately after the write. \
                 This usually happens while Windows Update is working; try again once it has finished.",
                reverted.join(", ")
            )));
        }
        cancel.check()?;
        if let Some(path) = cache {
            use crate::snapshot::{NativeStep, StepState};
            let mut step = NativeStep::started(true, false);
            let record = Change::native("Clear the Windows Update cache");
            let index = self.store.start_step(session, owner, record, &step)?;
            let result = cleaner::clean_dir(&path);
            step.permanent = result.removed_files > 0;
            step.cleanup = Some(result);
            step.state = StepState::Completed;
            self.store.update_step(session, index, step)?;
        }
        Ok(())
    }

    /// The installed Windows version as Windows Update names it, such as 26H2.
    fn display_version(&self) -> Result<String> {
        let key = RegPath::parse(r"HKLM\SOFTWARE\Microsoft\Windows NT\CurrentVersion")?;
        match self.scope.read(&key, "DisplayVersion")? {
            Some(crate::registry::RegValue::String(text)) if !text.trim().is_empty() => Ok(text.trim().to_owned()),
            _ => Err(EngineError::Invalid("Windows reports no version (DisplayVersion) to stay on".to_owned())),
        }
    }

    /// Identifies the active mode from policy values.
    pub fn current_update_mode(&self) -> Result<&'static str> {
        use crate::registry::RegValue;
        let au = RegPath::parse(AU_POLICY)?;
        if self.scope.read(&au, "NoAutoUpdate")? == Some(RegValue::DWord(1)) {
            return Ok("disabled");
        }
        let policy = RegPath::parse(r"HKLM\SOFTWARE\Policies\Microsoft\Windows\WindowsUpdate")?;
        if self.scope.read(&policy, "TargetReleaseVersion")? == Some(RegValue::DWord(1)) {
            return Ok("pin-version");
        }
        let deferred = self.scope.read(&policy, "DeferFeatureUpdatesPeriodInDays")?;
        Ok(if deferred.is_some() { "security" } else { "default" })
    }
}

/// Spelled-out guard for the destructive mode, used by the CLI and the dialog.
pub fn require_confirmation(mode: &UpdateMode, confirmed: bool) -> Result<()> {
    if mode.confirm && !confirmed {
        return Err(EngineError::Invalid(format!("{} needs explicit confirmation", mode.name)));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::executor::RecordingRunner;
    use crate::registry::RegValue;
    use crate::services::MemoryServices;
    use crate::snapshot::SnapshotStore;
    use crate::testing::Sandbox;
    use std::sync::Arc;
    use windowcraft_config::Catalog;

    struct Rig {
        engine: Engine,
        services: Arc<MemoryServices>,
        _sandbox: Sandbox,
        _dir: tempfile::TempDir,
    }

    fn rig(name: &str) -> Rig {
        let sandbox = Sandbox::new(name);
        let dir = tempfile::tempdir().unwrap();
        let catalog = Arc::new(Catalog::load().unwrap());
        let services = Arc::new(MemoryServices::with(&[
            ("BITS", StartupType::Manual),
            ("wuauserv", StartupType::Manual),
            ("UsoSvc", StartupType::Automatic),
            ("RpcSs", StartupType::Automatic),
        ]));
        let engine = Engine {
            scope: sandbox.scope.clone(),
            services: services.clone(),
            native: Arc::new(RecordingRunner::default()),
            store: Arc::new(SnapshotStore::open(&dir.path().join("u.redb")).unwrap()),
            catalog,
            ram_kb: 16 * 1024 * 1024,
            os_build: "26100.1".to_owned(),
        };
        Rig { engine, services, _sandbox: sandbox, _dir: dir }
    }

    #[test]
    fn destructive_update_mode_requires_explicit_confirmation() {
        let catalog = Catalog::load().unwrap();
        let default_mode = catalog.update_mode("default").unwrap();
        let security_mode = catalog.update_mode("security").unwrap();
        let disabled_mode = catalog.update_mode("disabled").unwrap();

        assert!(require_confirmation(default_mode, false).is_ok());
        assert!(require_confirmation(security_mode, false).is_ok());
        assert!(require_confirmation(disabled_mode, false).is_err());
        assert!(require_confirmation(disabled_mode, true).is_ok());
    }

    #[test]
    fn update_modes_restore_the_previous_install_and_restart_policies_on_rollback() {
        let rig = rig("update-notify");
        let scope = &rig.engine.scope;
        let version = RegPath::parse(r"HKLM\SOFTWARE\Microsoft\Windows NT\CurrentVersion").unwrap();
        scope.write(&version, "DisplayVersion", &RegValue::String("26H2".into())).unwrap();
        let au = RegPath::parse(AU_POLICY).unwrap();
        scope.write(&au, "AUOptions", &RegValue::DWord(4)).unwrap();
        scope.write(&au, "NoAutoRebootWithLoggedOnUsers", &RegValue::DWord(1)).unwrap();
        for id in ["security", "pin-version", "default"] {
            let session = rig.engine.apply_update_mode(rig.engine.catalog.update_mode(id).unwrap()).unwrap();
            let expected = (id != "default").then_some(RegValue::DWord(3));
            assert_eq!(scope.read(&au, "AUOptions").unwrap(), expected, "{id}");
            assert_eq!(scope.read(&au, "NoAutoRebootWithLoggedOnUsers").unwrap(), None, "{id}");
            rig.engine.rollback_session(session).unwrap();
            assert_eq!(scope.read(&au, "AUOptions").unwrap(), Some(RegValue::DWord(4)), "{id}");
            assert_eq!(scope.read(&au, "NoAutoRebootWithLoggedOnUsers").unwrap(), Some(RegValue::DWord(1)), "{id}");
        }
    }

    #[test]
    fn applying_and_rolling_back_update_modes_switches_active_policy_and_services() {
        let rig = rig("updatemodes");
        assert_eq!(rig.engine.current_update_mode().unwrap(), "default");

        let security = rig.engine.catalog.update_mode("security").unwrap().clone();
        let sec_session = rig.engine.apply_update_mode(&security).unwrap();
        assert_eq!(rig.engine.current_update_mode().unwrap(), "security");

        let disabled = rig.engine.catalog.update_mode("disabled").unwrap().clone();
        let dis_session = rig.engine.apply_update_mode(&disabled).unwrap();
        assert_eq!(rig.engine.current_update_mode().unwrap(), "disabled");
        assert_eq!(rig.services.startup("wuauserv"), Some(StartupType::Disabled));
        assert_eq!(rig.services.startup("UsoSvc"), Some(StartupType::Disabled));

        rig.engine.rollback_session(dis_session).unwrap();
        assert_eq!(rig.engine.current_update_mode().unwrap(), "security");
        assert_eq!(rig.services.startup("wuauserv"), Some(StartupType::Manual));
        assert_eq!(rig.services.startup("UsoSvc"), Some(StartupType::AutomaticDelayedStart));

        rig.engine.rollback_session(sec_session).unwrap();
        assert_eq!(rig.services.startup("UsoSvc"), Some(StartupType::Automatic));
        assert_eq!(rig.engine.current_update_mode().unwrap(), "default");
    }

    #[test]
    fn a_failing_service_change_reverts_earlier_registry_writes_and_marks_session_failed() {
        let rig = rig("updatefail");
        let mut mode = rig.engine.catalog.update_mode("disabled").unwrap().clone();
        mode.services.push(ServiceRule {
            name: "RpcSs".to_owned(),
            startup: StartupType::Disabled,
            original: StartupType::Automatic,
            optional: false,
        });

        assert!(matches!(rig.engine.apply_update_mode(&mode), Err(EngineError::ProtectedService(_))));
        let au = RegPath::parse(AU_POLICY).unwrap();
        assert_eq!(
            rig.engine.scope.read(&au, "NoAutoUpdate").unwrap(),
            None,
            "registry write must be reverted when a later service rule fails"
        );
        assert_eq!(rig.engine.current_update_mode().unwrap(), "default");
        let sessions = rig.engine.store.sessions().unwrap();
        assert_eq!(sessions[0].state, SessionState::Failed);
    }

    #[test]
    fn a_service_that_windows_puts_back_fails_the_mode_and_reverts_everything() {
        let rig = rig("updatepinned");
        rig.services.pin("wuauserv");
        let disabled = rig.engine.catalog.update_mode("disabled").unwrap().clone();

        let error = rig.engine.apply_update_mode(&disabled).unwrap_err();
        assert!(matches!(&error, EngineError::Message(text) if text.contains("wuauserv") && !text.contains("UsoSvc")), "{error}");
        assert_eq!(rig.engine.current_update_mode().unwrap(), "default");
        assert_eq!(rig.services.startup("UsoSvc"), Some(StartupType::Automatic));
        assert_eq!(rig.services.startup("BITS"), Some(StartupType::Manual));
        assert_eq!(rig.engine.store.sessions().unwrap()[0].state, SessionState::Failed);
    }

    #[test]
    fn enabled_modes_keep_windows_managed_bits_and_delayed_orchestrator() {
        let rig = rig("update-delayed");
        let version = RegPath::parse(r"HKLM\SOFTWARE\Microsoft\Windows NT\CurrentVersion").unwrap();
        rig.engine.scope.write(&version, "DisplayVersion", &RegValue::String("26H2".into())).unwrap();
        for bits in [StartupType::Manual, StartupType::AutomaticDelayedStart] {
            rig.services.force("BITS", bits);
            rig.services.force("UsoSvc", StartupType::AutomaticDelayedStart);
            for id in ["pin-version", "security", "default"] {
                rig.engine.apply_update_mode(rig.engine.catalog.update_mode(id).unwrap()).unwrap();
                assert_eq!(rig.services.startup("BITS"), Some(bits), "{id}");
                assert_eq!(rig.services.startup("UsoSvc"), Some(StartupType::AutomaticDelayedStart), "{id}");
            }
        }
    }

    #[test]
    fn default_mode_clears_existing_policy_values_and_restores_service_startups() {
        let rig = rig("updatedefault");
        let au = RegPath::parse(AU_POLICY).unwrap();
        rig.engine.scope.write(&au, "NoAutoUpdate", &RegValue::DWord(1)).unwrap();
        rig.services.force("wuauserv", StartupType::Disabled);
        rig.services.force("BITS", StartupType::Disabled);
        rig.services.force("UsoSvc", StartupType::Disabled);
        assert_eq!(rig.engine.current_update_mode().unwrap(), "disabled");

        let default_mode = rig.engine.catalog.update_mode("default").unwrap().clone();
        rig.engine.apply_update_mode(&default_mode).unwrap();
        assert_eq!(rig.engine.current_update_mode().unwrap(), "default");
        assert_eq!(rig.engine.scope.read(&au, "NoAutoUpdate").unwrap(), None);
        assert_eq!(rig.services.startup("wuauserv"), Some(StartupType::Manual));
        assert_eq!(rig.services.startup("BITS"), Some(StartupType::Manual));
        assert_eq!(rig.services.startup("UsoSvc"), Some(StartupType::AutomaticDelayedStart));
    }
}
