// Made by Nordan
//! Offline Windows image registry hive loading and cleanup.
//!
//! Hives are mounted under `HKEY_LOCAL_MACHINE` with per-process names and
//! unloaded through `Drop` on every exit path.

use crate::error::{EngineError, Result};
use crate::win::{HandleGuard, from_pcwstr, from_wide, pcwstr, wide};
use std::path::{Path, PathBuf};
use std::time::Duration;
use windows::Win32::Foundation::{
    ERROR_NO_MORE_ITEMS, ERROR_NOT_ALL_ASSIGNED, ERROR_SUCCESS, GetLastError, HANDLE, LUID,
};
use windows::Win32::Security::{
    AdjustTokenPrivileges, LUID_AND_ATTRIBUTES, LookupPrivilegeValueW, SE_BACKUP_NAME, SE_PRIVILEGE_ENABLED,
    SE_RESTORE_NAME, TOKEN_ADJUST_PRIVILEGES, TOKEN_PRIVILEGES, TOKEN_QUERY,
};
use windows::Win32::System::Registry::{HKEY_LOCAL_MACHINE, RegEnumKeyExW, RegLoadKeyW, RegUnLoadKeyW};
use windows::Win32::System::Threading::{GetCurrentProcess, OpenProcessToken};
use windows::core::{PCWSTR, PWSTR};

const UNLOAD_RETRIES: usize = 20;
const UNLOAD_RETRY_WAIT: Duration = Duration::from_millis(250);

/// Enables the named privileges on the current process token.
pub(crate) fn enable_privileges(privileges: &[PCWSTR]) -> Result<()> {
    let mut raw_token = HANDLE::default();
    // SAFETY: GetCurrentProcess returns a pseudo-handle and `raw_token` is a valid out pointer.
    unsafe { OpenProcessToken(GetCurrentProcess(), TOKEN_ADJUST_PRIVILEGES | TOKEN_QUERY, &mut raw_token) }
        .map_err(|error| EngineError::windows("OpenProcessToken", "current process", &error))?;
    let token = HandleGuard(raw_token);

    for &privilege in privileges {
        // SAFETY: Privilege constants from windows-rs are static null-terminated UTF-16 strings.
        let label = unsafe { from_pcwstr(privilege) };
        let mut luid = LUID::default();
        // SAFETY: `privilege` is null-terminated and `luid` is a valid out pointer.
        unsafe { LookupPrivilegeValueW(None, privilege, &mut luid) }
            .map_err(|error| EngineError::windows("LookupPrivilegeValueW", label.clone(), &error))?;

        let state = TOKEN_PRIVILEGES {
            PrivilegeCount: 1,
            Privileges: [LUID_AND_ATTRIBUTES { Luid: luid, Attributes: SE_PRIVILEGE_ENABLED }],
        };
        // SAFETY: `token` is live and `state` has exactly one privilege entry.
        unsafe { AdjustTokenPrivileges(token.raw(), false, Some(&state), 0, None, None) }
            .map_err(|error| EngineError::windows("AdjustTokenPrivileges", label.clone(), &error))?;

        // AdjustTokenPrivileges returns success even when the token lacks a privilege;
        // ERROR_NOT_ALL_ASSIGNED reports that case.
        // SAFETY: Reads the last error set by AdjustTokenPrivileges on this thread.
        if unsafe { GetLastError() } == ERROR_NOT_ALL_ASSIGNED {
            return Err(EngineError::NeedsElevation(format!("privilege {label}")));
        }
    }
    Ok(())
}

fn unload_key_with_retry(name: &str) -> Result<()> {
    let wide_name = wide(name);
    let mut last_status = ERROR_SUCCESS;
    for attempt in 0..UNLOAD_RETRIES {
        // SAFETY: `wide_name` is null-terminated and outlives the call.
        let status = unsafe { RegUnLoadKeyW(HKEY_LOCAL_MACHINE, pcwstr(&wide_name)) };
        if status == ERROR_SUCCESS {
            return Ok(());
        }
        last_status = status;
        if attempt + 1 < UNLOAD_RETRIES {
            std::thread::sleep(UNLOAD_RETRY_WAIT);
        }
    }
    Err(EngineError::win32("RegUnLoadKeyW", format!("HKLM\\{name}"), last_status.0))
}

/// An offline registry hive mounted at `HKLM\<name>`.
pub struct LoadedHive {
    name: String,
    file: PathBuf,
    loaded: bool,
}

