// Made by Nordan
//! Maps catalog operations onto the native adapters.

use crate::atomicfs::{atomic_write, hosts_with, hosts_without, sanitize_blocklist};
use crate::dism::{DismSession, enable_online_feature};
use crate::download::{block_on, download, fetch_text_pinned};
use crate::error::{EngineError, Result};
use crate::executor::NativeRunner;
use crate::jobs::CancelToken;
use crate::process::{run, run_ok};
use crate::registry::{RegPath, RegistryScope};
use crate::security::{AclGuard, SID_ADMINISTRATORS, SID_EVERYONE, add_deny, delete_mask, rights_mask};
use crate::win::{expand_env, system32};
use crate::{appx, dns, fixes, packages, power, shell, sysinfo, tasks, wmi};
use std::path::{Path, PathBuf};
use std::time::Duration;
use windowcraft_config::{AclRights, App, NativeOp};

pub(crate) mod state;

const SHORT: Duration = Duration::from_secs(120);
const LONG: Duration = Duration::from_secs(60 * 60);
/// WindowCraft's own PowerShell 7 profile, built into the executable.
const PROFILE: &str = include_str!("../assets/powershell-profile.ps1");
/// First line of that profile, which tells it apart from the user's own.
const PROFILE_MARKER: &str = "# WindowCraft PowerShell profile";

/// Runs against the live system.
#[derive(Debug, Default, Clone, Copy)]
pub struct SystemRunner;

fn hosts_path() -> PathBuf {
    system32(r"drivers\etc\hosts")
}

pub(crate) fn validate_folder(path: &Path) -> Result<()> {
    let io = |error| EngineError::io(path.display().to_string(), error);
    if !crate::cleaner::plain_root(path) || std::fs::read_dir(path).map_err(io)?.next().is_some() {
        return Err(EngineError::Invalid(format!("Refusing to change a non-empty or redirected folder: {}", path.display())));
    }
    Ok(())
}

fn block_directory(path: &Path) -> Result<()> {
    let existed = path.try_exists().map_err(|e| EngineError::io(path.display().to_string(), e))?;
    if existed {
        validate_folder(path)?;
    } else {
        std::fs::create_dir_all(path).map_err(|e| EngineError::io(path.display().to_string(), e))?;
    }
    let result = add_deny(path, SID_EVERYONE, rights_mask(AclRights::Write));
    if result.is_err() && !existed {
        let _ = remove_empty_directory(path);
    }
    result
}

pub(crate) fn remove_empty_directory(path: &Path) -> Result<()> {
    use std::io::ErrorKind;
    match std::fs::remove_dir(path) {
        Ok(()) => Ok(()),
        Err(e) if matches!(e.kind(), ErrorKind::NotFound | ErrorKind::DirectoryNotEmpty) => Ok(()),
        Err(e) => Err(EngineError::io(path.display().to_string(), e)),
    }
}

fn find_edge_setup(application: &Path) -> Option<PathBuf> {
    let mut candidates: Vec<PathBuf> = std::fs::read_dir(application)
        .ok()?
        .flatten()
        .map(|entry| entry.path().join(r"Installer\setup.exe"))
        .filter(|path| path.exists())
        .collect();
    candidates.sort_by_key(|path| {
        path.ancestors().nth(2).and_then(Path::file_name).unwrap_or_default()
            .to_string_lossy().split('.').filter_map(|s| s.parse::<u32>().ok()).collect::<Vec<_>>()
    });
    candidates.pop()
}

pub(crate) fn edge_uninstaller_available() -> Result<bool> {
    let path = PathBuf::from(expand_env(r"%ProgramFiles(x86)%\Microsoft\Edge\Application"));
    if !path.join("msedge.exe").is_file() || find_edge_setup(&path).is_none() {
        return Ok(false);
    }
    for branch in [r"SOFTWARE\WOW6432Node", "SOFTWARE"] {
        let key = RegPath::parse(&format!(r"HKLM\{branch}\Microsoft\Windows\CurrentVersion\Uninstall\Microsoft Edge"))?;
        if RegistryScope::System.open(&key)?.is_some() {
            return Ok(!matches!(RegistryScope::System.read(&key, "NoRemove")?, Some(crate::RegValue::DWord(1)))
                && RegistryScope::System.read(&key, "UninstallString")?.is_some());
        }
    }
    Ok(false)
}

