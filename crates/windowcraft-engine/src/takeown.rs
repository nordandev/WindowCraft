// Made by Nordan
//! Ownership takeover and forced removal for TrustedInstaller-owned files inside
//! mounted Windows images.
//!
//! All principals are SIDs (`S-1-5-32-544` for Administrators), so behaviour is
//! independent of Windows display language. Reparse points are never followed.

use crate::error::{EngineError, Result};
use crate::offline_hive::enable_privileges;
use crate::security::SID_ADMINISTRATORS;
use crate::win::{HandleGuard, LocalGuard, pcwstr, wide};
use std::path::Path;
use windows::Win32::Foundation::{ERROR_FILE_NOT_FOUND, ERROR_PATH_NOT_FOUND, GENERIC_ALL, GetLastError};
use windows::Win32::Security::Authorization::{
    ConvertStringSidToSidW, EXPLICIT_ACCESS_W, SE_FILE_OBJECT, SET_ACCESS, SetEntriesInAclW, SetNamedSecurityInfoW,
    SetSecurityInfo, TRUSTEE_IS_SID, TRUSTEE_IS_WELL_KNOWN_GROUP, TRUSTEE_W,
};
use windows::Win32::Security::{
    ACL, ACE_FLAGS, DACL_SECURITY_INFORMATION, NO_INHERITANCE, OWNER_SECURITY_INFORMATION,
    PROTECTED_DACL_SECURITY_INFORMATION, PSID, SE_RESTORE_NAME, SE_TAKE_OWNERSHIP_NAME,
    SUB_CONTAINERS_AND_OBJECTS_INHERIT,
};
use windows::Win32::Storage::FileSystem::{
    CreateFileW, DeleteFileW, FILE_ATTRIBUTE_DIRECTORY, FILE_ATTRIBUTE_HIDDEN, FILE_ATTRIBUTE_NORMAL,
    FILE_ATTRIBUTE_READONLY, FILE_ATTRIBUTE_REPARSE_POINT, FILE_ATTRIBUTE_SYSTEM, FILE_FLAGS_AND_ATTRIBUTES,
    FILE_FLAG_BACKUP_SEMANTICS, FILE_FLAG_OPEN_REPARSE_POINT, FILE_SHARE_DELETE, FILE_SHARE_READ, FILE_SHARE_WRITE,
    GetFileAttributesW, INVALID_FILE_ATTRIBUTES, OPEN_EXISTING, RemoveDirectoryW, SetFileAttributesW, WRITE_DAC,
    WRITE_OWNER,
};
use windows::core::PWSTR;

const CLEAR_ATTR_MASK: u32 = FILE_ATTRIBUTE_READONLY.0 | FILE_ATTRIBUTE_SYSTEM.0 | FILE_ATTRIBUTE_HIDDEN.0;

struct AdminSecurity {
    sid: LocalGuard,
    file_dacl: LocalGuard,
    dir_dacl: LocalGuard,
}

impl AdminSecurity {
    fn build() -> Result<Self> {
        let wide_sid = wide(SID_ADMINISTRATORS);
        let mut raw_sid = PSID::default();
        // SAFETY: `wide_sid` is null-terminated and `raw_sid` is a valid out pointer.
        // The returned SID is LocalAlloc'd and owned by `sid`.
        unsafe { ConvertStringSidToSidW(pcwstr(&wide_sid), &mut raw_sid) }
            .map_err(|error| EngineError::windows("ConvertStringSidToSidW", SID_ADMINISTRATORS, &error))?;
        let sid = LocalGuard(raw_sid.0);

        let file_dacl = build_admin_dacl(raw_sid, NO_INHERITANCE)?;
        let dir_dacl = build_admin_dacl(raw_sid, SUB_CONTAINERS_AND_OBJECTS_INHERIT)?;
        Ok(Self { sid, file_dacl, dir_dacl })
    }