impl LoadedHive {
    /// Loads `file` as `HKLM\<name>`. Enables `SeBackupPrivilege` and
    /// `SeRestorePrivilege` on the process token first.
    pub fn load(file: &Path, name: &str) -> Result<Self> {
        if name.is_empty() || name.contains('\\') {
            return Err(EngineError::Invalid(format!("invalid hive mount name '{name}'")));
        }
        enable_privileges(&[SE_BACKUP_NAME, SE_RESTORE_NAME])?;
        let wide_name = wide(name);
        let wide_file = wide(file);
        // SAFETY: Both strings are null-terminated and outlive the call.
        let status = unsafe { RegLoadKeyW(HKEY_LOCAL_MACHINE, pcwstr(&wide_name), pcwstr(&wide_file)) };
        if status != ERROR_SUCCESS {
            return Err(EngineError::win32("RegLoadKeyW", format!("HKLM\\{name} ({})", file.display()), status.0));
        }
        Ok(Self { name: name.to_owned(), file: file.to_path_buf(), loaded: true })
    }

    /// Registry root path in the form `"HKLM\\<name>"`.
    pub fn root(&self) -> String {
        format!("HKLM\\{}", self.name)
    }

    /// Unloads the hive, retrying up to 20 times with 250 ms waits while
    /// recently closed handles finish releasing.
    pub fn unload(mut self) -> Result<()> {
        self.unload_inner()
    }

    fn unload_inner(&mut self) -> Result<()> {
        if !self.loaded {
            return Ok(());
        }
        // Mark unloaded before returning so Drop does not run another 20 retries.
        self.loaded = false;
        let _ = &self.file;
        unload_key_with_retry(&self.name)
    }
}

impl Drop for LoadedHive {
    fn drop(&mut self) {
        if self.loaded {
            let _ = self.unload_inner();
        }
    }
}

/// Standard registry hives of a mounted Windows image, loaded under
/// `WC<pid>_*` keys.
pub struct ImageHives {
    pub software: LoadedHive,
    pub system: LoadedHive,
    pub default: LoadedHive,
    pub ntuser: LoadedHive,
    pub components: Option<LoadedHive>,
}

impl ImageHives {
    /// Loads `SOFTWARE`, `SYSTEM`, `DEFAULT`, `Users\Default\NTUSER.DAT`, and
    /// optionally `COMPONENTS` from `mount` under `WC<pid>_*` names.
    pub fn load(mount: &Path, with_components: bool) -> Result<Self> {
        let prefix = format!("WC{}", std::process::id());
        let config = mount.join(r"Windows\System32\config");
        let software = LoadedHive::load(&config.join("SOFTWARE"), &format!("{prefix}_SOFTWARE"))?;
        let system = LoadedHive::load(&config.join("SYSTEM"), &format!("{prefix}_SYSTEM"))?;
        let default = LoadedHive::load(&config.join("DEFAULT"), &format!("{prefix}_DEFAULT"))?;
        let ntuser = LoadedHive::load(&mount.join(r"Users\Default\NTUSER.DAT"), &format!("{prefix}_NTUSER"))?;
        let components = if with_components {
            Some(LoadedHive::load(&config.join("COMPONENTS"), &format!("{prefix}_COMPONENTS"))?)
        } else {
            None
        };
        Ok(Self { software, system, default, ntuser, components })
    }

    /// Unloads every loaded hive and returns the first error if any failed.
    pub fn unload(self) -> Result<()> {
        let Self { software, system, default, ntuser, components } = self;
        let mut first_error = None;
        let mut record = |result: Result<()>| {
            if let Err(error) = result
                && first_error.is_none()
            {
                first_error = Some(error);
            }
        };
        if let Some(components) = components {
            record(components.unload());
        }
        record(ntuser.unload());
        record(default.unload());
        record(system.unload());
        record(software.unload());
        match first_error {
            Some(error) => Err(error),
            None => Ok(()),
        }
    }
}

/// True for hive mount names matching `WC<digits>_<suffix>`.
fn is_stale_hive_name(name: &str) -> bool {
    let Some(rest) = name.strip_prefix("WC").or_else(|| name.strip_prefix("wc")) else {
        return false;
    };
    let Some((digits, suffix)) = rest.split_once('_') else {
        return false;
    };
    !digits.is_empty() && digits.bytes().all(|b| b.is_ascii_digit()) && !suffix.is_empty()
}

fn hklm_subkeys() -> Result<Vec<String>> {
    let mut names = Vec::new();
    let mut buffer = [0u16; 256];
    for index in 0u32.. {
        let mut length = buffer.len() as u32;
        // SAFETY: `HKEY_LOCAL_MACHINE` is a predefined key handle and `buffer` holds `length` UTF-16 units.
        let status = unsafe {
            RegEnumKeyExW(
                HKEY_LOCAL_MACHINE,
                index,
                Some(PWSTR(buffer.as_mut_ptr())),
                &mut length,
                None,
                None,
                None,
                None,
            )
        };
        if status == ERROR_NO_MORE_ITEMS {
            break;
        }
        if status != ERROR_SUCCESS {
            return Err(EngineError::win32("RegEnumKeyExW", "HKLM", status.0));
        }
        names.push(from_wide(&buffer[..length as usize]));
    }
    Ok(names)
}

