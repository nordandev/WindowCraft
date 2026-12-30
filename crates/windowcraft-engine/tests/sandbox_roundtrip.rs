// Made by Nordan
//! End-to-end engine tests against real registry calls, confined to
//! `HKCU\Software\WindowCraft_TestSandbox` and an in-memory service table.

use std::sync::Arc;
use windowcraft_config::{Catalog, NativeOp, Profile, StartupType, Tweak, TweakKind, import_any};
use windowcraft_engine::executor::RecordingRunner;
use windowcraft_engine::services::MemoryServices;
use windowcraft_engine::snapshot::{Change, SessionState};
use windowcraft_engine::testing::Sandbox;
use windowcraft_engine::*;

struct Rig {
    engine: Engine,
    services: Arc<MemoryServices>,
    native: Arc<RecordingRunner>,
    sandbox: Sandbox,
    _dir: tempfile::TempDir,
}

fn rig(name: &str) -> Rig {
    let sandbox = Sandbox::new(name);
    let dir = tempfile::tempdir().unwrap();
    let catalog = Arc::new(Catalog::load().unwrap());
    let mut table: Vec<(&str, StartupType)> = Vec::new();
    for tweak in &catalog.tweaks {
        for rule in &tweak.services {
            table.push((rule.name.as_str(), rule.original));
        }
    }
    let services = Arc::new(MemoryServices::with(&table));
    let native = Arc::new(RecordingRunner::default());
    let engine = Engine {
        scope: sandbox.scope.clone(),
        services: services.clone(),
        native: native.clone(),
        store: Arc::new(SnapshotStore::open(&dir.path().join("t.redb")).unwrap()),
        catalog,
        ram_kb: 16 * 1024 * 1024,
        os_build: "26300.1000".to_owned(),
    };
    Rig { engine, services, native, sandbox, _dir: dir }
}

fn tweak<'a>(rig: &'a Rig, id: &str) -> &'a Tweak {
    rig.engine.catalog.tweak(id).unwrap_or_else(|| panic!("no tweak {id}"))
}

fn dword(rig: &Rig, path: &str, name: &str) -> Option<RegValue> {
    rig.sandbox.scope.read(&RegPath::parse(path).unwrap(), name).unwrap()
}

const SYSTEM_POLICY: &str = r"HKLM\SOFTWARE\Policies\Microsoft\Windows\System";

#[test]
fn full_lifecycle_apply_detect_snapshot_drift_rollback() {
    let rig = rig("lifecycle");
    let scope = &rig.sandbox.scope;
    let activity = tweak(&rig, "activity").clone();
    let cancel = CancelToken::new();

    // A pre-existing value must come back exactly, not a catalog default.
    let policy = RegPath::parse(SYSTEM_POLICY).unwrap();
    scope.write(&policy, "UploadUserActivities", &RegValue::DWord(7)).unwrap();

    assert_eq!(rig.engine.detect(&activity).unwrap(), Detection::NotApplied);

    // Apply
    let report = rig.engine.run("Lifecycle", &[(&activity, TweakAction::Apply)], &cancel, |_, _| {}).unwrap();
    assert_eq!(report.applied, ["activity"]);
    assert!(report.failed.is_empty());

    // Detect
    assert_eq!(rig.engine.detect(&activity).unwrap(), Detection::Applied);
    assert_eq!(dword(&rig, SYSTEM_POLICY, "UploadUserActivities"), Some(RegValue::DWord(0)));

    // Snapshot holds the true pre-change values
    let records = rig.engine.store.changes(report.session).unwrap();
    assert_eq!(records.len(), 2);
    assert!(records.iter().any(|record| matches!(
        &record.change,
        Change::Registry { name, before: Some(RegValue::DWord(7)), .. } if name == "UploadUserActivities"
    )));
    assert_eq!(rig.engine.store.session(report.session).unwrap().unwrap().state, SessionState::Committed);

    // Simulate a Windows Update resetting one value
    assert!(rig.engine.detect_drift().unwrap().is_empty());
    scope.write(&policy, "PublishUserActivities", &RegValue::DWord(1)).unwrap();

    // Detect drift
    let drifted = rig.engine.detect_drift().unwrap();
    assert_eq!(drifted.len(), 1);
    assert_eq!(drifted[0].tweak_id, "activity");
    assert_eq!(drifted[0].entries[0].1, "0");
    assert_eq!(drifted[0].entries[0].2, "1");
    assert_eq!(rig.engine.detect(&activity).unwrap(), Detection::Partial { matched: 1, total: 2 });

    // Repair keeps the original undo point
    assert_eq!(rig.engine.repair_drift().unwrap(), 1);
    assert!(rig.engine.detect_drift().unwrap().is_empty());

    // Rollback restores the pre-existing value, and removes values that were absent
    rig.engine.rollback_session(report.session).unwrap();
    assert_eq!(dword(&rig, SYSTEM_POLICY, "UploadUserActivities"), Some(RegValue::DWord(7)));
    assert_eq!(dword(&rig, SYSTEM_POLICY, "PublishUserActivities"), None);
    assert_eq!(dword(&rig, SYSTEM_POLICY, "EnableActivityFeed"), None);
    assert_eq!(rig.engine.detect(&activity).unwrap(), Detection::NotApplied);
    assert_eq!(rig.engine.store.session(report.session).unwrap().unwrap().state, SessionState::RolledBack);
    assert!(rig.engine.store.applied().unwrap().is_empty());
}

#[test]
fn applying_twice_keeps_the_true_original_for_undo() {
    let rig = rig("reapply");
    let scope = &rig.sandbox.scope;
    let activity = tweak(&rig, "activity").clone();
    let cancel = CancelToken::new();
    let policy = RegPath::parse(SYSTEM_POLICY).unwrap();
    scope.write(&policy, "UploadUserActivities", &RegValue::DWord(7)).unwrap();

    let first = rig.engine.run("First", &[(&activity, TweakAction::Apply)], &cancel, |_, _| {}).unwrap();
    let second = rig.engine.run("Second", &[(&activity, TweakAction::Apply)], &cancel, |_, _| {}).unwrap();
    assert_ne!(first.session, second.session);

    let rows = rig.engine.inspect(&activity, &TweakAction::Apply).unwrap();
    let upload = rows.iter().find(|row| row.target.ends_with("UploadUserActivities")).unwrap();
    assert_eq!(upload.undo, "7", "the inspector must show the true original");

    rig.engine.undo_tweak(&activity).unwrap();
    assert_eq!(dword(&rig, SYSTEM_POLICY, "UploadUserActivities"), Some(RegValue::DWord(7)));
    assert_eq!(dword(&rig, SYSTEM_POLICY, "PublishUserActivities"), None);
    assert!(rig.engine.store.applied_state("activity").unwrap().is_none());
}

#[test]
fn rolling_back_only_a_reapply_keeps_the_tweak_tracked() {
    let rig = rig("reapplyrollback");
    let activity = tweak(&rig, "activity").clone();
    let cancel = CancelToken::new();
    let first = rig.engine.run("First", &[(&activity, TweakAction::Apply)], &cancel, |_, _| {}).unwrap();
    let second = rig.engine.run("Second", &[(&activity, TweakAction::Apply)], &cancel, |_, _| {}).unwrap();

    rig.engine.rollback_session(second.session).unwrap();
    assert_eq!(dword(&rig, SYSTEM_POLICY, "UploadUserActivities"), Some(RegValue::DWord(0)), "still applied");
    let state = rig.engine.store.applied_state("activity").unwrap().unwrap();
    assert_eq!(state.session, first.session);

    rig.engine.rollback_session(first.session).unwrap();
    assert_eq!(dword(&rig, SYSTEM_POLICY, "UploadUserActivities"), None);
    assert!(rig.engine.store.applied_state("activity").unwrap().is_none());
}

#[test]
fn an_interrupted_session_can_still_be_rolled_back() {
    let rig = rig("interrupted");
    let scope = &rig.sandbox.scope;
    let activity = tweak(&rig, "activity").clone();
    let policy = RegPath::parse(SYSTEM_POLICY).unwrap();
    scope.write(&policy, "UploadUserActivities", &RegValue::DWord(7)).unwrap();

    // A crash leaves the session open with its writes already on disk.
    let session = rig.engine.store.begin_session("Crashed").unwrap();
    rig.engine.apply_tweak(session, &activity, &TweakAction::Apply, &CancelToken::new()).unwrap();
    assert_eq!(rig.engine.store.session(session).unwrap().unwrap().state, SessionState::Open);

    rig.engine.rollback_session(session).unwrap();
    assert_eq!(dword(&rig, SYSTEM_POLICY, "UploadUserActivities"), Some(RegValue::DWord(7)));
}

#[test]
fn a_rollback_names_what_it_cannot_restore() {
    let rig = rig("irreversiblenames");
    let ai = tweak(&rig, "reset-component-base").clone();
    let report = rig.engine.run("AI", &[(&ai, TweakAction::Apply)], &CancelToken::new(), |_, _| {}).unwrap();
    assert!(report.failed.is_empty(), "{:?}", report.failed);
    assert_eq!(rig.engine.irreversible_in_session(report.session).unwrap(), std::slice::from_ref(&ai.name));
}