    fn psid(&self) -> PSID {
        PSID(self.sid.0)
    }

    fn dacl(&self, is_dir: bool) -> *const ACL {
        if is_dir { self.dir_dacl.0.cast() } else { self.file_dacl.0.cast() }
    }
}

fn build_admin_dacl(sid: PSID, inheritance: ACE_FLAGS) -> Result<LocalGuard> {
    let entry = EXPLICIT_ACCESS_W {
        grfAccessPermissions: GENERIC_ALL.0,
        grfAccessMode: SET_ACCESS,
        grfInheritance: inheritance,
        Trustee: TRUSTEE_W {
            TrusteeForm: TRUSTEE_IS_SID,
            TrusteeType: TRUSTEE_IS_WELL_KNOWN_GROUP,
            ptstrName: PWSTR(sid.0.cast()),
            ..TRUSTEE_W::default()
        },
    };
    let mut raw_acl = core::ptr::null_mut();
    // SAFETY: `entry` references `sid` which is live for this call.
    // The returned ACL is LocalAlloc'd and moved into `LocalGuard`.
    let status = unsafe { SetEntriesInAclW(Some(&[entry]), None, &mut raw_acl) };
    if status.is_err() {
        return Err(EngineError::win32("SetEntriesInAclW", SID_ADMINISTRATORS, status.0));
    }
    Ok(LocalGuard(raw_acl.cast()))
}

fn file_attributes(path: &Path) -> Result<Option<u32>> {
    let wide_path = wide(path);
    // SAFETY: `wide_path` is null-terminated. GetFileAttributesW does not follow reparse points.
    let attrs = unsafe { GetFileAttributesW(pcwstr(&wide_path)) };
    if attrs != INVALID_FILE_ATTRIBUTES {
        return Ok(Some(attrs));
    }
    // SAFETY: Reads the last Win32 error set by GetFileAttributesW.
    let code = unsafe { GetLastError() };
    if code == ERROR_FILE_NOT_FOUND || code == ERROR_PATH_NOT_FOUND {
        return Ok(None);
    }
    Err(EngineError::win32("GetFileAttributesW", path.display().to_string(), code.0))
}

fn cleared_attributes(attrs: u32) -> Option<u32> {
    let next = attrs & !CLEAR_ATTR_MASK;
    if next == attrs {
        return None;
    }
    Some(if next == 0 { FILE_ATTRIBUTE_NORMAL.0 } else { next })
}

fn clear_restrictive_attributes(path: &Path, attrs: u32) -> Result<()> {
    let Some(target) = cleared_attributes(attrs) else {
        return Ok(());
    };
    let wide_path = wide(path);
    // SAFETY: `wide_path` is null-terminated. SetFileAttributesW operates on the path itself.
    unsafe { SetFileAttributesW(pcwstr(&wide_path), FILE_FLAGS_AND_ATTRIBUTES(target)) }
        .map_err(|error| EngineError::windows("SetFileAttributesW", path.display().to_string(), &error))
}

/// Applies Administrators owner and full-control DACL to a regular file or directory.
/// Caller must verify `path` is not a reparse point, because `SetNamedSecurityInfoW` follows links.
fn grant_on_path(path: &Path, is_dir: bool, security: &AdminSecurity) -> Result<()> {
    let wide_path = wide(path);
    let label = path.display().to_string();
    // SAFETY: `wide_path` is null-terminated and `security.psid()` is live.
    let owner_status = unsafe {
        SetNamedSecurityInfoW(
            pcwstr(&wide_path),
            SE_FILE_OBJECT,
            OWNER_SECURITY_INFORMATION,
            Some(security.psid()),
            None,
            None,
            None,
        )
    };
    if owner_status.is_err() {
        return Err(EngineError::win32("SetNamedSecurityInfoW", label, owner_status.0));
    }

    let dacl_info = DACL_SECURITY_INFORMATION | PROTECTED_DACL_SECURITY_INFORMATION;
    // SAFETY: `wide_path` is null-terminated and `security.dacl(is_dir)` is a valid ACL.
    let dacl_status = unsafe {
        SetNamedSecurityInfoW(
            pcwstr(&wide_path),
            SE_FILE_OBJECT,
            dacl_info,
            None,
            None,
            Some(security.dacl(is_dir)),
            None,
        )
    };
    if dacl_status.is_err() {
        return Err(EngineError::win32("SetNamedSecurityInfoW", label, dacl_status.0));
    }
    Ok(())
}

