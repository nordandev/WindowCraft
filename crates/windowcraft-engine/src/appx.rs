// Made by Nordan
//! AppX and MSIX packages through WinRT, without `Get-AppxPackage`.

use crate::error::{EngineError, Result};
use crate::jobs::CancelToken;
use crate::registry::{RegPath, RegistryScope};
use crate::win::{ComApartment, wildcard_match};
use windows_collections::IIterable;
use windows::Management::Deployment::{DeploymentOptions, PackageManager, PackageVolume, RemovalOptions};
use windows::Win32::Foundation::HANDLE;
use windows::Win32::Security::Authorization::ConvertSidToStringSidW;
use windows::Win32::Security::{GetTokenInformation, TOKEN_QUERY, TOKEN_USER, TokenUser};
use windows::Win32::System::Threading::{GetCurrentProcess, OpenProcessToken};
use windows::core::{HSTRING, PWSTR};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct InstalledPackage {
    pub name: String,
    pub full_name: String,
    pub family_name: String,
}

fn fail(operation: &'static str, target: &str, error: &windows::core::Error) -> EngineError {
    EngineError::windows(operation, target, error)
}

fn collect(
    iterable: impl IntoIterator<Item = windows::ApplicationModel::Package>,
    include: impl Fn(&str) -> bool,
) -> Result<Vec<InstalledPackage>> {
    let identity = |e: windows::core::Error| fail("Package.Id", "AppX", &e);
    let mut found = Vec::new();
    for package in iterable {
        let id = package.Id().map_err(identity)?;
        let name = id.Name().map_err(identity)?.to_string();
        if !include(&name) {
            continue;
        }
        found.push(InstalledPackage {
            name,
            full_name: id.FullName().map_err(identity)?.to_string(),
            family_name: id.FamilyName().map_err(identity)?.to_string(),
        });
    }
    Ok(found)
}

fn registered(manager: &PackageManager, package: &InstalledPackage) -> Result<bool> {
    let users = manager.FindUsers(&HSTRING::from(&package.full_name))
        .map_err(|e| fail("FindUsers", &package.name, &e))?;
    for user in users {
        let state = user.InstallState().map_err(|e| fail("InstallState", &package.name, &e))?;
        if state == windows::Management::Deployment::PackageInstallState::Installed {
            return Ok(true);
        }
    }
    Ok(false)
}

fn check_deployment(
    operation: &'static str, target: &str,
    result: windows::core::Result<windows::Management::Deployment::DeploymentResult>,
) -> Result<()> {
    result.and_then(|outcome| outcome.ExtendedErrorCode()?.ok()).map_err(|e| fail(operation, target, &e))
}

/// Packages for the current user. Works without elevation.
pub fn installed() -> Result<Vec<InstalledPackage>> {
    installed_matching(|_| true)
}

fn installed_matching(include: impl Fn(&str) -> bool) -> Result<Vec<InstalledPackage>> {
    let _apartment = ComApartment::enter()?;
    let manager = PackageManager::new().map_err(|e| fail("PackageManager", "AppX", &e))?;
    let packages = manager
        .FindPackagesByUserSecurityId(&HSTRING::new())
        .map_err(|e| fail("FindPackagesByUserSecurityId", "AppX", &e))?;
    collect(packages, include)
}