#[test]
fn protected_package_reports_partial_application_and_keeps_policy_undo() {
    let rig = rig("protected-coreai");
    let mut ai = tweak(&rig, "windows-ai").clone();
    let package = "MicrosoftWindows.Client.CoreAI";
    assert!(ai.apply.is_empty());
    ai.apply.push(NativeOp::RemoveAppx { pattern: package.to_owned() });
    let ai = &ai;
    rig.native.installed_appx.lock().unwrap().push(package.to_owned());
    let report = rig.engine.run("AI", &[(ai, TweakAction::Apply)], &CancelToken::new(), |_, _| {}).unwrap();
    assert!(report.applied.is_empty());
    assert_eq!(report.failed.len(), 1);
    assert!(report.failed[0].1.contains(package));
    assert!(matches!(rig.engine.detect(ai).unwrap(), Detection::Partial { .. }));
    assert_eq!(rig.engine.store.session(report.session).unwrap().unwrap().state, SessionState::Committed);
    rig.native.installed_appx.lock().unwrap().clear();
    assert_eq!(rig.engine.detect(ai).unwrap(), Detection::Applied);
    rig.engine.rollback_session(report.session).unwrap();
    assert_eq!(rig.engine.detect(ai).unwrap(), Detection::NotApplied);
}

#[test]
fn widget_reinstall_does_not_count_as_a_full_rollback() {
    let rig = rig("widget-rollback");
    let widget = tweak(&rig, "widget");
    let report = rig.engine.run("widgets", &[(widget, TweakAction::Apply)], &CancelToken::new(), |_, _| {}).unwrap();
    assert!(report.failed.is_empty());
    rig.engine.rollback_session(report.session).unwrap();
    assert_eq!(rig.engine.store.session(report.session).unwrap().unwrap().state, SessionState::PartlyRolledBack);
    rig.engine.rollback_session(report.session).unwrap();
    assert_eq!(rig.native.ran.lock().unwrap().iter().filter(|op| **op == widget.undo[0]).count(), 1);
    assert_eq!(session_state(&rig, report.session), SessionState::PartlyRolledBack);
}

