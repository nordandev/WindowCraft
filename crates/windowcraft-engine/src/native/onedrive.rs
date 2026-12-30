// Made by Nordan
//! OneDrive removal, including installations that have no Windows setup binary.

use crate::authenticode::{Trust, verify_file};
use crate::error::{EngineError, Result};
use crate::jobs::CancelToken;
use crate::process::run_ok;
use crate::registry::RegValue;
use crate::security::{self, AclGuard, SID_ADMINISTRATORS, delete_mask};
use crate::win::{VersionInfo, expand_env, system32};
use std::fs;
use std::os::windows::fs::{MetadataExt, OpenOptionsExt};
use std::path::{Path, PathBuf};
use std::time::Duration;
use windows::Win32::Storage::FileSystem::{
    FILE_ATTRIBUTE_REPARSE_POINT, FILE_FLAG_OPEN_REPARSE_POINT, FILE_SHARE_READ,
};

const SETUP: &str = "OneDriveSetup.exe";
const APP: &str = "OneDrive.exe";

fn system_setup() -> Option<PathBuf> {
    let native = system32(SETUP);
    let wow = system32("").with_file_name("SysWOW64").join(SETUP);
    [native, wow].into_iter().find(|path| path.is_file())
}

fn plain_file(meta: &fs::Metadata) -> bool {
    meta.is_file() && meta.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT.0 == 0
}

fn user_setup(root: &Path) -> Option<PathBuf> {
    if !crate::cleaner::plain_root(root) || !plain_file(&root.join("OneDrive.exe").symlink_metadata().ok()?) {
        return None;
    }
    fs::read_dir(root).ok()?.flatten().filter_map(|entry| {
        let name = entry.file_name();
        let mut parts = name.to_str()?.split('.');
        let mut version = [0u32; 4];
        for part in &mut version {
            let digits = parts.next()?;
            if !digits.bytes().all(|b| b.is_ascii_digit()) {
                return None;
            }
            *part = digits.parse().ok()?;
        }
        let folder = entry.path();
        let setup = folder.join(SETUP);
        (parts.next().is_none() && crate::cleaner::plain_root(&folder) && plain_file(&setup.symlink_metadata().ok()?))
            .then_some((version, setup))
    }).max_by_key(|(version, _)| *version).map(|(_, setup)| setup)
}

fn local_setup() -> Option<PathBuf> {
    user_setup(&PathBuf::from(std::env::var_os("LOCALAPPDATA")?).join(r"Microsoft\OneDrive"))
}

pub(crate) fn available() -> bool {
    system_setup().is_some() || local_setup().is_some()
}

fn staging_dir() -> PathBuf {
    system32("").with_file_name("Temp").join("WindowCraft-OneDrive")
}

struct StagedSetup {
    dir: PathBuf,
    locked: Option<fs::File>,
}

fn remove_staged_files(dir: &Path) -> Result<()> {
    let file = dir.join(SETUP);
    if let Err(error) = fs::remove_file(&file) && error.kind() != std::io::ErrorKind::NotFound {
        return Err(EngineError::io(file.display().to_string(), error));
    }
    // Leave unexpected files in place, even if they prevent cleanup.
    fs::remove_dir(dir).map_err(|error| EngineError::io(dir.display().to_string(), error))
}

impl Drop for StagedSetup {
    fn drop(&mut self) {
        drop(self.locked.take());
        let _ = remove_staged_files(&self.dir);
    }
}

/// Remove only our own installer if an earlier run was interrupted.
pub(crate) fn clear_staging() -> Result<bool> {
    let dir = staging_dir();
    if !crate::cleaner::plain_root(&dir) || !security::admin_only(&security::owner_and_dacl_sddl(&dir)?, true) {
        return Ok(false);
    }
    remove_staged_files(&dir)?;
    Ok(true)
}

fn microsoft_setup(trust: &Trust) -> bool {
    trust.trusted && trust.publisher.as_deref() == Some("Microsoft Corporation")
}

fn is_onedrive_setup(path: &Path) -> Result<bool> {
    let name = VersionInfo::read(path)?.original_filename();
    Ok(name.is_some_and(|name| name.eq_ignore_ascii_case(SETUP)))
}

