// Made by Nordan
//! Applies, detects and reverts catalog entries transactionally.

use crate::error::{EngineError, Result};
use crate::jobs::CancelToken;
use crate::registry::{RegPath, RegTarget, RegValue, RegistryScope, resolve_value};
use crate::services::{ServiceBackend, guard_change};
use crate::snapshot::{AppliedState, Change, ChangeRecord, FeatureStep, SessionState, SnapshotStore, unix_now};

mod journal;
mod preferences;
mod support;

/// Description prefix of a feature step in the timeline.
const FEATURE_STEP: &str = "Enable Windows feature ";
use std::path::PathBuf;
use std::sync::Arc;
#[cfg(any(test, feature = "testing"))]
use std::sync::Mutex;
use windowcraft_config::{Catalog, Feature, NativeOp, RegistryEntry, ServiceRule, StartupType, Tweak, TweakKind};

/// Runs non-registry operations. The real implementation lives in `native`;
/// tests substitute a recorder that can inject failures.
pub trait NativeRunner: Send + Sync {
    fn remaining_appx(&self, patterns: &[&str]) -> Result<Option<String>>;
    /// `OneDrive.exe` that is still present after its uninstaller finished.
    fn remaining_onedrive(&self) -> Result<Option<PathBuf>>;
    /// True when a Run command starts a OneDrive that is no longer there.
    fn orphaned_onedrive_startup(&self, command: &RegValue) -> Result<bool>;
    fn clean_temp(&self, cancel: &CancelToken) -> Result<crate::cleaner::CleanResult> {
        self.run(&NativeOp::TempCleanup, cancel)?;
        Ok(crate::cleaner::CleanResult::default())
    }
    fn remove_appx(&self, pattern: &str, cancel: &CancelToken) -> Result<crate::appx::RemovalReport> {
        cancel.check()?;
        self.run(&NativeOp::RemoveAppx { pattern: pattern.to_owned() }, cancel)?;
        if let Some(name) = self.remaining_appx(&[pattern])? {
            return Err(EngineError::Invalid(format!("{name} is still installed")));
        }
        Ok(crate::appx::RemovalReport::default())
    }
    fn run(&self, op: &NativeOp, cancel: &CancelToken) -> Result<()>;
    fn enable_feature(&self, name: &str, cancel: &CancelToken) -> Result<()>;
    fn disable_feature(&self, name: &str, cancel: &CancelToken) -> Result<()>;
    fn feature_enabled(&self, name: &str) -> Result<bool>;
}

/// Records operations without touching the system.
#[cfg(any(test, feature = "testing"))]
#[derive(Debug, Default)]
pub struct RecordingRunner {
    pub installed_appx: Mutex<Vec<String>>,
    /// Stands in for the account's OneDrive folder. None means nothing to find.
    pub onedrive_folder: Mutex<Option<PathBuf>>,
    pub ran: Mutex<Vec<NativeOp>>,
    pub features: Mutex<Vec<String>>,
    pub disabled_features: Mutex<Vec<String>>,
    /// Features that report as already on.
    pub features_on: Mutex<Vec<String>>,
    pub fail_on: Mutex<Option<NativeOp>>,
    /// An optional feature that fails to enable.
    pub fail_feature: Mutex<Option<String>>,
    pub feature_query_fails: std::sync::atomic::AtomicBool,
}

#[cfg(any(test, feature = "testing"))]
impl NativeRunner for RecordingRunner {
    fn remaining_appx(&self, patterns: &[&str]) -> Result<Option<String>> {
        let packages = self.installed_appx.lock().unwrap();
        Ok(packages.iter().find(|name| patterns.iter().any(|p| crate::win::wildcard_match(p, name))).cloned())
    }

    fn remaining_onedrive(&self) -> Result<Option<PathBuf>> {
        crate::native::onedrive::remaining_in(self.onedrive_folder.lock().unwrap().clone())
    }

    fn orphaned_onedrive_startup(&self, command: &RegValue) -> Result<bool> {
        self.onedrive_folder.lock().unwrap().as_deref()
            .map_or(Ok(false), |folder| crate::native::onedrive::orphaned_startup_in(command, folder))
    }

    fn run(&self, op: &NativeOp, _cancel: &CancelToken) -> Result<()> {
        if self.fail_on.lock().is_ok_and(|fail| fail.as_ref() == Some(op)) {
            return Err(EngineError::Process { program: "injected".into(), code: 1, detail: "fault".into() });
        }
        if let Ok(mut ran) = self.ran.lock() {
            ran.push(op.clone());
        }
        Ok(())
    }

    fn enable_feature(&self, name: &str, _cancel: &CancelToken) -> Result<()> {
        if self.fail_feature.lock().is_ok_and(|fail| fail.as_deref() == Some(name)) {
            return Err(EngineError::Process { program: "injected".into(), code: 1, detail: "fault".into() });
        }
        if let Ok(mut features) = self.features.lock() {
            features.push(name.to_owned());
        }
        Ok(())
    }

    fn disable_feature(&self, name: &str, _cancel: &CancelToken) -> Result<()> {
        if let Ok(mut disabled) = self.disabled_features.lock() {
            disabled.push(name.to_owned());
        }
        Ok(())
    }