#[test]
fn onedrive_undo_restores_the_original_sign_in_command() {
    let rig = rig("onedrive-undo");
    let onedrive = tweak(&rig, "remove-one-drive");
    let run = RegPath::parse(r"HKCU\Software\Microsoft\Windows\CurrentVersion\Run").unwrap();
    let command = RegValue::String(r#""C:\Apps\OneDrive.exe" /background"#.to_owned());
    rig.sandbox.scope.write(&run, "OneDrive", &command).unwrap();
    let report = rig.engine.run("OneDrive", &[(onedrive, TweakAction::Apply)], &CancelToken::new(), |_, _| {}).unwrap();
    assert!(report.failed.is_empty());
    rig.sandbox.scope.write_opt(&run, "OneDrive", None).unwrap();
    rig.engine.undo_tweak(onedrive).unwrap();
    assert_eq!(rig.sandbox.scope.read(&run, "OneDrive").unwrap(), Some(command));
}

#[test]
fn a_directory_block_without_registry_rules_keeps_its_undo_session() {
    let rig = rig("directory-undo");
    let logi = tweak(&rig, "logi-block");
    let report = rig.engine.run("Logitech", &[(logi, TweakAction::Apply)], &CancelToken::new(), |_, _| {}).unwrap();
    assert_eq!(rig.engine.store.applied_state(&logi.id).unwrap().unwrap().undo_session(), report.session);
    rig.engine.undo_tweak(logi).unwrap();
    assert!(rig.engine.store.applied_state(&logi.id).unwrap().is_none());
    assert!(rig.native.ran.lock().unwrap().contains(&logi.undo[0]));
}

#[test]
fn a_failing_service_takes_the_update_policy_back_with_it() {
    let rig = rig("updatefault");
    // UsoSvc is missing from nothing here: BITS is present, then a protected
    // rule forces the failure after the registry was already written.
    rig.services.force("BITS", StartupType::Manual);
    rig.services.force("RpcSs", StartupType::Automatic);
    let mut mode = rig.engine.catalog.update_mode("disabled").unwrap().clone();
    mode.services.push(windowcraft_config::ServiceRule {
        name: "RpcSs".to_owned(),
        startup: StartupType::Disabled,
        original: StartupType::Automatic,
        optional: false,
    });
    assert!(rig.engine.apply_update_mode(&mode).is_err());

    let au = r"HKLM\SOFTWARE\Policies\Microsoft\Windows\WindowsUpdate\AU";
    assert_eq!(dword(&rig, au, "NoAutoUpdate"), None, "the policy must not stay half applied");
    assert_eq!(rig.services.startup("BITS"), Some(StartupType::Manual));
}

#[test]
fn every_catalog_tweak_applies_and_rolls_back_in_the_sandbox() {
    let rig = rig("everytweak");
    let cancel = CancelToken::new();
    for tweak in rig.engine.catalog.tweaks.clone() {
        let action = match tweak.kind {
            TweakKind::Toggle => TweakAction::Set(true),
            TweakKind::Segmented => TweakAction::Select(tweak.options[1].value().to_owned()),
            _ => TweakAction::Apply,
        };
        let report = rig.engine.run(&tweak.name, &[(&tweak, action)], &cancel, |_, _| {}).unwrap();
        if tweak.is_retired() {
            assert_eq!(report.failed.len(), 1);
            assert!(rig.engine.store.changes(report.session).unwrap().is_empty());
            continue;
        }
        assert!(report.failed.is_empty(), "{}: {:?}", tweak.id, report.failed);
        let detection = rig.engine.detect(&tweak).unwrap();
        if tweak.is_detectable() {
            assert_eq!(detection, Detection::Applied, "{}", tweak.id);
        }
        rig.engine.rollback_session(report.session).unwrap();
    }
    // Every tweak was reverted, so the sandboxed registry holds no leftovers.
    for tweak in &rig.engine.catalog.tweaks {
        for entry in tweak.registry.iter() {
            let path = RegPath::parse(&entry.path).unwrap();
            assert_eq!(rig.sandbox.scope.read(&path, &entry.name).unwrap(), None, "{}", tweak.id);
        }
    }
    for tweak in &rig.engine.catalog.tweaks {
        for rule in &tweak.services {
            assert_eq!(rig.services.startup(&rule.name), Some(rule.original), "{}", rule.name);
        }
    }
}

#[test]
fn single_key_rollback_leaves_the_rest_applied() {
    let rig = rig("singlekey");
    let activity = tweak(&rig, "activity").clone();
    let report =
        rig.engine.run("One", &[(&activity, TweakAction::Apply)], &CancelToken::new(), |_, _| {}).unwrap();
    let records = rig.engine.store.changes(report.session).unwrap();
    rig.engine.rollback_change(report.session, records[0].index).unwrap();
    assert!(rig.engine.detect_drift().unwrap().is_empty());
    assert_eq!(rig.engine.repair_drift().unwrap(), 0);

    assert_eq!(dword(&rig, SYSTEM_POLICY, "UploadUserActivities"), Some(RegValue::DWord(0)));
    assert_eq!(dword(&rig, SYSTEM_POLICY, "PublishUserActivities"), None);
    assert!(rig.engine.store.changes(report.session).unwrap()[0].rolled_back);
    assert!(rig.engine.rollback_change(report.session, 999).is_err());
}

#[test]
fn an_older_row_undo_survives_rolling_back_the_reapplication() {
    let rig = rig("reapply-row");
    let activity = tweak(&rig, "activity");
    let run = || rig.engine.run("Activity", &[(activity, TweakAction::Apply)], &CancelToken::new(), |_, _| {}).unwrap().session;
    let a = run();
    let b = run();
    let row = rig.engine.store.changes(a).unwrap()[0].index;
    rig.engine.rollback_change(a, row).unwrap();
    assert_eq!(dword(&rig, SYSTEM_POLICY, "PublishUserActivities"), None);
    assert_eq!(dword(&rig, SYSTEM_POLICY, "UploadUserActivities"), Some(RegValue::DWord(0)));
    rig.engine.rollback_session(b).unwrap();
    assert_eq!(dword(&rig, SYSTEM_POLICY, "PublishUserActivities"), None);
    assert_eq!(rig.engine.repair_drift().unwrap(), 0);
    rig.engine.rollback_session(a).unwrap();
    assert!(rig.engine.store.applied().unwrap().is_empty());
}

#[test]
fn rollback_clears_new_tweaks_and_preserves_a_previous_application() {
    let rig = rig("mixed-rollback");
    let activity = tweak(&rig, "activity");
    let toggle = tweak(&rig, "show-ext");
    let first = rig.engine.run("First", &[(toggle, TweakAction::Set(false))], &CancelToken::new(), |_, _| {}).unwrap();
    let batch = [
        (toggle, TweakAction::Set(true)),
        (activity, TweakAction::Apply),
        (tweak(&rig, "hidden-files"), TweakAction::Set(true)),
    ];
    let next = rig.engine.run("Mixed", &batch, &CancelToken::new(), |_, _| {}).unwrap();
    assert_eq!(next.applied.len(), 3);
    rig.engine.rollback_session(next.session).unwrap();
    let remaining = rig.engine.store.applied().unwrap();
    assert_eq!(remaining.len(), 1);
    assert_eq!(remaining[0].tweak_id, toggle.id);
    assert_eq!(remaining[0].session, first.session);
    assert_eq!(rig.engine.detect(toggle).unwrap(), Detection::NotApplied);
    assert_eq!(dword(&rig, SYSTEM_POLICY, "PublishUserActivities"), None);
    rig.engine.rollback_session(first.session).unwrap();
    assert!(rig.engine.store.applied().unwrap().is_empty());
}

#[test]
fn rolling_back_a_middle_application_keeps_the_earlier_snapshot() {
    let rig = rig("reapply-middle");
    let toggle = tweak(&rig, "show-ext");
    let run = |on| rig.engine.run("Visibility", &[(toggle, TweakAction::Set(on))], &CancelToken::new(), |_, _| {}).unwrap().session;
    let a = run(false);
    let b = run(true);
    let c = run(true);
    rig.engine.rollback_session(b).unwrap();
    assert_eq!(session_state(&rig, c), SessionState::RolledBack);
    assert_eq!(rig.engine.store.applied_state(&toggle.id).unwrap().unwrap().session, a);
    assert_eq!(rig.engine.detect(toggle).unwrap(), Detection::NotApplied);
    rig.engine.rollback_session(c).unwrap();
    assert!(rig.engine.detect_drift().unwrap().is_empty());
    rig.engine.rollback_session(a).unwrap();
    assert!(rig.engine.store.applied().unwrap().is_empty());
}

#[test]
fn a_missing_value_takes_the_state_default_on_names() {
    let rig = rig("default-on");
    let path = RegPath::parse(r"HKCU\Software\Microsoft\Windows\CurrentVersion\Explorer\Advanced").unwrap();

    // default_on: true. A clean Windows 11 centers the taskbar without TaskbarAl.
    let centered = tweak(&rig, "taskbar-alignment").clone();
    assert_eq!(rig.engine.detect(&centered).unwrap(), Detection::Applied);
    rig.sandbox.scope.write(&path, "TaskbarAl", &RegValue::DWord(0)).unwrap();
    assert_eq!(rig.engine.detect(&centered).unwrap(), Detection::NotApplied);

    // default_on: false. Hidden files stay hidden without the value.
    let hidden = tweak(&rig, "hidden-files").clone();
    assert_eq!(rig.engine.detect(&hidden).unwrap(), Detection::NotApplied);
    rig.sandbox.scope.write(&path, "Hidden", &RegValue::DWord(1)).unwrap();
    assert_eq!(rig.engine.detect(&hidden).unwrap(), Detection::Applied);
}

#[test]
fn a_value_removed_where_default_on_means_the_applied_state_is_not_drift() {
    let rig = rig("default-on-drift");
    let path = RegPath::parse(r"HKCU\Software\Microsoft\Windows\CurrentVersion\Explorer\Advanced").unwrap();
    let cancel = CancelToken::new();
    let centered = tweak(&rig, "taskbar-alignment").clone();
    let hidden = tweak(&rig, "hidden-files").clone();
    let actions = [(&centered, TweakAction::Set(true)), (&hidden, TweakAction::Set(true))];
    rig.engine.run("default-on drift", &actions, &cancel, |_, _| {}).unwrap();
    assert!(rig.engine.detect_drift().unwrap().is_empty());

    rig.sandbox.scope.write_opt(&path, "TaskbarAl", None).unwrap();
    assert!(rig.engine.detect_drift().unwrap().is_empty(), "a missing TaskbarAl still means centered");

    rig.sandbox.scope.write_opt(&path, "Hidden", None).unwrap();
    let drift = rig.engine.detect_drift().unwrap();
    assert_eq!(drift.iter().map(|d| d.tweak_id.as_str()).collect::<Vec<_>>(), ["hidden-files"]);
}

#[test]
fn folder_discovery_rollback_brings_back_the_folder_type_it_replaced() {
    let rig = rig("folder-discovery");
    let cancel = CancelToken::new();
    let shell = r"HKCU\Software\Classes\Local Settings\Software\Microsoft\Windows\Shell";
    let all_folders = RegPath::parse(&format!(r"{shell}\Bags\AllFolders\Shell")).unwrap();
    let saved_view = RegPath::parse(&format!(r"{shell}\Bags\7\Shell")).unwrap();
    rig.sandbox.scope.write(&all_folders, "FolderType", &RegValue::String("Pictures".to_owned())).unwrap();
    rig.sandbox.scope.write(&saved_view, "Mode", &RegValue::DWord(4)).unwrap();

    let discovery = tweak(&rig, "disable-explorer-auto-discovery").clone();
    let report = rig.engine.run("discovery", &[(&discovery, TweakAction::Apply)], &cancel, |_, _| {}).unwrap();
    assert_eq!(report.applied, ["disable-explorer-auto-discovery"]);
    assert_eq!(rig.sandbox.scope.read(&saved_view, "Mode").unwrap(), Some(RegValue::DWord(4)), "saved views must survive");
    assert_eq!(
        rig.sandbox.scope.read(&all_folders, "FolderType").unwrap(),
        Some(RegValue::String("NotSpecified".to_owned()))
    );

    rig.engine.rollback_session(report.session).unwrap();
    assert_eq!(rig.sandbox.scope.read(&all_folders, "FolderType").unwrap(), Some(RegValue::String("Pictures".to_owned())));
}

#[test]
fn menu_upgrade_rolls_back_in_either_order_without_replaying_old_values() {
    for oldest_first in [true, false] {
        let rig = rig(if oldest_first { "menu-old-first" } else { "menu-new-first" });
        let menu = tweak(&rig, "right-click-menu");
        let mut old = menu.clone();
        old.registry.truncate(1);
        let first = RegPath::parse(&menu.registry[0].path).unwrap();
        let added = RegPath::parse(&menu.registry[1].path).unwrap();
        let scope = &rig.sandbox.scope;
        let original = RegValue::String("original.dll".into());
        scope.write(&added, "", &original).unwrap();
        let run = |items: &[(&Tweak, TweakAction)]| {
            let report = rig.engine.run("Menu", items, &CancelToken::new(), |_, _| {}).unwrap();
            assert!(report.failed.is_empty(), "{:?}", report.failed);
            report.session
        };
        let a = run(&[(&old, TweakAction::Apply)]);
        let b = run(&[(menu, TweakAction::Apply), (tweak(&rig, "activity"), TweakAction::Apply)]);
        assert_eq!(rig.engine.detect(menu).unwrap(), Detection::Applied);

        if oldest_first {
            rig.engine.rollback_session(a).unwrap();
            assert!(scope.open(&first).unwrap().is_none());
            assert_eq!(scope.read(&added, "").unwrap(), Some(original.clone()));
            assert_eq!(dword(&rig, SYSTEM_POLICY, "PublishUserActivities"), Some(RegValue::DWord(0)));
            assert!(rig.engine.store.applied_state(&menu.id).unwrap().is_none());
            assert_eq!(session_state(&rig, b), SessionState::Committed);
            rig.engine.rollback_session(b).unwrap();
        } else {
            rig.engine.rollback_session(b).unwrap();
            assert_eq!(scope.read(&first, "").unwrap(), Some(RegValue::String(String::new())));
            assert_eq!(scope.read(&added, "").unwrap(), Some(original.clone()));
            assert_eq!(rig.engine.store.applied_state(&menu.id).unwrap().unwrap().session, a);
            rig.engine.rollback_session(a).unwrap();
        }
        assert!(scope.open(&first).unwrap().is_none());
        assert_eq!(scope.read(&added, "").unwrap(), Some(original));
        assert_eq!(dword(&rig, SYSTEM_POLICY, "PublishUserActivities"), None);
        assert!(rig.engine.store.applied().unwrap().is_empty());
    }
}

#[test]
fn inspector_undo_uses_the_first_snapshot_of_each_menu_value() {
    let rig = rig("menu-inspector");
    let menu = tweak(&rig, "right-click-menu");
    let mut old = menu.clone();
    old.registry.truncate(1);
    let first = RegPath::parse(&menu.registry[0].path).unwrap();
    let added = RegPath::parse(&menu.registry[1].path).unwrap();
    let original = RegValue::String("existing.dll".into());
    rig.sandbox.scope.write(&added, "", &original).unwrap();
    for version in [&old, menu, menu] {
        let result = rig.engine.run("Menu", &[(version, TweakAction::Apply)], &CancelToken::new(), |_, _| {}).unwrap();
        assert!(result.failed.is_empty());
    }
    let rows = rig.engine.inspect(menu, &TweakAction::Apply).unwrap();
    assert_eq!(rows[1].undo, original.display());
    rig.engine.undo_tweak(menu).unwrap();
    assert_eq!(rig.native.ran.lock().unwrap().len(), 4, "three applications and only one shell restart on undo");
    for session in rig.engine.store.sessions().unwrap() {
        assert_eq!(session.state, SessionState::RolledBack);
        rig.engine.rollback_session(session.id).unwrap();
    }
    assert!(rig.sandbox.scope.open(&first).unwrap().is_none());
    assert_eq!(rig.sandbox.scope.read(&added, "").unwrap(), Some(original));
    assert!(!rig.engine.can_undo(menu).unwrap());
}

#[test]
fn undo_deletes_a_tree_only_when_the_tweak_created_what_is_in_it() {
    let cancel = CancelToken::new();
    let clsid = RegPath::parse(r"HKCU\Software\Classes\CLSID\{86ca1aa0-34aa-4e8b-a509-50c905bae2a2}").unwrap();
    let server = RegPath::parse(r"HKCU\Software\Classes\CLSID\{86ca1aa0-34aa-4e8b-a509-50c905bae2a2}\InprocServer32").unwrap();

    // Both keys belonged to this change.
    let new = rig("undo-tree-new");
    let menu = tweak(&new, "right-click-menu").clone();
    let report = new.engine.run("menu", &[(&menu, TweakAction::Apply)], &cancel, |_, _| {}).unwrap();
    assert!(new.sandbox.scope.read(&server, "").unwrap().is_some());
    new.engine.rollback_session(report.session).unwrap();
    assert!(new.sandbox.scope.open(&clsid).unwrap().is_none());

    let sibling = RegPath::parse(&format!(r"{}\Other", clsid.display())).unwrap();
    let foreign = rig("undo-tree-siblings");
    foreign.sandbox.scope.open_for_write(&clsid).unwrap();
    let report = foreign.engine.run("menu", &[(&menu, TweakAction::Apply)], &cancel, |_, _| {}).unwrap();
    foreign.sandbox.scope.write(&sibling, "unrelated", &RegValue::DWord(42)).unwrap();
    foreign.sandbox.scope.write(&server, "ThreadingModel", &RegValue::String("Both".into())).unwrap();
    foreign.engine.rollback_session(report.session).unwrap();
    assert_eq!(foreign.sandbox.scope.read(&server, "").unwrap(), None);
    assert_eq!(foreign.sandbox.scope.read(&server, "ThreadingModel").unwrap(), Some(RegValue::String("Both".into())));
    assert_eq!(foreign.sandbox.scope.read(&sibling, "unrelated").unwrap(), Some(RegValue::DWord(42)));

    // A value set before the tweak comes back and stays.
    let kept = rig("undo-tree-kept");
    kept.sandbox.scope.write(&server, "", &RegValue::String("mine.dll".to_owned())).unwrap();
    let report = kept.engine.run("menu", &[(&menu, TweakAction::Apply)], &cancel, |_, _| {}).unwrap();
    kept.engine.rollback_session(report.session).unwrap();
    assert_eq!(kept.sandbox.scope.read(&server, "").unwrap(), Some(RegValue::String("mine.dll".to_owned())));
}

#[test]
fn toggles_switch_both_ways_with_catalog_values() {
    let rig = rig("toggle");
    let toggle = tweak(&rig, "show-ext").clone();
    let cancel = CancelToken::new();
    let session = rig.engine.store.begin_session("toggle").unwrap();
    let path = r"HKCU\Software\Microsoft\Windows\CurrentVersion\Explorer\Advanced";

    rig.engine.apply_tweak(session, &toggle, &TweakAction::Set(true), &cancel).unwrap();
    assert_eq!(dword(&rig, path, "HideFileExt"), Some(RegValue::DWord(0)));
    assert_eq!(rig.engine.detect(&toggle).unwrap(), Detection::Applied);

    rig.engine.apply_tweak(session, &toggle, &TweakAction::Set(false), &cancel).unwrap();
    assert_eq!(dword(&rig, path, "HideFileExt"), Some(RegValue::DWord(1)));
    assert_eq!(rig.engine.detect(&toggle).unwrap(), Detection::NotApplied);
    assert!(rig.engine.store.applied_state("show-ext").unwrap().is_some());

    let ran = rig.native.ran.lock().unwrap();
    assert_eq!(ran.iter().filter(|op| **op == NativeOp::RestartExplorer).count(), 2);
}

#[test]
fn turning_a_toggle_off_tracks_the_off_preference() {
    let rig = rig("toggle-off");
    let cancel = CancelToken::new();
    for toggle in rig.engine.catalog.tweaks.iter().filter(|t| t.kind == TweakKind::Toggle && !t.is_retired()) {
        let session = rig.engine.store.begin_session(&toggle.id).unwrap();
        rig.engine.apply_tweak(session, toggle, &TweakAction::Set(true), &cancel).unwrap();
        assert_eq!(rig.engine.detect(toggle).unwrap(), Detection::Applied, "{}", toggle.id);
        rig.engine.apply_tweak(session, toggle, &TweakAction::Set(false), &cancel).unwrap();
        assert_eq!(rig.engine.detect(toggle).unwrap(), Detection::NotApplied, "{}", toggle.id);
        rig.engine.rollback_session(session).unwrap();
    }
}

#[test]
fn outlook_visibility_leaves_the_current_client_and_migration_alone() {
    let rig = rig("outlook-defaults");
    let outlook = tweak(&rig, "new-outlook");
    assert_eq!(rig.engine.detect(outlook).unwrap(), Detection::Applied);

    let path = RegPath::parse(r"HKCU\SOFTWARE\Microsoft\Office\16.0\Outlook\Preferences").unwrap();
    rig.sandbox.scope.write(&path, "UseNewOutlook", &RegValue::DWord(0)).unwrap();
    assert_eq!(rig.engine.detect(outlook).unwrap(), Detection::Applied);
    rig.engine.run("Hide", &[(outlook, TweakAction::Set(false))], &CancelToken::new(), |_, _| {}).unwrap();
    assert_eq!(rig.engine.detect(outlook).unwrap(), Detection::NotApplied);
    assert_eq!(rig.sandbox.scope.read(&path, "UseNewOutlook").unwrap(), Some(RegValue::DWord(0)));
}

#[test]
fn segmented_control_writes_and_detects_each_state() {
    let rig = rig("segmented");
    let mpo = tweak(&rig, "multiplane-overlay").clone();
    let cancel = CancelToken::new();
    let session = rig.engine.store.begin_session("mpo").unwrap();
    let dwm = r"HKLM\SOFTWARE\Microsoft\Windows\Dwm";
    let graphics = r"HKLM\SYSTEM\CurrentControlSet\Control\GraphicsDrivers";

    assert_eq!(rig.engine.current_option(&mpo).unwrap().as_deref(), Some("Enabled"));

    let fully = TweakAction::Select("Fully Disabled".to_owned());
    rig.engine.apply_tweak(session, &mpo, &fully, &cancel).unwrap();
    assert_eq!(dword(&rig, dwm, "OverlayTestMode"), Some(RegValue::DWord(5)));
    assert_eq!(dword(&rig, graphics, "DisableOverlays"), Some(RegValue::DWord(1)));
    assert_eq!(rig.engine.current_option(&mpo).unwrap().as_deref(), Some("Fully Disabled"));

    let compatibility = TweakAction::Select("Disabled (Compatibility)".to_owned());
    rig.engine.apply_tweak(session, &mpo, &compatibility, &cancel).unwrap();
    assert_eq!(dword(&rig, graphics, "DisableOverlays"), None);
    assert_eq!(rig.engine.current_option(&mpo).unwrap().as_deref(), Some("Disabled (Compatibility)"));
}

#[test]
fn ram_token_and_binary_values_are_written_correctly() {
    let rig = rig("tokens");
    let cancel = CancelToken::new();
    let session = rig.engine.store.begin_session("t").unwrap();

    rig.engine.apply_tweak(session, tweak(&rig, "svc-host-splitting"), &TweakAction::Apply, &cancel).unwrap();
    assert_eq!(
        dword(&rig, r"HKLM\SYSTEM\CurrentControlSet\Control", "SvcHostSplitThresholdInKB"),
        Some(RegValue::DWord(16 * 1024 * 1024))
    );

    let desktop = RegPath::parse(r"HKCU\Control Panel\Desktop").unwrap();
    rig.sandbox.scope.write(&desktop, "UserPreferencesMask", &RegValue::Binary(vec![1, 2, 127, 3])).unwrap();
    rig.engine.apply_tweak(session, tweak(&rig, "display"), &TweakAction::Apply, &cancel).unwrap();
    assert_eq!(
        dword(&rig, r"HKCU\Control Panel\Desktop", "UserPreferencesMask"),
        Some(RegValue::Binary(vec![1, 2, 127, 3]))
    );
}

#[test]
fn failure_midway_reverts_the_whole_tweak() {
    let rig = rig("fault");
    let hibernate = tweak(&rig, "hiber").clone();
    let path = r"HKLM\System\CurrentControlSet\Control\Session Manager\Power";
    rig.sandbox.scope.write(&RegPath::parse(path).unwrap(), "HibernateEnabled", &RegValue::DWord(1)).unwrap();

    *rig.native.fail_on.lock().unwrap() = Some(NativeOp::Hibernate { enabled: false });
    let report =
        rig.engine.run("Fault", &[(&hibernate, TweakAction::Apply)], &CancelToken::new(), |_, _| {}).unwrap();

    assert_eq!(report.failed.len(), 1);
    assert!(report.applied.is_empty());
    assert_eq!(dword(&rig, path, "HibernateEnabled"), Some(RegValue::DWord(1)), "value must be restored");
    assert_eq!(rig.engine.store.session(report.session).unwrap().unwrap().state, SessionState::Failed);
    assert!(rig.engine.store.applied_state("hiber").unwrap().is_none());
}

#[test]
fn one_failure_does_not_stop_the_batch() {
    let rig = rig("batch");
    let (hibernate, activity) = (tweak(&rig, "hiber").clone(), tweak(&rig, "activity").clone());
    *rig.native.fail_on.lock().unwrap() = Some(NativeOp::Hibernate { enabled: false });
    let items = [(&hibernate, TweakAction::Apply), (&activity, TweakAction::Apply)];
    let report = rig.engine.run("Batch", &items, &CancelToken::new(), |_, _| {}).unwrap();
    assert_eq!(report.applied, ["activity"]);
    assert_eq!(report.failed[0].0, "hiber");
    assert_eq!(rig.engine.store.session(report.session).unwrap().unwrap().state, SessionState::Committed);
}

#[test]
fn cancellation_stops_between_tweaks_and_keeps_a_valid_session() {
    let rig = rig("cancel");
    let activity = tweak(&rig, "activity").clone();
    let cancel = CancelToken::new();
    cancel.cancel();
    let report = rig.engine.run("Cancelled", &[(&activity, TweakAction::Apply)], &cancel, |_, _| {}).unwrap();
    assert!(report.cancelled);
    assert!(report.applied.is_empty());
    assert_eq!(dword(&rig, SYSTEM_POLICY, "UploadUserActivities"), None);
}

#[test]
fn protected_service_in_custom_config_writes_nothing() {
    let rig = rig("protected");
    let mut malicious = tweak(&rig, "activity").clone();
    malicious.services.push(windowcraft_config::ServiceRule {
        name: "windefend".to_owned(),
        startup: StartupType::Disabled,
        original: StartupType::Automatic,
        optional: false,
    });
    rig.services.force("WinDefend", StartupType::Automatic);

    let report =
        rig.engine.run("Bad", &[(&malicious, TweakAction::Apply)], &CancelToken::new(), |_, _| {}).unwrap();
    assert_eq!(report.failed.len(), 1);
    assert!(report.failed[0].1.contains("protected"));
    assert_eq!(dword(&rig, SYSTEM_POLICY, "UploadUserActivities"), None, "no partial apply");
    assert_eq!(rig.services.startup("WinDefend"), Some(StartupType::Automatic));
}

#[test]
fn undo_without_snapshot_preserves_existing_values() {
    let rig = rig("undofallback");
    let path = RegPath::parse(SYSTEM_POLICY).unwrap();
    rig.sandbox.scope.write(&path, "PublishUserActivities", &RegValue::DWord(7)).unwrap();
    assert!(rig.engine.undo_tweak(tweak(&rig, "activity")).is_err());
    assert_eq!(dword(&rig, SYSTEM_POLICY, "PublishUserActivities"), Some(RegValue::DWord(7)));
    assert!(rig.engine.store.sessions().unwrap().is_empty());
}

#[test]
fn irreversible_tweaks_refuse_automatic_undo() {
    let rig = rig("irreversible");
    let error = rig.engine.undo_tweak(tweak(&rig, "disable-bit-locker")).unwrap_err();
    assert!(matches!(error, EngineError::Unsupported(_)));
}

#[test]
fn inspector_rows_show_current_target_and_undo() {
    let rig = rig("inspect");
    let wpbt = tweak(&rig, "wpbt").clone();
    let rows = rig.engine.inspect(&wpbt, &TweakAction::Apply).unwrap();
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0].current, "(not set)");
    assert_eq!(rows[0].desired, "1");
    assert_eq!(rows[0].undo, "(remove value)");
    assert!(!rows[0].matches);

    let report = rig.engine.run("W", &[(&wpbt, TweakAction::Apply)], &CancelToken::new(), |_, _| {}).unwrap();
    assert!(report.failed.is_empty());
    let rows = rig.engine.inspect(&wpbt, &TweakAction::Apply).unwrap();
    assert_eq!(rows[0].current, "1");
    assert_eq!(rows[0].undo, "(not set)", "undo must come from the snapshot");
    assert!(rows[0].matches);

    let services = rig.engine.inspect(tweak(&rig, "location"), &TweakAction::Apply).unwrap();
    let service = services.iter().find(|row| row.target == "Service lfsvc").unwrap();
    assert_eq!((service.current.as_str(), service.desired.as_str()), ("Manual", "Disabled"));
}