/// Applies owner and DACL to a reparse point handle directly so junctions and
/// symlinks are never followed out of the target tree.
fn grant_on_reparse_point(path: &Path, is_dir: bool, security: &AdminSecurity) -> Result<()> {
    let wide_path = wide(path);
    let label = path.display().to_string();
    let share = FILE_SHARE_READ | FILE_SHARE_WRITE | FILE_SHARE_DELETE;
    let flags = FILE_FLAG_OPEN_REPARSE_POINT | FILE_FLAG_BACKUP_SEMANTICS;

    // SAFETY: Opens the reparse point itself with WRITE_OWNER only.
    let owner_handle = HandleGuard(
        unsafe { CreateFileW(pcwstr(&wide_path), WRITE_OWNER.0, share, None, OPEN_EXISTING, flags, None) }
            .map_err(|error| EngineError::windows("CreateFileW", label.clone(), &error))?,
    );
    // SAFETY: `owner_handle` and `security.psid()` are live.
    let owner_status = unsafe {
        SetSecurityInfo(
            owner_handle.raw(),
            SE_FILE_OBJECT,
            OWNER_SECURITY_INFORMATION,
            Some(security.psid()),
            None,
            None,
            None,
        )
    };
    drop(owner_handle);
    if owner_status.is_err() {
        return Err(EngineError::win32("SetSecurityInfo", label, owner_status.0));
    }

    // SAFETY: Reopens the reparse point itself with WRITE_DAC now that Administrators owns it.
    let dacl_handle = HandleGuard(
        unsafe { CreateFileW(pcwstr(&wide_path), WRITE_DAC.0, share, None, OPEN_EXISTING, flags, None) }
            .map_err(|error| EngineError::windows("CreateFileW", label.clone(), &error))?,
    );
    let dacl_info = DACL_SECURITY_INFORMATION | PROTECTED_DACL_SECURITY_INFORMATION;
    // SAFETY: `dacl_handle` and the ACL pointer are live.
    let dacl_status = unsafe {
        SetSecurityInfo(
            dacl_handle.raw(),
            SE_FILE_OBJECT,
            dacl_info,
            None,
            None,
            Some(security.dacl(is_dir)),
            None,
        )
    };
    if dacl_status.is_err() {
        return Err(EngineError::win32("SetSecurityInfo", label, dacl_status.0));
    }
    Ok(())
}

fn delete_entry(path: &Path, is_dir: bool) -> Result<()> {
    let wide_path = wide(path);
    if is_dir {
        // SAFETY: `wide_path` is null-terminated. Removes an empty directory or directory reparse point.
        unsafe { RemoveDirectoryW(pcwstr(&wide_path)) }
            .map_err(|error| EngineError::windows("RemoveDirectoryW", path.display().to_string(), &error))
    } else {
        // SAFETY: `wide_path` is null-terminated. Removes a file or file symlink.
        unsafe { DeleteFileW(pcwstr(&wide_path)) }
            .map_err(|error| EngineError::windows("DeleteFileW", path.display().to_string(), &error))
    }
}