    fn feature_enabled(&self, name: &str) -> Result<bool> {
        if self.feature_query_fails.load(std::sync::atomic::Ordering::Relaxed) {
            return Err(EngineError::Invalid("injected".into()));
        }
        Ok(self.features_on.lock().is_ok_and(|on| on.iter().any(|feature| feature == name)))
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TweakAction {
    /// Queue-style apply for check tweaks and actions.
    Apply,
    /// Instant toggle.
    Set(bool),
    /// Segmented control option.
    Select(String),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Detection {
    Applied,
    Partial { matched: usize, total: usize },
    NotApplied,
    /// A required component is missing from this installation.
    Unavailable,
    /// Nothing about this entry can be compared with the live system.
    Unknown,
}

/// One row of the X-Ray Inspector.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct InspectRow {
    pub target: String,
    pub kind: String,
    pub current: String,
    pub desired: String,
    pub undo: String,
    pub matches: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Drift {
    pub tweak_id: String,
    pub tweak_name: String,
    /// Target, expected value, live value.
    pub entries: Vec<(String, String, String)>,
    /// The OS build changed after this tweak was applied.
    pub after_update: bool,
}

#[derive(Debug, Clone, Default)]
pub struct RunReport {
    pub session: u64,
    pub applied: Vec<String>,
    pub failed: Vec<(String, String)>,
    pub cancelled: bool,
}

pub struct Engine {
    pub scope: RegistryScope,
    pub services: Arc<dyn ServiceBackend>,
    pub native: Arc<dyn NativeRunner>,
    pub store: Arc<SnapshotStore>,
    pub catalog: Arc<Catalog>,
    pub ram_kb: u64,
    pub os_build: String,
}

fn value_text(value: Option<&RegValue>) -> String {
    value.map_or_else(|| "(not set)".to_owned(), RegValue::display)
}

fn startup_text(value: Option<StartupType>) -> String {
    value.map_or_else(|| "(absent)".to_owned(), |startup| startup.label().to_owned())
}

/// Picks the text for an entry under a given action.
fn desired_text<'a>(entry: &'a RegistryEntry, action: &TweakAction) -> Option<&'a str> {
    match action {
        TweakAction::Apply | TweakAction::Set(true) => entry.value.as_deref(),
        TweakAction::Set(false) => entry.original.as_deref(),
        TweakAction::Select(option) => {
            entry.values.as_ref().and_then(|values| values.get(option)).map(String::as_str)
        }
    }
}

fn extract_key(value: Option<RegValue>, key: Option<&str>) -> Option<RegValue> {
    let Some(key) = key else { return value };
    match value {
        Some(RegValue::String(text) | RegValue::ExpandString(text)) => {
            crate::registry::kv_get(&text, key).map(|v| RegValue::String(v.to_owned()))
        }
        _ => None,
    }
}

fn merge_key(before: Option<&RegValue>, key: Option<&str>, desired: Option<&RegValue>) -> Option<RegValue> {
    let Some(key) = key else { return desired.cloned() };
    let raw = match before {
        Some(RegValue::String(text) | RegValue::ExpandString(text)) => Some(text.as_str()),
        _ => None,
    };
    let val = desired.map(RegValue::display);
    crate::registry::kv_set(raw, key, val.as_deref()).map(RegValue::String)
}

/// True when a live value, or its absence, equals the wanted value. A missing
/// value stands for `absent`, the state `default_on` names, when there is one.
fn same_value(live: Option<&RegValue>, want: Option<&RegValue>, absent: Option<Option<&RegValue>>) -> bool {
    match (live, want) {
        (Some(live), Some(want)) => live.matches(want),
        (None, None) => true,
        (None, Some(want)) => absent.flatten().is_some_and(|value| value.matches(want)),
        (Some(_), None) => false,
    }
}

impl Engine {
    /// The value a missing entry stands for: the "on" value when `default_on`
    /// is true, the "off" value when it is false, nothing when it is unset.
    fn absent_value(&self, entry: &RegistryEntry) -> Result<Option<Option<RegValue>>> {
        let Some(on) = entry.default_on else { return Ok(None) };
        let text = if on { entry.value.as_deref() } else { entry.original.as_deref() };
        Ok(Some(resolve_value(entry, text, self.ram_kb)?.value))
    }

    fn registry_targets(&self, entries: &[RegistryEntry], action: &TweakAction) -> Result<Vec<RegTarget>> {
        entries.iter().map(|entry| resolve_value(entry, desired_text(entry, action), self.ram_kb)).collect()
    }

    fn read_target(&self, owner: &str, path: &RegPath, name: &str) -> Result<Option<RegValue>> {
        if self.scope == RegistryScope::System
            && matches!(name, "Flags" | "MouseSpeed" | "WindowArrangementActive")
            && let Some(live) = preferences::live_value(owner)?
        {
            return Ok(Some(live));
        }
        self.scope.read(path, name)
    }

    fn write_target(&self, owner: &str, path: &RegPath, name: &str, value: Option<&RegValue>) -> Result<()> {
        if self.scope == RegistryScope::System
            && matches!((owner, name), ("sticky-keys", "Flags") | ("mouse-acceleration", "MouseSpeed")
                | ("window-snapping", "WindowArrangementActive"))
            && let Some(value) = value
        {
            return preferences::set_live(owner, value);
        }
        self.scope.write_opt(path, name, value)?;
        if self.scope.read(path, name)?.as_ref() != value {
            return Err(EngineError::Invalid(format!("Windows did not keep {}\\{name}", path.display())));
        }
        Ok(())
    }

    fn set_service(&self, name: &str, startup: StartupType) -> Result<()> {
        self.services.set_startup(name, startup)?;
        if self.services.query(name)?.is_none_or(|s| s.startup != startup) {
            return Err(EngineError::Invalid(format!("Windows did not keep the startup mode for {name}")));
        }
        Ok(())
    }

    fn service_target(rule: &ServiceRule, action: &TweakAction) -> StartupType {
        if matches!(action, TweakAction::Set(false)) { rule.original } else { rule.startup }
    }

    /// A catalog rule for manual startup must not re-enable a service the user
    /// disabled. Custom rules name the mode the user asked for.
    fn keeps_disabled(tweak_id: &str, rule: &ServiceRule, live: StartupType) -> bool {
        tweak_id != "custom-services" && rule.startup == StartupType::Manual && live == StartupType::Disabled
    }

    fn remaining_appx(&self, tweak: &Tweak) -> Result<Option<String>> {
        let patterns: Vec<_> = tweak.apply.iter().filter_map(|op| match op {
            NativeOp::RemoveAppx { pattern } => Some(pattern.as_str()),
            _ => None,
        }).collect();
        if patterns.is_empty() { Ok(None) } else { self.native.remaining_appx(&patterns) }
    }