/// A successful removal request can leave a protected package registered.
/// Staged files alone do not count as an installed app.
pub(crate) fn still_installed(patterns: &[&str]) -> Result<Option<String>> {
    let matches = |name: &str| patterns.iter().any(|pattern| wildcard_match(pattern, name));
    if !crate::sysinfo::is_elevated() {
        return Ok(installed_matching(matches)?.into_iter().next().map(|p| p.name));
    }
    let _apartment = ComApartment::enter()?;
    let manager = PackageManager::new().map_err(|e| fail("PackageManager", "AppX", &e))?;
    let packages = manager.FindPackages().map_err(|e| fail("FindPackages", "AppX", &e))?;
    for package in collect(packages, matches)? {
        if registered(&manager, &package)? {
            return Ok(Some(package.name));
        }
    }
    Ok(None)
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct RemovalReport {
    pub removed: usize,
    pub deprovisioned: usize,
}

fn provisioned(manager: &PackageManager, pattern: &str) -> Result<std::collections::BTreeSet<String>> {
    let packages = manager.FindProvisionedPackages().map_err(|e| fail("FindProvisionedPackages", pattern, &e))?;
    Ok(collect(packages, |name| wildcard_match(pattern, name))?.into_iter()
        .map(|p| p.family_name)
        .collect())
}

/// Counts registered packages separately from the families provisioned for new accounts.
pub fn remove_checked(pattern: &str, cancel: &CancelToken) -> Result<RemovalReport> {
    cancel.check()?;
    if wildcard_match(pattern, "Microsoft.Windows.DevHome") {
        return Err(EngineError::Unsupported("Windows Advanced Settings is protected".into()));
    }
    let _apartment = ComApartment::enter()?;
    let manager = PackageManager::new().map_err(|e| fail("PackageManager", "AppX", &e))?;
    let families = provisioned(&manager, pattern)?;
    let packages = manager.FindPackages().map_err(|e| fail("FindPackages", pattern, &e))?;
    let mut matching = Vec::new();
    for package in collect(packages, |name| wildcard_match(pattern, name))? {
        cancel.check()?;
        if registered(&manager, &package)? {
            matching.push(package);
        }
    }

    for package in &matching {
        cancel.check()?;
        let removal = manager.RemovePackageWithOptionsAsync(
            &HSTRING::from(&package.full_name), RemovalOptions::RemoveForAllUsers,
        ).and_then(|op| op.join());
        check_deployment("RemovePackageAsync", &package.name, removal)?;
    }
    if !families.is_empty() {
        let remaining = provisioned(&manager, pattern)?;
        for family in families.intersection(&remaining) {
            cancel.check()?;
            let result = manager.DeprovisionPackageForAllUsersAsync(&HSTRING::from(family)).and_then(|op| op.join());
            check_deployment("DeprovisionPackageForAllUsersAsync", family, result)?;
        }
        if let Some(family) = provisioned(&manager, pattern)?.first() {
            return Err(EngineError::Invalid(format!("{family} remains provisioned for new accounts")));
        }
    }
    if let Some(name) = still_installed(&[pattern])? {
        return Err(EngineError::Invalid(format!("{name} is still registered for an existing account")));
    }
    Ok(RemovalReport { removed: matching.len(), deprovisioned: families.len() })
}

pub fn remove(pattern: &str, cancel: &CancelToken) -> Result<usize> {
    remove_checked(pattern, cancel).map(|report| report.removed)
}

/// Re-registers an installed package by family name.
pub fn register_family(family: &str) -> Result<()> {
    let _apartment = ComApartment::enter()?;
    let manager = PackageManager::new().map_err(|e| fail("PackageManager", family, &e))?;
    let operation = manager
        .RegisterPackageByFamilyNameAndOptionalPackagesAsync(
            &HSTRING::from(family),
            None::<&IIterable<HSTRING>>,
            DeploymentOptions::ForceApplicationShutdown,
            None::<&PackageVolume>,
            None::<&IIterable<HSTRING>>,
        )
        .map_err(|e| fail("RegisterPackageByFamilyNameAsync", family, &e))?;
    check_deployment("RegisterPackageByFamilyNameAsync", family, operation.join())
}

/// Text SID of the current user.
pub fn current_user_sid() -> Result<String> {
    let mut token = HANDLE::default();
    // SAFETY: The pseudo-handle is always valid and `token` is an out pointer.
    unsafe { OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &mut token) }
        .map_err(|e| fail("OpenProcessToken", "current process", &e))?;
    let token = crate::win::HandleGuard(token);

    let mut size = 0;
    // SAFETY: A null buffer asks for the size, so the expected error is ignored.
    let _ = unsafe { GetTokenInformation(token.raw(), TokenUser, None, 0, &mut size) };
    let mut storage = vec![0u64; (size as usize).div_ceil(8)];
    // SAFETY: `storage` provides `size` aligned, writable bytes.
    unsafe { GetTokenInformation(token.raw(), TokenUser, Some(storage.as_mut_ptr().cast()), size, &mut size) }
        .map_err(|e| fail("GetTokenInformation", "current process", &e))?;

    let user = storage.as_ptr().cast::<TOKEN_USER>();
    let mut text = PWSTR::null();
    // SAFETY: The buffer holds a TOKEN_USER, and the output string is
    // LocalAlloc'd and moved into a guard below.
    unsafe { ConvertSidToStringSidW((*user).User.Sid, &mut text) }
        .map_err(|e| fail("ConvertSidToStringSidW", "current user", &e))?;
    let _guard = crate::win::LocalGuard::pwstr(text);
    // SAFETY: On success `text` is a valid null-terminated string.
    Ok(unsafe { crate::win::from_pcwstr(windows::core::PCWSTR(text.0)) })
}

/// Registers a package under `EndOfLife`, which stops Windows reinstalling it.
pub fn mark_end_of_life(pattern: &str) -> Result<()> {
    let sid = current_user_sid()?;
    for package in installed_matching(|name| wildcard_match(pattern, name))? {
        let path = RegPath::parse(&format!(
            r"HKLM\SOFTWARE\Microsoft\Windows\CurrentVersion\Appx\AppxAllUserStore\EndOfLife\{sid}\{}",
            package.full_name
        ))?;
        drop(RegistryScope::System.open_for_write(&path)?);
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lists_packages_for_the_current_user() {
        let packages = installed().unwrap();
        assert!(!packages.is_empty());
        assert!(packages.iter().all(|package| !package.name.is_empty()));
        assert!(packages.iter().all(|package| !package.full_name.is_empty()));
        assert!(packages.iter().all(|package| !package.family_name.is_empty()));
        assert!(packages.iter().all(|package| package.full_name.starts_with(&package.name)));
        let name = &packages[0].name;
        let matching = installed_matching(|candidate| candidate == name).unwrap();
        assert!(!matching.is_empty() && matching.iter().all(|package| package.name == *name));
    }

    #[test]
    fn reads_the_current_user_sid() {
        assert!(current_user_sid().unwrap().starts_with("S-1-5-"));
    }

    #[test]
    fn collect_returns_empty_list_when_given_no_packages() {
        assert!(collect(std::iter::empty(), |_| true).unwrap().is_empty());
    }

    #[test]
    fn fail_maps_access_denied_to_needs_elevation_and_preserves_other_hresults() {
        let denied = windows::core::Error::from_hresult(windows::core::HRESULT(0x8007_0005_u32.cast_signed()));
        let err = fail("FindPackages", "AppX", &denied);
        assert!(matches!(&err, EngineError::NeedsElevation(detail) if detail == "FindPackages on AppX"));

        let missing = windows::core::Error::from_hresult(windows::core::HRESULT(0x8007_0490_u32.cast_signed()));
        let err = fail("RemovePackageAsync", "Clipchamp", &missing);
        assert!(err.is_not_found());
        assert!(matches!(
            &err,
            EngineError::Win32 { operation: "RemovePackageAsync", target, code: 0x8007_0490, .. }
                if target == "Clipchamp"
        ));
    }

    #[test]
    fn mark_end_of_life_with_unmatched_pattern_performs_no_registry_writes() {
        mark_end_of_life("WindowCraft.DefinitelyNotInstalled.98765").unwrap();
    }
}
