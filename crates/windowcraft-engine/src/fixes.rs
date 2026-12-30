// Made by Nordan
//! Repair workflows.

use crate::cleaner;
use crate::dynlib::DynLib;
use crate::error::{EngineError, Result};
use crate::jobs::CancelToken;
use crate::process::{run, run_ok};
use crate::registry::{RegPath, RegistryScope};
use crate::services::{RunState, ScmBackend, ServiceBackend, start};
use crate::win::system32;
use std::path::PathBuf;
use std::time::Duration;
use windows::core::HRESULT;
use windowcraft_config::StartupType;

const SHORT: Duration = Duration::from_secs(120);
const LONG: Duration = Duration::from_secs(3 * 60 * 60);

const UPDATE_DLLS: [&str; 9] = [
    "atl.dll", "urlmon.dll", "msxml3.dll", "msxml6.dll", "wuapi.dll", "wuaueng.dll", "wups.dll", "wups2.dll",
    "qmgr.dll",
];

fn windows_dir(child: &str) -> PathBuf {
    PathBuf::from(std::env::var("SystemRoot").unwrap_or_else(|_| r"C:\Windows".to_owned())).join(child)
}

/// Folders `rename_aside` may have left. They can reach several gigabytes.
pub fn backup_folders() -> [PathBuf; 3] {
    [
        windows_dir(r"SoftwareDistribution\Download.wcbak"),
        windows_dir(r"SoftwareDistribution\DataStore.wcbak"),
        system32("catroot2.wcbak"),
    ]
}

fn rename_aside(path: &std::path::Path) -> Result<()> {
    if !path.exists() {
        return Ok(());
    }
    let backup = path.with_extension("wcbak");
    if !cleaner::plain_root(path) {
        return Err(EngineError::Invalid(format!("Unsafe update folder: {}", path.display())));
    }
    if backup.exists() {
        if cleaner::clean_dir(&backup).skipped > 0 {
            return Err(EngineError::Invalid(format!("Could not clear previous backup: {}", backup.display())));
        }
        std::fs::remove_dir(&backup).map_err(|e| EngineError::io(backup.display().to_string(), e))?;
    }
    std::fs::rename(path, &backup).map_err(|error| EngineError::io(path.display().to_string(), error))
}

/// Calls `DllRegisterServer` in-process, without spawning regsvr32. Libraries
/// missing on this build are skipped, because not all exist on every SKU.
fn register_dll(name: &str) {
    type Register = unsafe extern "system" fn() -> HRESULT;
    if let Ok(library) = DynLib::load(name) {
        // SAFETY: DllRegisterServer has this signature by COM convention.
        if let Ok(register) = unsafe { library.symbol::<Register>(c"DllRegisterServer") } {
            // SAFETY: `library` stays loaded for the call. Registration
            // failures on inbox DLLs are non-fatal for the reset.
            let _ = unsafe { register() };
        }
    }
}

/// Stops `services`, runs `body` and starts again every service it stopped,
/// also when a stop, `body` or cancellation ends the work early. A failed
/// start is added to the first error, or returned when there was none.
fn with_services_stopped<T>(
    services: &[&str],
    cancel: &CancelToken,
    stop: impl Fn(&str) -> Result<()>,
    start: impl Fn(&str) -> Result<()>,
    body: impl FnOnce() -> Result<T>,
) -> Result<T> {
    let mut stopped = Vec::new();
    let mut outcome = Ok(());
    for service in services {
        if let Err(error) = cancel.check() {
            outcome = Err(error);
            break;
        }
        // A failed stop can still leave the service stopping, so it is
        // started again too.
        stopped.push(*service);
        if let Err(error) = stop(service) {
            outcome = Err(error);
            break;
        }
    }
    let result = outcome.and_then(|()| cancel.check()).and_then(|()| body());
    let mut failed = Vec::new();
    for service in stopped.into_iter().rev() {
        if let Err(error) = start(service) {
            failed.push(format!("{service}: {error}"));
        }
    }
    if failed.is_empty() {
        return result;
    }
    let restart = format!("Starting the update services failed ({})", failed.join("; "));
    Err(match result {
        Ok(_) => EngineError::Message(format!("{restart}.")),
        Err(error) => EngineError::Message(format!("{error}. {restart}.")),
    })
}

