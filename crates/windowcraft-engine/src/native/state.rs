// Made by Nordan
//! System settings with a native read-back and a restorable previous value.

use super::*;
use serde::{Deserialize, Serialize};
use windows::core::w;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) enum Setting {
    Hibernate { file_type: u8, size_percent: u32 },
    ReservedStorage(bool),
    Teredo(u32),
}

pub(crate) fn teredo_mode() -> Result<u32> {
    let mode = wmi::query_number(r"ROOT\StandardCimv2",
        "SELECT Type FROM MSFT_NetTeredoConfiguration WHERE InstanceID='ActiveStore'", w!("Type"))?;
    mode.ok_or_else(|| EngineError::Unsupported("Teredo configuration is unavailable".into()))
}

fn teredo_argument(mode: u32) -> Result<&'static str> {
    match mode {
        0 => Ok("default"),
        4 => Ok("disabled"),
        // On current Windows 11, netsh client selects Automatic in the CIM provider.
        5 => Ok("client"),
        6 => Ok("enterpriseclient"),
        7 => Ok("natawareclient"),
        _ => Err(EngineError::Unsupported(format!("Cannot restore Teredo mode {mode}"))),
    }
}

pub(crate) fn set_teredo(mode: u32, cancel: &CancelToken) -> Result<()> {
    let args = ["interface", "teredo", "set", "state", teredo_argument(mode)?];
    run_ok(&system32("netsh.exe"), &args, cancel, SHORT)?;
    if teredo_mode()? != mode {
        return Err(EngineError::Invalid("The active Teredo mode did not change".into()));
    }
    Ok(())
}

pub(crate) fn set_reserved_storage(enabled: bool) -> Result<()> {
    let session = DismSession::online()?;
    if session.reserved_storage()? != enabled {
        session.set_reserved_storage(enabled)?;
        if session.reserved_storage()? != enabled {
            return Err(EngineError::Invalid("DISM did not change reserved storage".into()));
        }
    }
    Ok(())
}

pub(crate) fn hiber_file_type() -> Result<u8> {
    use windows::Win32::System::Power::{GetPwrCapabilities, SYSTEM_POWER_CAPABILITIES};
    let mut caps = SYSTEM_POWER_CAPABILITIES::default();
    // SAFETY: caps is writable until GetPwrCapabilities returns.
    if !unsafe { GetPwrCapabilities(&mut caps) } || !caps.SystemS4 {
        return Err(EngineError::Unsupported("This device does not report S4 support".into()));
    }
    match (caps.HiberFilePresent, caps.HiberFileType) {
        (false, _) => Ok(0),
        (true, kind @ (1 | 2)) => Ok(kind),
        _ => Err(EngineError::Unsupported("Unknown hibernation file type".into())),
    }
}

pub(crate) fn set_hibernation(enabled: bool, cancel: &CancelToken) -> Result<()> {
    if (hiber_file_type()? != 0) != enabled {
        let state = if enabled { "on" } else { "off" };
        run_ok(&system32("powercfg.exe"), &["/hibernate", state], cancel, SHORT)?;
        if (hiber_file_type()? != 0) != enabled {
            return Err(EngineError::Invalid("Windows did not change hibernation".into()));
        }
    }
    Ok(())
}

impl Setting {
    pub(crate) fn capture(op: &NativeOp) -> Result<Option<Self>> {
        Ok(Some(match op {
            NativeOp::Hibernate { .. } => {
                let key = RegPath::parse(r"HKLM\SYSTEM\CurrentControlSet\Control\Power")?;
                let size_percent = match RegistryScope::System.read(&key, "HiberFileSizePercent")? {
                    Some(crate::RegValue::DWord(value @ 0..=100)) => value,
                    None => 0,
                    _ => return Err(EngineError::Invalid("Invalid hibernation file size".into())),
                };
                Self::Hibernate { file_type: hiber_file_type()?, size_percent }
            }
            NativeOp::ReservedStorage { .. } => Self::ReservedStorage(DismSession::online()?.reserved_storage()?),
            NativeOp::Teredo { .. } => {
                let mode = teredo_mode()?;
                teredo_argument(mode)?;
                Self::Teredo(mode)
            }
            _ => return Ok(None),
        }))
    }

    pub(crate) fn restore(self) -> Result<()> {
        let cancel = CancelToken::new();
        match self {
            Self::Hibernate { file_type, size_percent } => {
                set_hibernation(file_type != 0, &cancel)?;
                if file_type != 0 {
                    let exe = system32("powercfg.exe");
                    let kind = if file_type == 1 { "reduced" } else { "full" };
                    if file_type == 1 {
                        run_ok(&exe, &["/hibernate", "/size", "0"], &cancel, SHORT)?;
                    }
                    run_ok(&exe, &["/hibernate", "/type", kind], &cancel, SHORT)?;
                    if file_type == 2 && (40..=100).contains(&size_percent) {
                        run_ok(&exe, &["/hibernate", "/size", &size_percent.to_string()], &cancel, SHORT)?;
                    }
                }
                if hiber_file_type()? != file_type {
                    return Err(EngineError::Invalid("Could not restore the hibernation file type".into()));
                }
                Ok(())
            }
            Self::ReservedStorage(enabled) => set_reserved_storage(enabled),
            Self::Teredo(mode) => {
                if teredo_mode()? == mode { Ok(()) } else { set_teredo(mode, &cancel) }
            }
        }
    }
}