fn remove_edge(cancel: &CancelToken) -> Result<()> {
    if !edge_uninstaller_available()? {
        return Err(EngineError::Unsupported("Windows does not offer Edge removal on this device".into()));
    }
    let root = std::env::var_os("ProgramFiles(x86)").ok_or_else(|| EngineError::NotFound("ProgramFiles(x86)".into()))?;
    let application = PathBuf::from(root).join(r"Microsoft\Edge\Application");
    let browser = application.join("msedge.exe");
    let installed = || browser.try_exists().map_err(|e| EngineError::io(browser.display().to_string(), e));
    if !installed()? {
        return Ok(());
    }
    let setup = find_edge_setup(&application).ok_or_else(|| EngineError::NotFound("Microsoft Edge uninstaller".into()))?;
    let runtime = PathBuf::from(expand_env(r"%ProgramFiles(x86)%\Microsoft\EdgeWebView\Application"));
    let had_runtime = runtime.is_dir();
    let output = run(&setup, &["--uninstall", "--system-level"], cancel, LONG, |_| {})?;
    if had_runtime && !runtime.is_dir() {
        return Err(EngineError::Message("WebView2 is no longer present after Edge setup".into()));
    }
    if installed()? || output.code != 0 {
        return Err(EngineError::Message(format!(
            "Edge removal was not confirmed. Setup returned code {}. Check Installed apps in Windows Settings.",
            output.code
        )));
    }
    Ok(())
}

pub(crate) fn onedrive_setup() -> Option<PathBuf> {
    let root = PathBuf::from(std::env::var_os("SystemRoot")?);
    [root.join(r"System32\OneDriveSetup.exe"), root.join(r"SysWOW64\OneDriveSetup.exe")]
        .into_iter()
        .find(|path| path.exists())
}

/// Uninstalls OneDrive with the user's files shielded by a temporary DENY.
/// The guard restores the original ACL on success, failure, timeout or panic.
fn remove_onedrive(cancel: &CancelToken) -> Result<()> {
    let setup = onedrive_setup().ok_or_else(|| EngineError::NotFound("OneDrive uninstaller".into()))?;
    let folder = std::env::var_os("OneDrive").map(PathBuf::from).filter(|path| path.is_dir());
    let guard = folder.as_deref().map(|path| AclGuard::deny(path, SID_ADMINISTRATORS, delete_mask())).transpose()?;
    run_ok(&setup, &["/uninstall"], cancel, Duration::from_secs(15 * 60))?;
    if let Some(guard) = guard {
        guard.restore()?;
    }
    Ok(())
}

fn profile_backup(target: &Path) -> PathBuf {
    target.with_file_name(format!(
        "{}.bak",
        target.file_name().map_or_else(String::new, |name| name.to_string_lossy().into_owned())
    ))
}

fn read_profile(target: &Path) -> Result<Option<Vec<u8>>> {
    match std::fs::read(target) {
        Ok(bytes) => Ok(Some(bytes)),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(error) => Err(EngineError::io(target.display().to_string(), error)),
    }
}

