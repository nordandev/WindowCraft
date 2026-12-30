// Made by Nordan
//! Driver export, deduplication and injection.

use crate::error::{IsoError, Result};
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use windowcraft_engine::dism::{DismSession, DriverInfo};
use windowcraft_engine::jobs::JobContext;

/// Classes that must exist in `boot.wim` so Setup can see the target disk.
pub const BOOT_CLASSES: [&str; 2] = ["SCSIAdapter", "HDC"];

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct InfFacts {
    pub class: String,
    /// `(year, month, day)` from `DriverVer`.
    pub date: (u32, u32, u32),
    pub version: Vec<u32>,
}

/// Reads `Class` and `DriverVer` from INF text. Lines may be UTF-16 on disk;
/// callers pass decoded text.
pub fn parse_inf(text: &str) -> Option<InfFacts> {
    let mut class = String::new();
    let mut driver_ver = None;
    for raw in text.lines() {
        let line = raw.split(';').next().unwrap_or_default().trim();
        let Some((key, value)) = line.split_once('=') else { continue };
        let (key, value) = (key.trim(), value.trim().trim_matches('"'));
        if key.eq_ignore_ascii_case("Class") && class.is_empty() {
            class = value.to_owned();
        } else if key.eq_ignore_ascii_case("DriverVer") && driver_ver.is_none() {
            driver_ver = Some(value.to_owned());
        }
    }

    let driver_ver = driver_ver?;
    let (date, version) = driver_ver.split_once(',')?;
    let mut parts = date.trim().split(['/', '-']).map(|p| p.trim().parse::<u32>().ok());
    let (month, day, year) = (parts.next()??, parts.next()??, parts.next()??);
    if parts.next().is_some() || class.is_empty() || !(1..=12).contains(&month) || !(1..=31).contains(&day) {
        return None;
    }
    let version = version.trim().split('.').map(|part| part.trim().parse().ok()).collect::<Option<Vec<_>>>()?;
    Some(InfFacts { class, date: (year, month, day), version })
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DriverPackage {
    /// Folder holding the `.inf`, `.sys` and catalog files.
    pub directory: PathBuf,
    pub inf: PathBuf,
    pub facts: InfFacts,
}

impl DriverPackage {
    pub fn is_boot_critical(&self) -> bool {
        BOOT_CLASSES.iter().any(|class| class.eq_ignore_ascii_case(&self.facts.class))
    }

    fn key(&self) -> String {
        self.inf.to_string_lossy().to_lowercase()
    }
}

/// Driver Store folders distinguish packages that share an INF name but support different hardware.
pub fn deduplicate(packages: Vec<DriverPackage>) -> Vec<DriverPackage> {
    let mut newest: HashMap<String, DriverPackage> = HashMap::new();
    for package in packages {
        let key = package.key();
        match newest.get(&key) {
            Some(current)
                if (current.facts.date, &current.facts.version) >= (package.facts.date, &package.facts.version) => {}
            _ => {
                newest.insert(key, package);
            }
        }
    }
    let mut unique: Vec<DriverPackage> = newest.into_values().collect();
    unique.sort_by(|a, b| a.inf.cmp(&b.inf));
    unique
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DriverTarget {
    pub inf: PathBuf,
    pub boot: bool,
    pub install: bool,
    pub sha256: String,
}

fn read_inf(path: &Path) -> Result<InfFacts> {
    let bytes = std::fs::read(path).map_err(|e| IsoError::io(path.display().to_string(), e))?;
    parse_inf(&windowcraft_engine::process::decode(&bytes))
        .ok_or_else(|| IsoError::Invalid(format!("Cannot read Class and DriverVer from {}", path.display())))
}

fn package_from(
    info: &DriverInfo, root: &Path, copied: &mut HashSet<PathBuf>, context: Option<&JobContext>,
) -> Result<DriverPackage> {
    let path = &info.inf_path;
    let invalid = || IsoError::Invalid(format!("Invalid Driver Store path {}", path.display()));
    let directory = path.parent().ok_or_else(invalid)?;
    let folder = directory.file_name().ok_or_else(invalid)?;
    let filename = path.file_name().ok_or_else(invalid)?;
    let facts = read_inf(path)?;
    let exported = root.join(folder);
    if !copied.contains(directory) {
        if exported.exists() {
            return Err(IsoError::Invalid(format!("Driver destination already exists: {}", exported.display())));
        }
        crate::pipeline::copy_tree(directory, &exported, context)?;
        copied.insert(directory.to_owned());
    }
    let inf = exported.join(filename);
    if !inf.is_file() {
        return Err(invalid());
    }
    Ok(DriverPackage { inf, directory: exported, facts })
}

fn stops_export(error: &IsoError) -> bool {
    match error {
        IsoError::Engine(windowcraft_engine::EngineError::Cancelled) => true,
        IsoError::Io { source, .. } => source.kind() == std::io::ErrorKind::StorageFull
            || matches!(source.raw_os_error(), Some(39 | 112)), // ERROR_HANDLE_DISK_FULL and ERROR_DISK_FULL
        _ => false,
    }
}

fn export_packages(
    drivers: &[DriverInfo], root: &Path, context: Option<&JobContext>,
) -> Result<(Vec<DriverPackage>, Vec<String>)> {
    let mut packages = Vec::new();
    let mut warnings = Vec::new();
    let mut copied = HashSet::new();
    for driver in drivers.iter().filter(|info| !info.in_box) {
        if let Some(context) = context {
            context.cancel.check()?;
        }
        match package_from(driver, root, &mut copied, context) {
            Ok(package) => packages.push(package),
            Err(error) if stops_export(&error) => return Err(error),
            Err(error) => warnings.push(format!("Skipped driver {}. {error}", driver.inf_path.display())),
        }
    }
    Ok((deduplicate(packages), warnings))
}

pub(crate) fn stage(state: &mut crate::BuildState, root: &Path, context: &JobContext) -> Result<Vec<DriverPackage>> {
    let architecture = windowcraft_engine::sysinfo::query()?.architecture;
    if architecture == "unknown" || !state.edition.architecture.eq_ignore_ascii_case(architecture) {
        return Err(IsoError::Invalid(format!(
            "Cannot inject {architecture} drivers into a {} image", state.edition.architecture
        )));
    }
    let drivers = DismSession::online()?.drivers()?;
    crate::pipeline::remove_media(root)?;
    let (packages, warnings) = export_packages(&drivers, root, Some(context))?;
    for warning in warnings {
        state.push_warning(warning);
    }
    state.drivers.clear();
    for package in &packages {
        context.cancel.check()?;
        let inf = package.inf.strip_prefix(root).map_err(|e| IsoError::Invalid(e.to_string()))?;
        state.drivers.push(DriverTarget {
            inf: inf.to_owned(),
            sha256: windowcraft_engine::download::sha256_file(&package.inf)?,
            install: true,
            boot: package.is_boot_critical(),
        });
    }
    if !state.drivers.iter().any(|target| target.boot) {
        state.push_warning("No third-party storage driver was exported. Check that the image supports the disk controller.");
    }
    Ok(packages)
}

pub(crate) fn boot_packages(targets: &[DriverTarget], root: &Path) -> Result<Vec<DriverPackage>> {
    targets.iter().filter(|target| target.boot).map(|target| {
        let mut parts = target.inf.components();
        if !matches!((parts.next(), parts.next(), parts.next()),
            (Some(std::path::Component::Normal(_)), Some(std::path::Component::Normal(_)), None)) {
            return Err(IsoError::Invalid("Invalid staged driver path".into()));
        }
        let inf = root.join(&target.inf);
        let facts = read_inf(&inf)?;
        let directory = inf.parent().ok_or_else(|| IsoError::Invalid("Missing driver directory".into()))?.to_owned();
        let package = DriverPackage { inf, directory, facts };
        if !target.install || !package.is_boot_critical()
            || windowcraft_engine::download::sha256_file(&package.inf)? != target.sha256
        {
            return Err(IsoError::Invalid(format!("Staged driver changed: {}", package.inf.display())));
        }
        Ok(package)
    }).collect()
}

/// Injects packages into a mounted image.
pub fn inject(mount: &Path, packages: &[DriverPackage]) -> Result<usize> {
    let session = DismSession::image(mount)?;
    let mut injected = 0;
    for package in packages {
        session.add_driver(&package.inf)?;
        injected += 1;
    }
    Ok(injected)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn package(name: &str, class: &str, date: (u32, u32, u32), version: &[u32]) -> DriverPackage {
        DriverPackage {
            directory: PathBuf::from(name),
            inf: PathBuf::from(format!(r"C:\export\{name}")),
            facts: InfFacts { class: class.to_owned(), date, version: version.to_vec() },
        }
    }

    #[test]
    fn parses_inf_metadata() {
        let inf = "[Version]\r\nSignature = \"$Windows NT$\"\r\nClass=SCSIAdapter ; storage\r\n\
                   ClassGuid={4D36E97B-E325-11CE-BFC1-08002BE10318}\r\nDriverVer = 04/12/2024, 10.1.20.3\r\n";
        let facts = parse_inf(inf).unwrap();
        assert_eq!(facts.class, "SCSIAdapter");
        assert_eq!(facts.date, (2024, 4, 12));
        assert_eq!(facts.version, [10, 1, 20, 3]);
    }

    #[test]
    fn inf_without_driver_ver_is_rejected() {
        assert!(parse_inf("[Version]\nClass=Net\n").is_none());
        assert!(parse_inf("DriverVer = garbage").is_none());
    }

    #[test]
    fn comments_do_not_leak_into_values() {
        let facts = parse_inf(";Class=Wrong\nClass=Net\nDriverVer=01/02/2023,1.0\n").unwrap();
        assert_eq!(facts.class, "Net");
    }

    #[test]
    fn utf16_inf_files_decode() {
        let mut bytes = vec![0xFF, 0xFE];
        bytes.extend("Class=Net".encode_utf16().flat_map(u16::to_le_bytes));
        assert_eq!(windowcraft_engine::process::decode(&bytes), "Class=Net");
    }

    #[test]
    fn deduplication_keeps_the_newest_date_then_version() {
        let packages = vec![
            package("net.inf", "Net", (2022, 1, 1), &[1, 0]),
            package("net.inf", "Net", (2024, 1, 1), &[1, 0]),
            package("net.inf", "Net", (2023, 1, 1), &[9, 0]),
            package("gpu.inf", "Display", (2024, 1, 1), &[1, 0]),
            package("gpu.inf", "Display", (2024, 1, 1), &[2, 0]),
        ];
        let unique = deduplicate(packages);
        assert_eq!(unique.len(), 2);
        let net = unique.iter().find(|p| p.facts.class == "Net").unwrap();
        assert_eq!(net.facts.date, (2024, 1, 1));
        let gpu = unique.iter().find(|p| p.facts.class == "Display").unwrap();
        assert_eq!(gpu.facts.version, [2, 0]);
    }

    #[test]
    fn storage_drivers_are_boot_critical() {
        let packages = [
            package("nvme.inf", "SCSIAdapter", (2024, 1, 1), &[1]),
            package("sata.inf", "hdc", (2024, 1, 1), &[1]),
            package("net.inf", "Net", (2024, 1, 1), &[1]),
        ];
        assert_eq!(packages.each_ref().map(DriverPackage::is_boot_critical), [true, true, false]);
    }

    #[test]
    fn a_full_disk_or_cancellation_must_not_look_like_a_bad_driver() {
        let error = |code| IsoError::io("driver.inf", std::io::Error::from_raw_os_error(code));
        assert!(stops_export(&error(112)));
        assert!(stops_export(&error(39)));
        assert!(stops_export(&IsoError::Engine(windowcraft_engine::EngineError::Cancelled)));
        assert!(!stops_export(&error(2)));
    }

    #[test]
    fn export_accounts_for_packages_with_shared_names_or_bad_sources() {
        let source = tempfile::tempdir().unwrap();
        let target = tempfile::tempdir().unwrap();
        let mut infos = Vec::new();
        for folder in ["nvme.inf_amd64_a", "nvme.inf_amd64_b", "malformed", "blocked"] {
            let directory = source.path().join(folder);
            std::fs::create_dir(&directory).unwrap();
            let inf_path = directory.join("nvme.inf");
            let body = if folder == "malformed" {
                "Class=HDC\nDriverVer=01/05/2024,1.x.2".into()
            } else {
                format!("Class=HDC\nDriverVer=01/05/2024,1.0\n[Models]\n%Disk%=Setup,PCI\\{folder}")
            };
            std::fs::write(&inf_path, body).unwrap();
            infos.push(DriverInfo { inf_path, in_box: false });
        }
        std::fs::write(target.path().join("blocked"), b"keep").unwrap();
        let (packages, warnings) = export_packages(&infos, target.path(), None).unwrap();
        assert_eq!(packages.len(), 2);
        assert_ne!(packages[0].inf, packages[1].inf);
        assert_eq!(warnings.len(), 2);
        assert!(warnings[0].contains("malformed"));
        assert!(warnings[1].contains("blocked"));
        assert_eq!(std::fs::read(target.path().join("blocked")).unwrap(), b"keep");
        assert!(packages.iter().all(DriverPackage::is_boot_critical));
    }

    #[test]
    fn copy_tree_preserves_structure() {
        let source = tempfile::tempdir().unwrap();
        let target = tempfile::tempdir().unwrap();
        std::fs::create_dir(source.path().join("sub")).unwrap();
        std::fs::write(source.path().join("a.inf"), b"a").unwrap();
        std::fs::write(source.path().join("sub/b.sys"), b"b").unwrap();
        crate::pipeline::copy_tree(source.path(), &target.path().join("pkg"), None).unwrap();
        assert_eq!(std::fs::read(target.path().join("pkg/sub/b.sys")).unwrap(), b"b");
    }
}
