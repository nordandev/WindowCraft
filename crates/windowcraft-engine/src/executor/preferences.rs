// Made by Nordan
//! System preferences that share one registry value with other controls.

use super::*;
use windows::Win32::UI::Accessibility::{SKF_HOTKEYACTIVE, STICKYKEYS};
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::BOOL;

fn invalid(name: &str) -> EngineError {
    EngineError::Invalid(format!("Cannot interpret the current value of {name}"))
}

fn number(value: Option<&RegValue>, fallback: u32) -> Result<u32> {
    match value {
        Some(RegValue::String(raw)) => raw.parse().map_err(|_| invalid("flags")),
        Some(RegValue::DWord(value)) => Ok(*value),
        None => Ok(fallback),
        _ => Err(invalid("flags")),
    }
}

fn home_page(value: Option<&RegValue>, show: bool) -> Result<Option<RegValue>> {
    let rules = match value {
        Some(RegValue::String(text)) if !text.is_empty() => text.as_str(),
        None | Some(RegValue::String(_)) => "hide:",
        _ => return Err(invalid("SettingsPageVisibility")),
    };
    let (mode, list) = rules.split_once(':').ok_or_else(|| invalid("SettingsPageVisibility"))?;
    let only = mode.eq_ignore_ascii_case("showonly");
    if !only && !mode.eq_ignore_ascii_case("hide") {
        return Err(invalid("SettingsPageVisibility"));
    }
    let mut pages: Vec<_> = list.split(';').filter(|page| !page.is_empty()).collect();
    if only == show {
        if !pages.iter().any(|page| page.eq_ignore_ascii_case("home")) {
            pages.push("home");
        }
    } else {
        pages.retain(|page| !page.eq_ignore_ascii_case("home"));
    }
    if pages.is_empty() {
        if only {
            return Err(EngineError::Invalid("Home is the only allowed Settings page".into()));
        }
        Ok(None)
    } else {
        Ok(Some(RegValue::String(format!("{mode}:{}", pages.join(";")))))
    }
}

pub(super) fn merged_value(id: &str, live: Option<&RegValue>, target: Option<&RegValue>) -> Result<Option<RegValue>> {
    let string = |v: u32| Some(RegValue::String(v.to_string()));
    Ok(match id {
        "hide-settings-home" => return home_page(live, target.is_none()),
        "num-lock" => string((number(live, 0)? & !2) | (number(target, 0)? & 2)),
        "sticky-keys" => string((number(live, 510)? & !4) | (number(target, 0)? & 4)),
        "ipv46" => Some(RegValue::DWord((number(live, 0)? & !32) | (number(target, 0)? & 32))),
        "taskbar-search" if target == Some(&RegValue::DWord(1)) && matches!(live, Some(RegValue::DWord(2 | 3))) => live.cloned(),
        "mouse-acceleration" if number(target, 0)? > 0 && number(live, 0)? == 2 => string(2),
        _ => target.cloned(),
    })
}

pub(super) fn logical_target(id: &str, value: Option<&RegValue>) -> Result<Option<RegValue>> {
    if value.is_none() {
        return Ok(None);
    }
    match id {
        "hide-settings-home" => {
            if let Some(RegValue::String(text)) = value {
                let (mode, list) = text.split_once(':').ok_or_else(|| invalid("SettingsPageVisibility"))?;
                let contains = list.split(';').any(|p| p.eq_ignore_ascii_case("home"));
                if contains == mode.eq_ignore_ascii_case("hide") {
                    return Ok(Some(RegValue::String("hide:home".into())));
                }
            }
            Ok(None)
        }
        "num-lock" | "sticky-keys" | "ipv46" => merged_value(id, Some(&RegValue::DWord(0)), value),
        "taskbar-search" if matches!(value, Some(RegValue::DWord(2 | 3))) => Ok(Some(RegValue::DWord(1))),
        "mouse-acceleration" if number(value, 0)? == 2 => Ok(Some(RegValue::String("1".into()))),
        _ => Ok(value.cloned()),
    }
}

