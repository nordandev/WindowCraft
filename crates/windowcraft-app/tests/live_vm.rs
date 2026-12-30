// Made by Nordan
//! Live tests for a disposable Hyper-V guest. They change the real system:
//! registry, services, AppX packages, optional features, update policy, and
//! with the ISO variables set, ISO builds and a USB disk.
//!
//! Every test is ignored and reports WC_SKIP unless
//! `WINDOWCRAFT_LIVE_VM=1` is set, the process is elevated, and the firmware
//! reports a Hyper-V virtual machine, so neither `cargo test --ignored` on a workstation nor
//! CI can reach them. Build with
//! `cargo test --release -p windowcraft-app --test live_vm --no-run` and run
//! the exe in the guest with `--ignored --test-threads=1 --nocapture`.
//!
//! Checks read the system through PowerShell, a different path from the one
//! WindowCraft writes through.

use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::Arc;
use windowcraft_config::{Catalog, NativeOp, Tweak};
use windowcraft_engine::jobs::{self, JobContext, JobEvent};
use windowcraft_engine::snapshot::SessionState;
use windowcraft_engine::{CancelToken, Engine, TweakAction};

fn live() {
    assert_eq!(std::env::var("WINDOWCRAFT_LIVE_VM").as_deref(), Ok("1"), "WC_SKIP missing VM opt-in");
    assert!(windowcraft_engine::sysinfo::is_elevated(), "WC_SKIP not elevated");
    let maker = ps(r"(Get-ItemProperty 'HKLM:\HARDWARE\DESCRIPTION\System\BIOS').SystemManufacturer");
    let product = ps(r"(Get-ItemProperty 'HKLM:\HARDWARE\DESCRIPTION\System\BIOS').SystemProductName");
    assert!(maker == "Microsoft Corporation" && product == "Virtual Machine", "WC_SKIP not Hyper-V");
    println!("WC_BEGIN {}", std::thread::current().name().unwrap_or("unnamed"));
}

fn finished() {
    println!("WC_DONE {}", std::thread::current().name().unwrap_or("unnamed"));
}

fn ps(script: &str) -> String {
    let output = Command::new("powershell.exe")
        .args(["-NoProfile", "-NonInteractive", "-ExecutionPolicy", "Bypass", "-Command", script])
        .output()
        .expect("powershell runs");
    String::from_utf8_lossy(&output.stdout).trim().to_owned()
}

fn registry_path(path: &str) -> String {
    let (hive, rest) = path.split_once('\\').expect("hive");
    let root = match hive {
        "HKLM" => "HKEY_LOCAL_MACHINE",
        "HKCU" => "HKEY_CURRENT_USER",
        "HKU" => "HKEY_USERS",
        "HKCR" => "HKEY_CLASSES_ROOT",
        other => panic!("unexpected hive {other}"),
    };
    format!("Registry::{root}\\{rest}")
}

/// A DWORD read through PowerShell, `None` when the value is absent.
fn dword(path: &str, name: &str) -> Option<u32> {
    let text = ps(&format!(
        "$v = Get-ItemProperty -LiteralPath '{}' -Name '{name}' -ErrorAction SilentlyContinue; if ($v) {{ $v.'{name}' }}",
        registry_path(path)
    ));
    text.parse().ok()
}

fn service_start(name: &str) -> Option<u32> {
    dword(&format!(r"HKLM\SYSTEM\CurrentControlSet\Services\{name}"), "Start")
}

fn feature_state(name: &str) -> String {
    ps(&format!("(Get-WindowsOptionalFeature -Online -FeatureName '{name}' -WarningAction SilentlyContinue).State"))
}

fn engine() -> Engine {
    Engine::system(Arc::new(Catalog::load().expect("catalog"))).expect("engine on the live system")
}

fn tweak<'a>(engine: &'a Engine, id: &str) -> &'a Tweak {
    engine.catalog.tweak(id).unwrap_or_else(|| panic!("tweak {id}"))
}

fn state(engine: &Engine, session: u64) -> SessionState {
    engine.store.session(session).expect("store").expect("session").state
}

fn run(engine: &Engine, label: &str, items: &[(&Tweak, TweakAction)]) -> u64 {
    let report = engine.run(label, items, &CancelToken::new(), |_, name| println!("  applying {name}")).expect("run");
    assert!(report.failed.is_empty(), "failed: {:?}", report.failed);
    report.session
}

#[test]
#[ignore = "changes the live system; Hyper-V guest only"]
fn t20_classic_menu_upgrade_preserves_both_originals() {
    live();
    let engine = engine();
    let menu = tweak(&engine, "right-click-menu");
    let mut old = menu.clone();
    old.registry.truncate(1);
    let before = registry_snapshot(menu);
    assert_eq!(before.len(), 2);
    assert!(engine.store.applied_state(&menu.id).unwrap().is_none(), "requires a fresh menu history");
    for mode in ["oldest first", "newest first", "inspector"] {
        let a = run(&engine, "Legacy menu", &[(&old, TweakAction::Apply)]);
        let legacy = registry_snapshot(menu);
        assert_eq!(legacy, ["String=", before[1].as_str()]);
        let b = run(&engine, "Updated menu", &[(menu, TweakAction::Apply)]);
        assert_eq!(registry_snapshot(menu), ["String=", "String="]);
        match mode {
            "oldest first" => engine.rollback_session(a).unwrap(),
            "newest first" => {
                engine.rollback_session(b).unwrap();
                assert_eq!(registry_snapshot(menu), legacy);
                engine.rollback_session(a).unwrap();
            }
            _ => engine.undo_tweak(menu).unwrap(),
        }
        assert_eq!(registry_snapshot(menu), before, "{mode}");
        assert!(!engine.can_undo(menu).unwrap());
        engine.rollback_session(b).unwrap();
        assert_eq!(registry_snapshot(menu), before, "repeated rollback after {mode}");
        println!("  {mode}: {before:?} -> {legacy:?} -> both set -> {before:?}");
    }
    finished();
}

/// Runs a pipeline step the way the app does, on a job thread with a context.
fn job(name: &str, body: impl FnOnce(&JobContext) -> windowcraft_engine::Result<String> + Send + 'static) -> String {
    let mut handle = jobs::spawn(name, body);
    let mut outcome = None;
    while let Some(event) = handle.events.blocking_recv() {
        match event {
            JobEvent::Finished { outcome: done } => outcome = Some(done),
            JobEvent::Progress { step, .. } => println!("  {step}"),
        }
    }
    outcome.expect("job finished").unwrap_or_else(|error| panic!("{name} failed: {error}"))
}

const SYSTEM: &str = r"HKLM\SOFTWARE\Policies\Microsoft\Windows\System";
const PERSONALIZE: &str = r"HKCU\SOFTWARE\Microsoft\Windows\CurrentVersion\Themes\Personalize";
const ADVANCED: &str = r"HKCU\Software\Microsoft\Windows\CurrentVersion\Explorer\Advanced";
const DWM: &str = r"HKLM\SOFTWARE\Microsoft\Windows\Dwm";

