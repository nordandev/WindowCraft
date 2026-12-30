// Made by Nordan
//! A native call can outlive the process. Only a completed call has a known effect.

use super::*;
use crate::native::validate_folder;
use crate::security::{apply_sddl, dacl_sddl};
use crate::snapshot::{AclSnapshot, NativeStep, StepState};
use std::path::{Path, PathBuf};

const RUN_KEY: &str = r"HKCU\Software\Microsoft\Windows\CurrentVersion\Run";

fn classify(op: &NativeOp, has_undo: bool) -> (bool, bool) {
    use NativeOp::*;
    match op {
        RestartExplorer | RefreshShell | BroadcastEnvironment => (false, has_undo),
        KillProcesses { .. } | RequireKbAbsent { .. } | Launch { .. } => (false, false),
        RemoveAppx { .. } | SshServer | RemoveOnedrive | RemoveEdge => (true, has_undo),
        RegDeleteTree { .. } | MarkAppxEndOfLife { .. } => (true, false),
        _ => (!has_undo, has_undo),
    }
}

fn directory(op: &NativeOp) -> Option<PathBuf> {
    let NativeOp::BlockDirectory { path } = op else { return None };
    Some(PathBuf::from(crate::win::expand_env(path)))
}

pub(super) fn legacy_reversible(tweak: &Tweak, change: &Change) -> bool {
    let Change::Native { description, .. } = change else { return true };
    if tweak.undo.is_empty() || description.starts_with("Re-applied ") {
        return false;
    }
    tweak.apply.iter().any(|op| {
        !matches!(op, NativeOp::BlockDirectory { .. } | NativeOp::AclDeny { .. } | NativeOp::KillProcesses { .. })
            && (!matches!(op, NativeOp::RestartExplorer | NativeOp::RefreshShell | NativeOp::BroadcastEnvironment)
                || tweak.undo.contains(op))
            && op.describe() == *description
    })
}

impl Engine {
    pub(super) fn recorded_op(&self, session: u64, owner: &str, op: &NativeOp, has_undo: bool, cancel: &CancelToken) -> Result<()> {
        cancel.check()?;
        let notification = matches!(op, NativeOp::RestartExplorer | NativeOp::RefreshShell | NativeOp::BroadcastEnvironment);
        let has_undo = has_undo && (!notification || self.catalog.tweak(owner).is_some_and(|t| t.undo.contains(op)));
        let (permanent, catalog_undo) = classify(op, has_undo);
        let mut step = NativeStep::started(permanent, catalog_undo);
        if self.scope == RegistryScope::System {
            step.setting = crate::native::state::Setting::capture(op)?;
        }
        let mut change = Change::native(op.describe());
        let folder = directory(op).filter(|_| self.scope == RegistryScope::System);
        if let Some(path) = &folder
            && !path.try_exists().map_err(|e| EngineError::io(path.display().to_string(), e))?
        {
            if path.parent().is_none_or(|parent| !crate::cleaner::plain_root(parent)) {
                return Err(EngineError::Invalid(format!("Refusing to create a folder under {}", path.display())));
            }
            std::fs::create_dir(path).map_err(|e| EngineError::io(path.display().to_string(), e))?;
            if let Change::Native { created_directory, .. } = &mut change {
                *created_directory = Some(path.display().to_string());
            }
        }
        let mut startup = None;
        if matches!(op, NativeOp::RemoveOnedrive) {
            let path = RegPath::parse(RUN_KEY)?;
            startup = self.scope.read(&path, "OneDrive")?;
            self.store.record(session, owner, &[Change::Registry {
                path: path.display(), name: "OneDrive".into(), before: startup.clone(), after: None, key: None,
            }])?;
        }
        let created = matches!(change, Change::Native { created_directory: Some(_), .. });
        let start = (|| {
            if let Some(path) = &folder {
                validate_folder(path)?;
                step.acl = Some(AclSnapshot { before: dacl_sddl(path)?, after: None });
                step.catalog_undo = false;
            }
            self.store.start_step(session, owner, change, &step)
        })();
        let cleanup = || -> Result<()> {
            if created && let Some(path) = &folder {
                crate::native::remove_empty_directory(path)?;
            }
            Ok(())
        };
        let index = match start {
            Ok(index) => index,
            Err(error) => {
                cleanup()?;
                return Err(error);
            }
        };
        let result = if matches!(op, NativeOp::TempCleanup) {
            self.native.clean_temp(cancel).map(|result| {
                step.permanent = result.removed_files != 0;
                step.cleanup = Some(result);
            })
        } else if let NativeOp::RemoveAppx { pattern } = op
            && self.scope == RegistryScope::System
        {
            self.native.remove_appx(pattern, cancel).map(|report| {
                if report == crate::appx::RemovalReport::default() {
                    step.permanent = false;
                    step.catalog_undo = false;
                } else if report.removed == 0 {
                    step.catalog_undo = false;
                }
            })
        } else {
            self.run_op(op, cancel)
        };
        if let Err(error) = result {
            cleanup()?;
            if let Some(setting) = step.setting {
                setting.restore()?;
                self.store.mark_rolled_back(session, &[index])?;
            }
            return Err(error);
        }
        if let Some(command) = &startup {
            // An error here would roll back a finished removal and put the dead
            // command back. `onedrive_leftover` reports an entry that stayed.
            let _ = self.remove_orphaned_startup(command);
        }
        if let (Some(acl), Some(path)) = (&mut step.acl, &folder) {
            acl.after = Some(dacl_sddl(path)?);
        }
        step.state = StepState::Completed;
        self.store.update_step(session, index, step)
    }