/// Only the catroot2 rename needs CryptSvc and its dependent AppIDSvc stopped.
/// Inspect the whole list before stopping anything we might not be able to restart.
fn update_plan(
    aggressive: bool,
    query: impl Fn(&str) -> Result<(RunState, StartupType)>,
) -> Result<(Vec<&'static str>, bool)> {
    let services: &[&str] = if aggressive { &["BITS", "wuauserv", "appidsvc", "cryptsvc"] } else { &["BITS", "wuauserv"] };
    let mut running = Vec::new();
    let mut scan = true;
    for &name in services {
        let (state, startup) = query(name)?;
        if name == "wuauserv" && startup == StartupType::Disabled {
            scan = false;
        }
        match state {
            RunState::Stopped => {}
            RunState::Running if startup != StartupType::Disabled => running.push(name),
            _ => return Err(EngineError::Message(format!("Cannot safely restart {name} ({state:?}, {startup:?})."))),
        }
    }
    Ok((running, scan))
}

pub fn reset_windows_update(aggressive: bool, cancel: &CancelToken, mut log: impl FnMut(&str)) -> Result<()> {
    cancel.check()?;
    let backend = ScmBackend;
    let (running, scan) = update_plan(aggressive, |name| {
        let info = backend.query(name)?.ok_or_else(|| EngineError::NotFound(format!("service {name}")))?;
        Ok((info.state, info.startup))
    })?;
    log("Stopping update services");
    with_services_stopped(&running, cancel, |name| backend.stop(name), start, || {
        reset_with_services_stopped(aggressive, cancel, &mut log)
    })?;

    cancel.check()?;
    if scan {
        log("Requesting an update scan");
        run_ok(&system32("usoclient.exe"), &["StartScan"], cancel, SHORT)?;
    }
    Ok(())
}

fn reset_with_services_stopped(aggressive: bool, cancel: &CancelToken, log: &mut dyn FnMut(&str)) -> Result<()> {
    log("Removing BITS job queue");
    let downloader = PathBuf::from(std::env::var("ProgramData").unwrap_or_else(|_| r"C:\ProgramData".to_owned()))
        .join(r"Microsoft\Network\Downloader");
    if let Ok(entries) = std::fs::read_dir(&downloader) {
        for entry in entries.flatten() {
            let name = entry.file_name().to_string_lossy().to_lowercase();
            if name.starts_with("qmgr") && name.ends_with(".dat") {
                // Files recreated by a racing service are harmless.
                let _ = std::fs::remove_file(entry.path());
            }
        }
    }

    log("Renaming SoftwareDistribution download cache");
    rename_aside(&windows_dir(r"SoftwareDistribution\Download"))?;
    if aggressive {
        log("Renaming DataStore and Catroot2");
        rename_aside(&windows_dir(r"SoftwareDistribution\DataStore"))?;
        rename_aside(&system32("catroot2"))?;
    }

    log("Clearing WSUS client identity");
    let path = RegPath::parse(r"HKLM\SOFTWARE\Microsoft\Windows\CurrentVersion\WindowsUpdate")?;
    for name in ["AccountDomainSid", "PingID", "SusClientId", "SusClientIDValidation"] {
        RegistryScope::System.write_opt(&path, name, None)?;
    }

    log("Re-registering update components");
    for name in UPDATE_DLLS {
        cancel.check()?;
        register_dll(name);
    }

    log("Resetting WinSock");
    run_ok(&system32("netsh.exe"), &["winsock", "reset"], cancel, SHORT)?;

    log("Starting update services");
    Ok(())
}

pub fn reset_network(cancel: &CancelToken) -> Result<()> {
    let netsh = system32("netsh.exe");
    reset_network_with(cancel, |args| run_ok(&netsh, args, cancel, SHORT).map(drop))
}