#[test]
#[ignore = "changes the live system; Hyper-V guest only"]
fn t01_tweaks_apply_and_roll_back() {
    live();
    let engine = engine();
    let watched = [
        (SYSTEM, "EnableActivityFeed"),
        (SYSTEM, "PublishUserActivities"),
        (SYSTEM, "UploadUserActivities"),
        (PERSONALIZE, "AppsUseLightTheme"),
        (ADVANCED, "HideFileExt"),
        (DWM, "OverlayTestMode"),
    ];
    let before: Vec<Option<u32>> = watched.iter().map(|(path, name)| dword(path, name)).collect();
    println!("before: {before:?}");

    let items = [
        (tweak(&engine, "activity"), TweakAction::Apply),
        (tweak(&engine, "dark-mode"), TweakAction::Set(true)),
        (tweak(&engine, "show-ext"), TweakAction::Set(true)),
        (tweak(&engine, "multiplane-overlay"), TweakAction::Select("Disabled (Compatibility)".to_owned())),
    ];
    let session = run(&engine, "VM tweaks", &items);
    let after: Vec<Option<u32>> = watched.iter().map(|(path, name)| dword(path, name)).collect();
    println!("after:  {after:?}");
    assert_eq!(after, [before[0], Some(0), Some(0), Some(0), Some(0), Some(5)]);

    // A single change first, as the per-change undo button does it.
    let overlay = engine
        .store
        .changes(session)
        .unwrap()
        .into_iter()
        .find(|record| record.change.target().ends_with("OverlayTestMode"))
        .expect("OverlayTestMode record");
    engine.rollback_change(session, overlay.index).unwrap();
    assert_eq!(dword(DWM, "OverlayTestMode"), before[5], "single change undo");

    engine.rollback_session(session).unwrap();
    let restored: Vec<Option<u32>> = watched.iter().map(|(path, name)| dword(path, name)).collect();
    println!("rolled back: {restored:?}");
    assert_eq!(restored, before);
    assert_eq!(state(&engine, session), SessionState::RolledBack);
    finished();
}

#[test]
#[ignore = "changes the live system; Hyper-V guest only"]
fn t02_drift_is_found_repaired_and_baseline_kept() {
    live();
    let engine = engine();
    let before = dword(SYSTEM, "PublishUserActivities");
    let session = run(&engine, "VM drift", &[(tweak(&engine, "activity"), TweakAction::Apply)]);
    assert!(engine.detect_drift().unwrap().is_empty(), "no drift right after apply");

    let set = ps(&format!(
        "Set-ItemProperty -LiteralPath '{}' -Name PublishUserActivities -Value 1 -Type DWord; 'ok'",
        registry_path(SYSTEM)
    ));
    assert_eq!(set, "ok");
    let drift = engine.detect_drift().unwrap();
    println!("drift: {drift:?}");
    assert_eq!(drift.len(), 1);
    assert_eq!(drift[0].tweak_id, "activity");

    assert_eq!(engine.repair_drift().unwrap(), 1);
    assert_eq!(dword(SYSTEM, "PublishUserActivities"), Some(0));
    assert!(engine.detect_drift().unwrap().is_empty(), "no drift after repair");

    engine.rollback_session(session).unwrap();
    assert_eq!(dword(SYSTEM, "PublishUserActivities"), before, "original baseline");
    finished();
}

#[test]
#[ignore = "changes the live system; Hyper-V guest only"]
fn t03_services_apply_and_roll_back() {
    live();
    let engine = engine();
    let names = ["MapsBroker", "CscService", "RemoteRegistry", "RetailDemo", "DiagTrack", "StorSvc", "SharedAccess"];
    let before: Vec<Option<u32>> = names.iter().map(|name| service_start(name)).collect();
    println!("before: {before:?}");
    let session = run(&engine, "VM services", &[(tweak(&engine, "services"), TweakAction::Apply)]);
    let after: Vec<Option<u32>> = names.iter().map(|name| service_start(name)).collect();
    println!("after:  {after:?}");
    assert_eq!(after[0], before[0].map(|start| if start == 4 { 4 } else { 3 }), "MapsBroker starts manually unless it was disabled");
    for i in 1..4 {
        assert_eq!(after[i], before[i].map(|_| 4), "{} must be disabled if installed", names[i]);
    }
    assert_eq!(&after[4..], &before[4..], "leave telemetry, storage and hotspot services alone");
    engine.rollback_session(session).unwrap();
    let restored: Vec<Option<u32>> = names.iter().map(|name| service_start(name)).collect();
    assert_eq!(restored, before);
    finished();
}

#[test]
#[ignore = "changes the live system; Hyper-V guest only"]
fn t04_appx_removal_for_all_users() {
    live();
    let engine = engine();
    let package = engine.catalog.appx_package("microsoft-windows-feedback-hub").expect("catalog entry");
    let query = format!(
        "@(Get-AppxPackage -AllUsers '*{0}*').Count + @(Get-AppxProvisionedPackage -Online | Where-Object DisplayName -like '*{0}*').Count",
        package.package_id
    );
    let present = ps(&query);
    println!("installed and provisioned before: {present}");
    if present == "0" {
        panic!("WC_SKIP Feedback Hub is not on this image");
    }
    let cancel = CancelToken::new();
    let removed = engine.native.remove_appx(&package.package_id, &cancel).unwrap();
    println!("removed: {removed:?}");
    assert!(removed.removed + removed.deprovisioned > 0);
    assert_eq!(engine.native.remove_appx(&package.package_id, &cancel).unwrap(), Default::default());
    assert_eq!(ps(&query), "0", "removed for all users and deprovisioned");
    finished();
}

#[test]
#[ignore = "changes the live system; Hyper-V guest only"]
fn t05_features_roll_back_only_what_was_off() {
    live();
    let engine = engine();
    let platform = "VirtualMachinePlatform";
    let linux = "Microsoft-Windows-Subsystem-Linux";
    println!("before: {platform}={} {linux}={}", feature_state(platform), feature_state(linux));
    assert_eq!(feature_state(linux), "Disabled", "the test needs WSL off at the start");

    // One feature on before, so the rollback has to leave it.
    ps(&format!(
        "Enable-WindowsOptionalFeature -Online -FeatureName {platform} -NoRestart -All -WarningAction SilentlyContinue | Out-Null"
    ));
    let enabled = feature_state(platform);
    println!("{platform} switched on outside WindowCraft: {enabled}");
    assert!(enabled == "Enabled" || enabled == "EnablePending", "{enabled}");

    let wsl = engine.catalog.feature("wsl").expect("wsl").clone();
    let session = engine.apply_feature(&wsl, None, &CancelToken::new()).unwrap();
    let on = feature_state(linux);
    println!("after apply: {linux}={on}");
    assert!(on == "Enabled" || on == "EnablePending", "{on}");
    assert!(engine.irreversible_in_session(session).unwrap().is_empty());

    engine.rollback_session(session).unwrap();
    let (kept, off) = (feature_state(platform), feature_state(linux));
    println!("after rollback: {platform}={kept} {linux}={off}");
    assert!(off == "Disabled" || off == "DisablePending", "{linux} must be off again: {off}");
    assert!(kept == "Enabled" || kept == "EnablePending", "{platform} was on before and must stay: {kept}");
    assert_eq!(state(&engine, session), SessionState::RolledBack);

    let backup = engine.catalog.feature("reg-backup").expect("reg-backup").clone();
    let config = r"HKLM\SYSTEM\CurrentControlSet\Control\Session Manager\Configuration Manager";
    let value_before = dword(config, "EnablePeriodicBackup");
    let session = engine.apply_feature(&backup, None, &CancelToken::new()).unwrap();
    assert_eq!(dword(config, "EnablePeriodicBackup"), Some(1));
    assert_eq!(ps("@(Get-ScheduledTask -TaskName AutoRegBackup -ErrorAction SilentlyContinue).Count"), "1");
    engine.rollback_session(session).unwrap();
    assert_eq!(dword(config, "EnablePeriodicBackup"), value_before);
    assert_eq!(ps("@(Get-ScheduledTask -TaskName AutoRegBackup -ErrorAction SilentlyContinue).Count"), "0");
    finished();
}