#[test]
fn drift_on_a_service_is_detected_and_reported_after_update() {
    let mut rig = rig("servicedrift");
    let location = tweak(&rig, "location").clone();
    rig.engine.run("L", &[(&location, TweakAction::Apply)], &CancelToken::new(), |_, _| {}).unwrap();
    assert_eq!(rig.services.startup("lfsvc"), Some(StartupType::Disabled));

    rig.services.force("lfsvc", StartupType::Manual);
    rig.engine.os_build = "26300.2000".to_owned();

    let drifted = rig.engine.detect_drift().unwrap();
    assert_eq!(drifted.len(), 1);
    assert!(drifted[0].after_update);
    assert_eq!(
        Engine::drift_summary(&drifted).unwrap(),
        "1 applied tweak was reset by a recent Windows Update"
    );
    assert_eq!(rig.engine.repair_drift().unwrap(), 1);
    assert_eq!(rig.services.startup("lfsvc"), Some(StartupType::Disabled));
    assert!(Engine::drift_summary(&[]).is_none());
}

#[test]
fn a_disabled_service_is_not_switched_back_to_manual() {
    let rig = rig("keepdisabled");
    let services = tweak(&rig, "services").clone();
    rig.services.force("MapsBroker", StartupType::Disabled);

    let rows = rig.engine.inspect(&services, &TweakAction::Apply).unwrap();
    let row = rows.iter().find(|row| row.target == "Service MapsBroker").unwrap();
    assert_eq!((row.desired.as_str(), row.matches), ("Disabled", true));

    rig.engine.run("S", &[(&services, TweakAction::Apply)], &CancelToken::new(), |_, _| {}).unwrap();
    assert_eq!(rig.services.startup("MapsBroker"), Some(StartupType::Disabled));
    assert_eq!(rig.services.startup("RemoteRegistry"), Some(StartupType::Disabled));
    assert_eq!(rig.engine.detect(&services).unwrap(), Detection::Applied);
    assert!(rig.engine.detect_drift().unwrap().is_empty());
}