fn force_access_inner(path: &Path, security: &AdminSecurity) -> Result<()> {
    let Some(attrs) = file_attributes(path)? else {
        return Err(EngineError::win32("GetFileAttributesW", path.display().to_string(), ERROR_FILE_NOT_FOUND.0));
    };
    let is_dir = (attrs & FILE_ATTRIBUTE_DIRECTORY.0) != 0;
    let is_reparse = (attrs & FILE_ATTRIBUTE_REPARSE_POINT.0) != 0;

    if is_reparse {
        grant_on_reparse_point(path, is_dir, security)?;
        clear_restrictive_attributes(path, attrs)?;
        return Ok(());
    }

    grant_on_path(path, is_dir, security)?;
    clear_restrictive_attributes(path, attrs)?;

    if is_dir {
        let entries =
            std::fs::read_dir(path).map_err(|error| EngineError::io(path.display().to_string(), error))?;
        for entry in entries {
            let entry = entry.map_err(|error| EngineError::io(path.display().to_string(), error))?;
            force_access_inner(&entry.path(), security)?;
        }
    }
    Ok(())
}

fn force_remove_inner(path: &Path, security: &AdminSecurity) -> Result<u64> {
    let Some(attrs) = file_attributes(path)? else {
        return Ok(0);
    };
    let is_dir = (attrs & FILE_ATTRIBUTE_DIRECTORY.0) != 0;
    let is_reparse = (attrs & FILE_ATTRIBUTE_REPARSE_POINT.0) != 0;

    if is_reparse {
        clear_restrictive_attributes(path, attrs)?;
        match delete_entry(path, is_dir) {
            Ok(()) => return Ok(0),
            Err(EngineError::NeedsElevation(_))
            | Err(EngineError::Win32 { code: 5, .. }) => {
                grant_on_reparse_point(path, is_dir, security)?;
                delete_entry(path, is_dir)?;
                return Ok(0);
            }
            Err(error) if error.is_not_found() => return Ok(0),
            Err(error) => return Err(error),
        }
    }

    grant_on_path(path, is_dir, security)?;
    clear_restrictive_attributes(path, attrs)?;

    if is_dir {
        let mut removed_bytes = 0u64;
        let entries =
            std::fs::read_dir(path).map_err(|error| EngineError::io(path.display().to_string(), error))?;
        for entry in entries {
            let entry = entry.map_err(|error| EngineError::io(path.display().to_string(), error))?;
            removed_bytes = removed_bytes.saturating_add(force_remove_inner(&entry.path(), security)?);
        }
        delete_entry(path, true)?;
        return Ok(removed_bytes);
    }

    let size = std::fs::symlink_metadata(path).map(|meta| meta.len()).unwrap_or(0);
    match delete_entry(path, false) {
        Ok(()) => Ok(size),
        Err(error) if error.is_not_found() => Ok(0),
        Err(error) => Err(error),
    }
}

/// Takes ownership of `path` (recursively for a directory) for
/// `BUILTIN\Administrators` (`S-1-5-32-544`), grants Administrators full
/// control, clears read-only/system/hidden attributes, then deletes it.
/// Returns the number of file bytes removed. A missing path returns `Ok(0)`.
pub fn force_remove(path: &Path) -> Result<u64> {
    if file_attributes(path)?.is_none() {
        return Ok(0);
    }
    enable_privileges(&[SE_TAKE_OWNERSHIP_NAME, SE_RESTORE_NAME])?;
    let security = AdminSecurity::build()?;
    force_remove_inner(path, &security)
}