#[test]
#[ignore = "changes the live system; Hyper-V guest only"]
fn t06_update_modes_apply_and_roll_back() {
    live();
    let engine = engine();
    let policy = r"HKLM\SOFTWARE\Policies\Microsoft\Windows\WindowsUpdate";
    let au = r"HKLM\SOFTWARE\Policies\Microsoft\Windows\WindowsUpdate\AU";
    let services = ["BITS", "wuauserv", "UsoSvc"];
    let tasks = "@(Get-ScheduledTask -TaskPath '\\Microsoft\\Windows\\WindowsUpdate\\' | Where-Object State -eq 'Disabled').Count";
    let starts = || services.iter().map(|name| service_start(name)).collect::<Vec<_>>();
    let before = (dword(policy, "DeferQualityUpdatesPeriodInDays"), dword(au, "NoAutoUpdate"), starts());
    println!("before: {before:?}, disabled update tasks: {}", ps(tasks));

    let mode = |id: &str| engine.catalog.update_mode(id).unwrap_or_else(|| panic!("mode {id}")).clone();
    let security = engine.apply_update_mode(&mode("security")).unwrap();
    assert_eq!(dword(policy, "DeferQualityUpdatesPeriodInDays"), Some(4));
    assert_eq!(dword(policy, "DeferFeatureUpdatesPeriodInDays"), Some(365));
    assert_eq!(dword(policy, "ExcludeWUDriversInQualityUpdate"), Some(1));
    assert_eq!(engine.current_update_mode().unwrap(), "security");
    let security_starts = starts();
    assert!(matches!(security_starts[0], Some(2 | 3)));
    assert_eq!(&security_starts[1..], &[Some(3), Some(2)]);
    let uso_path = r"HKLM\SYSTEM\CurrentControlSet\Services\UsoSvc";
    assert_eq!(dword(uso_path, "DelayedAutoStart"), Some(1));

    let disabled = engine.apply_update_mode(&mode("disabled")).unwrap();
    assert_eq!(dword(au, "NoAutoUpdate"), Some(1));
    assert_eq!(starts(), [Some(4), Some(4), Some(4)]);
    let off = ps(tasks);
    println!("disabled update tasks after Disable ALL: {off}");
    assert_ne!(off, "0");
    assert_eq!(engine.current_update_mode().unwrap(), "disabled");

    engine.rollback_session(disabled).unwrap();
    assert_eq!(engine.current_update_mode().unwrap(), "security", "rollback returns to the earlier mode");
    assert_eq!(dword(au, "NoAutoUpdate"), None);
    assert_eq!(starts(), security_starts, "restore the security mode service settings");
    assert_eq!(dword(uso_path, "DelayedAutoStart"), Some(1));

    engine.rollback_session(security).unwrap();
    let after = (dword(policy, "DeferQualityUpdatesPeriodInDays"), dword(au, "NoAutoUpdate"), starts());
    println!("after both rollbacks: {after:?}, disabled update tasks: {}", ps(tasks));
    assert_eq!(after, before);
    finished();
}

#[test]
#[ignore = "changes the live system; Hyper-V guest only"]
fn t07_bitlocker_decrypt_on_this_volume() {
    live();
    let engine = engine();
    let status = "(Get-BitLockerVolume -MountPoint $env:SystemDrive).VolumeStatus";
    println!("before: {}", ps(status));
    let decrypt = tweak(&engine, "disable-bit-locker");
    assert!(decrypt.irreversible);
    let report = engine.run("VM BitLocker", &[(decrypt, TweakAction::Apply)], &CancelToken::new(), |_, _| {}).unwrap();
    assert!(report.failed.is_empty(), "{:?}", report.failed);
    let after = ps(status);
    println!("after: {after}");
    assert!(after == "FullyDecrypted" || after == "DecryptionInProgress", "{after}");
    finished();
}