fn stage(source: &Path) -> Result<StagedSetup> {
    if !crate::sysinfo::is_elevated() {
        return Err(EngineError::NeedsElevation("OneDrive".into()));
    }
    let dir = staging_dir();
    if !dir.parent().is_some_and(crate::cleaner::plain_root) {
        return Err(EngineError::Invalid(dir.display().to_string()));
    }
    // A previous process may have crashed after staging. Never reuse its directory.
    clear_staging()?;
    security::create_admin_dir(&dir)?;
    let mut guard = StagedSetup { dir, locked: None };
    let dest = guard.dir.join(SETUP);
    // Copy bytes only. Do not inherit the source ACL or run from a user-writable directory.
    let io = |error| EngineError::io(source.display().to_string(), error);
    let mut input = fs::File::options().read(true).share_mode(FILE_SHARE_READ.0)
        .custom_flags(FILE_FLAG_OPEN_REPARSE_POINT.0).open(source).map_err(io)?;
    let meta = input.metadata().map_err(io)?;
    if !plain_file(&meta) {
        return Err(EngineError::Invalid(source.display().to_string()));
    }
    let write_error = |error| EngineError::io(dest.display().to_string(), error);
    let mut output = fs::File::options().write(true).create_new(true).share_mode(0).open(&dest).map_err(write_error)?;
    std::io::copy(&mut input, &mut output).map_err(write_error)?;
    drop(output);
    // A concurrent retry or purge must not remove the copy between verification and launch.
    guard.locked = Some(fs::File::options().read(true).share_mode(FILE_SHARE_READ.0).open(&dest).map_err(write_error)?);
    if !microsoft_setup(&verify_file(&dest)) {
        return Err(EngineError::Invalid("OneDriveSetup.exe failed Microsoft signature verification".into()));
    }
    if !is_onedrive_setup(&dest)? {
        return Err(EngineError::Invalid("The signed file is not OneDriveSetup.exe".into()));
    }
    Ok(guard)
}

pub(crate) fn remove(cancel: &CancelToken) -> Result<()> {
    cancel.check()?;
    let staged;
    let setup = if let Some(path) = system_setup() {
        path
    } else {
        let source = local_setup().ok_or_else(|| EngineError::NotFound("OneDrive uninstaller".into()))?;
        staged = stage(&source)?;
        staged.dir.join(SETUP)
    };
    cancel.check()?;
    let folder = std::env::var_os("OneDrive").map(PathBuf::from).filter(|path| path.is_dir());
    let guard = folder.as_deref().map(|path| AclGuard::deny(path, SID_ADMINISTRATORS, delete_mask())).transpose()?;
    run_ok(&setup, &["/uninstall"], cancel, Duration::from_secs(15 * 60))?;
    wait_for_removal(cancel);
    match guard.map(AclGuard::restore) {
        // A folder that is already gone needs no permissions back.
        Some(Err(error)) if !error.is_not_found() => Err(error),
        _ => Ok(()),
    }
}

/// Setup can exit before its helper deletes the app. The snapshot is only kept
/// for a completed removal, so a leftover file or a late cancel is not an error
/// here. The engine checks the files again and reports what is left.
fn wait_for_removal(cancel: &CancelToken) {
    for _ in 0..30 {
        if cancel.is_cancelled() || !matches!(remaining(), Ok(Some(_))) {
            return;
        }
        std::thread::sleep(Duration::from_millis(500));
    }
}

/// Only a missing path counts as absent. An unreadable one is an error.
fn exists(path: &Path) -> Result<bool> {
    match path.symlink_metadata() {
        Ok(_) => Ok(true),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(false),
        Err(error) => Err(EngineError::io(path.display().to_string(), error)),
    }
}

pub(crate) fn remaining_in(folders: impl IntoIterator<Item = PathBuf>) -> Result<Option<PathBuf>> {
    for folder in folders {
        let app = folder.join(APP);
        if exists(&app)? {
            return Ok(Some(app));
        }
    }
    Ok(None)
}

/// `OneDrive.exe` left in this account's folder or in a per-machine installation.
pub(crate) fn remaining() -> Result<Option<PathBuf>> {
    let folders = [
        ("LOCALAPPDATA", r"Microsoft\OneDrive"),
        ("ProgramFiles", "Microsoft OneDrive"),
        ("ProgramFiles(x86)", "Microsoft OneDrive"),
    ];
    remaining_in(folders.into_iter().filter_map(|(root, folder)| Some(PathBuf::from(std::env::var_os(root)?).join(folder))))
}