#[test]
fn a_service_disabled_after_apply_stays_disabled_during_drift_repair() {
    let rig = rig("later-disabled");
    let services = tweak(&rig, "services");
    let apply = |tweak| rig.engine.run("Services", &[(tweak, TweakAction::Apply)], &CancelToken::new(), |_, _| {}).unwrap();
    let session = apply(services).session;
    rig.services.force("MapsBroker", StartupType::Disabled);
    rig.services.force("RemoteRegistry", StartupType::Automatic);
    assert_eq!(rig.engine.repair_drift().unwrap(), 1);
    assert_eq!(rig.services.startup("MapsBroker"), Some(StartupType::Disabled));
    assert_eq!(rig.services.startup("RemoteRegistry"), Some(StartupType::Disabled));
    rig.engine.rollback_session(session).unwrap();
    assert_eq!(rig.services.startup("MapsBroker"), Some(StartupType::Automatic));

    let mut custom = services.clone();
    custom.id = "custom-services".to_owned();
    custom.services.retain(|rule| rule.name == "MapsBroker");
    rig.services.force("MapsBroker", StartupType::Disabled);
    let session = apply(&custom).session;
    assert_eq!(rig.services.startup("MapsBroker"), Some(StartupType::Manual));
    rig.engine.rollback_session(session).unwrap();
    assert_eq!(rig.services.startup("MapsBroker"), Some(StartupType::Disabled));
}

