// Made by Nordan
//! Power plans through PowrProf and System Restore through srclient.

use crate::dynlib::DynLib;
use crate::error::{EngineError, Result};
use crate::win::{LocalGuard, from_wide, pcwstr, wide};
use windows::Win32::System::Power::*;
use windows::Win32::System::Restore::*;
use windows::core::{BOOL, GUID, PCWSTR};

/// Template GUID shipped with Windows for Ultimate Performance.
pub const ULTIMATE_PERFORMANCE: GUID = GUID::from_u128(0xe9a42b02_d5df_448d_aa00_03f14749eb61);
#[cfg(test)]
const BALANCED: GUID = GUID::from_u128(0x381b4222_f694_41f0_9685_ff5bb260df2e);
const ULTIMATE_NAME: &str = "Ultimate Performance";

fn check(status: windows::Win32::Foundation::WIN32_ERROR, operation: &'static str, target: &str) -> Result<()> {
    if status.is_ok() { Ok(()) } else { Err(EngineError::win32(operation, target, status.0)) }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PowerScheme {
    pub guid: GUID,
    pub name: String,
}

pub fn active_scheme() -> Result<GUID> {
    let mut pointer = core::ptr::null_mut();
    // SAFETY: `pointer` is a valid out pointer. The result is LocalAlloc'd.
    let status = unsafe { PowerGetActiveScheme(None, &mut pointer) };
    check(status, "PowerGetActiveScheme", "active scheme")?;
    let _guard = LocalGuard(pointer.cast());
    // SAFETY: On success the pointer references a GUID.
    Ok(unsafe { *pointer })
}

fn friendly_name(guid: &GUID) -> String {
    let mut size = 0u32;
    // SAFETY: A null buffer asks for the size.
    let _ = unsafe { PowerReadFriendlyName(None, Some(guid), None, None, None, &mut size) };
    let mut units = vec![0u16; (size as usize).div_ceil(2)];
    // SAFETY: `units` holds at least `size` bytes.
    let status =
        unsafe { PowerReadFriendlyName(None, Some(guid), None, None, Some(units.as_mut_ptr().cast()), &mut size) };
    if status.is_ok() { from_wide(&units) } else { String::new() }
}

pub fn schemes() -> Result<Vec<PowerScheme>> {
    let mut found = Vec::new();
    for index in 0u32.. {
        let mut guid = GUID::zeroed();
        let mut size = size_of::<GUID>() as u32;
        // SAFETY: `guid` provides `size` writable bytes.
        let status = unsafe {
            PowerEnumerate(None, None, None, ACCESS_SCHEME, index, Some((&raw mut guid).cast()), &mut size)
        };
        const NO_MORE_ITEMS: u32 = 259;
        if status.0 == NO_MORE_ITEMS {
            break;
        }
        check(status, "PowerEnumerate", "schemes")?;
        found.push(PowerScheme { guid, name: friendly_name(&guid) });
    }
    Ok(found)
}

// A duplicate made by a user gets another GUID, even if they copy our description.
const OWNED_PLAN: GUID = GUID::from_u128(0xdb198e7f_fed9_4403_aa71_9e43cb5e0fd3);
const ORIGIN: &str = "WindowCraft Ultimate Performance. Previous power plan ";

fn previous_guid(description: &str) -> Option<GUID> {
    let guid = GUID::try_from(description.strip_prefix(ORIGIN)?).ok()?;
    (guid != OWNED_PLAN && guid != GUID::zeroed()).then_some(guid)
}

fn owned_plan() -> Result<Option<(PowerScheme, GUID)>> {
    let Some(plan) = schemes()?.into_iter().find(|p| p.guid == OWNED_PLAN) else { return Ok(None) };
    let mut buffer = [0u16; 256];
    let mut size = size_of_val(&buffer) as u32;
    // SAFETY: size covers the writable UTF-16 array and the scheme GUID is live.
    let status = unsafe {
        PowerReadDescription(None, Some(&OWNED_PLAN), None, None, Some(buffer.as_mut_ptr().cast()), &mut size)
    };
    check(status, "PowerReadDescription", ULTIMATE_NAME)?;
    let previous = previous_guid(&from_wide(&buffer)).ok_or_else(|| {
        EngineError::Invalid("This power plan has no WindowCraft record. Manage it in Power Options.".into())
    })?;
    Ok(Some((plan, previous)))
}

pub fn ultimate_copies() -> Result<Vec<PowerScheme>> {
    Ok(owned_plan()?.map(|(plan, _)| plan).into_iter().collect())
}

pub fn supports_custom_plans() -> bool {
    let mut caps = SYSTEM_POWER_CAPABILITIES::default();
    // SAFETY: caps is writable for the duration of the call.
    unsafe { GetPwrCapabilities(&mut caps) && !caps.AoAc }
}

fn activate(guid: &GUID) -> Result<()> {
    // SAFETY: guid points to a scheme identifier for the duration of the call.
    check(unsafe { PowerSetActiveScheme(None, Some(guid)) }, "PowerSetActiveScheme", ULTIMATE_NAME)?;
    if active_scheme()? != *guid {
        return Err(EngineError::Invalid("Windows did not switch power plans".into()));
    }
    Ok(())
}

fn delete_owned() -> Result<()> {
    // SAFETY: only the fixed WindowCraft GUID can be passed here.
    check(unsafe { PowerDeleteScheme(None, &OWNED_PLAN) }, "PowerDeleteScheme", ULTIMATE_NAME)
}

pub fn enable_ultimate_performance() -> Result<()> {
    if !supports_custom_plans() {
        return Err(EngineError::Unsupported("The current standby model does not support this plan".into()));
    }
    let previous = active_scheme()?;
    let create = owned_plan()?.is_none();
    if previous == OWNED_PLAN {
        return Ok(());
    }
    if create {
        // A non-null destination selects our GUID and leaves an existing scheme alone.
        let mut guid = OWNED_PLAN;
        let mut destination = &raw mut guid;
        // SAFETY: both pointers are valid and we supply the destination storage.
        let status = unsafe { PowerDuplicateScheme(None, &ULTIMATE_PERFORMANCE, &mut destination) };
        check(status, "PowerDuplicateScheme", ULTIMATE_NAME)?;
    }
    let description: Vec<_> = wide(format!("{ORIGIN}{previous:?}")).into_iter().flat_map(u16::to_le_bytes).collect();
    // SAFETY: description is a NUL-terminated UTF-16 byte slice.
    let status = unsafe { PowerWriteDescription(None, &OWNED_PLAN, None, None, &description) };
    let result = check(status, "PowerWriteDescription", ULTIMATE_NAME).and_then(|()| activate(&OWNED_PLAN));
    if result.is_err() && create {
        if active_scheme()? == OWNED_PLAN {
            activate(&previous)?;
        }
        delete_owned()?;
    }
    result
}

pub fn remove_ultimate_performance() -> Result<()> {
    let (_, previous) = owned_plan()?.ok_or_else(|| {
        EngineError::NotFound("No WindowCraft power plan. Manage other plans in Power Options.".into())
    })?;
    if active_scheme()? == OWNED_PLAN {
        if !schemes()?.iter().any(|plan| plan.guid == previous) {
            return Err(EngineError::Invalid("The previous plan is gone. Select another plan in Power Options first.".into()));
        }
        activate(&previous)?;
    }
    delete_owned()
}

pub const RESTORE_DESCRIPTION: &str = "WindowCraft Automatic Restore Point";

/// Creates a restore point on the system drive, enabling protection first.
pub fn create_restore_point() -> Result<()> {
    with_restore_interval(&crate::registry::RegistryScope::System, record_restore_point)
}

fn with_restore_interval(scope: &crate::registry::RegistryScope, create: impl FnOnce() -> Result<()>) -> Result<()> {
    use crate::registry::{RegPath, RegValue};
    let path = RegPath::parse(r"HKLM\SOFTWARE\Microsoft\Windows NT\CurrentVersion\SystemRestore")?;
    let name = "SystemRestorePointCreationFrequency";
    let before = scope.read(&path, name)?;
    let temporary = RegValue::DWord(0);
    if before.as_ref() == Some(&temporary) {
        return create();
    }
    scope.write(&path, name, &temporary)?;
    let result = create();
    if scope.read(&path, name)?.as_ref() == Some(&temporary) {
        scope.write_opt(&path, name, before.as_ref())?;
    }
    result
}

fn record_restore_point() -> Result<()> {
    type EnableSr = unsafe extern "system" fn(PCWSTR) -> u32;

    let library = DynLib::load("srclient.dll")?;
    let drive = std::env::var("SystemDrive").unwrap_or_else(|_| "C:".to_owned());
    let root = wide(format!("{drive}\\"));
    // SAFETY: EnableSR takes one wide drive path and returns a Win32 code.
    if let Ok(enable) = unsafe { library.symbol::<EnableSr>(c"EnableSR") } {
        // SAFETY: `root` is null-terminated. Already-enabled is not an error
        // worth surfacing, because SRSetRestorePointW reports the real outcome.
        let _ = unsafe { enable(pcwstr(&root)) };
    }

    let mut description = [0u16; 256];
    for (slot, unit) in description.iter_mut().zip(RESTORE_DESCRIPTION.encode_utf16()) {
        *slot = unit;
    }
    let mut info = RESTOREPOINTINFOW {
        dwEventType: BEGIN_SYSTEM_CHANGE,
        dwRestorePtType: MODIFY_SETTINGS,
        llSequenceNumber: 0,
        szDescription: description,
    };
    let mut status = STATEMGRSTATUS::default();
    // SAFETY: Both structures are valid for the call.
    let started: BOOL = unsafe { SRSetRestorePointW(&info, &mut status) };
    if !started.as_bool() || status.nStatus.0 != 0 {
        let code = status.nStatus.0;
        return Err(EngineError::win32("SRSetRestorePointW", RESTORE_DESCRIPTION, code));
    }
    if status.llSequenceNumber <= 0 {
        return Err(EngineError::Invalid("System Restore did not return a restore point number".into()));
    }
    info.dwEventType = END_SYSTEM_CHANGE;
    info.llSequenceNumber = status.llSequenceNumber;
    // SAFETY: As above, closing the sequence opened by the first call.
    let finished: BOOL = unsafe { SRSetRestorePointW(&info, &mut status) };
    if !finished.as_bool() || status.nStatus.0 != 0 {
        let code = status.nStatus.0;
        return Err(EngineError::win32("SRSetRestorePointW", RESTORE_DESCRIPTION, code));
    }
    Ok(())
}

/// True when the firmware offers S4, the sleep state hibernation needs.
/// When the question cannot be answered it says yes, so powercfg decides.
pub fn firmware_supports_hibernation() -> bool {
    let mut capabilities = SYSTEM_POWER_CAPABILITIES::default();
    // SAFETY: The structure is owned here and outlives the call.
    if unsafe { GetPwrCapabilities(&mut capabilities) } { capabilities.SystemS4 } else { true }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn restore_point_failure_restores_the_original_interval() {
        use crate::registry::{RegPath, RegValue};
        let sandbox = crate::testing::Sandbox::new("restoreinterval");
        let path = RegPath::parse(r"HKLM\SOFTWARE\Microsoft\Windows NT\CurrentVersion\SystemRestore").unwrap();
        let name = "SystemRestorePointCreationFrequency";
        for before in [None, Some(RegValue::DWord(90)), Some(RegValue::DWord(0))] {
            sandbox.scope.write_opt(&path, name, before.as_ref()).unwrap();
            let result = with_restore_interval(&sandbox.scope, || {
                assert_eq!(sandbox.scope.read(&path, name)?, Some(RegValue::DWord(0)));
                Err(EngineError::Cancelled)
            });
            assert!(result.is_err());
            assert_eq!(sandbox.scope.read(&path, name).unwrap(), before);
        }
    }

    #[test]
    fn hibernation_support_can_be_asked() {
        // Any answer is valid; the call must simply work on this machine.
        let _ = firmware_supports_hibernation();
    }

    #[test]
    fn only_a_recorded_previous_plan_is_accepted() {
        assert_eq!(previous_guid(&format!("{ORIGIN}{BALANCED:?}")), Some(BALANCED));
        assert_eq!(previous_guid(&format!("{ORIGIN}{OWNED_PLAN:?}")), None);
        assert_eq!(previous_guid(ULTIMATE_NAME), None);
        assert_eq!(previous_guid(&format!("{ORIGIN}invalid")), None);
    }

    #[test]
    fn copies_never_include_builtin_plans_or_the_template() {
        const BUILT_IN: [GUID; 3] = [
            BALANCED,
            GUID::from_u128(0x8c5e7fda_e8bf_4a96_9a85_a6e23a8c635c),
            GUID::from_u128(0xa1841308_3541_4fab_bc81_f71556f20b4a),
        ];
        for scheme in ultimate_copies().unwrap() {
            assert!(!BUILT_IN.contains(&scheme.guid), "{} is a built-in plan", scheme.name);
            assert_ne!(scheme.guid, ULTIMATE_PERFORMANCE);
        }
    }

    #[test]
    fn active_scheme_is_listed() {
        let active = active_scheme().unwrap();
        let schemes = schemes().unwrap();
        assert!(!schemes.is_empty());
        assert!(schemes.iter().any(|scheme| scheme.guid == active));
        assert!(schemes.iter().all(|scheme| !scheme.name.is_empty()));
    }
}