/// True for the command OneDrive itself writes to the Run key when the program
/// in `folder` is gone. Custom paths and arguments never match.
pub(crate) fn orphaned_startup_in(command: &RegValue, folder: &Path) -> Result<bool> {
    let command = match command {
        RegValue::String(text) => text.clone(),
        RegValue::ExpandString(text) => expand_env(text),
        _ => return Ok(false),
    };
    let app = folder.join(APP);
    let standard = format!(r#""{}" /background"#, app.display());
    if !app.is_absolute() || command.trim().to_lowercase() != standard.to_lowercase() {
        return Ok(false);
    }
    // An unavailable profile drive must not look like a removed app.
    Ok(folder.parent().is_some_and(Path::is_dir) && !exists(&app)?)
}

pub(crate) fn orphaned_startup(command: &RegValue) -> Result<bool> {
    let Some(local) = std::env::var_os("LOCALAPPDATA") else { return Ok(false) };
    orphaned_startup_in(command, &PathBuf::from(local).join(r"Microsoft\OneDrive"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_versioned_installed_user_copy_is_a_candidate() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        for version in ["25.9.9.9000", "25.10.1.0001", "25.11.0", "Backup", "26.0.0.0.old", "+26.1.0.0"] {
            fs::create_dir(root.join(version)).unwrap();
            fs::write(root.join(version).join(SETUP), b"fixture").unwrap();
        }
        assert!(user_setup(root).is_none());
        fs::write(root.join("OneDrive.exe"), b"fixture").unwrap();
        assert_eq!(user_setup(root), Some(root.join("25.10.1.0001").join(SETUP)));
    }

    #[test]
    fn interrupted_staging_can_be_cleaned_without_removing_active_or_unrelated_files() {
        let root = tempfile::tempdir().unwrap();
        let dir = root.path().join("stage");
        fs::create_dir(&dir).unwrap();
        let setup = dir.join(SETUP);
        fs::write(&setup, b"fixture").unwrap();
        let locked = fs::File::options().read(true).share_mode(FILE_SHARE_READ.0).open(&setup).unwrap();
        assert!(remove_staged_files(&dir).is_err());
        assert!(setup.exists());
        drop(locked);
        let other = dir.join("other.txt");
        fs::write(&other, b"keep").unwrap();
        assert!(remove_staged_files(&dir).is_err());
        assert!(!setup.exists());
        assert_eq!(fs::read(&other).unwrap(), b"keep");
        fs::remove_file(&other).unwrap();
        remove_staged_files(&dir).unwrap();
        assert!(!dir.exists());
    }

    #[test]
    fn only_the_standard_startup_command_of_a_missing_app_is_orphaned() {
        let dir = tempfile::tempdir().unwrap();
        let folder = dir.path().join("OneDrive");
        let app = folder.join(APP);
        let text = |path: &Path, arguments: &str| RegValue::String(format!(r#""{}"{arguments}"#, path.display()));
        let standard = text(&app, " /background");
        assert!(orphaned_startup_in(&standard, &folder).unwrap());
        assert!(!orphaned_startup_in(&text(&app, " /background /custom"), &folder).unwrap());
        assert!(!orphaned_startup_in(&text(&app, ""), &folder).unwrap());
        assert!(!orphaned_startup_in(&text(&dir.path().join("Other").join(APP), " /background"), &folder).unwrap());
        assert!(!orphaned_startup_in(&RegValue::DWord(1), &folder).unwrap());
        let unavailable = dir.path().join("missing").join("OneDrive");
        assert!(!orphaned_startup_in(&text(&unavailable.join(APP), " /background"), &unavailable).unwrap());

        // An empty folder is not an installation.
        fs::create_dir(&folder).unwrap();
        assert!(orphaned_startup_in(&standard, &folder).unwrap());
        assert_eq!(remaining_in([folder.clone()]).unwrap(), None);
        fs::write(&app, b"fixture").unwrap();
        assert!(!orphaned_startup_in(&standard, &folder).unwrap());
        assert_eq!(remaining_in([dir.path().join("missing"), folder]).unwrap(), Some(app));
    }

    #[test]
    fn setup_identity_comes_from_the_version_resource() {
        let other = system32("cmd.exe");
        assert!(VersionInfo::read(&other).unwrap().original_filename().is_some());
        assert!(!is_onedrive_setup(&other).unwrap());
        if let Some(setup) = system_setup() {
            assert!(is_onedrive_setup(&setup).unwrap());
        }
    }

    #[test]
    fn the_user_uninstaller_requires_a_trusted_microsoft_signature() {
        let publisher = Some("Microsoft Corporation".to_owned());
        assert!(!microsoft_setup(&Trust { trusted: false, publisher: publisher.clone() }));
        assert!(!microsoft_setup(&Trust { trusted: true, publisher: Some("Other".to_owned()) }));
        assert!(microsoft_setup(&Trust { trusted: true, publisher }));
    }
}