#[test]
fn preset_runs_end_to_end() {
    let rig = rig("preset");
    let catalog = rig.engine.catalog.clone();
    let scope = &rig.sandbox.scope;
    let menu = &catalog.tweak("right-click-menu").unwrap().registry;
    let handler = RegValue::String("original.dll".into());
    for entry in menu {
        scope.write(&RegPath::parse(&entry.path).unwrap(), &entry.name, &handler).unwrap();
    }
    let shell = r"HKCU\Software\Classes\Local Settings\Software\Microsoft\Windows\Shell";
    let view = RegPath::parse(&format!(r"{shell}\Bags\7\Shell")).unwrap();
    let history = RegPath::parse(&format!(r"{shell}\BagMRU\0")).unwrap();
    scope.write(&view, "Mode", &RegValue::DWord(4)).unwrap();
    scope.write(&history, "NodeSlot", &RegValue::DWord(7)).unwrap();
    let items: Vec<(&Tweak, TweakAction)> = catalog
        .presets
        .standard
        .iter()
        .map(|id| (catalog.tweak(id).unwrap(), TweakAction::Apply))
        .collect();
    let mut steps = 0;
    let report = rig.engine.run("Standard", &items, &CancelToken::new(), |_, _| steps += 1).unwrap();
    assert_eq!(report.applied.len(), 14, "{:?}", report.failed);
    assert_eq!(steps, 14);
    {
        let ran = rig.native.ran.lock().unwrap();
        assert_eq!(ran.first(), Some(&NativeOp::RestorePoint));
        assert!(ran.contains(&NativeOp::TempCleanup));
        assert!(!ran.contains(&NativeOp::DiskCleanup));
        assert!(!ran.contains(&NativeOp::ResetComponentBase));
    }
    let check_explorer = || {
        for entry in menu {
            let path = RegPath::parse(&entry.path).unwrap();
            assert_eq!(scope.read(&path, &entry.name).unwrap().as_ref(), Some(&handler));
        }
        assert_eq!(scope.read(&view, "Mode").unwrap(), Some(RegValue::DWord(4)));
        assert_eq!(scope.read(&history, "NodeSlot").unwrap(), Some(RegValue::DWord(7)));
    };
    check_explorer();
    rig.engine.rollback_session(report.session).unwrap();
    check_explorer();
}

