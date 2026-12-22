// Made by Nordan
//! Read-only Windows image inventory exporter for diagnostics and catalog authoring.

use crate::error::{IsoError, Result};
use crate::mount::MountedIso;
use crate::pipeline::{self, IsoStep};
use crate::wim::{ImageInfo, WimFile};
use std::fmt::Write as _;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use windowcraft_engine::atomicfs::atomic_write;
use windowcraft_engine::dism::{
    CapabilityEntry, DismSession, FeatureEntry, MountedImage, PackageEntry, ProvisionedAppx, state as dism_state,
};
use windowcraft_engine::dism_exe::{Compression as DismCompression, export_image, mui_languages};
use windowcraft_engine::jobs::JobContext;
use windowcraft_engine::offline_hive::LoadedHive;
use windowcraft_engine::registry::{Key, RegPath, RegValue};

/// Collected metadata for a single Windows image edition.
#[derive(Debug, Clone, Default)]
pub struct InventoryData {
    pub edition: String,
    pub name: String,
    pub architecture: String,
    pub build: String,
    pub languages: Vec<String>,
    pub appx: Vec<ProvisionedAppx>,
    pub packages: Vec<PackageEntry>,
    pub capabilities: Vec<CapabilityEntry>,
    pub features: Vec<FeatureEntry>,
    pub services: Vec<(String, Option<u32>)>,
    pub winsxs: Vec<(String, u64)>,
}

/// Maps numeric `DismPackageFeatureState` values to fixed English labels.
pub fn dism_state_label(state: i32) -> &'static str {
    match state {
        dism_state::STATE_NOT_PRESENT => "NotPresent",
        dism_state::STATE_UNINSTALL_PENDING => "UninstallPending",
        dism_state::STATE_STAGED => "Staged",
        dism_state::STATE_REMOVED => "Removed",
        dism_state::STATE_INSTALLED => "Installed",
        dism_state::STATE_INSTALL_PENDING => "InstallPending",
        dism_state::STATE_SUPERSEDED => "Superseded",
        dism_state::STATE_PARTIALLY_INSTALLED => "PartiallyInstalled",
        _ => "Unknown",
    }
}

fn dir_size_bytes(path: &Path) -> u64 {
    let Ok(meta) = fs::symlink_metadata(path) else {
        return 0;
    };
    if meta.file_type().is_symlink() {
        return 0;
    }
    if meta.is_file() {
        return meta.len();
    }
    if meta.is_dir() {
        return fs::read_dir(path)
            .map(|entries| entries.flatten().map(|entry| dir_size_bytes(&entry.path())).sum())
            .unwrap_or(0);
    }
    0
}

/// Lists direct child folders of `winsxs_dir` with their recursive byte totals, largest first.
pub fn winsxs_folder_sizes(winsxs_dir: &Path) -> Result<Vec<(String, u64)>> {
    let Ok(entries) = fs::read_dir(winsxs_dir) else {
        return Ok(Vec::new());
    };
    let mut folders = Vec::new();
    for entry in entries.flatten() {
        let path = entry.path();
        let Ok(meta) = fs::symlink_metadata(&path) else { continue };
        if !meta.is_dir() || meta.file_type().is_symlink() {
            continue;
        }
        let name = entry.file_name().to_string_lossy().into_owned();
        let bytes = dir_size_bytes(&path);
        folders.push((name, bytes));
    }
    folders.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.cmp(&b.0)));
    Ok(folders)
}

