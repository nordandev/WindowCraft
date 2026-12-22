// Made by Nordan
//! Build, edition and hardware checks shared by detection, apply and drift repair.

use super::*;
use windows::Win32::System::SystemInformation::{ACPI, GetSystemFirmwareTable};

fn version(text: &str) -> (u32, u32) {
    let (build, revision) = text.split_once('.').unwrap_or((text, "0"));
    (build.parse().unwrap_or(0), revision.parse().unwrap_or(0))
}

fn supports_build(id: &str, build: (u32, u32)) -> bool {
    match id {
        "start-menu-recommendations" => build.0 >= 22621,
        "taskbar-clock-seconds" => build >= (22621, 1778),
        "taskbar-combine" | "end-task-on-taskbar" | "hide-settings-home" => build >= (22621, 2361),
        "disable-recall" | "sudo-mode" => build.0 >= 26100,
        "battery-percentage" => match build.0 {
            26100 | 26200 => build.1 >= 7019,
            other => other > 26200,
        },
        _ => true,
    }
}

fn edition() -> Result<String> {
    let path = RegPath::parse(r"HKLM\SOFTWARE\Microsoft\Windows NT\CurrentVersion")?;
    match RegistryScope::System.read(&path, "EditionID")? {
        Some(RegValue::String(value)) => Ok(value),
        _ => Err(EngineError::NotFound("Windows EditionID".into())),
    }
}

fn supports_consumer_policies(edition: &str) -> bool {
    ["Enterprise", "Education", "IoTEnterprise"].iter().any(|prefix| edition.starts_with(prefix))
}

fn present(path: &str) -> Result<bool> {
    Ok(RegistryScope::System.open(&RegPath::parse(path)?)?.is_some())
}

fn registered_application(name: &str) -> Result<bool> {
    for hive in ["HKLM", "HKCU"] {
        for branch in [r"SOFTWARE", r"SOFTWARE\WOW6432Node"] {
            if present(&format!(r"{hive}\{branch}\Microsoft\Windows\CurrentVersion\App Paths\{name}"))? {
                return Ok(true);
            }
        }
    }
    Ok(false)
}

fn policy(path: &str, name: &str) -> Result<Option<RegValue>> {
    RegistryScope::System.read(&RegPath::parse(path)?, name)
}

impl Engine {
    pub fn available(&self, tweak: &Tweak) -> Result<bool> {
        if tweak.is_retired() {
            return Ok(false);
        }
        if self.scope != RegistryScope::System {
            return Ok(true);
        }
        let id = tweak.id.as_str();
        if !supports_build(id, version(&self.os_build)) {
            return Ok(false);
        }
        let policy_system = r"HKLM\SOFTWARE\Microsoft\Windows\CurrentVersion\Policies\System";
        let supported = match id {
            "consumer-features" => supports_consumer_policies(&edition()?),
            "start-menu-recommendations" => !edition()?.starts_with("Core"),
            "hiber" => crate::power::firmware_supports_hibernation(),
            "wpbt" => {
                // SAFETY: a null output buffer requests only the ACPI table size.
                unsafe { GetSystemFirmwareTable(ACPI, u32::from_le_bytes(*b"WPBT"), None) > 0 }
            }
            "battery-percentage" => {
                use windows::Win32::System::Power::{GetPwrCapabilities, SYSTEM_POWER_CAPABILITIES};
                let mut caps = SYSTEM_POWER_CAPABILITIES::default();
                // SAFETY: caps is a valid out parameter.
                unsafe { GetPwrCapabilities(&mut caps) && caps.SystemBatteriesPresent }
            }
            "sudo-mode" => crate::win::system32("sudo.exe").is_file()
                && policy(r"HKLM\SOFTWARE\Policies\Microsoft\Windows\Sudo", "Enabled")?.is_none(),
            "brave-debloat" => registered_application("brave.exe")?,
            "edge-debloat" => registered_application("msedge.exe")?,
            "remove-edge" => crate::native::edge_uninstaller_available()?,
            "remove-one-drive" => crate::native::onedrive_setup().is_some() && (
                registered_application("OneDrive.exe")?
                || [r"%LocalAppData%\Microsoft\OneDrive\OneDrive.exe", r"%ProgramFiles%\Microsoft OneDrive\OneDrive.exe",
                    r"%ProgramFiles(x86)%\Microsoft OneDrive\OneDrive.exe"].iter()
                    .any(|path| std::path::Path::new(&crate::win::expand_env(path)).is_file())),
            "new-outlook" => registered_application("OUTLOOK.EXE")?
                && present(r"HKCU\SOFTWARE\Microsoft\Office\16.0\Outlook")?,
            "verbose-logon" => !matches!(policy(policy_system, "DisableStatusMessages")?, Some(RegValue::DWord(1))),
            "disable-lockscreen" => !matches!(policy(policy_system, "DisableCAD")?, Some(RegValue::DWord(0))),
            "aero-shake" => policy(r"HKCU\Software\Policies\Microsoft\Windows\Explorer", "NoWindowMinimizingShortcuts")?.is_none(),
            "hide-settings-home" => policy(r"HKLM\SOFTWARE\Microsoft\Windows\CurrentVersion\Policies\Explorer", "SettingsPageVisibility")?.is_none(),
            "add-ult-perf" => crate::power::supports_custom_plans(),
            "remove-ult-perf" => !crate::power::ultimate_copies()?.is_empty(),
            _ => true,
        };
        Ok(supported)
    }

    pub(super) fn supports_entry(&self, id: &str, entry: &RegistryEntry) -> Result<bool> {
        if self.scope != RegistryScope::System {
            return Ok(true);
        }
        match id {
            "disable-windows-ads" if matches!(entry.name.as_str(),
                "DisableCloudOptimizedContent" | "DisableConsumerAccountStateContent"
            ) => Ok(supports_consumer_policies(&edition()?)),
            "remove-home-and-gallery" if entry.name == "System.IsPinnedToNameSpaceTree" => {
                present(&entry.path.replacen(r"HKCU\Software\Classes", "HKCR", 1))
            }
            _ => Ok(true),
        }
    }

    pub(super) fn system_check(&self, id: &str) -> Result<Option<(&'static str, bool)>> {
        if self.scope != RegistryScope::System {
            return Ok(None);
        }
        use crate::native::state;
        Ok(match id {
            "hiber" => Some(("Hibernation file absent", state::hiber_file_type()? == 0)),
            "teredo" => Some(("Teredo disabled", state::teredo_mode()? == 4)),
            "reserved-storage" if crate::sysinfo::is_elevated() =>
                Some(("Reserved storage disabled", !crate::dism::DismSession::online()?.reserved_storage()?)),
            "disable-vbs" => crate::wmi::vbs_status()?.map(|s| ("VBS disabled after restart", s == 0)),
            "disable-bit-locker" if crate::sysinfo::is_elevated() =>
                Some(("BitLocker fully decrypted", crate::wmi::system_volume_status()? == 0)),
            _ => None,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn supported_builds_and_editions() {
        for major in [26100, 26200] {
            assert!(!supports_build("battery-percentage", (major, 7018)));
            assert!(supports_build("battery-percentage", (major, 7019)));
        }
        assert!(!supports_build("sudo-mode", version("22631.4500")));
        assert!(supports_build("sudo-mode", version("26100.1")));
        assert!(!supports_build("start-menu-recommendations", version("22000.0")));
        assert!(!supports_consumer_policies("Professional"));
        assert!(!supports_consumer_policies("CoreSingleLanguage"));
        assert!(supports_consumer_policies("EnterpriseS"));
        assert!(supports_consumer_policies("EducationN"));
    }
}