    /// Compares a tweak with the live system.
    pub fn detect(&self, tweak: &Tweak) -> Result<Detection> {
        if !self.available(tweak)? {
            return Ok(Detection::Unavailable);
        }
        let system = self.system_check(&tweak.id)?;
        if !tweak.is_detectable() && system.is_none() {
            return Ok(Detection::Unknown);
        }
        if tweak.kind == TweakKind::Segmented {
            return Ok(if self.current_option(tweak)?.is_some() { Detection::Applied } else { Detection::NotApplied });
        }

        let mut matched = usize::from(system.is_some_and(|(_, matches)| matches));
        let mut total = usize::from(system.is_some());
        for (entry, target) in tweak.registry.iter().zip(self.registry_targets(&tweak.registry, &TweakAction::Apply)?) {
            // The inspector lists edition-specific items as unavailable. Keep them in the denominator.
            total += 1;
            if !self.supports_entry(&tweak.id, entry)? {
                continue;
            }
            let live = extract_key(self.read_target(&tweak.id, &target.path, &target.name)?, target.key.as_deref());
            let absent = self.absent_value(entry)?;
            let logical = preferences::logical_target(&tweak.id, live.as_ref())?;
            let same = same_value(logical.as_ref(), target.value.as_ref(), absent.as_ref().map(Option::as_ref));
            matched += usize::from(same);
        }
        for rule in &tweak.services {
            if let Some(info) = self.services.query(&rule.name)? {
                total += 1;
                matched += usize::from(info.startup == rule.startup || Self::keeps_disabled(&tweak.id, rule, info.startup));
            } else if !rule.optional {
                return Ok(Detection::Unavailable);
            }
        }

        Ok(match matched {
            0 if total == 0 => Detection::Unavailable,
            0 => Detection::NotApplied,
            n if n == total && self.remaining_appx(tweak)?.is_some() => Detection::Partial { matched, total: total + 1 },
            n if n == total => Detection::Applied,
            n => Detection::Partial { matched: n, total },
        })
    }

    /// Finds which segmented option the live registry corresponds to.
    pub fn current_option(&self, tweak: &Tweak) -> Result<Option<String>> {
        if !self.available(tweak)? {
            return Ok(None);
        }
        for option in &tweak.options {
            let action = TweakAction::Select(option.value().to_owned());
            let mut all = true;
            for target in self.registry_targets(&tweak.registry, &action)? {
                let live = extract_key(self.read_target(&tweak.id, &target.path, &target.name)?, target.key.as_deref());
                all &= match (&live, &target.value) {
                    (Some(live), Some(want)) => live.matches(want),
                    (Some(RegValue::DWord(0)), None) if tweak.id == "taskbar-combine" => true,
                    (None, None) => true,
                    _ => false,
                };
            }
            if all {
                return Ok(Some(option.value().to_owned()));
            }
        }
        Ok(None)
    }

    /// Current, target and undo values for every target of a tweak.
    pub fn inspect(&self, tweak: &Tweak, action: &TweakAction) -> Result<Vec<InspectRow>> {
        let snapshot = self.undo_values(&tweak.id)?;
        let mut rows = Vec::new();
        let available = self.available(tweak)?;
        if available && let Some((check, matches)) = self.system_check(&tweak.id)? {
            rows.push(InspectRow {
                target: check.into(), kind: "System".into(), current: matches.to_string(),
                desired: "true".into(), undo: String::new(), matches,
            });
        }
        for (entry, target) in tweak.registry.iter().zip(self.registry_targets(&tweak.registry, action)?) {
            let live = extract_key(self.read_target(&tweak.id, &target.path, &target.name)?, target.key.as_deref());
            let key = match &entry.key {
                Some(k) => format!("{}\\{} [{k}]", entry.path, entry.name),
                None => format!("{}\\{}", entry.path, entry.name),
            };
            if !available || !self.supports_entry(&tweak.id, entry)? {
                rows.push(InspectRow {
                    target: key, kind: format!("{:?}", entry.kind), current: value_text(live.as_ref()),
                    desired: "Unavailable".into(), undo: String::new(), matches: false,
                });
                continue;
            }
            let undo = snapshot.as_ref().and_then(|values| values.iter().find(|(k, _)| *k == key)).map_or_else(
                || match entry.original.as_deref() {
                    None | Some(windowcraft_config::REMOVE_ENTRY) => "(remove value)".to_owned(),
                    Some(text) => text.to_owned(),
                },
                |(_, value)| value.clone(),
            );
            let absent = self.absent_value(entry)?;
            let logical = preferences::logical_target(&tweak.id, live.as_ref())?;
            let matches = same_value(logical.as_ref(), target.value.as_ref(), absent.as_ref().map(Option::as_ref));
            let desired = preferences::merged_value(&tweak.id, live.as_ref(), target.value.as_ref())?;
            rows.push(InspectRow {
                target: key,
                kind: format!("{:?}", entry.kind),
                current: value_text(live.as_ref()),
                desired: desired.as_ref().map_or_else(|| "(remove value)".to_owned(), RegValue::display),
                undo,
                matches,
            });
        }
        for rule in &tweak.services {
            let live = self.services.query(&rule.name)?.map(|info| info.startup);
            let desired = match live {
                Some(live) if !matches!(action, TweakAction::Set(false)) && Self::keeps_disabled(&tweak.id, rule, live) => live,
                _ => Self::service_target(rule, action),
            };
            let target = format!("Service {}", rule.name);
            let undo = snapshot.as_ref().and_then(|values| values.iter().find(|(key, _)| *key == target))
                .map_or_else(|| format!("Default: {}", rule.original.label()), |(_, value)| value.clone());
            rows.push(InspectRow {
                target,
                kind: "StartupType".to_owned(),
                current: startup_text(live),
                desired: desired.label().to_owned(),
                undo,
                matches: live == Some(desired),
            });
        }
        Ok(rows)
    }