/// Unloads hives named `WC<digits>_*` left under `HKLM` by an earlier crashed run.
pub fn unload_stale_hives() -> Result<Vec<String>> {
    let stale: Vec<String> = hklm_subkeys()?.into_iter().filter(|name| is_stale_hive_name(name)).collect();
    if stale.is_empty() {
        return Ok(Vec::new());
    }
    enable_privileges(&[SE_BACKUP_NAME, SE_RESTORE_NAME])?;
    let mut unloaded = Vec::new();
    let mut first_error = None;
    for name in stale {
        match unload_key_with_retry(&name) {
            Ok(()) => unloaded.push(name),
            Err(error) if first_error.is_none() => first_error = Some(error),
            Err(_) => {}
        }
    }
    match first_error {
        Some(error) => Err(error),
        None => Ok(unloaded),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::registry::{Hive, Key, RegPath, RegValue};

    #[test]
    fn stale_hive_pattern_matches_wc_pid_keys_only() {
        assert!(is_stale_hive_name("WC1234_SOFTWARE"));
        assert!(is_stale_hive_name("WC0_SYSTEM"));
        assert!(is_stale_hive_name("WC999999_COMPONENTS"));
        assert!(is_stale_hive_name("wc42_NTUSER"));

        assert!(!is_stale_hive_name("SOFTWARE"));
        assert!(!is_stale_hive_name("SYSTEM"));
        assert!(!is_stale_hive_name("BCD00000000"));
        assert!(!is_stale_hive_name("WC_SOFTWARE"));
        assert!(!is_stale_hive_name("WC1234_"));
        assert!(!is_stale_hive_name("WC1234"));
        assert!(!is_stale_hive_name("WC12a4_SOFTWARE"));
        assert!(!is_stale_hive_name("W1234_SOFTWARE"));
    }

    #[test]
    fn load_rejects_empty_or_nested_hive_names() {
        let path = Path::new(r"C:\missing\SOFTWARE");
        assert!(matches!(LoadedHive::load(path, ""), Err(EngineError::Invalid(_))));
        assert!(matches!(LoadedHive::load(path, r"A\B"), Err(EngineError::Invalid(_))));
    }

    #[test]
    fn reg_path_accepts_mounted_offline_hive_paths() {
        let parsed = RegPath::parse(r"HKLM\WC1234_SOFTWARE\Policies\Microsoft\Windows").unwrap();
        assert_eq!(parsed.hive, Hive::LocalMachine);
        assert_eq!(parsed.subkey, r"WC1234_SOFTWARE\Policies\Microsoft\Windows");
    }

    /// Runs only in the Hyper-V test VM. Creates a hive file via
    /// `RegLoadAppKeyW`, loads it with `LoadedHive`, writes a value, unloads,
    /// reloads, and reads the value back.
    #[test]
    #[ignore]
    fn live_hive_load_write_unload() {
        use windows::Win32::System::Registry::{HKEY, KEY_ALL_ACCESS, RegCloseKey, RegLoadAppKeyW};

        let dir = tempfile::tempdir().unwrap();
        let hive_file = dir.path().join("TESTHIVE");
        let wide_file = wide(&hive_file);
        let mut app_key = HKEY::default();
        // SAFETY: `wide_file` outlives the call and `app_key` is a valid out pointer.
        let status = unsafe { RegLoadAppKeyW(pcwstr(&wide_file), &mut app_key, KEY_ALL_ACCESS.0, 0, None) };
        assert_eq!(status, ERROR_SUCCESS, "RegLoadAppKeyW failed: {}", status.0);
        // SAFETY: Closes the app hive handle opened above so the file is flushed and unlocked.
        let _ = unsafe { RegCloseKey(app_key) };

        let mount_name = format!("WC{}_TESTHIVE", std::process::id());
        let hive = LoadedHive::load(&hive_file, &mount_name).unwrap();
        let target_path = RegPath::parse(&format!(r"{}\Policies\WindowCraft", hive.root())).unwrap();
        {
            let key = Key::create(&target_path).unwrap();
            key.write("Marker", &RegValue::DWord(42)).unwrap();
        }
        hive.unload().unwrap();

        let hive = LoadedHive::load(&hive_file, &mount_name).unwrap();
        let read_back = {
            let key = Key::open(&target_path).unwrap().unwrap();
            key.read("Marker").unwrap()
        };
        assert_eq!(read_back, Some(RegValue::DWord(42)));
        hive.unload().unwrap();
    }
}