fn install_profile_at(target: &Path) -> Result<()> {
    if let Some(parent) = target.parent() {
        std::fs::create_dir_all(parent).map_err(|e| EngineError::io(parent.display().to_string(), e))?;
    }
    let previous = read_profile(target)?;
    if previous.as_deref() == Some(PROFILE.as_bytes()) {
        return Ok(());
    }
    let backup = profile_backup(target);
    if previous.as_ref().is_some_and(|bytes| bytes.starts_with(PROFILE_MARKER.as_bytes()))
        || backup.try_exists().map_err(|e| EngineError::io(backup.display().to_string(), e))?
    {
        return Err(EngineError::Invalid("Keep the edited profile and its backup before installing again".into()));
    }
    if let Some(previous) = &previous {
        crate::atomicfs::write_new(&backup, previous)?;
    }
    crate::atomicfs::replace(target, PROFILE.as_bytes())
}

fn install_profile() -> Result<()> {
    install_profile_at(&powershell_profile_path()?)
}

fn uninstall_profile() -> Result<()> {
    uninstall_profile_at(&powershell_profile_path()?)
}

fn uninstall_profile_at(target: &Path) -> Result<()> {
    let Some(current) = read_profile(target)? else { return Ok(()) };
    if current != PROFILE.as_bytes() {
        return Err(EngineError::Invalid("The PowerShell profile changed. Its contents and backup were kept.".into()));
    }
    let backup = profile_backup(target);
    if let Some(original) = read_profile(&backup)? {
        crate::atomicfs::replace(target, &original)?;
        std::fs::remove_file(&backup).map_err(|e| EngineError::io(backup.display().to_string(), e))
    } else {
        std::fs::remove_file(target).map_err(|e| EngineError::io(target.display().to_string(), e))
    }
}

fn powershell_profile_path() -> Result<PathBuf> {
    use windows::Win32::UI::Shell::{FOLDERID_Documents, KF_FLAG_DEFAULT, SHGetKnownFolderPath};
    // SAFETY: The GUID is a static and no token is passed. The returned string
    // is CoTaskMem-allocated and freed below.
    let path = unsafe { SHGetKnownFolderPath(&FOLDERID_Documents, KF_FLAG_DEFAULT, None) }
        .map_err(|error| EngineError::windows("SHGetKnownFolderPath", "Documents", &error))?;
    // SAFETY: On success `path` is a valid null-terminated string.
    let text = unsafe { path.to_string() }.unwrap_or_default();
    // SAFETY: Frees the allocation made by SHGetKnownFolderPath, exactly once.
    unsafe { windows::Win32::System::Com::CoTaskMemFree(Some(path.0.cast())) };
    if text.is_empty() {
        return Err(EngineError::NotFound("Documents folder".to_owned()));
    }
    Ok(PathBuf::from(text).join(r"PowerShell\Microsoft.PowerShell_profile.ps1"))
}

fn expected_publisher(file: &str, publisher: Option<&str>) -> bool {
    matches!((file, publisher),
        ("OOSU10.exe", Some("O&O Software GmbH")) | ("Autologon.exe", Some("Microsoft Corporation")))
}

fn winget_install(id: &str, cancel: &CancelToken) -> Result<()> {
    let app = App {
        id: id.to_owned(),
        name: id.to_owned(),
        category: String::new(),
        description: String::new(),
        link: String::new(),
        foss: false,
        winget: Some(id.to_owned()),
        choco: None,
    };
    packages::install(packages::PackageManager::Winget, &app, cancel, &mut |_| {})
}

impl NativeRunner for SystemRunner {
    fn clean_temp(&self, cancel: &CancelToken) -> Result<crate::cleaner::CleanResult> {
        cancel.check()?;
        Ok(crate::cleaner::clean_temporary_files())
    }

    fn remove_appx(&self, pattern: &str, cancel: &CancelToken) -> Result<appx::RemovalReport> {
        appx::remove_checked(pattern, cancel)
    }

    fn remaining_appx(&self, patterns: &[&str]) -> Result<Option<String>> {
        appx::still_installed(patterns)
    }