    /// Follow the saved applications, skipping repairs and sessions already
    /// rolled back. Older databases only identify the first and last apply.
    fn applications(&self, state: &AppliedState) -> Result<Vec<u64>> {
        let first = state.undo_session();
        let mut session = state.session;
        let mut sessions = vec![session];
        while session > first {
            session = self.store.previous_applied(session, &state.tweak_id)?
                .filter(|prior| (first..session).contains(&prior.session))
                .map_or(first, |prior| prior.session);
            sessions.push(session);
        }
        sessions.reverse();
        Ok(sessions)
    }

    /// A newer catalog can introduce a target long after the first apply.
    fn applied_records(&self, state: &AppliedState, from: u64) -> Result<Vec<ChangeRecord>> {
        let sessions = self.applications(state)?;
        let Some(start) = sessions.iter().position(|&id| id == from) else { return Ok(Vec::new()) };
        let mut records = Vec::new();
        for &session in &sessions[start..] {
            records.extend(self.store.changes(session)?.into_iter().filter(|r| r.owner == state.tweak_id));
        }
        Ok(records)
    }

    /// The inspector uses the first outstanding write to each target.
    fn undo_values(&self, tweak_id: &str) -> Result<Option<Vec<(String, String)>>> {
        let Some(state) = self.store.applied_state(tweak_id)? else {
            return Ok(None);
        };
        let records = self.applied_records(&state, state.undo_session())?;
        let mut values = Vec::new();
        for record in records.iter().filter(|record| !record.rolled_back) {
            let value = match &record.change {
                Change::Service { before, .. } => startup_text(*before),
                Change::Registry { before, .. } => value_text(before.as_ref()),
                _ => continue,
            };
            values.push((record.change.target(), value));
        }
        Ok(Some(values))
    }

    /// On failure, roll back completed steps that have saved undo information.
    pub fn apply_tweak(&self, session: u64, tweak: &Tweak, action: &TweakAction, cancel: &CancelToken) -> Result<()> {
        if tweak.is_retired() {
            return Err(EngineError::Unsupported(format!("Retired setting: {}", tweak.id)));
        }
        if !self.available(tweak)? {
            return Err(EngineError::Unsupported(format!("{} is unavailable on this system", tweak.name)));
        }
        if matches!(action, TweakAction::Select(option) if !tweak.options.iter().any(|o| o.value() == option))
            || (tweak.kind == windowcraft_config::TweakKind::Segmented && !matches!(action, TweakAction::Select(_)))
        {
            return Err(EngineError::Invalid(format!("Invalid option for {}", tweak.id)));
        }
        cancel.check()?;
        // Refuse protected services before anything is written.
        for rule in &tweak.services {
            guard_change(&rule.name, Self::service_target(rule, action))?;
        }

        let mut targets = Vec::new();
        for entry in &tweak.registry {
            if self.supports_entry(&tweak.id, entry)? {
                targets.push(resolve_value(entry, desired_text(entry, action), self.ram_kb)?);
            }
        }
        let mut service_targets = Vec::new();
        for rule in &tweak.services {
            if let Some(info) = self.services.query(&rule.name)? {
                if !matches!(action, TweakAction::Set(false)) && Self::keeps_disabled(&tweak.id, rule, info.startup) {
                    continue;
                }
                service_targets.push((rule.name.clone(), Self::service_target(rule, action)));
            } else if !rule.optional {
                return Err(EngineError::NotFound(format!("service {}", rule.name)));
            }
        }
        let native_ops = Self::native_ops(tweak, action);
        let prepare = Self::prepare_count(tweak, action);
        let before = self.store.next_change_index(session)?;
        let outcome = (|| {
            for op in &native_ops[..prepare] {
                self.recorded_op(session, &tweak.id, op, false, cancel)?;
            }
            self.write_targets(session, &tweak.id, &targets, &service_targets, cancel)?;
            for op in &native_ops[prepare..] {
                self.recorded_op(session, &tweak.id, op, !tweak.undo.is_empty(), cancel)?;
            }
            Ok(())
        })();
        if let Err(error) = outcome {
            let records = self.store.changes_from(session, before)?;
            self.revert_records(session, &records)?;
            return Err(error);
        }

        let blocks_directory = native_ops.iter().any(|op| matches!(op, NativeOp::BlockDirectory { .. }));
        if tweak.is_detectable() || blocks_directory || (!tweak.undo.is_empty() && !tweak.irreversible) {
            // Applying twice must not forget what was there before the first
            // time, or undo would restore an already-tweaked value.
            let baseline_session = self.store.applied_state(&tweak.id)?.map_or(session, |state| state.undo_session());
            let mut registry = Vec::with_capacity(targets.len());
            for target in &targets {
                registry.push((target.path.display(), target.name.clone(), target.value.clone()));
            }
            self.store.set_applied(&AppliedState {
                tweak_id: tweak.id.clone(),
                session,
                baseline_session,
                applied_unix: unix_now(),
                os_build: self.os_build.clone(),
                registry,
                services: service_targets,
            })?;
        } else {
            self.store.clear_applied(&tweak.id)?;
        }
        Ok(())
    }

    fn prepare_count(tweak: &Tweak, action: &TweakAction) -> usize {
        if matches!(action, TweakAction::Set(false)) { 0 } else { tweak.prepare.len() }
    }