/// Needs `WINDOWCRAFT_LIVE_ISO` (a Windows 11 ISO) and `WINDOWCRAFT_LIVE_OUT`
/// (where the built ISO goes). `WINDOWCRAFT_LIVE_MODE` picks lite (default),
/// core or a recipe file; `WINDOWCRAFT_LIVE_COMPRESSION` picks fast
/// (default), max or recovery. The work files stay for t09.
#[test]
#[ignore = "changes the live system; Hyper-V guest only"]
fn t08_iso_studio_build() {
    live();
    let (Ok(source), Ok(output)) = (std::env::var("WINDOWCRAFT_LIVE_ISO"), std::env::var("WINDOWCRAFT_LIVE_OUT")) else {
        panic!("WC_SKIP WINDOWCRAFT_LIVE_ISO or WINDOWCRAFT_LIVE_OUT not set");
    };
    use windowcraft_iso::groups::Mode;
    use windowcraft_iso::recipe::{self, Compression, Recipe};
    use windowcraft_iso::{BuildRequest, builder, pipeline};
    let catalog = Arc::new(Catalog::load().unwrap());
    let work = windowcraft_engine::win::local_app_dir().join("iso");

    let mode = std::env::var("WINDOWCRAFT_LIVE_MODE").unwrap_or_else(|_| "lite".to_owned());
    let mut chosen = match mode.as_str() {
        "lite" => Recipe::new(Mode::Lite),
        "core" => Recipe::new(Mode::Core),
        path => recipe::load(&std::fs::read_to_string(path).expect("recipe file")).expect("valid recipe"),
    };
    chosen.compression = match std::env::var("WINDOWCRAFT_LIVE_COMPRESSION").as_deref() {
        Ok("recovery") => Compression::Recovery,
        Ok("max") => Compression::Max,
        _ => Compression::Fast,
    };
    let images = pipeline::read_editions(Path::new(&source)).expect("editions");
    let image = pipeline::default_edition(&images).expect("an edition").clone();
    println!("  editions: {}, chosen {} {}, mode {mode}", images.len(), image.index, image.name);
    let boot_test = std::env::var("WINDOWCRAFT_LIVE_BOOT").as_deref() == Ok("1");
    let requested = PathBuf::from(&output);
    let initial = if boot_test {
        chosen.iso_size_limit_bytes = Some(700_000_000);
        chosen.options.inject_drivers = true;
        chosen.options.shrink_boot_image = true;
        work.with_file_name("before-resume.iso")
    } else {
        requested.clone()
    };
    let request = BuildRequest {
        source_iso: PathBuf::from(&source),
        edition_index: image.index,
        recipe: chosen,
        output: initial,
        keep_working_files: true,
        // The builder would otherwise copy the live test runner to the new Windows installation.
        profile: None,
    };

    let (work_job, catalog_job) = (work.clone(), catalog);
    let summary = job("iso", move |context| {
        let build = builder::build_checked(&request, &work_job, &catalog_job, context, Some(&image), Vec::new());
        let report = if boot_test {
            let Err(windowcraft_iso::IsoError::SizeLimit { actual, limit, oversized_path }) = build else {
                panic!("expected a staged ISO, got {build:?}");
            };
            assert!(actual > limit && oversized_path.is_file());
            assert!(!request.output.exists() && !requested.exists());
            let hash = windowcraft_engine::download::sha256_file(&oversized_path)?;
            let changes = builder::ResumeChanges {
                output: Some(requested.clone()),
                compression: Some(request.recipe.compression),
                keep_working_files: Some(true),
                remove_size_limit: true,
            };
            let report = builder::resume(&work_job, changes, &catalog_job, context)
                .map_err(|error| windowcraft_engine::EngineError::Invalid(error.to_string()))?;
            assert_eq!(report.iso_path, requested);
            assert_eq!(report.iso_sha256, hash);
            assert!(!oversized_path.exists() && !request.output.exists());
            assert!(!recipe::selected_groups(&report.recipe).contains(&"bypass-requirements"));
            assert!(!recipe::selected_groups(&report.recipe).contains(&"no-device-encryption"));
            println!("  staged {actual} bytes, published with the same hash at {}", requested.display());
            println!("  drivers: {:?}", report.drivers);
            report
        } else {
            build.map_err(|error| windowcraft_engine::EngineError::Invalid(error.to_string()))?
        };
        println!("  stages: {:?}", report.stages);
        println!("  warnings: {:?}", report.warnings);
        println!("  deferred: {:?}", report.deferred_items);
        println!("  removed bytes: {}, boot.wim: {:?}", report.removed_logical_bytes, report.boot_wim);
        Ok(format!("built {} bytes, SHA-256 {}", report.iso_size_bytes, report.iso_sha256))
    });
    println!("{summary}");

    let media = work.join("media");
    let answer = std::fs::read_to_string(media.join("autounattend.xml")).expect("autounattend.xml");
    for needed in ["/IMAGE/INDEX", "<Value>1</Value>", "HideOnlineAccountScreens"] {
        assert!(answer.contains(needed), "autounattend.xml lacks {needed}");
    }
    for forbidden in ["DiskConfiguration", "WillWipeDisk", "<ProductKey>", "<Password>", "AutoLogon"] {
        assert!(!answer.contains(forbidden), "autounattend.xml must not contain {forbidden}");
    }
    let scripts = media.join(r"sources\$OEM$\$$\Setup\Scripts");
    assert!(scripts.join("SetupComplete.cmd").exists());
    assert!(!scripts.join("WindowCraft").exists());
    assert!(!media.join(r"sources\PID.txt").exists());
    let report: serde_json::Value =
        serde_json::from_str(&std::fs::read_to_string(work.join("report.json")).expect("report.json")).unwrap();
    let hash = windowcraft_engine::download::sha256_file(Path::new(&output)).unwrap();
    assert_eq!(report["iso_sha256"].as_str(), Some(hash.as_str()), "report.json names the ISO's SHA-256");
    assert_eq!(ps("@(Get-WindowsImage -Mounted).Count"), "0", "no WIM left mounted");
    assert_eq!(ps("@(Get-ChildItem HKLM:\\ | Where-Object PSChildName -like 'WC*_*').Count"), "0", "no hive left loaded");
    let volume = ps(&format!(
        "$m = Mount-DiskImage -ImagePath '{output}' -PassThru; $l = ($m | Get-Volume).FileSystemLabel; Dismount-DiskImage -ImagePath '{output}' | Out-Null; $l"
    ));
    println!("built ISO mounts with label '{volume}'");
    assert_eq!(volume, "WIN11");
    finished();
}

/// Needs `WINDOWCRAFT_LIVE_USB_MODEL`: the model string of a throwaway disk on
/// the USB bus. Runs after t08, from the media tree t08 kept.
#[test]
#[ignore = "changes the live system; Hyper-V guest only"]
fn t09_usb_guard_and_write() {
    live();
    let Ok(model) = std::env::var("WINDOWCRAFT_LIVE_USB_MODEL") else {
        panic!("WC_SKIP WINDOWCRAFT_LIVE_USB_MODEL not set");
    };
    use windowcraft_iso::{pipeline, usb};
    let all = usb::disks();
    let eligible = usb::eligible_disks();
    println!("disks: {:?}", all.iter().map(|d| (d.number, d.model.clone(), d.bus.label())).collect::<Vec<_>>());
    println!("eligible: {:?}", eligible.iter().map(|d| (d.number, d.model.clone())).collect::<Vec<_>>());
    assert!(eligible.iter().all(|disk| !disk.is_system), "the system disk is never offered");
    let target = eligible.iter().find(|disk| disk.model.trim() == model.trim()).expect("the throwaway USB disk is offered");
    assert_eq!(eligible.len(), 1, "only the throwaway disk is offered");

    let work = windowcraft_engine::win::local_app_dir().join("iso");
    assert!(work.join(r"media\sources\boot.wim").exists(), "t08 keeps the media tree");
    let (number, identity) = (target.number, target.identity.clone());
    job("usb", move |context| {
        pipeline::write_built_media_to_usb(&work, number, &identity, context)
            .map_err(|error| windowcraft_engine::EngineError::Invalid(error.to_string()))?;
        Ok("written".to_owned())
    });
    let layout = ps(&format!(
        "$d = Get-Disk -Number {number}; $p = Get-Partition -DiskNumber {number} | Where-Object DriveLetter; $v = $p | Get-Volume; \"$($d.PartitionStyle) $($v.FileSystem) $($v.FileSystemLabel) $(Test-Path \"$($p.DriveLetter):\\autounattend.xml\") $(Test-Path \"$($p.DriveLetter):\\sources\\boot.wim\")\""
    ));
    println!("USB layout: {layout}");
    assert_eq!(layout, "GPT FAT32 WIN11 True True");
    finished();
}