fn reset_network_with(cancel: &CancelToken, mut run: impl FnMut(&[&str]) -> Result<()>) -> Result<()> {
    let mut first_error = None;
    for args in [&["winsock", "reset"][..], &["int", "ipv4", "reset"], &["int", "ipv6", "reset"]] {
        cancel.check()?;
        match run(args) {
            Ok(()) => {}
            Err(EngineError::Cancelled) => return Err(EngineError::Cancelled),
            Err(error) => {
                first_error.get_or_insert(error);
            }
        }
    }
    first_error.map_or(Ok(()), Err)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ScanOutcome {
    Clean,
    Completed,
    Repaired,
    RestartRequired,
    NeedsAttention,
}

#[derive(Clone, Copy)]
enum ScanTool {
    Chkdsk,
    Dism,
    Sfc,
}

impl ScanTool {
    fn outcome(self, code: i32) -> ScanOutcome {
        match (self, code) {
            (Self::Chkdsk, 0) => ScanOutcome::Clean,
            (Self::Chkdsk, 1) => ScanOutcome::Repaired,
            // CHKDSK can perform cleanup or skip it without /f.
            (Self::Chkdsk, 2) | (Self::Dism | Self::Sfc, 0) => ScanOutcome::Completed,
            (Self::Dism, 3010) => ScanOutcome::RestartRequired,
            // SFC reports repair details in its output and the CBS log.
            _ => ScanOutcome::NeedsAttention,
        }
    }

    fn result(self, label: &str, code: i32) -> (String, ScanOutcome) {
        (format!("{label} [{code}]"), self.outcome(code))
    }
}

/// Check the disk, repair the component store and then verify system files.
pub fn system_scan(cancel: &CancelToken, mut progress: impl FnMut(f32, &str)) -> Result<Vec<(String, ScanOutcome)>> {
    if !crate::sysinfo::is_elevated() {
        return Err(EngineError::NeedsElevation("the system corruption scan".to_owned()));
    }
    let drive = std::env::var("SystemDrive").unwrap_or_else(|_| "C:".to_owned());
    let disk_args = [drive.as_str(), "/scan", "/perf"];
    let stages = [
        (ScanTool::Chkdsk, "chkdsk /scan /perf", system32("chkdsk.exe"), disk_args.as_slice()),
        (
            ScanTool::Dism,
            "dism /online /cleanup-image /restorehealth",
            system32("Dism.exe"),
            &["/online", "/cleanup-image", "/restorehealth"][..],
        ),
        (ScanTool::Sfc, "sfc /scannow", system32("sfc.exe"), &["/scannow"][..]),
    ];
    let mut results = Vec::with_capacity(stages.len());
    for (index, (tool, label, program, arguments)) in stages.iter().enumerate() {
        cancel.check()?;
        let base = index as f32 / stages.len() as f32;
        progress(base, label);
        let output = run(program, arguments, cancel, LONG, |line| {
            let percent = line.split('%').next().and_then(|t| t.rsplit([' ', '[']).next()?.parse::<f32>().ok());
            let local = percent.map_or(0.0, |value| value / 100.0);
            progress(base + local / stages.len() as f32, line);
        })?;
        results.push(tool.result(label, output.code));
    }
    Ok(results)
}

impl ScanOutcome {
    pub fn label(self) -> &'static str {
        match self {
            Self::Clean => "clean",
            Self::Completed => "completed",
            Self::Repaired => "repaired",
            Self::RestartRequired => "restart required",
            Self::NeedsAttention => "needs attention",
        }
    }
}

/// One line per stage, for the user.
pub fn scan_summary(results: &[(String, ScanOutcome)]) -> String {
    results.iter().map(|(stage, outcome)| format!("{stage}: {}", outcome.label())).collect::<Vec<_>>().join("\n")
}

/// Turns a stage that could not finish cleanly into an error.
pub fn require_clean(results: &[(String, ScanOutcome)]) -> Result<()> {
    if results.iter().any(|(_, outcome)| *outcome == ScanOutcome::NeedsAttention) {
        return Err(EngineError::Message(scan_summary(results)));
    }
    Ok(())
}

/// Re-registers App Installer, which provides `winget.exe`.
pub fn repair_winget() -> Result<()> {
    crate::appx::register_family("Microsoft.DesktopAppInstaller_8wekyb3d8bbwe")
}

pub fn configure_ntp(cancel: &CancelToken) -> Result<()> {
    let time = system32("w32tm.exe");
    sync_clock(cancel, start, |args| run_ok(&time, args, cancel, SHORT).map(drop))
}