/// Formats inventory data into plain UTF-8 text without a byte order mark.
pub fn format_inventory(data: &InventoryData) -> String {
    let mut out = String::new();
    let _ = writeln!(out, "WindowCraft Image Inventory");
    let _ = writeln!(out, "Version: {}", env!("CARGO_PKG_VERSION"));
    let _ = writeln!(out, "Name: {}", data.name);
    let _ = writeln!(out, "Edition: {}", data.edition);
    let _ = writeln!(out, "Architecture: {}", data.architecture);
    let _ = writeln!(out, "Build: {}", data.build);
    let _ = writeln!(out, "Languages: {}", data.languages.join(", "));
    out.push('\n');

    let _ = writeln!(out, "[Provisioned AppX] ({})", data.appx.len());
    let mut appx = data.appx.clone();
    appx.sort_by(|a, b| a.display_name.cmp(&b.display_name).then_with(|| a.package_name.cmp(&b.package_name)));
    for item in &appx {
        let _ = writeln!(out, "{} | {}", item.display_name, item.package_name);
    }
    out.push('\n');

    let _ = writeln!(out, "[Packages] ({})", data.packages.len());
    let mut packages = data.packages.clone();
    packages.sort_by(|a, b| a.name.cmp(&b.name));
    for item in &packages {
        let _ = writeln!(out, "{} | {}", item.name, dism_state_label(item.state));
    }
    out.push('\n');

    let _ = writeln!(out, "[Capabilities] ({})", data.capabilities.len());
    let mut capabilities = data.capabilities.clone();
    capabilities.sort_by(|a, b| a.name.cmp(&b.name));
    for item in &capabilities {
        let _ = writeln!(out, "{} | {}", item.name, dism_state_label(item.state));
    }
    out.push('\n');

    let _ = writeln!(out, "[Features] ({})", data.features.len());
    let mut features = data.features.clone();
    features.sort_by(|a, b| a.name.cmp(&b.name));
    for item in &features {
        let _ = writeln!(out, "{} | {}", item.name, dism_state_label(item.state));
    }
    out.push('\n');

    let _ = writeln!(out, "[Services] ({})", data.services.len());
    let mut services = data.services.clone();
    services.sort_by(|a, b| a.0.cmp(&b.0));
    for (name, start) in &services {
        match start {
            Some(value) => {
                let _ = writeln!(out, "{name} | Start={value}");
            }
            None => {
                let _ = writeln!(out, "{name} | Start=unknown");
            }
        }
    }
    out.push('\n');

    let _ = writeln!(out, "[WinSxS] ({})", data.winsxs.len());
    for (name, bytes) in &data.winsxs {
        let _ = writeln!(out, "{bytes} | {name}");
    }
    out
}

fn read_services_from_hive(mount: &Path) -> Result<Vec<(String, Option<u32>)>> {
    let hive_file = mount.join(r"Windows\System32\config\SYSTEM");
    let hive_name = format!("WC{}_INV_SYSTEM", std::process::id());
    let loaded = LoadedHive::load(&hive_file, &hive_name)?;
    let services_root = RegPath::parse(&format!("{}\\ControlSet001\\Services", loaded.root()))?;
    let mut list = Vec::new();
    if let Some(root_key) = Key::open(&services_root)? {
        for name in root_key.subkeys()? {
            let service_path = RegPath::parse(&format!("{}\\ControlSet001\\Services\\{name}", loaded.root()))?;
            let start = Key::open(&service_path)?
                .and_then(|key| key.read("Start").ok().flatten())
                .and_then(|value| match value {
                    RegValue::DWord(v) => Some(v),
                    _ => None,
                });
            list.push((name, start));
        }
    }
    loaded.unload()?;
    Ok(list)
}

struct RemoveDirOnDrop(PathBuf);

fn inventory_workspace(work: &Path) -> Result<RemoveDirOnDrop> {
    static NEXT: AtomicU64 = AtomicU64::new(0);
    let parent = work.join("inventory");
    fs::create_dir_all(&parent).map_err(|e| IsoError::io(parent.display().to_string(), e))?;
    loop {
        let next = NEXT.fetch_add(1, Ordering::Relaxed);
        let dir = parent.join(format!("export-{}-{next}", std::process::id()));
        match fs::create_dir(&dir) {
            Ok(()) => return Ok(RemoveDirOnDrop(dir)),
            Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => continue,
            Err(error) => return Err(IsoError::io(dir.display().to_string(), error)),
        }
    }
}