/// The WindowCraft PowerShell profile from the System page: installed over a
/// profile of the user's own, kept as a backup, removed again.
#[test]
#[ignore = "changes the live system; Hyper-V guest only"]
fn t10_powershell_profile_install_and_remove() {
    live();
    let engine = engine();
    let path = ps("[Environment]::GetFolderPath('MyDocuments')") + r"\PowerShell\Microsoft.PowerShell_profile.ps1";
    let path = PathBuf::from(path);
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(&path, "# the user's own profile\n").unwrap();

    let install = engine.catalog.feature("install-psprofile").expect("install-psprofile").clone();
    let remove = engine.catalog.feature("uninstall-psprofile").expect("uninstall-psprofile").clone();
    engine.apply_feature(&install, None, &CancelToken::new()).unwrap();
    engine.apply_feature(&install, None, &CancelToken::new()).unwrap();
    let text = std::fs::read_to_string(&path).unwrap();
    assert!(text.starts_with("# WindowCraft PowerShell profile"), "profile written");
    let backup = path.with_file_name("Microsoft.PowerShell_profile.ps1.bak");
    assert_eq!(std::fs::read_to_string(&backup).unwrap(), "# the user's own profile\n", "backup kept after two installs");

    // The profile has to load and its prompt and commands have to run.
    let loaded = ps(&format!(
        ". '{}'; $p = prompt; $u = uptime; $w = which powershell; \"ok $($p.Length -gt 0) $($u -match 'days') $($w -match 'powershell')\"",
        path.display()
    ));
    println!("loaded: {loaded}");
    assert_eq!(loaded, "ok True True True");

    engine.apply_feature(&remove, None, &CancelToken::new()).unwrap();
    assert_eq!(std::fs::read_to_string(&path).unwrap(), "# the user's own profile\n", "the user's profile is back");
    assert!(!backup.exists());
    std::fs::remove_file(&path).unwrap();
    finished();
}

/// The scheduled check as Settings creates it: registered for this user
/// without elevation, run once by Task Scheduler, recorded, removed again.
#[test]
#[ignore = "changes the live system; Hyper-V guest only"]
fn t11_scheduled_check_from_settings() {
    use windowcraft_app::settings::{self, CheckInterval, Settings};
    live();
    let program = PathBuf::from(r"C:\WC\bin\windowcraft.exe");
    assert!(program.exists(), "the kit holds windowcraft.exe");
    {
        // A reverted tweak for the check to find.
        let engine = engine();
        run(&engine, "VM drift for the scheduled check", &[(tweak(&engine, "activity"), TweakAction::Apply)]);
    }
    ps(r"Set-ItemProperty 'HKLM:\SOFTWARE\Policies\Microsoft\Windows\System' -Name PublishUserActivities -Value 1 -Type DWord");

    let chosen = Settings { interval: CheckInterval::Weekly, after_updates: true, ..Settings::default() };
    settings::save(&chosen).unwrap();
    settings::apply_schedule_for(&chosen, "WindowCraft live test", &program).unwrap();
    let name = windowcraft_engine::tasks::drift_check_task();
    let facts = ps(&format!(
        "$t = Get-ScheduledTask -TaskName '{name}'; \"$($t.Principal.RunLevel) $($t.Principal.LogonType) $($t.Triggers.Count) $($t.Actions[0].Arguments)\""
    ));
    println!("task: {facts}");
    assert_eq!(facts, "Limited Interactive 2 --scheduled-check");

    ps(&format!("Start-ScheduledTask -TaskName '{name}'"));
    let mut recorded = false;
    for _ in 0..60 {
        std::thread::sleep(std::time::Duration::from_secs(1));
        if settings::load().last_check > 0 {
            recorded = true;
            break;
        }
    }
    // The run waits on its notification or message box; it is not needed any more.
    ps(&format!("Get-Process windowcraft -ErrorAction SilentlyContinue | Where-Object Path -eq '{}' | Stop-Process -Force", program.display()));
    assert!(recorded, "the task run recorded its check in settings.json");
    let after = settings::load();
    assert_eq!(after.interval, CheckInterval::Weekly);
    assert!(!after.last_build.is_empty());
    assert_eq!(dword(SYSTEM, "PublishUserActivities"), Some(1), "the check changes nothing");

    let off = Settings { interval: CheckInterval::Off, after_updates: false, ..after };
    settings::save(&off).unwrap();
    settings::apply_schedule_for(&off, "WindowCraft live test", &program).unwrap();
    assert_eq!(ps(&format!("@(Get-ScheduledTask -TaskName '{name}' -ErrorAction SilentlyContinue).Count")), "0");

    let engine = engine();
    assert_eq!(engine.repair_drift().unwrap(), 1);
    assert_eq!(dword(SYSTEM, "PublishUserActivities"), Some(0));
    finished();
}

/// The Group Policy value since 1.1.0. Up to 1.0.3 the tweak wrote the
/// Settings store under CurrentVersion\Policies, which DiagTrack writes back
/// after a delete, so a rollback could not remove it (KB-15).
const ALLOW_TELEMETRY: (&str, &str) = (r"HKLM\SOFTWARE\Policies\Microsoft\Windows\DataCollection", "AllowTelemetry");
const SETTINGS_STORE: &str = r"HKLM\SOFTWARE\Microsoft\Windows\CurrentVersion\Policies\DataCollection";

/// The Standard preset, which also contains Minimal, applied and rolled back.
#[test]
#[ignore = "changes the live system; Hyper-V guest only"]
fn t12_standard_preset_applies_and_rolls_back() {
    live();
    let engine = engine();
    let items: Vec<(&Tweak, TweakAction)> =
        engine.catalog.presets.standard.iter().filter_map(|id| {
            let item = tweak(&engine, id);
            if !engine.available(item).unwrap() {
                println!("WC_EXCLUDED {id}: unavailable");
                return None;
            }
            Some((item, TweakAction::Apply))
        }).collect();
    assert_eq!(items.first().unwrap().0.id, "restore-point");
    let watched = [
        (SYSTEM, "PublishUserActivities"),
        (r"HKLM\SOFTWARE\Policies\Microsoft\Windows\DeliveryOptimization", "DODownloadMode"),
        (r"HKLM\SOFTWARE\Policies\Microsoft\Windows\CloudContent", "DisableWindowsConsumerFeatures"),
    ];
    let read = || watched.iter().map(|(path, name)| dword(path, name)).collect::<Vec<_>>();
    let before = read();
    let restore_points = || {
        ps(&format!(
            "Get-ComputerRestorePoint -ErrorAction SilentlyContinue | Where-Object Description -eq '{}' | ForEach-Object SequenceNumber",
            windowcraft_engine::power::RESTORE_DESCRIPTION
        ))
        .lines()
        .map(|line| line.trim().parse::<u32>().expect("restore point sequence number"))
        .collect::<Vec<_>>()
    };
    let previous_points = restore_points();
    let session = run(&engine, "VM Standard preset", &items);
    let applied = read();
    println!("before {before:?} applied {applied:?}");
    let consumer = if items.iter().any(|(t, _)| t.id == "consumer-features") { Some(1) } else { before[2] };
    assert_eq!(applied, [Some(0), Some(0), consumer]);
    assert_eq!(dword(ALLOW_TELEMETRY.0, ALLOW_TELEMETRY.1), Some(0));
    let points = restore_points();
    println!("WindowCraft restore points before {previous_points:?}, after {points:?}");
    assert!(points.iter().any(|id| !previous_points.contains(id)), "the preset must create a new restore point");

    engine.rollback_session(session).unwrap();
    assert_eq!(read(), before);
    let final_state = state(&engine, session);
    println!("state after rollback: {final_state:?}");
    assert!(matches!(final_state, SessionState::RolledBack | SessionState::PartlyRolledBack));
    finished();
}