fn sync_clock(
    cancel: &CancelToken,
    start_service: impl FnOnce(&str) -> Result<()>,
    mut w32tm: impl FnMut(&[&str]) -> Result<()>,
) -> Result<()> {
    cancel.check()?;
    start_service("w32time")?;
    cancel.check()?;
    w32tm(&["/config", "/manualpeerlist:pool.ntp.org,0x8", "/syncfromflags:manual", "/reliable:no", "/update"])?;
    cancel.check()?;
    w32tm(&["/resync", "/rediscover"])
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::RefCell;

    const NAMES: [&str; 3] = ["a", "b", "c"];

    fn recorded(log: &RefCell<Vec<String>>, prefix: &str, name: &str) -> Result<()> {
        log.borrow_mut().push(format!("{prefix} {name}"));
        Ok(())
    }

    #[test]
    fn time_sync_propagates_service_and_configuration_failures() {
        let cancel = CancelToken::new();
        let result = sync_clock(&cancel, |_| Err(EngineError::Message("disabled".into())), |_| panic!("service failed"));
        assert!(matches!(result, Err(EngineError::Message(reason)) if reason == "disabled"));
        let result = sync_clock(&cancel, |_| Ok(()), |args| {
            assert_eq!(args[0], "/config");
            Err(EngineError::Message("config".into()))
        });
        assert!(matches!(result, Err(EngineError::Message(reason)) if reason == "config"));
    }

    #[test]
    fn time_sync_rediscovers_the_peer_unless_cancelled() {
        for stop in [false, true] {
            let cancel = CancelToken::new();
            let mut calls = Vec::new();
            let result = sync_clock(&cancel, |name| {
                assert_eq!(name, "w32time");
                Ok(())
            }, |args| {
                calls.push(args.join(" "));
                if stop {
                    cancel.cancel();
                }
                Ok(())
            });
            assert_eq!(calls[0], "/config /manualpeerlist:pool.ntp.org,0x8 /syncfromflags:manual /reliable:no /update");
            if stop {
                assert!(matches!(result, Err(EngineError::Cancelled)));
                assert_eq!(calls.len(), 1);
            } else {
                result.unwrap();
                assert_eq!(&calls[1..], ["/resync /rediscover"]);
            }
        }
    }

    #[test]
    fn update_reset_preserves_stopped_services_and_only_touches_cryptsvc_for_catroot2() {
        let active = |_: &str| Ok((RunState::Running, StartupType::Manual));
        assert_eq!(update_plan(false, active).unwrap(), (vec!["BITS", "wuauserv"], true));
        let plan = update_plan(true, |name| match name {
            "BITS" => Ok((RunState::Stopped, StartupType::Manual)),
            "wuauserv" => Ok((RunState::Stopped, StartupType::Disabled)),
            _ => active(name),
        }).unwrap();
        assert_eq!(plan, (vec!["appidsvc", "cryptsvc"], false));
        assert!(update_plan(false, |_| Ok((RunState::Running, StartupType::Disabled))).is_err());
        assert!(update_plan(false, |_| Ok((RunState::Pending, StartupType::Manual))).is_err());
    }

    #[test]
    fn services_come_back_after_success() {
        let log = RefCell::new(Vec::new());
        let result = with_services_stopped(
            &NAMES,
            &CancelToken::new(),
            |name| recorded(&log, "stop", name),
            |name| recorded(&log, "start", name),
            || Ok(5),
        );
        assert_eq!(result.unwrap(), 5);
        assert_eq!(log.into_inner(), ["stop a", "stop b", "stop c", "start c", "start b", "start a"]);
    }

    #[test]
    fn services_come_back_when_the_work_fails() {
        let started = RefCell::new(Vec::new());
        let result: Result<()> = with_services_stopped(
            &NAMES,
            &CancelToken::new(),
            |_| Ok(()),
            |name| recorded(&started, "start", name),
            || Err(EngineError::Invalid("rename".into())),
        );
        assert!(matches!(result, Err(EngineError::Invalid(_))));
        assert_eq!(started.into_inner(), ["start c", "start b", "start a"]);
    }

    #[test]
    fn cancelling_while_stopping_starts_what_was_stopped() {
        let cancel = CancelToken::new();
        let started = RefCell::new(Vec::new());
        let ran = RefCell::new(false);
        let result: Result<()> = with_services_stopped(
            &NAMES,
            &cancel,
            |name| {
                if name == "b" {
                    cancel.cancel();
                }
                Ok(())
            },
            |name| recorded(&started, "start", name),
            || {
                *ran.borrow_mut() = true;
                Ok(())
            },
        );
        assert!(matches!(result, Err(EngineError::Cancelled)));
        assert!(!ran.into_inner());
        assert_eq!(started.into_inner(), ["start b", "start a"]);
    }

    #[test]
    fn a_failed_start_is_added_to_the_first_error() {
        let result: Result<()> = with_services_stopped(
            &NAMES,
            &CancelToken::new(),
            |_| Ok(()),
            |name| if name == "b" { Err(EngineError::NotFound("b".into())) } else { Ok(()) },
            || Err(EngineError::Invalid("rename".into())),
        );
        let text = result.unwrap_err().to_string();
        assert!(text.contains("rename") && text.contains("b: not found"), "{text}");
    }

    #[test]
    fn network_reset_tries_both_protocols_and_keeps_the_first_failure() {
        let mut calls = Vec::new();
        let result = reset_network_with(&CancelToken::new(), |args| {
            calls.push(args.join(" "));
            if args[0] == "int" {
                return Err(EngineError::Message(args[1].to_owned()));
            }
            Ok(())
        });
        assert_eq!(calls, ["winsock reset", "int ipv4 reset", "int ipv6 reset"]);
        assert!(matches!(result, Err(EngineError::Message(message)) if message == "ipv4"));
        let cancel = CancelToken::new();
        let result = reset_network_with(&cancel, |args| {
            assert_eq!(args, ["winsock", "reset"]);
            cancel.cancel();
            Ok(())
        });
        assert!(matches!(result, Err(EngineError::Cancelled)));
    }

    #[test]
    fn scan_exit_codes_are_specific_to_the_command() {
        assert_eq!(ScanTool::Chkdsk.outcome(0), ScanOutcome::Clean);
        assert_eq!(ScanTool::Chkdsk.outcome(1), ScanOutcome::Repaired);
        assert_eq!(ScanTool::Chkdsk.outcome(2), ScanOutcome::Completed);
        assert_eq!(ScanTool::Chkdsk.outcome(3), ScanOutcome::NeedsAttention);
        assert_eq!(ScanTool::Chkdsk.outcome(3010), ScanOutcome::NeedsAttention);
        assert_eq!(ScanTool::Dism.outcome(3010), ScanOutcome::RestartRequired);
        for tool in [ScanTool::Dism, ScanTool::Sfc] {
            assert_eq!(tool.outcome(0), ScanOutcome::Completed);
            for code in [1, 2, 87, -1] {
                assert_eq!(tool.outcome(code), ScanOutcome::NeedsAttention);
            }
        }
    }

    #[test]
    fn a_failed_stage_is_reported_instead_of_swallowed() {
        let results = [ScanTool::Sfc.result("sfc", 0), ScanTool::Dism.result("dism", 2)];
        let error = require_clean(&results).unwrap_err().to_string();
        assert!(error.contains("dism [2]: needs attention") && error.contains("sfc [0]: completed"), "{error}");
        assert!(require_clean(&results[..1]).is_ok());
    }

    #[test]
    fn scan_outcome_labels_and_summary_format_each_stage() {
        let stages = [
            ScanTool::Chkdsk.result("chkdsk", 1),
            ScanTool::Dism.result("dism", 3010),
            ScanTool::Sfc.result("sfc", 0),
        ];
        assert_eq!(
            scan_summary(&stages),
            "chkdsk [1]: repaired\ndism [3010]: restart required\nsfc [0]: completed"
        );
        assert!(require_clean(&stages).is_ok());
        assert_eq!(scan_summary(&[]), "");
        assert!(require_clean(&[]).is_ok());
    }

    #[test]
    fn backup_folders_match_what_rename_aside_creates() {
        let renamed = windows_dir(r"SoftwareDistribution\Download").with_extension("wcbak");
        assert!(backup_folders().contains(&renamed));
        assert!(backup_folders().contains(&system32("catroot2").with_extension("wcbak")));
    }

    #[test]
    fn windows_dir_joins_child_under_system_root() {
        let path = windows_dir(r"SoftwareDistribution\Download");
        assert!(path.is_absolute());
        assert!(path.ends_with(r"SoftwareDistribution\Download"));
    }

    #[test]
    fn rename_aside_ignores_missing_target_and_replaces_existing_wcbak_directory() {
        let temp = tempfile::tempdir().unwrap();
        let target = temp.path().join("Download");
        let backup = temp.path().join("Download.wcbak");

        rename_aside(&target).unwrap();
        assert!(!backup.exists());

        std::fs::create_dir(&target).unwrap();
        std::fs::write(target.join("first.cab"), b"old").unwrap();
        rename_aside(&target).unwrap();
        assert!(!target.exists());
        assert_eq!(std::fs::read(backup.join("first.cab")).unwrap(), b"old");

        std::fs::create_dir(&target).unwrap();
        std::fs::write(target.join("second.cab"), b"new").unwrap();
        rename_aside(&target).unwrap();
        assert!(!target.exists());
        assert!(!backup.join("first.cab").exists());
        assert_eq!(std::fs::read(backup.join("second.cab")).unwrap(), b"new");
    }

    #[test]
    fn register_dll_tolerates_missing_and_non_com_libraries() {
        register_dll("windowcraft_nonexistent_12345.dll");
        register_dll("kernel32.dll");
    }
}