impl Drop for RemoveDirOnDrop {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
        if let Some(parent) = self.0.parent() {
            let _ = fs::remove_dir(parent);
        }
    }
}

/// Mounts the chosen edition read-only and writes its full inventory to `output_txt`.
pub fn export_inventory(
    source_iso: &Path,
    edition_index: u32,
    work: &Path,
    output_txt: &Path,
    context: &JobContext,
) -> Result<()> {
    export_inventory_checked(source_iso, edition_index, work, output_txt, context, None)
}

/// Check the edition shown in the picker before reading its components.
pub fn export_inventory_checked(
    source_iso: &Path,
    edition_index: u32,
    work: &Path,
    output_txt: &Path,
    context: &JobContext,
    selected: Option<&ImageInfo>,
) -> Result<()> {
    context.cancel.check().map_err(IsoError::Engine)?;
    let check_output = || crate::preflight::check_export(work, [source_iso], output_txt, "txt")
        .map_err(|issue| IsoError::Preflight(vec![issue]));
    check_output()?;
    pipeline::report_step(context, 0.05, IsoStep::ExportingInventory);

    let workspace = inventory_workspace(work)?;
    let inv_dir = &workspace.0;

    let mount_dir = inv_dir.join("mount");
    let scratch_dir = inv_dir.join("scratch");
    fs::create_dir_all(&mount_dir).map_err(|e| IsoError::io(mount_dir.display().to_string(), e))?;
    fs::create_dir_all(&scratch_dir).map_err(|e| IsoError::io(scratch_dir.display().to_string(), e))?;

    let mounted_iso = MountedIso::attach(source_iso)?;
    let install = pipeline::install_image(mounted_iso.root())
        .ok_or_else(|| IsoError::Invalid("no sources\\install.wim or install.esd in source ISO".to_owned()))?;

    let images = WimFile::open(&install)?.images()?;
    let chosen: ImageInfo = images
        .into_iter()
        .find(|img| img.index == edition_index)
        .ok_or_else(|| IsoError::Preflight(vec![crate::PreflightIssue::InvalidEdition { index: edition_index }]))?;
    crate::preflight::check_edition(selected, &chosen)?;

    context.cancel.check().map_err(IsoError::Engine)?;
    let is_esd = install.extension().and_then(|e| e.to_str()).is_some_and(|e| e.eq_ignore_ascii_case("esd"));
    let (wim_to_mount, mount_index) = if is_esd {
        let temp_wim = inv_dir.join("install.wim");
        export_image(&install, edition_index, &temp_wim, DismCompression::Fast, false, &scratch_dir, &context.cancel)?;
        (temp_wim, 1)
    } else {
        (install, edition_index)
    };

    pipeline::report_step(context, 0.25, IsoStep::MountingImage);
    let mounted = MountedImage::mount_read_only(&wim_to_mount, mount_index, &mount_dir)?;

    pipeline::report_step(context, 0.50, IsoStep::ExportingInventory);
    let (appx, packages, capabilities, features) = {
        let session = DismSession::image(mounted.path())?;
        let appx = session.provisioned_appx()?;
        let packages = session.packages()?;
        let capabilities = session.capabilities()?;
        let features = session.features()?;
        (appx, packages, capabilities, features)
    };

    context.cancel.check().map_err(IsoError::Engine)?;
    pipeline::report_step(context, 0.70, IsoStep::ExportingInventory);
    let services = read_services_from_hive(mounted.path())?;
    let languages = mui_languages(mounted.path());
    let winsxs = winsxs_folder_sizes(&mounted.path().join(r"Windows\WinSxS"))?;

    mounted.discard()?;
    drop(mounted_iso);

    let data = InventoryData {
        edition: chosen.edition,
        name: chosen.name,
        architecture: chosen.architecture,
        build: chosen.build,
        languages,
        appx,
        packages,
        capabilities,
        features,
        services,
        winsxs,
    };
    let text = format_inventory(&data);
    context.cancel.check().map_err(IsoError::Engine)?;
    check_output()?;
    if let Some(parent) = output_txt.parent()
        && !parent.as_os_str().is_empty()
    {
        fs::create_dir_all(parent).map_err(|e| IsoError::io(parent.display().to_string(), e))?;
    }
    atomic_write(output_txt, text.as_bytes())?;
    pipeline::report_step(context, 1.0, IsoStep::ExportingInventory);
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn inventory_cleanup_keeps_other_exports_and_preexisting_files() {
        let dir = tempfile::tempdir().unwrap();
        let parent = dir.path().join("inventory");
        fs::create_dir(&parent).unwrap();
        let existing = parent.join("previous.txt");
        fs::write(&existing, b"saved").unwrap();
        let first = inventory_workspace(dir.path()).unwrap();
        let second = inventory_workspace(dir.path()).unwrap();
        let path = first.0.join("scratch");
        fs::create_dir(&path).unwrap();
        drop(first);
        assert!(!path.exists());
        assert!(second.0.exists());
        drop(second);
        assert_eq!(fs::read(existing).unwrap(), b"saved");
    }

    #[test]
    fn formatted_inventory_has_no_bom_and_contains_every_section() {
        let data = InventoryData {
            edition: "Professional".to_owned(),
            name: "Windows 11 Pro".to_owned(),
            architecture: "x64".to_owned(),
            build: "26100".to_owned(),
            languages: vec!["en-US".to_owned(), "pl-PL".to_owned()],
            appx: vec![ProvisionedAppx {
                display_name: "Microsoft.BingNews".to_owned(),
                package_name: "Microsoft.BingNews_1.0".to_owned(),
            }],
            packages: vec![PackageEntry {
                name: "Microsoft-Windows-Test-Package".to_owned(),
                state: dism_state::STATE_INSTALLED,
                release_type: 0,
            }],
            capabilities: vec![CapabilityEntry {
                name: "Language.OCR~~~en-US~0.0.1.0".to_owned(),
                state: dism_state::STATE_STAGED,
            }],
            features: vec![FeatureEntry {
                name: "Recall".to_owned(),
                state: dism_state::STATE_INSTALLED,
            }],
            services: vec![("WinDefend".to_owned(), Some(2))],
            winsxs: vec![("Catalogs".to_owned(), 4096)],
        };
        let text = format_inventory(&data);
        assert!(!text.starts_with('\u{FEFF}'), "header must be BOM-less UTF-8");
        assert!(text.starts_with("WindowCraft Image Inventory"));
        assert!(text.contains("Edition: Professional"));
        assert!(text.contains("Microsoft.BingNews | Microsoft.BingNews_1.0"));
        assert!(text.contains("Microsoft-Windows-Test-Package | Installed"));
        assert!(text.contains("Language.OCR~~~en-US~0.0.1.0 | Staged"));
        assert!(text.contains("Recall | Installed"));
        assert!(text.contains("WinDefend | Start=2"));
        assert!(text.contains("4096 | Catalogs"));
    }

    #[test]
    fn winsxs_folder_sizes_sorts_largest_first_and_skips_files() {
        let dir = tempfile::tempdir().unwrap();
        fs::create_dir_all(dir.path().join("small")).unwrap();
        fs::create_dir_all(dir.path().join("large/sub")).unwrap();
        fs::write(dir.path().join("small/a.bin"), vec![0u8; 10]).unwrap();
        fs::write(dir.path().join("large/sub/b.bin"), vec![0u8; 500]).unwrap();
        fs::write(dir.path().join("top_file.txt"), vec![0u8; 9999]).unwrap();

        let sizes = winsxs_folder_sizes(dir.path()).unwrap();
        assert_eq!(sizes, vec![("large".to_owned(), 500), ("small".to_owned(), 10)]);
    }
}