    fn run(&self, op: &NativeOp, cancel: &CancelToken) -> Result<()> {
        cancel.check()?;
        match op {
            NativeOp::RestartExplorer => shell::restart_explorer(),
            NativeOp::RefreshShell => {
                shell::refresh_theme();
                Ok(())
            }
            NativeOp::BroadcastEnvironment => {
                shell::broadcast_environment();
                Ok(())
            }
            NativeOp::KillProcesses { pattern } => shell::kill_matching(pattern).map(drop),
            NativeOp::RemoveAppx { pattern } => appx::remove(pattern, cancel).map(drop),
            NativeOp::MarkAppxEndOfLife { pattern } => appx::mark_end_of_life(pattern),
            NativeOp::Hibernate { enabled } => state::set_hibernation(*enabled, cancel),
            // A target that does not exist has nothing to protect.
            NativeOp::AclDeny { path, sid, rights } => {
                match add_deny(Path::new(&expand_env(path)), sid, rights_mask(*rights)) {
                    Err(error) if error.is_not_found() => Ok(()),
                    other => other,
                }
            }
            NativeOp::AclClearDeny { .. } | NativeOp::UnblockDirectory { .. } => {
                Err(EngineError::Unsupported("Changing permissions requires a saved ACL".into()))
            }
            NativeOp::BlockDirectory { path } => block_directory(Path::new(&expand_env(path))),
            NativeOp::TempCleanup => self.clean_temp(cancel).map(drop),
            NativeOp::DiskCleanup => {
                let drive = std::env::var("SystemDrive").unwrap_or_else(|_| "C:".to_owned());
                crate::process::disk_cleanup(&drive, cancel, LONG).map(drop)
            }
            NativeOp::ResetComponentBase => {
                let arguments = ["/online", "/Cleanup-Image", "/StartComponentCleanup", "/ResetBase"];
                run_ok(&system32("Dism.exe"), &arguments, cancel, LONG).map(drop)
            }
            NativeOp::RestorePoint => power::create_restore_point(),
            NativeOp::BitlockerDecrypt => wmi::decrypt_system_volume(),
            NativeOp::RemoveEdge => remove_edge(cancel),
            NativeOp::RemoveOnedrive => remove_onedrive(cancel),
            NativeOp::WingetInstall { id } => winget_install(id, cancel),
            NativeOp::ReservedStorage { enabled } => state::set_reserved_storage(*enabled),
            NativeOp::HostsBlock { section, url, sha256 } => {
                let list = sanitize_blocklist(&block_on(fetch_text_pinned(url, sha256))??);
                if list.is_empty() {
                    return Err(EngineError::Invalid(format!("block list at {url} held no valid entries")));
                }
                let path = hosts_path();
                let current = std::fs::read_to_string(&path).map_err(|e| EngineError::io(path.display().to_string(), e))?;
                atomic_write(&path, hosts_with(&current, section, &list).as_bytes())?;
                dns::flush_cache();
                Ok(())
            }
            NativeOp::HostsUnblock { section } => {
                let path = hosts_path();
                let current = std::fs::read_to_string(&path).map_err(|e| EngineError::io(path.display().to_string(), e))?;
                atomic_write(&path, hosts_without(&current, section).as_bytes())?;
                dns::flush_cache();
                Ok(())
            }
            NativeOp::RegDeleteTree { path } => RegistryScope::System.delete_tree(&RegPath::parse(path)?),
            NativeOp::Teredo { enabled } => state::set_teredo(if *enabled { 0 } else { 4 }, cancel),
            NativeOp::Ipv6Binding { enabled } => wmi::set_ipv6_binding(*enabled),
            NativeOp::DownloadAndRun { url, file, args } => {
                let destination = crate::win::local_app_dir().join(file);
                block_on(download(url, &destination, None, cancel, |_, _| {}))??;
                use std::os::windows::fs::OpenOptionsExt;
                let _lock = std::fs::OpenOptions::new().read(true).share_mode(1).open(&destination)
                    .map_err(|e| EngineError::io(destination.display().to_string(), e))?;
                let trust = crate::authenticode::verify_file(&destination);
                if !trust.trusted || !expected_publisher(file, trust.publisher.as_deref()) {
                    return Err(EngineError::Invalid(format!("{file} failed publisher verification")));
                }
                shell::launch(&destination.display().to_string(), args.as_deref())
            }
            NativeOp::UltimatePerformance { enabled } => {
                if *enabled { power::enable_ultimate_performance() } else { power::remove_ultimate_performance() }
            }
            NativeOp::DisableFeature { name } => match DismSession::online()?.disable_feature(name) {
                Err(error) if error.is_not_found() => Ok(()),
                other => other,
            },
            NativeOp::RequireKbAbsent { kb } => {
                if sysinfo::kb_installed(kb)? {
                    Err(EngineError::Unsupported(format!("{kb} is installed, which removes this option")))
                } else {
                    Ok(())
                }
            }
            NativeOp::BootMenuPolicy { legacy } => {
                let policy = if *legacy { "legacy" } else { "standard" };
                let arguments = ["/set", "bootmenupolicy", policy];
                run_ok(&system32("bcdedit.exe"), &arguments, cancel, SHORT).map(drop)
            }
            NativeOp::NfsConfigure => {
                let admin = system32("nfsadmin.exe");
                run(&admin, &["client", "stop"], cancel, SHORT, |_| {})?;
                run(&admin, &["client", "start"], cancel, SHORT, |_| {})?;
                let arguments = ["client", "localhost", "config", "fileaccess=755", "SecFlavors=+sys", "-krb5", "-krb5i"];
                run_ok(&admin, &arguments, cancel, SHORT).map(drop)
            }
            NativeOp::CreateRegistryBackupTask => tasks::register_daily(
                tasks::REGISTRY_BACKUP_TASK,
                "Create System Registry Backups",
                "schtasks",
                r#"/run /i /tn "\Microsoft\Windows\Registry\RegIdleBackup""#,
                "2024-01-01T00:30:00",
            ),
            NativeOp::FixWindowsUpdate { aggressive } => fixes::reset_windows_update(*aggressive, cancel, |_| {}),
            NativeOp::FixNetwork => fixes::reset_network(cancel),
            NativeOp::FixSystemScan => {
                let results = fixes::system_scan(cancel, |_, _| {})?;
                fixes::require_clean(&results)
            }
            NativeOp::FixWinget => fixes::repair_winget(),
            NativeOp::FixNtp => fixes::configure_ntp(cancel),
            NativeOp::PowershellProfile { install } => {
                if *install { install_profile() } else { uninstall_profile() }
            }
            NativeOp::SshServer => crate::ssh::install_server(),
            NativeOp::RemoveSshFirewallRule => crate::ssh::remove_firewall_rule(),
            NativeOp::RemoveRegistryBackupTask => {
                tasks::delete(&format!(r"\{}", tasks::REGISTRY_BACKUP_TASK)).map(drop)
            }
            NativeOp::Launch { target } => shell::launch(target, None),
        }
    }