    /// Deletes the startup command from the snapshot if it is unchanged and
    /// its program is gone.
    fn remove_orphaned_startup(&self, before: &RegValue) -> Result<()> {
        let path = RegPath::parse(RUN_KEY)?;
        if self.native.orphaned_onedrive_startup(before)? && self.scope.read(&path, "OneDrive")?.as_ref() == Some(before) {
            self.scope.write_opt(&path, "OneDrive", None)?;
        }
        Ok(())
    }

    /// Explains what a finished OneDrive removal left behind. The removal stays
    /// recorded, so its undo keeps working.
    fn onedrive_leftover(&self, tweak: &Tweak) -> Result<Option<String>> {
        if !tweak.apply.contains(&NativeOp::RemoveOnedrive) {
            return Ok(None);
        }
        if let Some(path) = self.native.remaining_onedrive()? {
            return Ok(Some(format!(
                "The uninstaller finished, but OneDrive is still at {}. Check Installed apps in Windows Settings.",
                path.display()
            )));
        }
        if let Some(command) = self.scope.read(&RegPath::parse(RUN_KEY)?, "OneDrive")?
            && self.native.orphaned_onedrive_startup(&command)?
        {
            return Ok(Some("OneDrive was removed, but its startup entry is still in the registry.".into()));
        }
        Ok(None)
    }

    /// Checks a finished removal, because an uninstaller can report success and
    /// leave its app in place.
    pub(super) fn removal_problem(&self, tweak: &Tweak) -> Option<String> {
        match self.remaining_appx(tweak) {
            Ok(None) => self.onedrive_leftover(tweak)
                .unwrap_or_else(|error| Some(format!("Could not verify OneDrive removal. {error}"))),
            Ok(Some(name)) => Some(format!("Windows still lists {name} as installed. Other changes were applied.")),
            Err(error) => Some(format!("Could not verify package removal. {error}")),
        }
    }

    pub(super) fn recorded_feature(&self, session: u64, owner: &str, name: &str, cancel: &CancelToken) -> Result<()> {
        cancel.check()?;
        let mut step = NativeStep::started(false, false);
        let change = Change::Native {
            description: format!("{FEATURE_STEP}{name}"),
            created_directory: None,
            feature: Some(FeatureStep { name: name.into(), was_on: false }),
        };
        let index = self.store.start_step(session, owner, change, &step)?;
        self.native.enable_feature(name, cancel)?;
        step.state = StepState::Completed;
        self.store.update_step(session, index, step)
    }

    fn restore_acl(&self, record: &ChangeRecord, acl: &AclSnapshot) -> Result<()> {
        let path = self.catalog.tweak(&record.owner).and_then(|t| t.apply.iter().find_map(directory))
            .ok_or_else(|| EngineError::Unsupported("Missing folder definition for saved permissions".into()))?;
        validate_folder(&path)?;
        let current = dacl_sddl(&path)?;
        if current != acl.before {
            if Some(&current) != acl.after.as_ref() {
                return Err(EngineError::Invalid(format!("Permissions changed since the snapshot: {}", path.display())));
            }
            apply_sddl(&path, &acl.before)?;
        }
        if let Change::Native { created_directory: Some(created), .. } = &record.change
            && Path::new(created) == path
        {
            crate::native::remove_empty_directory(&path)?;
        }
        Ok(())
    }