#[test]
fn profile_with_winutil_ids_resolves_for_execution() {
    let rig = rig("profile");
    let catalog = rig.engine.catalog;
    let resolved = import_any(r#"{"WPFTweaks":["WPFTweaksActivity","WPFToggleDarkMode"]}"#, &catalog).unwrap();
    let profile: Profile = resolved.profile;
    assert_eq!(profile.tweaks, ["activity"]);
    assert_eq!(profile.toggles.get("dark-mode"), Some(&true));
}

#[test]
fn features_enable_through_dism_and_snapshot_registry() {
    let rig = rig("features");
    let wsl = rig.engine.catalog.feature("wsl").unwrap().clone();
    rig.engine.apply_feature(&wsl, None, &CancelToken::new()).unwrap();
    assert_eq!(
        *rig.native.features.lock().unwrap(),
        ["VirtualMachinePlatform", "Microsoft-Windows-Subsystem-Linux"]
    );

    let backup = rig.engine.catalog.feature("reg-backup").unwrap().clone();
    let session = rig.engine.apply_feature(&backup, None, &CancelToken::new()).unwrap();
    assert_eq!(rig.engine.store.changes(session).unwrap().len(), 3, "two values and the task");
    assert!(rig.native.ran.lock().unwrap().contains(&NativeOp::CreateRegistryBackupTask));

    let update = rig.engine.catalog.feature("update").unwrap().clone();
    rig.engine.apply_feature(&update, Some("Aggressive"), &CancelToken::new()).unwrap();
    assert!(rig.native.ran.lock().unwrap().contains(&NativeOp::FixWindowsUpdate { aggressive: true }));
}

#[test]
fn update_modes_are_snapshotted_and_keep_wsus_settings() {
    let rig = rig("updates");
    let services = &rig.services;
    for name in ["BITS", "wuauserv", "UsoSvc"] {
        services.force(name, StartupType::Manual);
    }
    let policy = RegPath::parse(r"HKLM\SOFTWARE\Policies\Microsoft\Windows\WindowsUpdate").unwrap();
    let wsus = RegValue::String("https://wsus.corp.example".to_owned());
    rig.sandbox.scope.write(&policy, "WUServer", &wsus).unwrap();

    assert_eq!(rig.engine.current_update_mode().unwrap(), "default");

    let security = rig.engine.catalog.update_mode("security").unwrap().clone();
    let session = rig.engine.apply_update_mode(&security).unwrap();
    assert_eq!(rig.engine.current_update_mode().unwrap(), "security");
    assert_eq!(rig.sandbox.scope.read(&policy, "DeferQualityUpdatesPeriodInDays").unwrap(), Some(RegValue::DWord(4)));
    assert_eq!(rig.sandbox.scope.read(&policy, "WUServer").unwrap(), Some(wsus.clone()), "WSUS must survive");

    let version = RegPath::parse(r"HKLM\SOFTWARE\Microsoft\Windows NT\CurrentVersion").unwrap();
    rig.sandbox.scope.write(&version, "DisplayVersion", &RegValue::String("26H2".to_owned())).unwrap();
    let pinned = rig.engine.catalog.update_mode("pin-version").unwrap().clone();
    rig.engine.apply_update_mode(&pinned).unwrap();
    assert_eq!(rig.engine.current_update_mode().unwrap(), "pin-version");
    assert_eq!(
        rig.sandbox.scope.read(&policy, "TargetReleaseVersionInfo").unwrap(),
        Some(RegValue::String("26H2".to_owned())),
        "the pin follows the installed version"
    );
    assert_eq!(rig.sandbox.scope.read(&policy, "WUServer").unwrap(), Some(wsus.clone()), "WSUS must survive");

    let disabled = rig.engine.catalog.update_mode("disabled").unwrap().clone();
    assert!(windowcraft_engine::updates::require_confirmation(&disabled, false).is_err());
    rig.engine.apply_update_mode(&disabled).unwrap();
    assert_eq!(rig.engine.current_update_mode().unwrap(), "disabled");
    assert_eq!(services.startup("wuauserv"), Some(StartupType::Disabled));

    let default = rig.engine.catalog.update_mode("default").unwrap().clone();
    rig.engine.apply_update_mode(&default).unwrap();
    assert_eq!(rig.engine.current_update_mode().unwrap(), "default");
    assert_eq!(services.startup("wuauserv"), Some(StartupType::Manual));
    assert_eq!(rig.sandbox.scope.read(&policy, "WUServer").unwrap(), Some(wsus));

    rig.engine.rollback_session(session).unwrap();
}

#[test]
fn concurrent_batches_do_not_corrupt_the_store() {
    let rig = Arc::new(rig("concurrent"));
    let mut workers = Vec::new();
    for worker in 0..6 {
        let rig = Arc::clone(&rig);
        workers.push(std::thread::spawn(move || {
            let ids = ["activity", "wpbt", "consumer-features", "delivery-optimization"];
            let id = ids[worker % ids.len()];
            let tweak = rig.engine.catalog.tweak(id).unwrap();
            for _ in 0..10 {
                let report =
                    rig.engine.run(id, &[(tweak, TweakAction::Apply)], &CancelToken::new(), |_, _| {}).unwrap();
                assert!(report.failed.is_empty());
                rig.engine.store.sessions().unwrap();
                rig.engine.detect_drift().unwrap();
            }
        }));
    }
    for worker in workers {
        worker.join().unwrap();
    }
    assert_eq!(rig.engine.store.sessions().unwrap().len(), 60);
}

fn session_state(rig: &Rig, session: u64) -> SessionState {
    rig.engine.store.sessions().unwrap().iter().find(|entry| entry.id == session).unwrap().state
}

#[test]
fn rolling_back_the_registry_backup_feature_deletes_its_task() {
    let rig = rig("featureundo");
    let feature = rig.engine.catalog.feature("reg-backup").unwrap().clone();
    let session = rig.engine.apply_feature(&feature, None, &CancelToken::new()).unwrap();
    assert!(rig.engine.irreversible_in_session(session).unwrap().is_empty());

    rig.engine.rollback_session(session).unwrap();
    assert_eq!(session_state(&rig, session), SessionState::RolledBack);
    assert_eq!(
        *rig.native.ran.lock().unwrap(),
        [NativeOp::CreateRegistryBackupTask, NativeOp::RemoveRegistryBackupTask]
    );
}

#[test]
fn rolling_back_openssh_removes_the_rule_and_reports_the_rest_as_kept() {
    let rig = rig("featuressh");
    let feature = rig.engine.catalog.feature("sshserver").unwrap().clone();
    let session = rig.engine.apply_feature(&feature, None, &CancelToken::new()).unwrap();
    assert!(rig.engine.irreversible_in_session(session).unwrap().contains(&feature.name));

    rig.engine.rollback_session(session).unwrap();
    assert_eq!(session_state(&rig, session), SessionState::PartlyRolledBack);
    assert_eq!(*rig.native.ran.lock().unwrap(), [NativeOp::SshServer, NativeOp::RemoveSshFirewallRule]);
}

/// Time Machine offers a rollback for a failed session, so the part of a
/// feature set that did turn on can be turned off again.
#[test]
fn a_feature_set_that_failed_halfway_rolls_back_what_it_enabled() {
    let rig = rig("featurefailed");
    let feature = rig.engine.catalog.feature("wsl").unwrap().clone();
    assert!(feature.features.len() >= 2);
    let broken = feature.features.last().unwrap().clone();
    *rig.native.fail_feature.lock().unwrap() = Some(broken.clone());
    assert!(rig.engine.apply_feature(&feature, None, &CancelToken::new()).is_err());
    let session = rig.engine.store.sessions().unwrap().iter().map(|entry| entry.id).max().unwrap();
    assert_eq!(session_state(&rig, session), SessionState::Failed);
    let enabled = rig.native.features.lock().unwrap().clone();
    assert!(!enabled.is_empty() && !enabled.contains(&broken));

    rig.engine.rollback_session(session).unwrap();
    assert_eq!(session_state(&rig, session), SessionState::PartlyRolledBack);
    let disabled = rig.native.disabled_features.lock().unwrap().clone();
    assert!(!disabled.contains(&broken));
    for name in &enabled {
        assert!(disabled.contains(name), "{name} stayed on after the rollback");
    }
}

#[test]
fn rolling_back_windows_features_disables_them_newest_first() {
    let rig = rig("featuredism");
    let feature = rig.engine.catalog.feature("wsl").unwrap().clone();
    assert!(!feature.features.is_empty());
    let session = rig.engine.apply_feature(&feature, None, &CancelToken::new()).unwrap();
    assert!(rig.engine.irreversible_in_session(session).unwrap().is_empty());

    rig.engine.rollback_session(session).unwrap();
    assert_eq!(session_state(&rig, session), SessionState::RolledBack);
    assert_eq!(
        *rig.native.disabled_features.lock().unwrap(),
        ["Microsoft-Windows-Subsystem-Linux", "VirtualMachinePlatform"]
    );
}

#[test]
fn rolling_back_leaves_features_that_were_already_on() {
    let rig = rig("featurekeep");
    rig.native.features_on.lock().unwrap().push("VirtualMachinePlatform".to_owned());
    let feature = rig.engine.catalog.feature("wsl").unwrap().clone();
    let session = rig.engine.apply_feature(&feature, None, &CancelToken::new()).unwrap();

    rig.engine.rollback_session(session).unwrap();
    assert_eq!(session_state(&rig, session), SessionState::RolledBack);
    assert_eq!(*rig.native.disabled_features.lock().unwrap(), ["Microsoft-Windows-Subsystem-Linux"]);
}

#[test]
fn a_failed_feature_query_prevents_enablement() {
    let rig = rig("featurequeryfail");
    rig.native.feature_query_fails.store(true, std::sync::atomic::Ordering::Relaxed);
    let feature = rig.engine.catalog.feature("wsl").unwrap().clone();
    assert!(rig.engine.apply_feature(&feature, None, &CancelToken::new()).is_err());
    assert!(rig.native.features.lock().unwrap().is_empty());
    assert!(rig.native.disabled_features.lock().unwrap().is_empty());
}

#[test]
fn feature_steps_recorded_by_0_1_0_still_count_as_kept() {
    let rig = rig("featurelegacy");
    let session = rig.engine.store.begin_session("WSL").unwrap();
    // 0.1.0 wrote this record without the feature state.
    let legacy: Change = serde_json::from_str(
        r#"{"kind":"Native","description":"Enable Windows feature Microsoft-Windows-Subsystem-Linux"}"#,
    )
    .unwrap();
    rig.engine.store.record(session, "wsl", &[legacy]).unwrap();
    rig.engine.store.finish_session(session, SessionState::Committed).unwrap();

    let name = rig.engine.catalog.feature("wsl").unwrap().name.clone();
    assert_eq!(rig.engine.irreversible_in_session(session).unwrap(), [name]);
    rig.engine.rollback_session(session).unwrap();
    assert_eq!(session_state(&rig, session), SessionState::PartlyRolledBack);
    assert!(rig.native.disabled_features.lock().unwrap().is_empty());
}

#[test]
fn registry_only_tweaks_still_roll_back_fully() {
    let rig = rig("fullrollback");
    let activity = tweak(&rig, "activity").clone();
    let report = rig.engine.run("t", &[(&activity, TweakAction::Apply)], &CancelToken::new(), |_, _| {}).unwrap();

    rig.engine.rollback_session(report.session).unwrap();
    assert_eq!(session_state(&rig, report.session), SessionState::RolledBack);
}

#[test]
fn audited_tweak_fixes_write_correct_registry_types_and_paths() {
    let rig = rig("auditfixes");
    let cancel = CancelToken::new();
    let session = rig.engine.store.begin_session("audit").unwrap();

    // hide-settings-home: off writes hide:home, on removes the value instead of invalid show:home
    let home = tweak(&rig, "hide-settings-home").clone();
    let explorer_pol = r"HKCU\Software\Microsoft\Windows\CurrentVersion\Policies\Explorer";
    rig.engine.apply_tweak(session, &home, &TweakAction::Set(false), &cancel).unwrap();
    assert_eq!(dword(&rig, explorer_pol, "SettingsPageVisibility"), Some(RegValue::String("hide:home".to_owned())));
    rig.engine.apply_tweak(session, &home, &TweakAction::Set(true), &cancel).unwrap();
    assert_eq!(dword(&rig, explorer_pol, "SettingsPageVisibility"), None);

    // sticky-keys: Flags must be REG_SZ (String), not REG_DWORD
    let sticky = tweak(&rig, "sticky-keys").clone();
    let sticky_path = r"HKCU\Control Panel\Accessibility\StickyKeys";
    rig.sandbox.scope.write(&RegPath::parse(sticky_path).unwrap(), "Flags", &RegValue::String("62".into())).unwrap();
    rig.engine.apply_tweak(session, &sticky, &TweakAction::Set(false), &cancel).unwrap();
    assert_eq!(dword(&rig, sticky_path, "Flags"), Some(RegValue::String("58".to_owned())));

    // hidden-files: off must write 2 (Explorer "do not show hidden files"), not 0
    let hidden = tweak(&rig, "hidden-files").clone();
    let adv_path = r"HKCU\Software\Microsoft\Windows\CurrentVersion\Explorer\Advanced";
    rig.engine.apply_tweak(session, &hidden, &TweakAction::Set(false), &cancel).unwrap();
    assert_eq!(dword(&rig, adv_path, "Hidden"), Some(RegValue::DWord(2)));

    let retired = tweak(&rig, "standby-fix");
    assert!(rig.engine.apply_tweak(session, retired, &TweakAction::Set(false), &cancel).is_err());

    let bing = tweak(&rig, "bing-search");
    let policy = r"HKCU\Software\Policies\Microsoft\Windows\Explorer";
    rig.engine.apply_tweak(session, bing, &TweakAction::Set(false), &cancel).unwrap();
    assert_eq!(dword(&rig, policy, "DisableSearchBoxSuggestions"), None);

    // sudo-mode: segmented 0..3 modes
    let sudo = tweak(&rig, "sudo-mode").clone();
    assert_eq!(rig.engine.current_option(&sudo).unwrap().as_deref(), Some("Disabled"));
    rig.engine.apply_tweak(session, &sudo, &TweakAction::Select("Inline".to_owned()), &cancel).unwrap();
    assert_eq!(
        dword(&rig, r"HKLM\SOFTWARE\Microsoft\Windows\CurrentVersion\Sudo", "Enabled"),
        Some(RegValue::DWord(3))
    );
    assert_eq!(rig.engine.current_option(&sudo).unwrap().as_deref(), Some("Inline"));
}

#[test]
fn failed_restore_point_blocks_all_changes_even_when_selected_last() {
    let rig = rig("restore-failure");
    let restore = tweak(&rig, "restore-point");
    let activity = tweak(&rig, "activity");
    *rig.native.fail_on.lock().unwrap() = Some(restore.apply[0].clone());
    let mut started = Vec::new();
    let report = rig.engine.run("Guard", &[(activity, TweakAction::Apply), (restore, TweakAction::Apply)],
        &CancelToken::new(), |_, name| started.push(name.to_owned())).unwrap();
    assert_eq!(started, std::slice::from_ref(&restore.name));
    assert!(report.applied.is_empty());
    assert_eq!(report.failed[0].0, "restore-point");
    assert_eq!(session_state(&rig, report.session), SessionState::Failed);
    assert!(rig.engine.store.changes(report.session).unwrap().iter().all(|r| r.owner == restore.id));
    assert_eq!(dword(&rig, SYSTEM_POLICY, "PublishUserActivities"), None);
}

#[test]
fn failed_native_steps_never_schedule_an_unstarted_reinstall() {
    let rig = rig("widget-partial");
    let widget = tweak(&rig, "widget");
    for (index, failing) in widget.apply.iter().enumerate() {
        rig.native.ran.lock().unwrap().clear();
        *rig.native.fail_on.lock().unwrap() = Some(failing.clone());
        let report = rig.engine.run("Widgets", &[(widget, TweakAction::Apply)], &CancelToken::new(), |_, _| {}).unwrap();
        assert_eq!(report.failed.len(), 1);
        assert_eq!(rig.engine.store.changes(report.session).unwrap().len(), index + 1);
        let removed = widget.apply[..index].iter().any(|op| matches!(op, NativeOp::RemoveAppx { .. }));
        rig.engine.rollback_session(report.session).unwrap();
        rig.engine.rollback_session(report.session).unwrap();
        let runs = rig.native.ran.lock().unwrap();
        assert_eq!(runs.iter().filter(|op| **op == widget.undo[0]).count(), usize::from(removed));
        assert_eq!(session_state(&rig, report.session), SessionState::PartlyRolledBack);
    }
}

#[test]
fn an_interrupted_reinstall_is_not_replayed_by_a_second_rollback() {
    let rig = rig("widget-interrupted");
    let widget = tweak(&rig, "widget");
    let batch = [(widget, TweakAction::Apply), (tweak(&rig, "activity"), TweakAction::Apply)];
    let report = rig.engine.run("Widgets", &batch, &CancelToken::new(), |_, _| {}).unwrap();
    *rig.native.fail_on.lock().unwrap() = Some(widget.undo[0].clone());
    assert!(rig.engine.rollback_session(report.session).is_err());
    assert!(rig.engine.store.applied_state("activity").unwrap().is_some());
    *rig.native.fail_on.lock().unwrap() = None;
    rig.engine.rollback_session(report.session).unwrap();
    assert!(rig.engine.store.applied_state("activity").unwrap().is_none());
    assert_eq!(session_state(&rig, report.session), SessionState::PartlyRolledBack);
    assert!(!rig.native.ran.lock().unwrap().contains(&widget.undo[0]));
}

#[test]
fn older_sessions_require_a_confirmed_native_change_and_keep_the_same_result() {
    let rig = rig("legacy-undo");
    let legacy = tweak(&rig, "show-ext");
    for committed in [false, true] {
        let session = rig.engine.store.begin_session("2.2.2").unwrap();
        rig.engine.store.record(session, &legacy.id, &[Change::native(legacy.apply[0].describe())]).unwrap();
        if committed {
            rig.engine.store.finish_session(session, SessionState::Committed).unwrap();
        }
        let expected = if committed { SessionState::RolledBack } else { SessionState::PartlyRolledBack };
        for _ in 0..2 {
            rig.engine.rollback_session(session).unwrap();
            assert_eq!(session_state(&rig, session), expected);
            assert_eq!(rig.native.ran.lock().unwrap().len(), usize::from(committed));
        }
    }
}

#[test]
fn drift_repair_restores_the_manual_value_without_moving_the_original_snapshot() {
    let rig = rig("repair-undo");
    let activity = tweak(&rig, "activity");
    let report = rig.engine.run("Activity", &[(activity, TweakAction::Apply)], &CancelToken::new(), |_, _| {}).unwrap();
    let path = RegPath::parse(SYSTEM_POLICY).unwrap();
    rig.sandbox.scope.write(&path, "PublishUserActivities", &RegValue::DWord(42)).unwrap();
    assert_eq!(rig.engine.repair_drift().unwrap(), 1);
    let repair = rig.engine.store.sessions().unwrap()[0].id;
    assert_ne!(repair, report.session);
    assert_eq!(rig.engine.store.changes(repair).unwrap().len(), 1);
    assert_eq!(dword(&rig, SYSTEM_POLICY, "PublishUserActivities"), Some(RegValue::DWord(0)));
    rig.engine.rollback_session(repair).unwrap();
    assert_eq!(dword(&rig, SYSTEM_POLICY, "PublishUserActivities"), Some(RegValue::DWord(42)));
    assert_eq!(rig.engine.store.applied_state("activity").unwrap().unwrap().session, report.session);
    rig.engine.undo_tweak(activity).unwrap();
    assert_eq!(dword(&rig, SYSTEM_POLICY, "PublishUserActivities"), None);
}

#[test]
fn refused_service_repair_restores_the_registry_and_closes_the_failed_session() {
    let rig = rig("repair-failed");
    let location = tweak(&rig, "location");
    let entry = &location.registry[0];
    let path = RegPath::parse(&entry.path).unwrap();
    rig.services.force("lfsvc", StartupType::Automatic);
    rig.engine.run("Location", &[(location, TweakAction::Apply)], &CancelToken::new(), |_, _| {}).unwrap();
    let inspect = rig.engine.inspect(location, &TweakAction::Apply).unwrap();
    assert_eq!(inspect.iter().find(|r| r.target == "Service lfsvc").unwrap().undo, StartupType::Automatic.label());
    let manual = RegValue::String("Allow".into());
    rig.sandbox.scope.write(&path, &entry.name, &manual).unwrap();
    rig.services.force("lfsvc", StartupType::Manual);
    rig.services.pin("lfsvc");
    assert!(rig.engine.repair_drift().is_err());
    let latest = rig.engine.store.sessions().unwrap()[0].clone();
    assert_eq!(latest.state, SessionState::Failed);
    assert_eq!(rig.sandbox.scope.read(&path, &entry.name).unwrap(), Some(manual));
    assert_eq!(rig.services.startup("lfsvc"), Some(StartupType::Manual));
    assert_eq!(rig.engine.detect_drift().unwrap()[0].entries.len(), 2);
}

#[test]
fn old_paint_and_retired_targets_survive_in_history_but_cannot_be_repaired() {
    use windowcraft_engine::snapshot::AppliedState;
    let rig = rig("obsolete-targets");
    let path = r"HKLM\SOFTWARE\Policies\Microsoft\Paint";
    for id in ["windows-ai", "s3-sleep", "removed-id"] {
        let session = rig.engine.store.begin_session("2.2.2").unwrap();
        rig.engine.store.set_applied(&AppliedState {
            tweak_id: id.into(), session, baseline_session: 0, applied_unix: 1, os_build: "22631".into(),
            registry: vec![(path.into(), "DisableCocreator".into(), Some(RegValue::DWord(1)))],
            services: Vec::new(),
        }).unwrap();
    }
    assert!(rig.engine.detect_drift().unwrap().is_empty());
    assert_eq!(rig.engine.repair_drift().unwrap(), 0);
    assert_eq!(rig.engine.store.applied().unwrap().len(), 3);
    assert_eq!(dword(&rig, path, "DisableCocreator"), None);
}

#[test]
fn reapply_then_rollback_keeps_the_previous_off_target() {
    let rig = rig("off-target");
    let toggle = tweak(&rig, "show-ext");
    let run = |on| rig.engine.run("Visibility", &[(toggle, TweakAction::Set(on))], &CancelToken::new(), |_, _| {}).unwrap();
    let initial = run(false);
    let prior = rig.engine.store.applied_state(&toggle.id).unwrap().unwrap();
    let latest = run(true);
    rig.engine.rollback_session(latest.session).unwrap();
    assert_eq!(rig.engine.store.applied_state(&toggle.id).unwrap().unwrap(), prior);
    assert_eq!(rig.engine.detect(toggle).unwrap(), Detection::NotApplied);
    assert!(rig.engine.detect_drift().unwrap().is_empty());
    rig.engine.rollback_session(initial.session).unwrap();
    assert!(rig.engine.irreversible_in_session(initial.session).unwrap().is_empty());
    assert!(rig.engine.store.applied_state(&toggle.id).unwrap().is_none());
}

#[test]
fn rollback_preserves_later_changes_in_shared_registry_values() {
    let rig = rig("later-bits");
    let key = |n: u32| RegValue::String(n.to_string());
    for (id, on, before, modified, expected) in [
        ("num-lock", true, key(0x80000000), key(0x80000007), key(0x80000005)),
        ("ipv46", true, RegValue::DWord(1), RegValue::DWord(0x31), RegValue::DWord(0x11)),
        ("hide-settings-home", false, RegValue::String("hide:usb".into()),
            RegValue::String("hide:usb;home;network".into()), RegValue::String("hide:usb;network".into())),
    ] {
        let t = tweak(&rig, id);
        let entry = &t.registry[0];
        let path = RegPath::parse(&entry.path).unwrap();
        rig.sandbox.scope.write(&path, &entry.name, &before).unwrap();
        let report = rig.engine.run("Shared", &[(t, TweakAction::Set(on))], &CancelToken::new(), |_, _| {}).unwrap();
        assert!(report.failed.is_empty(), "{:?}", report.failed);
        rig.sandbox.scope.write(&path, &entry.name, &modified).unwrap();
        rig.engine.rollback_session(report.session).unwrap();
        assert_eq!(rig.sandbox.scope.read(&path, &entry.name).unwrap(), Some(expected), "{id}");
    }
}