/// Takes ownership of `path` (recursively for a directory) for
/// `BUILTIN\Administrators` (`S-1-5-32-544`), grants Administrators full
/// control, and clears read-only/system/hidden attributes without deleting it.
pub fn force_access(path: &Path) -> Result<()> {
    if file_attributes(path)?.is_none() {
        return Err(EngineError::win32("GetFileAttributesW", path.display().to_string(), ERROR_FILE_NOT_FOUND.0));
    }
    enable_privileges(&[SE_TAKE_OWNERSHIP_NAME, SE_RESTORE_NAME])?;
    let security = AdminSecurity::build()?;
    force_access_inner(path, &security)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn missing_path_returns_zero_for_force_remove_and_not_found_for_force_access() {
        let missing = Path::new(r"C:\WindowCraft\definitely\missing\path");
        assert_eq!(force_remove(missing).unwrap(), 0);
        assert!(force_access(missing).unwrap_err().is_not_found());
    }

    #[test]
    fn cleared_attributes_strips_readonly_system_and_hidden() {
        let combined = FILE_ATTRIBUTE_READONLY.0 | FILE_ATTRIBUTE_SYSTEM.0 | FILE_ATTRIBUTE_HIDDEN.0;
        assert_eq!(cleared_attributes(combined), Some(FILE_ATTRIBUTE_NORMAL.0));
        assert_eq!(
            cleared_attributes(FILE_ATTRIBUTE_DIRECTORY.0 | FILE_ATTRIBUTE_READONLY.0),
            Some(FILE_ATTRIBUTE_DIRECTORY.0)
        );
        assert_eq!(cleared_attributes(FILE_ATTRIBUTE_NORMAL.0), None);
        assert_eq!(cleared_attributes(FILE_ATTRIBUTE_DIRECTORY.0), None);
    }

    #[test]
    fn admin_security_builds_sid_and_acls_without_elevation() {
        let security = AdminSecurity::build().unwrap();
        assert!(!security.psid().is_invalid());
        assert!(!security.dacl(false).is_null());
        assert!(!security.dacl(true).is_null());
    }

    /// Runs only in the Hyper-V test VM. Copies a test file, assigns ownership
    /// and a restrictive DACL to TrustedInstaller (`S-1-5-80-956008885-...`),
    /// verifies normal deletion fails, then removes it with `force_remove`.
    #[test]
    #[ignore]
    fn live_force_remove_trustedinstaller_file() {
        const TRUSTED_INSTALLER_SID: &str = "S-1-5-80-956008885-3418522649-1831038044-1853292631-2271478464";

        enable_privileges(&[SE_TAKE_OWNERSHIP_NAME, SE_RESTORE_NAME]).unwrap();

        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("protected.dll");
        let payload = b"trustedinstaller test payload";
        std::fs::write(&file, payload).unwrap();

        let wide_ti = wide(TRUSTED_INSTALLER_SID);
        let mut ti_sid = PSID::default();
        // SAFETY: `wide_ti` is null-terminated and `ti_sid` is a valid out pointer.
        unsafe { ConvertStringSidToSidW(pcwstr(&wide_ti), &mut ti_sid) }.unwrap();
        let _ti_guard = LocalGuard(ti_sid.0);

        let ti_dacl = build_admin_dacl(ti_sid, NO_INHERITANCE).unwrap();
        let wide_file = wide(&file);
        // SAFETY: Sets TrustedInstaller as owner and sole ACE on the temporary copy.
        let status = unsafe {
            SetNamedSecurityInfoW(
                pcwstr(&wide_file),
                SE_FILE_OBJECT,
                OWNER_SECURITY_INFORMATION | DACL_SECURITY_INFORMATION | PROTECTED_DACL_SECURITY_INFORMATION,
                Some(ti_sid),
                None,
                Some(ti_dacl.0.cast()),
                None,
            )
        };
        assert!(status.is_ok(), "failed to lock test file with TrustedInstaller: {}", status.0);

        // SAFETY: Sets read-only, system, and hidden attributes on the test copy.
        unsafe { SetFileAttributesW(pcwstr(&wide_file), FILE_FLAGS_AND_ATTRIBUTES(CLEAR_ATTR_MASK)) }.unwrap();
        assert!(std::fs::remove_file(&file).is_err(), "normal deletion must fail before force_remove");

        let removed = force_remove(&file).unwrap();
        assert_eq!(removed, payload.len() as u64);
        assert!(!file.exists());
    }
}