    pub(super) fn undo_native(
        &self,
        record: &ChangeRecord,
        owners: &mut std::collections::BTreeMap<String, bool>,
    ) -> Result<bool> {
        let Change::Native { feature, description, .. } = &record.change else { return Ok(false) };
        let owner = &record.owner;
        let step = self.store.step(record.session, record.index)?;
        if let Some(step) = &step {
            if step.state != StepState::Completed {
                return Ok(false);
            }
            if let Some(setting) = step.setting {
                setting.restore()?;
                return Ok(true);
            }
            if let Some(acl) = &step.acl {
                self.restore_acl(record, acl)?;
                return Ok(true);
            }
        }
        if let Some(feature) = feature {
            if !feature.was_on {
                self.native.disable_feature(&feature.name, &CancelToken::new())?;
            }
            return Ok(true);
        }
        let undo = if let Some(step) = &step {
            step.catalog_undo
        } else {
            // Older sessions recorded a whole list up front, even after an interrupted apply.
            let committed = self.store.session(record.session)?.is_some_and(|s| s.state == SessionState::Committed);
            committed && !description.starts_with(FEATURE_STEP) && !description.starts_with("Re-applied ")
                && (self.catalog.tweak(owner).is_some_and(|t| legacy_reversible(t, &record.change))
                    || self.catalog.feature(owner).is_some_and(|f| !f.undo.is_empty()
                        && f.apply.iter().any(|op| op.describe() == *description)))
        };
        if undo {
            if let Some(done) = owners.get(owner) {
                return Ok(*done);
            }
            let mut pending = step.clone().unwrap_or_else(|| {
                let permanent = self.catalog.tweak(owner).is_some_and(|t| t.irreversible || t.apply.iter().any(|op| {
                    matches!(op, NativeOp::RemoveAppx { .. } | NativeOp::RemoveOnedrive | NativeOp::RemoveEdge)
                })) || self.catalog.feature(owner).is_some_and(|f| f.irreversible);
                NativeStep::started(permanent, true)
            });
            pending.state = StepState::Undoing;
            self.store.update_step(record.session, record.index, pending)?;
            owners.insert(owner.clone(), false);
            self.run_undo_ops(owner)?;
            owners.insert(owner.clone(), true);
        }
        Ok(step.is_some_and(|step| !step.permanent) || undo)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::services::MemoryServices;
    use crate::testing::Sandbox;

    /// Runs the OneDrive removal with `command` in the Run key. Returns the
    /// failures, the value after the run and the value after undo.
    fn removal(
        name: &str, folder: &Path, command: &RegValue,
    ) -> (Vec<(String, String)>, Option<RegValue>, Option<RegValue>) {
        let sandbox = Sandbox::new(name);
        let dir = tempfile::tempdir().unwrap();
        let native = Arc::new(RecordingRunner::default());
        *native.onedrive_folder.lock().unwrap() = Some(folder.to_path_buf());
        let engine = Engine {
            scope: sandbox.scope.clone(),
            services: Arc::new(MemoryServices::default()),
            native: native.clone(),
            store: Arc::new(SnapshotStore::open(&dir.path().join("o.redb")).unwrap()),
            catalog: Arc::new(Catalog::load().unwrap()),
            ram_kb: 0,
            os_build: "26300.1000".to_owned(),
        };
        let run = RegPath::parse(RUN_KEY).unwrap();
        engine.scope.write(&run, "OneDrive", command).unwrap();
        engine.scope.write(&run, "Other", &RegValue::DWord(1)).unwrap();
        let tweak = engine.catalog.tweak("remove-one-drive").unwrap();
        let report = engine.run("OneDrive", &[(tweak, TweakAction::Apply)], &CancelToken::new(), |_, _| {}).unwrap();
        let applied = engine.scope.read(&run, "OneDrive").unwrap();
        assert_eq!(engine.store.session(report.session).unwrap().unwrap().state, SessionState::Committed);
        engine.undo_tweak(tweak).unwrap();
        assert!(native.ran.lock().unwrap().contains(&tweak.undo[0]), "undo must reinstall OneDrive");
        assert_eq!(engine.scope.read(&run, "Other").unwrap(), Some(RegValue::DWord(1)));
        (report.failed, applied, engine.scope.read(&run, "OneDrive").unwrap())
    }

    #[test]
    fn a_removed_onedrive_loses_only_its_standard_startup_command() {
        let root = tempfile::tempdir().unwrap();
        let folder = root.path().join("OneDrive");
        let path = folder.join("OneDrive.exe");
        let standard = RegValue::String(format!(r#""{}" /background"#, path.display()));
        let (failed, applied, undone) = removal("onedrivegone", &folder, &standard);
        assert!(failed.is_empty(), "{failed:?}");
        assert_eq!((applied, undone), (None, Some(standard)));

        let custom = RegValue::String(format!(r#""{}" /background /custom"#, path.display()));
        let (failed, applied, undone) = removal("onedrivecustom", &folder, &custom);
        assert!(failed.is_empty(), "{failed:?}");
        assert_eq!((applied, undone), (Some(custom.clone()), Some(custom)));
    }

    #[test]
    fn a_onedrive_that_stays_is_reported_and_can_still_be_undone() {
        let root = tempfile::tempdir().unwrap();
        let folder = root.path().join("OneDrive");
        std::fs::create_dir(&folder).unwrap();
        let path = folder.join("OneDrive.exe");
        std::fs::write(&path, b"fixture").unwrap();
        let standard = RegValue::String(format!(r#""{}" /background"#, path.display()));
        let (failed, applied, undone) = removal("onedrivestays", &folder, &standard);
        assert_eq!(failed.len(), 1);
        assert!(failed[0].1.contains(&path.display().to_string()), "{failed:?}");
        assert_eq!((applied, undone), (Some(standard.clone()), Some(standard)));
    }
}