/// The telemetry tweak alone: every value it writes is gone or back after a
/// rollback, also 20 s later, and the Settings store is never touched.
#[test]
#[ignore = "changes the live system; Hyper-V guest only"]
fn t13_telemetry_rolls_back_every_value() {
    live();
    let engine = engine();
    let telemetry = tweak(&engine, "telemetry");
    let entries: Vec<(String, String)> = telemetry
        .registry
        .iter()
        .filter(|e| e.kind == windowcraft_config::RegKind::DWord)
        .map(|e| (e.path.clone(), e.name.clone()))
        .collect();
    let read = || entries.iter().map(|(path, name)| dword(path, name)).collect::<Vec<_>>();
    let store_before = dword(SETTINGS_STORE, "AllowTelemetry");
    let before = read();
    let session = run(&engine, "VM telemetry", &[(telemetry, TweakAction::Apply)]);
    assert_eq!(dword(ALLOW_TELEMETRY.0, ALLOW_TELEMETRY.1), Some(0), "the policy is set");
    let applied = read();
    engine.rollback_session(session).unwrap();
    let now = read();
    std::thread::sleep(std::time::Duration::from_secs(20));
    let later = read();
    for (index, (path, name)) in entries.iter().enumerate() {
        let mark = if before[index] == now[index] && now[index] == later[index] { "same" } else { "DIFFERENT" };
        println!("{mark}  {path}\\{name}: before {:?} applied {:?} rollback {:?} 20 s later {:?}", before[index], applied[index], now[index], later[index]);
    }
    assert_eq!(now, before, "right after the rollback");
    assert_eq!(later, before, "20 s after the rollback");
    assert_eq!(dword(SETTINGS_STORE, "AllowTelemetry"), store_before, "the Settings store is left alone");
    finished();
}