    fn native_ops<'a>(tweak: &'a Tweak, action: &TweakAction) -> Vec<&'a NativeOp> {
        let main = if matches!(action, TweakAction::Set(false)) { &tweak.undo } else { &tweak.apply };
        tweak.prepare.iter().take(Self::prepare_count(tweak, action)).chain(main).collect()
    }

    pub(crate) fn write_targets(
        &self,
        session: u64,
        owner: &str,
        targets: &[RegTarget],
        services: &[(String, StartupType)],
        cancel: &CancelToken,
    ) -> Result<()> {
        for target in targets {
            cancel.check()?;
            let raw = self.read_target(owner, &target.path, &target.name)?;
            let desired = preferences::merged_value(owner, raw.as_ref(), target.value.as_ref())?;
            let merged = merge_key(raw.as_ref(), target.key.as_deref(), desired.as_ref());
            let change = Change::Registry {
                path: target.path.display(),
                name: target.name.clone(),
                before: extract_key(raw, target.key.as_deref()),
                after: desired,
                key: target.key.clone(),
            };
            let created = if owner == "right-click-menu" && self.scope.open(&target.path)?.is_none() {
                let parent = target.path.display();
                let (class, _) = parent.rsplit_once('\\').ok_or_else(|| EngineError::Invalid(parent.clone()))?;
                1 + u8::from(self.scope.open(&RegPath::parse(class)?)?.is_none())
            } else {
                0
            };
            self.store.record_target(session, owner, change, created)?;
            self.write_target(owner, &target.path, &target.name, merged.as_ref())?;
        }
        for (name, startup) in services {
            cancel.check()?;
            guard_change(name, *startup)?;
            let info = self.services.query(name)?.ok_or_else(|| EngineError::NotFound(format!("service {name}")))?;
            self.store.record(session, owner, &[Change::Service {
                name: name.clone(), before: Some(info.startup), after: *startup,
            }])?;
            self.set_service(name, *startup)?;
        }
        Ok(())
    }

    /// Enables a feature set inside its own snapshot session.
    pub fn apply_feature(&self, feature: &Feature, option: Option<&str>, cancel: &CancelToken) -> Result<u64> {
        if !feature.has_work() {
            return Err(EngineError::Unsupported(format!("No operation for {}", feature.id)));
        }
        let session = self.store.begin_session(&feature.name)?;
        let outcome = self.feature_inner(session, feature, option, cancel);
        let state = if outcome.is_ok() { SessionState::Committed } else { SessionState::Failed };
        self.store.finish_session(session, state)?;
        outcome.map(|()| session)
    }

    fn feature_inner(
        &self,
        session: u64,
        feature: &Feature,
        option: Option<&str>,
        cancel: &CancelToken,
    ) -> Result<()> {
        let targets = self.registry_targets(&feature.registry, &TweakAction::Apply)?;
        let mut pending = Vec::new();
        for name in &feature.features {
            cancel.check()?;
            match self.native.feature_enabled(name) {
                Ok(true) => {}
                Ok(false) => pending.push(name),
                Err(error) if name.eq_ignore_ascii_case("NetFx3") && error.is_not_found() => {
                    return Err(crate::dism::netfx3_unavailable());
                }
                Err(error) => return Err(error),
            }
        }
        for name in pending {
            self.recorded_feature(session, &feature.id, name, cancel)?;
        }
        self.write_targets(session, &feature.id, &targets, &[], cancel)?;
        for op in &feature.apply {
            cancel.check()?;
            // The aggressive reset is an option on the same catalog entry.
            let selected = match op {
                NativeOp::FixWindowsUpdate { .. } => {
                    NativeOp::FixWindowsUpdate { aggressive: option == Some("Aggressive") }
                }
                other => other.clone(),
            };
            self.recorded_op(session, &feature.id, &selected, !feature.undo.is_empty(), cancel)?;
        }
        Ok(())
    }

    /// Runs one recorded change in its own session, so one-off controls such
    /// as MSI mode still appear in the timeline and can be rolled back.
    pub fn tracked(&self, label: &str, owner: &str, change: Change, work: impl FnOnce() -> Result<()>) -> Result<u64> {
        let session = self.store.begin_session(label)?;
        self.store.record(session, owner, &[change])?;
        let outcome = work();
        let state = if outcome.is_ok() { SessionState::Committed } else { SessionState::Failed };
        self.store.finish_session(session, state)?;
        outcome.map(|()| session)
    }

    /// Writes one registry value with a snapshot of the previous one.
    pub fn write_tracked(&self, label: &str, owner: &str, path: &RegPath, name: &str, value: RegValue) -> Result<u64> {
        let change = Change::Registry {
            path: path.display(),
            name: name.to_owned(),
            before: self.scope.read(path, name)?,
            after: Some(value.clone()),
            key: None,
        };
        self.tracked(label, owner, change, || self.scope.write(path, name, &value))
    }

    /// Runs a batch under a new session. One failure does not stop the rest.
    pub fn run(
        &self,
        label: &str,
        items: &[(&Tweak, TweakAction)],
        cancel: &CancelToken,
        mut progress: impl FnMut(usize, &str),
    ) -> Result<RunReport> {
        let session = self.store.begin_session(label)?;
        let mut report = RunReport { session, ..RunReport::default() };
        let mut committed = false;
        let restore = items.iter().find(|(tweak, _)| tweak.id == "restore-point");
        let ordered = restore.into_iter().chain(items.iter().filter(|(tweak, _)| tweak.id != "restore-point"));
        for (index, (tweak, action)) in ordered.enumerate() {
            if cancel.is_cancelled() {
                report.cancelled = true;
                break;
            }
            progress(index, &tweak.name);
            match self.apply_tweak(session, tweak, action, cancel) {
                Ok(()) => {
                    // Keep the applied policies and their undo records even if
                    // Windows accepted a removal request but kept the package.
                    committed = true;
                    let problem = if *action == TweakAction::Apply { self.removal_problem(tweak) } else { None };
                    match problem {
                        None => report.applied.push(tweak.id.clone()),
                        Some(message) => report.failed.push((tweak.id.clone(), message)),
                    }
                }
                Err(EngineError::Cancelled) => {
                    report.cancelled = true;
                    break;
                }
                Err(error) => {
                    report.failed.push((tweak.id.clone(), error.to_string()));
                    if tweak.id == "restore-point" {
                        break;
                    }
                }
            }
        }
        let state = if !committed && !report.failed.is_empty() {
            SessionState::Failed
        } else {
            SessionState::Committed
        };
        self.store.finish_session(session, state)?;
        Ok(report)
    }

    /// Restores recorded values in reverse order.
    pub(crate) fn revert_records(&self, session: u64, records: &[ChangeRecord]) -> Result<()> {
        self.revert_batch(session, records, &mut std::collections::BTreeMap::new())
    }

    fn revert_batch(
        &self, session: u64, records: &[ChangeRecord], owners: &mut std::collections::BTreeMap<String, bool>,
    ) -> Result<()> {
        let mut first_error = None;
        let mut reverted = Vec::with_capacity(records.len());
        for record in records.iter().filter(|record| matches!(record.change, Change::Native { .. })) {
            if let Some(step) = self.store.step(session, record.index)?
                && step.state == crate::snapshot::StepState::Undoing
            {
                owners.insert(record.owner.clone(), record.rolled_back);
            }
        }
        let pending = || records.iter().rev().filter(|record| !record.rolled_back);
        // Restore preferences before notifying Explorer or reinstalling a package.
        let ordered = pending().filter(|r| !matches!(r.change, Change::Native { .. }))
            .chain(pending().filter(|r| matches!(r.change, Change::Native { .. })));
        for record in ordered {
            let outcome = match &record.change {
                Change::Registry { path, name, before, after, key: None } => RegPath::parse(path)
                    .and_then(|path| {
                        let mut value = before.clone();
                        if matches!(record.owner.as_str(), "hide-settings-home" | "num-lock" | "ipv46" | "sticky-keys") {
                            let live = self.read_target(&record.owner, &path, name)?;
                            if &live != after {
                                let old = preferences::logical_target(&record.owner, before.as_ref())?;
                                value = preferences::merged_value(&record.owner, live.as_ref(), old.as_ref())?;
                            }
                        }
                        self.write_target(&record.owner, &path, name, value.as_ref())?;
                        if record.owner == "right-click-menu" && name.is_empty() && before.is_none() {
                            let created = self.store.created_keys(session, record.index)?;
                            if created >= 1 {
                                self.scope.remove_if_empty(&path)?;
                            }
                            if created == 2 && let Some((parent, _)) = path.display().rsplit_once('\\') {
                                self.scope.remove_if_empty(&RegPath::parse(parent)?)?;
                            }
                        }
                        Ok(())
                    }),
                Change::Registry { path, name, before, key: Some(key), .. } => {
                    crate::registry::RegPath::parse(path).and_then(|path| {
                        let live = self.scope.read(&path, name)?;
                        let merged = merge_key(live.as_ref(), Some(key), before.as_ref());
                        self.scope.write_opt(&path, name, merged.as_ref())
                    })
                }
                Change::Service { name, before: Some(before), .. } => self.set_service(name, *before),
                Change::Native { .. } => match self.undo_native(record, owners) {
                    Ok(true) => {
                        self.store.mark_rolled_back(session, &[record.index])?;
                        continue;
                    }
                    Ok(false) => continue,
                    Err(error) => Err(error),
                },
                Change::Service { .. } => continue,
                Change::Task { path, before, .. } => crate::tasks::set_enabled(path, *before),
            };
            match outcome {
                Ok(()) => reverted.push(record.index),
                Err(error) => {
                    first_error.get_or_insert(error);
                }
            }
        }
        self.store.mark_rolled_back(session, &reverted)?;
        first_error.map_or(Ok(()), Err)
    }

    /// Runs one catalog operation. Registry trees go through `scope` like
    /// every other registry write, so a sandbox keeps them inside it.
    fn run_op(&self, op: &NativeOp, cancel: &CancelToken) -> Result<()> {
        match op {
            NativeOp::RegDeleteTree { path } => self.scope.delete_tree(&RegPath::parse(path)?),
            other => self.native.run(other, cancel),
        }
    }

    fn run_undo_ops(&self, owner: &str) -> Result<()> {
        let tweak = self.catalog.tweak(owner).map(|tweak| &tweak.undo);
        let undo = tweak.or_else(|| self.catalog.feature(owner).map(|feature| &feature.undo));
        for op in undo.into_iter().flatten() {
            if matches!(op, NativeOp::RegDeleteTree { .. }) {
                return Err(EngineError::Unsupported("Rollback cannot erase a registry tree".into()));
            }
            self.run_op(op, &CancelToken::new())?;
        }
        Ok(())
    }

    /// Undo later writes first so their snapshots cannot bring the setting
    /// back. Keep the original session id for key ownership and the journal.
    /// Notify the shell only after all the values have been restored.
    fn revert_applications(&self, mut records: Vec<ChangeRecord>) -> Result<()> {
        records.sort_by_key(|r| (r.session, r.index));
        let mut sessions: Vec<_> = records.iter().filter(|r| !r.rolled_back).map(|r| r.session).collect();
        sessions.dedup();
        let (native, values): (Vec<_>, Vec<_>) = records.into_iter()
            .partition(|r| matches!(r.change, Change::Native { .. }));
        let mut owners = std::collections::BTreeMap::new();
        for group in [values, native] {
            for batch in group.chunk_by(|a, b| a.session == b.session).rev() {
                self.revert_batch(batch[0].session, batch, &mut owners)?;
            }
        }
        // A later session can still contain unrelated changes.
        for id in sessions {
            if self.store.changes(id)?.iter().all(|r| r.rolled_back)
                && self.store.session(id)?.is_some_and(|s| s.state == SessionState::Committed)
                && self.irreversible_in_session(id)?.is_empty()
            {
                self.store.finish_session(id, SessionState::RolledBack)?;
            }
        }
        Ok(())
    }

    fn forget_target(state: &mut AppliedState, change: &Change) {
        match change {
            Change::Registry { path, name, .. } => state.registry.retain(|(p, n, _)| p != path || n != name),
            Change::Service { name, .. } => state.services.retain(|(n, _)| n != name),
            _ => {}
        }
    }

    /// Reverts the selected session and reapplications of its tweaks only.
    pub fn rollback_session(&self, session: u64) -> Result<()> {
        let mut records = self.store.changes(session)?;
        let partial = !self.irreversible_in_session(session)?.is_empty();
        let mut affected = Vec::new();
        for state in self.store.applied()? {
            if session < state.undo_session() || session > state.session
                || !records.iter().any(|r| r.session == session && r.owner == state.tweak_id)
            {
                continue;
            }
            if session != state.session {
                let chain = self.applied_records(&state, session)?;
                if chain.is_empty() {
                    continue;
                }
                records.extend(chain.into_iter().filter(|r| r.session != session));
            }
            affected.push(state);
        }
        self.revert_applications(records)?;
        // The journal is already durable. Remove the tracking rows for
        // fully reverted tweaks in one transaction, even for large presets.
        let cleared: Vec<_> = affected.iter().filter(|s| s.undo_session() == session).map(|s| s.tweak_id.as_str()).collect();
        self.store.clear_applied_batch(&cleared)?;
        for mut state in affected.into_iter().filter(|s| s.undo_session() != session) {
            if let Some(mut previous) = self.store.previous_applied(session, &state.tweak_id)? {
                // An older row may have been undone after this snapshot was saved.
                for row in self.store.changes(previous.session)? {
                    if row.owner == state.tweak_id && row.rolled_back {
                        Self::forget_target(&mut previous, &row.change);
                    }
                }
                self.store.set_applied(&previous)?;
            } else {
                // Sessions saved before 2.2.3 have no previous target map.
                state.session = state.undo_session();
                self.store.set_applied(&state)?;
            }
        }
        let state = if partial { SessionState::PartlyRolledBack } else { SessionState::RolledBack };
        self.store.finish_session(session, state)
    }

    /// Names of tweaks in a session that a rollback cannot fully restore.
    pub fn irreversible_in_session(&self, session: u64) -> Result<Vec<String>> {
        let mut names = Vec::new();
        let committed = self.store.session(session)?.is_some_and(|s| s.state == SessionState::Committed);
        for record in self.store.changes(session)? {
            let native = matches!(record.change, Change::Native { .. });
            let step = if native { self.store.step(session, record.index)? } else { None };
            let kept = if let Some(step) = &step {
                let incomplete = step.state != crate::snapshot::StepState::Completed && !record.rolled_back;
                if !step.permanent && !incomplete {
                    continue;
                }
                self.catalog.tweak(&record.owner).map(|t| &t.name)
                    .or_else(|| self.catalog.feature(&record.owner).map(|f| &f.name)).or(Some(&record.owner))
            } else if let Some(tweak) = self.catalog.tweak(&record.owner) {
                let no_undo = native && ((!committed && !record.rolled_back)
                    || !journal::legacy_reversible(tweak, &record.change));
                // A Store reinstall for one user cannot restore provisioning
                // or registrations removed from other accounts.
                let removed_appx = native && tweak.apply.iter().any(|op| matches!(op, NativeOp::RemoveAppx { .. } | NativeOp::RemoveOnedrive));
                (tweak.irreversible || no_undo || removed_appx).then_some(&tweak.name)
            } else if let Some(feature) = self.catalog.feature(&record.owner) {
                // 0.1.0 recorded feature steps without their earlier state,
                // so a rollback of those sessions cannot turn the feature off.
                let no_undo = match &record.change {
                    Change::Native { feature: Some(_), .. } => false,
                    Change::Native { description, .. } if description.starts_with(FEATURE_STEP) => true,
                    Change::Native { .. } => feature.undo.is_empty() || (!committed && !record.rolled_back),
                    _ => false,
                };
                (feature.irreversible || no_undo).then_some(&feature.name)
            } else {
                None
            };
            if let Some(name) = kept
                && !names.contains(name)
            {
                names.push(name.clone());
            }
        }
        Ok(names)
    }

    /// Reverts a single key or service from a session.
    pub fn rollback_change(&self, session: u64, index: u32) -> Result<()> {
        let entry = self.store.change(session, index)?
            .ok_or_else(|| EngineError::NotFound(format!("change {index} in session {session}")))?;
        if entry.rolled_back {
            return Ok(());
        }
        if matches!(entry.change, Change::Native { .. }) {
            return Err(EngineError::Unsupported("Native operations require session rollback".into()));
        }
        let state = self.store.applied_state(&entry.owner)?;
        let mut chain = match &state {
            Some(state) => self.applied_records(state, session)?,
            None => Vec::new(),
        };
        let tracked = !chain.is_empty();
        let target = entry.change.target();
        chain.retain(|r| r.session > session && !matches!(r.change, Change::Native { .. })
            && r.change.target().eq_ignore_ascii_case(&target));
        chain.push(entry.clone());
        self.revert_applications(chain)?;
        if let Some(mut state) = state && tracked {
            Self::forget_target(&mut state, &entry.change);
            if state.registry.is_empty() && state.services.is_empty() {
                self.store.clear_applied(&entry.owner)?;
            } else {
                self.store.set_applied(&state)?;
            }
        }
        Ok(())
    }

    pub fn can_undo(&self, tweak: &Tweak) -> Result<bool> {
        if tweak.irreversible {
            return Ok(false);
        }
        let Some(state) = self.store.applied_state(&tweak.id)? else { return Ok(false) };
        Ok(self.applied_records(&state, state.undo_session())?.iter().any(|r| !r.rolled_back))
    }

    /// Restores only values for which a snapshot exists.
    pub fn undo_tweak(&self, tweak: &Tweak) -> Result<()> {
        if tweak.irreversible {
            return Err(EngineError::Unsupported(format!("{} cannot be undone automatically", tweak.name)));
        }
        if let Some(state) = self.store.applied_state(&tweak.id)? {
            let records = self.applied_records(&state, state.undo_session())?;
            if records.iter().any(|r| !r.rolled_back) {
                self.revert_applications(records)?;
                return self.store.clear_applied(&tweak.id);
            }
        }

        Err(EngineError::Unsupported(format!("No snapshot for {}", tweak.name)))
    }

    fn lookup_tweak(&self, id: &str) -> Option<Tweak> {
        self.catalog
            .tweak(id)
            .cloned()
            .or_else(|| crate::gaming::display_toggles().into_iter().find(|tweak| tweak.id == id))
    }

    fn drift_changes(&self, state: &AppliedState) -> Result<Vec<Change>> {
        let tweak = self.lookup_tweak(&state.tweak_id);
        if let Some(tweak) = &tweak && !self.available(tweak)? {
            return Ok(Vec::new());
        }
        let mut changes = Vec::new();
        for (path, name, expected) in &state.registry {
            // Old paths remain in history for rollback, never for a new write.
            let Some(entry) = tweak.as_ref().and_then(|t| t.registry.iter().find(|entry| {
                entry.name.eq_ignore_ascii_case(name)
                    && RegPath::parse(&entry.path).is_ok_and(|p| p.display().eq_ignore_ascii_case(path))
            })) else { continue };
            if !self.supports_entry(&state.tweak_id, entry)? {
                continue;
            }
            let allowed = if let Some(values) = &entry.values {
                values.values().any(|text| resolve_value(entry, Some(text), self.ram_kb).is_ok_and(|t| t.value == *expected))
            } else {
                resolve_value(entry, entry.value.as_deref(), self.ram_kb)?.value == *expected
                    || (tweak.as_ref().is_some_and(|t| t.kind == TweakKind::Toggle)
                        && resolve_value(entry, entry.original.as_deref(), self.ram_kb)?.value == *expected)
            };
            if !allowed {
                continue;
            }
            let live = extract_key(self.read_target(&state.tweak_id, &RegPath::parse(path)?, name)?, entry.key.as_deref());
            let logical = preferences::logical_target(&state.tweak_id, live.as_ref())?;
            let absent = self.absent_value(entry)?;
            if !same_value(logical.as_ref(), expected.as_ref(), absent.as_ref().map(Option::as_ref)) {
                let desired = preferences::merged_value(&state.tweak_id, live.as_ref(), expected.as_ref())?;
                changes.push(Change::Registry {
                    path: path.clone(), name: name.clone(), before: live, after: desired, key: entry.key.clone(),
                });
            }
        }
        for (name, expected) in &state.services {
            if state.tweak_id != "custom-services" && !tweak.as_ref().is_some_and(|t| t.services.iter().any(|rule| {
                rule.name.eq_ignore_ascii_case(name)
                    && (rule.startup == *expected || (t.kind == TweakKind::Toggle && rule.original == *expected))
            })) {
                continue;
            }
            if let Some(info) = self.services.query(name)?
                && info.startup != *expected
                && !tweak.as_ref().is_some_and(|t| t.kind != TweakKind::Toggle && t.services.iter().any(|rule| {
                    rule.name.eq_ignore_ascii_case(name) && Self::keeps_disabled(&state.tweak_id, rule, info.startup)
                }))
            {
                changes.push(Change::Service { name: name.clone(), before: Some(info.startup), after: *expected });
            }
        }
        Ok(changes)
    }

    pub fn detect_drift(&self) -> Result<Vec<Drift>> {
        let mut drifted = Vec::new();
        for state in self.store.applied()? {
            let entries: Vec<_> = self.drift_changes(&state)?.into_iter().filter_map(|change| {
                let target = change.target();
                match change {
                    Change::Registry { before, after, .. } => Some((target, value_text(after.as_ref()), value_text(before.as_ref()))),
                    Change::Service { before, after, .. } => Some((target, after.label().into(), startup_text(before))),
                    _ => None,
                }
            }).collect();
            if !entries.is_empty() {
                drifted.push(Drift {
                    tweak_name: self.lookup_tweak(&state.tweak_id).map_or_else(|| state.tweak_id.clone(), |t| t.name),
                    tweak_id: state.tweak_id,
                    entries,
                    after_update: state.os_build != self.os_build,
                });
            }
        }
        Ok(drifted)
    }

    /// Repairs have their own undo values and leave the original baseline alone.
    pub fn repair_drift(&self) -> Result<usize> {
        let mut plan = Vec::new();
        for state in self.store.applied()? {
            let changes = self.drift_changes(&state)?;
            if !changes.is_empty() {
                plan.push((state.tweak_id, changes));
            }
        }
        if plan.is_empty() {
            return Ok(0);
        }
        let session = self.store.begin_session(&format!("Re-apply {} drifted tweaks", plan.len()))?;
        let result = (|| {
            for (id, changes) in &plan {
                for change in changes {
                    self.store.record(session, id, std::slice::from_ref(change))?;
                    match change {
                        Change::Registry { path, name, after, key, .. } => {
                            let path = RegPath::parse(path)?;
                            let raw = self.scope.read(&path, name)?;
                            let merged = merge_key(raw.as_ref(), key.as_deref(), after.as_ref());
                            self.write_target(id, &path, name, merged.as_ref())?;
                        }
                        Change::Service { name, after, .. } => {
                            guard_change(name, *after)?;
                            self.set_service(name, *after)?;
                        }
                        _ => unreachable!("only registry and service targets can drift"),
                    }
                }
            }
            Ok(plan.len())
        })();
        if result.is_err() {
            let rollback = self.store.changes(session).and_then(|records| self.revert_records(session, &records));
            self.store.finish_session(session, SessionState::Failed)?;
            rollback?;
        } else {
            self.store.finish_session(session, SessionState::Committed)?;
        }
        result
    }

    /// Banner text for the drift guard.
    pub fn drift_summary(drifted: &[Drift]) -> Option<String> {
        if drifted.is_empty() {
            return None;
        }
        let count = drifted.len();
        let noun = if count == 1 { "tweak was" } else { "tweaks were" };
        let cause = if drifted.iter().any(|drift| drift.after_update) {
            "by a recent Windows Update"
        } else {
            "since it was applied"
        };
        Some(format!("{count} applied {noun} reset {cause}"))
    }
}