fn parameters<T>(action: SYSTEM_PARAMETERS_INFO_ACTION, size: u32, data: &mut T, write: bool) -> Result<()> {
    let flags = if write { SPIF_UPDATEINIFILE | SPIF_SENDCHANGE } else { SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS(0) };
    // SAFETY: Each caller supplies the structure or array specified for this action.
    unsafe { SystemParametersInfoW(action, size, Some(std::ptr::from_mut(data).cast()), flags) }
        .map_err(|e| EngineError::windows("SystemParametersInfoW", action.0.to_string(), &e))
}

fn sticky_keys() -> Result<STICKYKEYS> {
    let mut keys = STICKYKEYS { cbSize: size_of::<STICKYKEYS>() as u32, ..Default::default() };
    parameters(SPI_GETSTICKYKEYS, keys.cbSize, &mut keys, false)?;
    Ok(keys)
}

fn mouse() -> Result<[i32; 3]> {
    let mut values = [0; 3];
    parameters(SPI_GETMOUSE, 0, &mut values, false)?;
    Ok(values)
}

pub(super) fn live_value(id: &str) -> Result<Option<RegValue>> {
    let value = match id {
        "sticky-keys" => sticky_keys()?.dwFlags.0 & 0xffff,
        "mouse-acceleration" => mouse()?[2] as u32,
        "window-snapping" => {
            let mut active = BOOL::default();
            parameters(SPI_GETWINARRANGING, 0, &mut active, false)?;
            u32::from(active.as_bool())
        }
        _ => return Ok(None),
    };
    Ok(Some(RegValue::String(value.to_string())))
}

pub(super) fn set_live(id: &str, value: &RegValue) -> Result<()> {
    let n = number(Some(value), 0)?;
    match id {
        "sticky-keys" => {
            let mut keys = sticky_keys()?;
            let mask = SKF_HOTKEYACTIVE.0;
            keys.dwFlags.0 = (keys.dwFlags.0 & !mask) | (n & mask);
            parameters(SPI_SETSTICKYKEYS, keys.cbSize, &mut keys, true)?;
        }
        "mouse-acceleration" => {
            let mut values = mouse()?;
            values[2] = n as i32;
            parameters(SPI_SETMOUSE, 0, &mut values, true)?;
            if values != mouse()? {
                return Err(invalid("mouse thresholds"));
            }
        }
        "window-snapping" => {
            let enabled = u32::from(n != 0);
            // SAFETY: pvParam is a Boolean. Build 26300 reads uiParam, so pass the same flag in both.
            unsafe { SystemParametersInfoW(SPI_SETWINARRANGING, enabled, Some(enabled as usize as *mut _), SPIF_UPDATEINIFILE | SPIF_SENDCHANGE) }
                .map_err(|e| EngineError::windows("SystemParametersInfoW", id, &e))?;
        }
        _ => return Err(invalid(id)),
    }
    if logical_target(id, live_value(id)?.as_ref())? != logical_target(id, Some(value))? {
        return Err(EngineError::Invalid(format!("Windows did not apply {id}")));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn updates_only_the_home_page() {
        let raw = |s: &str| RegValue::String(s.into());
        assert_eq!(home_page(Some(&raw("hide:network;home;usb")), true).unwrap(), Some(raw("hide:network;usb")));
        assert_eq!(home_page(Some(&raw("showonly:usb;home;network")), false).unwrap(), Some(raw("showonly:usb;network")));
        assert_eq!(home_page(Some(&raw("showonly:usb")), true).unwrap(), Some(raw("showonly:usb;home")));
        assert!(home_page(Some(&raw("showonly:home")), false).is_err());
        assert!(home_page(Some(&raw("external:home")), true).is_err());
    }

    #[test]
    fn preserves_neighboring_flags() {
        let set = |id, was, wanted| merged_value(id, Some(&RegValue::DWord(was)), Some(&RegValue::DWord(wanted))).unwrap();
        assert_eq!(set("num-lock", 0x80000001, 2), Some(RegValue::String("2147483651".into())));
        assert_eq!(set("sticky-keys", 510, 0), Some(RegValue::String("506".into())));
        assert_eq!(set("ipv46", 1, 32), Some(RegValue::DWord(33)));
        assert_eq!(set("taskbar-search", 3, 1), Some(RegValue::DWord(3)));
    }
}