/// Read a whole tweak in one PowerShell process. GetValue also handles the
/// unnamed value used by the classic context menu, including an empty string.
fn registry_snapshot(tweak: &Tweak) -> Vec<String> {
    if tweak.registry.is_empty() {
        return Vec::new();
    }
    let mut script = String::from(r#"
        $ErrorActionPreference = 'Stop'
        function Read-Entry($path, $name) {
            if (!(Test-Path -LiteralPath $path)) { return '-' }
            $key = Get-Item -LiteralPath $path
            $v = $key.GetValue($name, $null, 'DoNotExpandEnvironmentNames')
            if ($null -eq $v) { return '-' }
            if ($v -is [byte[]]) { $v = [BitConverter]::ToString($v).Replace('-', '') }
            "$($key.GetValueKind($name))=$v"
        }
    "#);
    for entry in &tweak.registry {
        let path = registry_path(&entry.path).replace('\'', "''");
        let name = entry.name.replace('\'', "''");
        script.push_str(&format!("Read-Entry '{path}' '{name}'\n"));
    }
    let values: Vec<_> = ps(&script).lines().map(str::to_owned).collect();
    assert_eq!(values.len(), tweak.registry.len(), "could not read {}", tweak.id);
    values
}

fn check_applied(
    engine: &Engine, tweak: &Tweak, action: &TweakAction, label: &str, before: &[String], problems: &mut Vec<String>,
) {
    use windowcraft_engine::Detection;

    let applied = registry_snapshot(tweak);
    for ((entry, actual), prior) in tweak.registry.iter().zip(applied).zip(before) {
        let optional = match tweak.id.as_str() {
            "remove-home-and-gallery" if entry.name == "System.IsPinnedToNameSpaceTree" => {
                let path = entry.path.replacen(r"HKCU\Software\Classes", "HKCR", 1);
                ps(&format!("Test-Path -LiteralPath '{}'", registry_path(&path))) == "False"
            }
            "disable-windows-ads" if matches!(entry.name.as_str(), "DisableCloudOptimizedContent" | "DisableConsumerAccountStateContent") => {
                let edition = ps(r"(Get-ItemProperty 'HKLM:\SOFTWARE\Microsoft\Windows NT\CurrentVersion').EditionID");
                edition.starts_with("Professional") || edition.starts_with("Core")
            }
            _ => false,
        };
        if optional {
            if actual != *prior {
                problems.push(format!("{label}: unavailable {} changed", entry.name));
            }
            continue;
        }
        let text = match action {
            TweakAction::Select(option) => Some(entry.values.as_ref().unwrap()[option].as_str()),
            TweakAction::Set(false) => entry.original.as_deref(),
            _ => entry.value.as_deref(),
        };
        let target = windowcraft_engine::registry::resolve_value(entry, text, engine.ram_kb).unwrap();
        let number = |s: &str| s.split_once('=').and_then(|(_, n)| n.parse::<u32>().ok());
        let enabled = !matches!(action, TweakAction::Set(false));
        let expected = match tweak.id.as_str() {
            "num-lock" | "ipv46" | "sticky-keys" => {
                let (mask, fallback) = match tweak.id.as_str() {
                    "num-lock" => (2, 0),
                    "ipv46" => (32, 0),
                    _ => (4, 510),
                };
                let raw = number(prior).unwrap_or(fallback);
                let combined = if enabled { raw | mask } else { raw & !mask };
                format!("{:?}={combined}", entry.kind)
            }
            "taskbar-search" if enabled && matches!(number(prior), Some(2 | 3)) => prior.clone(),
            "mouse-acceleration" if enabled && number(prior) == Some(2) => prior.clone(),
            "hide-settings-home" => {
                let rules = prior.strip_prefix("String=").unwrap_or("hide:");
                let (mode, list) = rules.split_once(':').unwrap();
                let mut pages: Vec<_> = list.split(';').filter(|p| !p.is_empty() && !p.eq_ignore_ascii_case("home")).collect();
                if mode.eq_ignore_ascii_case("showonly") == enabled {
                    pages.push("home");
                }
                if pages.is_empty() { "-".into() } else { format!("String={mode}:{}", pages.join(";")) }
            }
            _ => target.value.map_or_else(|| "-".to_owned(), |v| format!("{:?}={}", entry.kind, v.display())),
        };
        if actual != expected {
            problems.push(format!("{label}: {}\\{} expected {expected}, got {actual}", entry.path, entry.name));
        }
    }
    let detected = match action {
        TweakAction::Select(option) => engine.current_option(tweak).unwrap().as_ref() == Some(option),
        TweakAction::Set(false) => engine.detect(tweak).unwrap() == Detection::NotApplied,
        _ if matches!(tweak.id.as_str(), "remove-home-and-gallery" | "disable-windows-ads") =>
            matches!(engine.detect(tweak).unwrap(), Detection::Applied | Detection::Partial { .. }),
        _ => !tweak.is_detectable() || engine.detect(tweak).unwrap() == Detection::Applied,
    };
    if !detected {
        problems.push(format!("{label}: detection disagrees with the action"));
    }
}

/// Every tweak that can be undone, one at a time: applied, rolled back, and
/// after 10 s every registry value and service it touches is as before.
/// Tweaks that remove apps, delete files or decrypt drives are left out.
#[test]
#[ignore = "changes the live system; Hyper-V guest only"]
fn t14_every_reversible_tweak_rolls_back_cleanly() {
    use windowcraft_config::TweakKind;
    live();
    let engine = engine();
    let eligible = |tweak: &Tweak| {
        !tweak.is_retired() && !tweak.requires_confirmation() && !matches!(tweak.kind, TweakKind::Action | TweakKind::Dns)
            && tweak.apply.iter().all(|op| matches!(op,
                NativeOp::RestartExplorer | NativeOp::RefreshShell | NativeOp::BroadcastEnvironment
                | NativeOp::Hibernate { .. } | NativeOp::ReservedStorage { .. } | NativeOp::Teredo { .. }
            ))
    };
    let mut problems = Vec::new();
    let mut skipped = Vec::new();
    let mut checked = 0;
    for tweak in &engine.catalog.tweaks {
        if !eligible(tweak) || !engine.available(tweak).unwrap() {
            println!("WC_EXCLUDED {}: protected, retired, unavailable or tested separately", tweak.id);
            skipped.push(tweak.id.clone());
            continue;
        }
        let actions = match tweak.kind {
            TweakKind::Check => vec![TweakAction::Apply],
            TweakKind::Toggle => vec![TweakAction::Set(true), TweakAction::Set(false)],
            TweakKind::Segmented => tweak.options.iter().map(|o| TweakAction::Select(o.value().to_owned())).collect(),
            TweakKind::Action | TweakKind::Dns => unreachable!(),
        };
        assert!(!actions.is_empty(), "no actions for {}", tweak.id);
        let read_services = || tweak.services.iter().map(|rule| service_start(&rule.name)).collect::<Vec<_>>();
        let before = registry_snapshot(tweak);
        let services = read_services();
        let previous_count = problems.len();
        for action in actions {
            let label = format!("{} {action:?}", tweak.id);
            let report = engine.run(&label, &[(tweak, action.clone())], &CancelToken::new(), |_, _| {}).unwrap();
            if !report.failed.is_empty() {
                problems.push(format!("{label}: apply failed: {:?}", report.failed));
                break;
            }
            check_applied(&engine, tweak, &action, &label, &before, &mut problems);
            for ((rule, actual), prior) in tweak.services.iter().zip(read_services()).zip(&services) {
                let desired = if matches!(action, TweakAction::Set(false)) { rule.original } else { rule.startup };
                let value = match desired {
                    windowcraft_config::StartupType::Disabled => 4,
                    windowcraft_config::StartupType::Manual => 3,
                    windowcraft_config::StartupType::Automatic | windowcraft_config::StartupType::AutomaticDelayedStart => 2,
                    windowcraft_config::StartupType::System => 1,
                    windowcraft_config::StartupType::Boot => 0,
                };
                let kept = value == 3 && *prior == Some(4) && !matches!(action, TweakAction::Set(false));
                let value = if kept { 4 } else { value };
                if actual != Some(value) && !(actual.is_none() && rule.optional) {
                    problems.push(format!("{label}: {} expected startup {value}, got {actual:?}", rule.name));
                }
            }
            if let Err(error) = engine.rollback_session(report.session) {
                problems.push(format!("{label}: rollback failed: {error}"));
                break;
            }
            std::thread::sleep(std::time::Duration::from_secs(10));
            let after = registry_snapshot(tweak);
            if before != after {
                problems.push(format!("{label}: registry was {before:?}, after rollback {after:?}"));
            }
            let restored = read_services();
            if services != restored {
                problems.push(format!("{label}: service starts were {services:?}, after rollback {restored:?}"));
            }
            println!("  {label} checked: {} values, {} services", before.len(), services.len());
        }
        if problems.len() == previous_count {
            checked += 1;
        }
    }
    println!("checked {checked} reversible tweaks, excluded {}: {skipped:?}", skipped.len());
    for problem in &problems {
        println!("PROBLEM {problem}");
    }
    assert!(problems.is_empty(), "{} problems, listed above", problems.len());
    assert_eq!(checked + skipped.len(), engine.catalog.tweaks.len(), "unaccounted tweaks");
    finished();
}

#[test]
#[ignore = "changes the live system; Hyper-V guest only"]
fn t15_power_plan_ownership() {
    live();
    use windowcraft_engine::power::*;
    let original = active_scheme().unwrap();
    let foreign = windows::core::GUID::from_u128(0xe128fb5c_3928_4c99_b5e1_34444209f738);
    let command = |args: String| {
        assert_eq!(ps(&format!("powercfg.exe {args} | Out-Null; $LASTEXITCODE")), "0");
    };
    assert!(!schemes().unwrap().iter().any(|plan| plan.guid == foreign));
    command(format!("/duplicatescheme {ULTIMATE_PERFORMANCE:?} {foreign:?}"));
    assert!(ultimate_copies().unwrap().is_empty());
    assert!(remove_ultimate_performance().is_err(), "never guess by name");
    enable_ultimate_performance().unwrap();
    let copy = active_scheme().unwrap();
    assert_ne!(original, copy);
    assert_ne!(foreign, copy);
    assert_eq!(ultimate_copies().unwrap().len(), 1);
    command(format!("/changename {copy:?} Renamed"));
    enable_ultimate_performance().unwrap();
    assert_eq!(active_scheme().unwrap(), copy);
    remove_ultimate_performance().unwrap();
    assert_eq!(active_scheme().unwrap(), original);
    assert!(schemes().unwrap().iter().any(|plan| plan.guid == foreign));
    assert!(!schemes().unwrap().iter().any(|plan| plan.guid == copy));
    command(format!("/delete {foreign:?}"));
    println!("original {original:?} preserved, foreign copy {foreign:?} untouched, renamed {copy:?} removed");
    finished();
}

#[test]
#[ignore = "changes the live system; Hyper-V guest only"]
fn t16_teredo_and_reserved_storage() {
    live();
    let engine = engine();
    let mode = || ps("[int](Get-NetTeredoConfiguration).Type");
    assert_eq!(mode(), "0", "the clean image starts in Default mode");
    assert_eq!(ps("netsh.exe interface teredo set state client | Out-Null; $LASTEXITCODE"), "0");
    let client = mode();
    assert_eq!(client, "5", "netsh client selects Automatic on this image");
    let ipv6 = r"HKLM\SYSTEM\CurrentControlSet\Services\Tcpip6\Parameters";
    let old = dword(ipv6, "DisabledComponents");
    let session = run(&engine, "VM Teredo", &[(tweak(&engine, "teredo"), TweakAction::Apply)]);
    assert_eq!(mode(), "4");
    assert_eq!(dword(ipv6, "DisabledComponents"), old);
    engine.rollback_session(session).unwrap();
    assert_eq!(mode(), client, "preserve a non-default configuration");
    assert_eq!(ps("netsh.exe interface teredo set state default | Out-Null; $LASTEXITCODE"), "0");
    let reserved = || ps("[int](Get-WindowsReservedStorageState).ReservedStorageState");
    let original = reserved();
    assert!(matches!(original.as_str(), "0" | "1"));
    let setting = tweak(&engine, "reserved-storage");
    let first = run(&engine, "VM storage", &[(setting, TweakAction::Apply)]);
    assert_eq!(reserved(), "0");
    let second = run(&engine, "VM storage again", &[(setting, TweakAction::Apply)]);
    engine.rollback_session(second).unwrap();
    assert_eq!(reserved(), "0");
    engine.rollback_session(first).unwrap();
    assert_eq!(reserved(), original);
    finished();
}

#[test]
#[ignore = "changes the live system; Hyper-V guest only"]
fn t17_live_accessibility_and_mouse() {
    live();
    use windows::Win32::UI::Accessibility::STICKYKEYS;
    use windows::Win32::UI::WindowsAndMessaging::*;
    use windows::core::BOOL;
    fn read() -> (u32, [i32; 3], bool) {
        let mut keys = STICKYKEYS { cbSize: size_of::<STICKYKEYS>() as u32, ..Default::default() };
        let mut mouse = [0i32; 3];
        let mut snap = BOOL::default();
        // SAFETY: each output matches its SPI action and lives through the call.
        unsafe {
            SystemParametersInfoW(SPI_GETSTICKYKEYS, keys.cbSize, Some((&raw mut keys).cast()), Default::default()).unwrap();
            SystemParametersInfoW(SPI_GETMOUSE, 0, Some(mouse.as_mut_ptr().cast()), Default::default()).unwrap();
            SystemParametersInfoW(SPI_GETWINARRANGING, 0, Some((&raw mut snap).cast()), Default::default()).unwrap();
        }
        (keys.dwFlags.0 & 0xffff, mouse, snap.as_bool())
    }
    let engine = engine();
    let (keys, mouse, snap) = read();
    let session = run(&engine, "VM controls", &[
        (tweak(&engine, "sticky-keys"), TweakAction::Set(keys & 4 == 0)),
        (tweak(&engine, "mouse-acceleration"), TweakAction::Set(mouse[2] == 0)),
        (tweak(&engine, "window-snapping"), TweakAction::Set(!snap)),
    ]);
    let (changed_keys, changed_mouse, changed_snap) = read();
    println!("flags {keys} -> {changed_keys}, mouse {mouse:?} -> {changed_mouse:?}, snap {snap} -> {changed_snap}");
    assert_eq!(changed_keys, keys ^ 4);
    assert_eq!(changed_mouse[..2], mouse[..2]);
    assert_ne!(changed_mouse[2] == 0, mouse[2] == 0);
    assert_ne!(changed_snap, snap);
    engine.rollback_session(session).unwrap();
    assert_eq!(read(), (keys, mouse, snap));
    finished();
}

#[test]
#[ignore = "changes the live system; Hyper-V guest only"]
fn t18_preserve_folders_acl_and_views() {
    live();
    use windowcraft_engine::{RegPath, RegValue, security::dacl_sddl};
    let engine = engine();
    let cancel = CancelToken::new();
    for id in ["razer-block", "logi-block"] {
        let setting = tweak(&engine, id);
        let NativeOp::BlockDirectory { path } = &setting.apply[0] else { panic!("unexpected action") };
        let path = PathBuf::from(windowcraft_engine::win::expand_env(path));
        assert!(!path.exists(), "a clean guest has no {}", path.display());
        std::fs::create_dir(&path).unwrap();
        let data = path.join("check.txt");
        std::fs::write(&data, b"preserve").unwrap();
        let original = dacl_sddl(&path).unwrap();
        let report = engine.run("VM existing files", &[(setting, TweakAction::Apply)], &cancel, |_, _| {}).unwrap();
        assert_eq!(report.failed.len(), 1);
        assert_eq!(std::fs::read(&data).unwrap(), b"preserve");
        assert_eq!(dacl_sddl(&path).unwrap(), original);
        std::fs::remove_file(&data).unwrap();
        let session = run(&engine, "VM permissions", &[(setting, TweakAction::Apply)]);
        assert_ne!(dacl_sddl(&path).unwrap(), original);
        engine.rollback_session(session).unwrap();
        assert_eq!(dacl_sddl(&path).unwrap(), original);
        std::fs::remove_dir(&path).unwrap();
        let session = run(&engine, "VM new folder", &[(setting, TweakAction::Apply)]);
        engine.rollback_session(session).unwrap();
        assert!(!path.exists());
    }
    let paths = ["Bags", "BagMRU"].map(|name| RegPath::parse(&format!(
        r"HKCU\Software\Classes\Local Settings\Software\Microsoft\Windows\Shell\{name}\WindowCraftTest"
    )).unwrap());
    for path in &paths {
        assert!(engine.scope.open(path).unwrap().is_none());
        engine.scope.write(path, "Keep", &RegValue::DWord(42)).unwrap();
    }
    let session = run(&engine, "VM folder views", &[(tweak(&engine, "disable-explorer-auto-discovery"), TweakAction::Apply)]);
    engine.rollback_session(session).unwrap();
    for path in &paths {
        assert_eq!(engine.scope.read(path, "Keep").unwrap(), Some(RegValue::DWord(42)));
        engine.scope.delete_tree(path).unwrap();
    }
    finished();
}

#[test]
#[ignore = "changes the live system; Hyper-V guest only"]
fn t19_dns_both_families() {
    live();
    use windowcraft_engine::dns;
    let catalog = Catalog::load().unwrap();
    let addresses = || ps("$a = Get-NetAdapter | Where-Object { $_.MediaConnectionState -eq 1 }; \
        foreach ($n in $a) { (Get-DnsClientServerAddress -InterfaceIndex $n.ifIndex).ServerAddresses }");
    let manual = || ps(r#"$a = Get-NetAdapter | Where-Object { $_.MediaConnectionState -eq 1 }
        foreach ($n in $a) { foreach ($p in 'Tcpip','Tcpip6') {
            $k = "HKLM:\SYSTEM\CurrentControlSet\Services\$p\Parameters\Interfaces\$(([guid]$n.InterfaceGuid).ToString('B'))"
            $v = (Get-ItemProperty -LiteralPath $k -ErrorAction SilentlyContinue).NameServer
            if ($v) { $v.Trim([char]0) }
        }}"#);
    let before = addresses();
    assert!(!before.is_empty(), "WC_SKIP missing adapter with automatic DNS");
    assert!(manual().is_empty(), "WC_SKIP test needs DHCP DNS");
    println!("  DHCP before: {before:?}");
    let test = std::panic::catch_unwind(|| {
        for name in ["Cloudflare", "Google", "Google"] {
            let provider = catalog.dns_provider(name).unwrap();
            let count = dns::set_provider(provider).unwrap();
            assert!(count > 0);
            let current = addresses();
            println!("  {name}, {count} interfaces: {current:?}");
            for ip in [&provider.primary, &provider.secondary, &provider.primary6, &provider.secondary6] {
                assert!(current.lines().any(|line| line == ip), "missing server {ip}");
            }
        }
    });
    let count = dns::reset_to_dhcp().unwrap();
    assert!(count > 0);
    println!("  DHCP after: {:?}", addresses());
    assert!(manual().is_empty());
    assert_eq!(addresses(), before);
    if let Err(panic) = test {
        std::panic::resume_unwind(panic);
    }
    finished();
}