    fn enable_feature(&self, name: &str, _cancel: &CancelToken) -> Result<()> {
        enable_online_feature(name)
    }

    fn disable_feature(&self, name: &str, _cancel: &CancelToken) -> Result<()> {
        // A feature that no longer exists is as good as off.
        match crate::dism::disable_online_feature(name) {
            Err(error) if error.is_not_found() => Ok(()),
            other => other,
        }
    }

    fn feature_enabled(&self, name: &str) -> Result<bool> {
        crate::dism::online_feature_enabled(name)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn downloads_require_their_own_publisher() {
        assert!(expected_publisher("OOSU10.exe", Some("O&O Software GmbH")));
        assert!(!expected_publisher("OOSU10.exe", Some("Microsoft Corporation")));
        assert!(!expected_publisher("Autologon.exe", None));
    }

    #[test]
    fn a_nonempty_folder_is_never_cleared_to_block_an_installer() {
        let root = tempfile::tempdir().unwrap();
        let data = root.path().join("keep.txt");
        std::fs::write(&data, b"saved").unwrap();
        assert!(block_directory(root.path()).is_err());
        assert_eq!(std::fs::read(data).unwrap(), b"saved");
    }

    #[test]
    fn directory_cleanup_keeps_new_files() {
        let root = tempfile::tempdir().unwrap();
        let directory = root.path().join("blocked");
        std::fs::create_dir(&directory).unwrap();
        let file = directory.join("user.txt");
        std::fs::write(&file, b"keep").unwrap();
        remove_empty_directory(&directory).unwrap();
        assert_eq!(std::fs::read(&file).unwrap(), b"keep");
        std::fs::remove_file(file).unwrap();
        remove_empty_directory(&directory).unwrap();
        remove_empty_directory(&directory).unwrap();
        assert!(!directory.exists());
    }

    #[test]
    fn the_profile_starts_with_its_marker_and_downloads_nothing() {
        assert!(PROFILE.starts_with(PROFILE_MARKER));
        for word in ["Invoke-WebRequest", "Invoke-RestMethod", "irm ", "iwr ", "DownloadString", "http"] {
            assert!(!PROFILE.contains(word), "the profile must not reach the network: {word}");
        }
    }

    #[test]
    fn installing_backs_up_the_users_profile_once_and_removing_restores_it() {
        let dir = tempfile::tempdir().unwrap();
        let target = dir.path().join(r"PowerShell\Microsoft.PowerShell_profile.ps1");
        std::fs::create_dir_all(target.parent().unwrap()).unwrap();
        std::fs::write(&target, "# mine\n").unwrap();

        install_profile_at(&target).unwrap();
        install_profile_at(&target).unwrap();
        assert!(std::fs::read_to_string(&target).unwrap().starts_with(PROFILE_MARKER));
        assert_eq!(std::fs::read_to_string(profile_backup(&target)).unwrap(), "# mine\n");

        uninstall_profile_at(&target).unwrap();
        assert_eq!(std::fs::read_to_string(&target).unwrap(), "# mine\n");
        assert!(!profile_backup(&target).exists());
    }

    #[test]
    fn removing_an_edited_or_non_utf8_profile_keeps_both_files() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("test.ps1");
        let backup = profile_backup(&path);
        std::fs::write(&backup, b"prior backup").unwrap();
        for bytes in [vec![0xff, 0xfe, 0x41, 0], format!("{PROFILE}\n# user content").into_bytes()] {
            std::fs::write(&path, &bytes).unwrap();
            assert!(uninstall_profile_at(&path).is_err());
            assert!(install_profile_at(&path).is_err());
            assert_eq!(std::fs::read(&path).unwrap(), bytes);
            assert_eq!(std::fs::read(&backup).unwrap(), b"prior backup");
        }
    }

    #[test]
    fn without_a_profile_of_the_users_removing_leaves_none() {
        let dir = tempfile::tempdir().unwrap();
        let target = dir.path().join("Microsoft.PowerShell_profile.ps1");
        install_profile_at(&target).unwrap();
        install_profile_at(&target).unwrap();
        assert!(!profile_backup(&target).exists(), "a backup of our own profile must not count as the user's");
        uninstall_profile_at(&target).unwrap();
        assert!(!target.exists());
    }

    /// Fetches every pinned hosts block list in the catalog. Needs network.
    #[tokio::test]
    #[ignore = "needs network access"]
    async fn pinned_block_lists_match_their_hashes() {
        let catalog = windowcraft_config::Catalog::load().unwrap();
        let mut checked = 0;
        for op in catalog.tweaks.iter().flat_map(|tweak| tweak.apply.iter()) {
            if let NativeOp::HostsBlock { url, sha256, .. } = op {
                let list = sanitize_blocklist(&crate::download::fetch_text_pinned(url, sha256).await.unwrap());
                assert!(!list.is_empty(), "{url}");
                checked += 1;
            }
        }
        assert!(checked > 0);
    }
}
