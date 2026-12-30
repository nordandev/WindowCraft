// Made by Nordan
//! Pre-build checks for elevation, NTFS, free space, DISM version and media layout.

pub(crate) mod paths;
pub use paths::check_export;

use crate::builder::BuildRequest;
use crate::mount::MountedIso;
use crate::recipe;
use crate::wim::{ImageInfo, WimFile};
use serde::{Deserialize, Serialize};
use std::fs;
use std::path::{Path, PathBuf};
use windows::Win32::Storage::FileSystem::{
    GetDiskFreeSpaceExW, GetVolumeInformationW, GetVolumeNameForVolumeMountPointW, GetVolumePathNameW,
};
use windowcraft_engine::dism::cleanup_mountpoints;
use windowcraft_engine::dism_exe::{dism_exe, dism_version};
use windowcraft_engine::offline_hive::unload_stale_hives;
use windowcraft_engine::sysinfo::is_elevated;
use windowcraft_engine::win::{from_wide, pcwstr, system32, wide};

/// Minimum DISM build required to service Windows 11 24H2 (26100) and newer images.
pub const MIN_DISM_BUILD_FOR_26100: u16 = 26_100;

/// One failed preflight condition. The app translates each variant for the UI.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum PreflightIssue {
    NotElevated,
    WorkNotNtfs { filesystem: String },
    UnsafePath { path: String },
    ReportConflict { path: String },
    OutputSpace { required_bytes: u64, available_bytes: u64 },
    InsufficientSpace { required_bytes: u64, available_bytes: u64 },
    DismMissing { detail: String },
    DismTooOld { dism_build: u16, image_build: u32 },
    SourceIsoMissing,
    MissingInstallImage,
    SplitInstallImage,
    InvalidEdition { index: u32 },
    EditionChanged,
    ServerEdition { edition_id: String },
    InvalidRecipe { detail: String },
    UpdateMissing { path: String },
    MissingWingetApps { names: String },
    ProfileArchitecture { app: String, image: String },
    CleanupFailed { detail: String },
}

impl PreflightIssue {
    /// Short English explanation for logs and tests.
    pub fn english(&self) -> String {
        match self {
            Self::NotElevated => "Administrator privileges are required.".to_owned(),
            Self::UnsafePath { path } => format!("Check that {path} is accessible and separate from the input and working files."),
            Self::OutputSpace { required_bytes, available_bytes } => format!(
                "The output drive needs {} MiB free and has {} MiB.", required_bytes.div_ceil(1 << 20), available_bytes >> 20
            ),
            Self::WorkNotNtfs { filesystem } => {
                format!("Work folder must be on NTFS; found {filesystem}.")
            }
            Self::InsufficientSpace { required_bytes, available_bytes } => {
                format!(
                    "Need at least {} MiB free on the work drive, only {} MiB available.",
                    required_bytes.div_ceil(1 << 20),
                    available_bytes >> 20
                )
            }
            Self::DismMissing { detail } => format!("Verified dism.exe was not found: {detail}"),
            Self::DismTooOld { dism_build, image_build } => {
                format!("DISM build {dism_build} cannot service image build {image_build}; build 26100 or newer is required.")
            }
            Self::SourceIsoMissing => "Source ISO file does not exist.".to_owned(),
            Self::MissingInstallImage => "Source media has no sources\\install.wim or sources\\install.esd.".to_owned(),
            Self::SplitInstallImage => "Split sources\\install.swm images are not supported.".to_owned(),
            Self::ReportConflict { path } => format!("Cannot replace {path} with an ISO report. Choose another output folder."),
            Self::InvalidEdition { index } => format!("Edition index {index} was not found in the install image."),
            Self::EditionChanged => "The selected edition changed. Open the ISO again.".to_owned(),
            Self::ServerEdition { edition_id } => format!("Windows Server edition {edition_id} is not supported."),
            Self::InvalidRecipe { detail } => format!("Recipe is invalid: {detail}"),
            Self::UpdateMissing { path } => format!("Update file not found: {path}"),
            Self::MissingWingetApps { names } => format!("WinGet cannot install {names} at first logon."),
            Self::ProfileArchitecture { app, image } => {
                format!("WindowCraft for {app} cannot run the bundled profile on {image}. Use WindowCraft for {image} or omit the profile.")
            }
            Self::CleanupFailed { detail } => format!("Failed to clean stale mounts or hives: {detail}"),
        }
    }
}

pub(crate) const APP_ARCH: &str = if cfg!(target_arch = "aarch64") { "ARM64" } else if cfg!(target_arch = "x86_64") { "x64" } else { "x86" };

// Setup runs a copy of the current executable at first logon. Windows 11
// on ARM64 can run the x64 build, but x64 Windows cannot run an ARM64 exe.
pub(crate) fn profile_architecture(app: &str, image: &str) -> Option<PreflightIssue> {
    let incompatible = (app == "ARM64" && image.eq_ignore_ascii_case("x64"))
        || (app != "x86" && image.eq_ignore_ascii_case("x86"));
    incompatible.then(|| PreflightIssue::ProfileArchitecture { app: app.to_owned(), image: image.to_owned() })
}

pub(crate) fn dism_api_build() -> windowcraft_engine::Result<u16> {
    // DismSession and MountedImage load this DLL from System32, even when
    // the command line tools come from a newer Windows ADK.
    dism_version(&system32("dismapi.dll")).map(|(_, _, build, _)| build)
}

pub(crate) fn check_edition(selected: Option<&ImageInfo>, actual: &ImageInfo) -> crate::error::Result<()> {
    if selected.is_some_and(|expected| expected != actual) {
        return Err(crate::IsoError::Preflight(vec![PreflightIssue::EditionChanged]));
    }
    Ok(())
}

impl std::fmt::Display for PreflightIssue {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.english())
    }
}

/// Pure facts gathered from the OS and source media, evaluated without side effects.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PreflightFacts {
    pub elevated: bool,
    pub filesystem: Option<String>,
    pub available_bytes: Option<u64>,
    pub source_iso_exists: bool,
    pub source_iso_bytes: u64,
    pub write_iso_on_work_volume: bool,
    pub updates_total_bytes: u64,
    pub missing_updates: Vec<String>,
    pub recipe_error: Option<String>,
    pub dism_build: Option<u16>,
    pub dism_error: Option<String>,
    pub media_checked: bool,
    pub has_install_image: bool,
    pub has_split_wim: bool,
    pub edition_index: u32,
    pub edition_id: Option<String>,
    pub image_build: Option<u32>,
}

/// Space for working files before accounting for the finished ISO.
pub fn required_free_bytes(source_iso_bytes: u64, updates_total_bytes: u64) -> u64 {
    source_iso_bytes.saturating_mul(2).saturating_add(updates_total_bytes.saturating_mul(3))
}

/// Evaluates collected preflight facts and returns every failed check.
pub fn evaluate(facts: &PreflightFacts) -> Vec<PreflightIssue> {
    let mut issues = Vec::new();

    if !facts.elevated {
        issues.push(PreflightIssue::NotElevated);
    }

    if let Some(detail) = &facts.recipe_error {
        issues.push(PreflightIssue::InvalidRecipe { detail: detail.clone() });
    }

    for path in &facts.missing_updates {
        issues.push(PreflightIssue::UpdateMissing { path: path.clone() });
    }

    match facts.filesystem.as_deref() {
        Some("NTFS") => {}
        Some(fs_name) => issues.push(PreflightIssue::WorkNotNtfs { filesystem: fs_name.to_owned() }),
        None => issues.push(PreflightIssue::WorkNotNtfs { filesystem: "unknown".to_owned() }),
    }

    let mut required = required_free_bytes(facts.source_iso_bytes, facts.updates_total_bytes);
    if facts.write_iso_on_work_volume {
        required = required.saturating_add(facts.source_iso_bytes);
    }
    match facts.available_bytes {
        Some(available) if available >= required => {}
        Some(available) => {
            issues.push(PreflightIssue::InsufficientSpace { required_bytes: required, available_bytes: available });
        }
        None if required > 0 => {
            issues.push(PreflightIssue::InsufficientSpace { required_bytes: required, available_bytes: 0 });
        }
        None => {}
    }

    if let Some(detail) = &facts.dism_error {
        issues.push(PreflightIssue::DismMissing { detail: detail.clone() });
    } else if facts.dism_build.is_none() {
        issues.push(PreflightIssue::DismMissing { detail: "version could not be read".to_owned() });
    }

    if !facts.source_iso_exists {
        issues.push(PreflightIssue::SourceIsoMissing);
    } else if !facts.media_checked {
        issues.push(PreflightIssue::MissingInstallImage);
    } else {
        if facts.has_split_wim {
            issues.push(PreflightIssue::SplitInstallImage);
        }
        if !facts.has_install_image {
            issues.push(PreflightIssue::MissingInstallImage);
        } else {
            match facts.edition_id.as_deref() {
                None => issues.push(PreflightIssue::InvalidEdition { index: facts.edition_index }),
                Some(edition) if edition.starts_with("Server") => {
                    issues.push(PreflightIssue::ServerEdition { edition_id: edition.to_owned() });
                }
                Some(_) => {}
            }
        }
    }

    if let (Some(dism_build), Some(image_build)) = (facts.dism_build, facts.image_build)
        && image_build >= u32::from(MIN_DISM_BUILD_FOR_26100)
        && dism_build < MIN_DISM_BUILD_FOR_26100
    {
        issues.push(PreflightIssue::DismTooOld { dism_build, image_build });
    }

    issues
}

/// Finds the nearest existing ancestor of `path` so Win32 volume queries work before `work` exists.
fn existing_anchor(path: &Path) -> PathBuf {
    for ancestor in path.ancestors() {
        if !ancestor.as_os_str().is_empty() && ancestor.exists() {
            return ancestor.to_path_buf();
        }
    }
    path.to_path_buf()
}

fn volume_root(path: &Path) -> Option<[u16; 260]> {
    let anchor = existing_anchor(&std::path::absolute(path).ok()?);
    let wide_anchor = wide(&anchor);
    let mut volume_root = [0u16; 260];
    // SAFETY: `wide_anchor` is null-terminated and `volume_root` is writable for its full length.
    unsafe { GetVolumePathNameW(pcwstr(&wide_anchor), &mut volume_root) }.ok()?;
    Some(volume_root)
}

fn volume_id(path: &Path) -> Option<String> {
    let root = volume_root(path)?;
    let mut name = [0u16; 50];
    // SAFETY: GetVolumePathNameW returned a terminated mount point. The output is writable.
    match unsafe { GetVolumeNameForVolumeMountPointW(pcwstr(&root), &mut name) } {
        Ok(()) => Some(from_wide(&name)),
        Err(_) => Some(from_wide(&root)), // Network shares can lack a volume GUID.
    }
}

pub(crate) fn same_volume(work: &Path, output: &Path) -> bool {
    let (Some(a), Some(b)) = (volume_id(work), volume_id(output)) else { return false };
    a.eq_ignore_ascii_case(&b)
}

fn writes_iso_on_work_volume(work: &Path, output: &Path, limit: Option<u64>) -> bool {
    // USB builds stop at the media tree. With a size limit the entire ISO is
    // written to work/oversized.iso before the actual size can be compared.
    !output.as_os_str().is_empty() && (limit.is_some() || same_volume(work, output))
}

/// Reads the file system name for the volume containing this path.
pub fn volume_filesystem(path: &Path) -> Option<String> {
    let volume_root = volume_root(path)?;
    let mut fs_name = [0u16; 64];
    // SAFETY: `volume_root` holds the null-terminated volume path written above; `fs_name` is writable.
    unsafe { GetVolumeInformationW(pcwstr(&volume_root), None, None, None, None, Some(&mut fs_name)) }.ok()?;

    let text = from_wide(&fs_name);
    if text.is_empty() { None } else { Some(text) }
}

/// Reads free bytes available to the caller on `path`'s volume.
pub fn volume_free_bytes(path: &Path) -> Option<u64> {
    let anchor = existing_anchor(path);
    let wide_anchor = wide(&anchor);
    let mut available = 0u64;
    // SAFETY: `wide_anchor` is null-terminated and `available` is a valid out pointer.
    unsafe { GetDiskFreeSpaceExW(pcwstr(&wide_anchor), Some(&mut available), None, None) }.ok()?;
    Some(available)
}

/// Checks whether `sources` holds any split `.swm` file (`install.swm`, `install2.swm`, ...).
pub fn has_split_install_wim(media: &Path) -> bool {
    let Ok(entries) = fs::read_dir(media.join("sources")) else {
        return false;
    };
    entries.flatten().any(|entry| {
        let name = entry.file_name().to_string_lossy().to_ascii_lowercase();
        name.starts_with("install") && name.ends_with(".swm")
    })
}

/// Inspects an already mounted or extracted media root for install image, edition, and build.
fn inspect_media(media: &Path, edition_index: u32) -> (bool, bool, Option<ImageInfo>) {
    let split = has_split_install_wim(media);
    let Some(install) = crate::pipeline::install_image(media) else {
        return (false, split, None);
    };
    let chosen = WimFile::open(&install)
        .ok()
        .and_then(|wim| wim.images().ok())
        .and_then(|images| images.into_iter().find(|img| img.index == edition_index));
    (true, split, chosen)
}

fn gather_facts(request: &BuildRequest, work: &Path) -> (PreflightFacts, Option<ImageInfo>) {
    let elevated = is_elevated();
    let recipe_error = recipe::validate(&request.recipe).err().map(|e| e.to_string());

    let mut updates_total_bytes = 0u64;
    let mut missing_updates = Vec::new();
    for item in &request.recipe.updates {
        match fs::metadata(item) {
            Ok(meta) if meta.is_file() => {
                updates_total_bytes = updates_total_bytes.saturating_add(meta.len());
            }
            _ => missing_updates.push(item.clone()),
        }
    }

    let (source_iso_exists, source_iso_bytes) = match fs::metadata(&request.source_iso) {
        Ok(meta) if meta.is_file() => (true, meta.len()),
        _ => (false, 0),
    };

    let filesystem = volume_filesystem(work);
    let available_bytes = volume_free_bytes(work);

    let (dism_build, dism_error) = match dism_exe() {
        Ok(exe) => match dism_version(&exe) {
            Ok((_, _, build, _)) => (Some(build), None),
            Err(err) => (None, Some(err.to_string())),
        },
        Err(err) => (None, Some(err.to_string())),
    };

    let mut media_checked = false;
    let mut has_install_image = false;
    let mut has_split_wim = false;
    let mut chosen_image = None;

    if source_iso_exists
        && let Ok(mounted) = MountedIso::attach(&request.source_iso)
    {
        media_checked = true;
        let (has_install, split, chosen) = inspect_media(mounted.root(), request.edition_index);
        has_install_image = has_install;
        has_split_wim = split;
        chosen_image = chosen;
    }

    let edition_id = chosen_image.as_ref().map(|img| img.edition.clone());
    let image_build = chosen_image.as_ref().and_then(|img| img.build.parse::<u32>().ok());

    let facts = PreflightFacts {
        elevated,
        filesystem,
        available_bytes,
        source_iso_exists,
        source_iso_bytes,
        write_iso_on_work_volume: writes_iso_on_work_volume(work, &request.output, request.recipe.iso_size_limit_bytes),
        updates_total_bytes,
        missing_updates,
        recipe_error,
        dism_build,
        dism_error,
        media_checked,
        has_install_image,
        has_split_wim,
        edition_index: request.edition_index,
        edition_id,
        image_build,
    };
    (facts, chosen_image)
}

/// Runs all read-only preflight checks and returns every failed condition.
pub fn preflight(request: &BuildRequest, work: &Path) -> Vec<PreflightIssue> {
    checked_facts(request, work).0
}

fn checked_facts(request: &BuildRequest, work: &Path) -> (Vec<PreflightIssue>, Option<ImageInfo>) {
    let (facts, image) = gather_facts(request, work);
    let mut issues = evaluate(&facts);
    if request.profile.is_some()
        && let Some(chosen) = &image
        && let Some(issue) = profile_architecture(APP_ARCH, &chosen.architecture)
    {
        issues.push(issue);
    }
    let bytes = facts.source_iso_bytes.min(request.recipe.iso_size_limit_bytes.unwrap_or(u64::MAX));
    if let Err(issue) = paths::check(work, &request.source_iso, &request.recipe.updates, &request.output, bytes) {
        issues.push(issue);
    }
    (issues, image)
}

/// Runs preflight checks and cleans stale hives and orphaned DISM mounts before starting a build.
pub(crate) fn run_stage_preflight(
    request: &BuildRequest,
    work: &Path,
) -> std::result::Result<Option<ImageInfo>, Vec<PreflightIssue>> {
    let (issues, chosen) = checked_facts(request, work);
    if !issues.is_empty() {
        return Err(issues);
    }
    if let Err(detail) = cleanup_stale_state() {
        return Err(vec![PreflightIssue::CleanupFailed { detail }]);
    }
    Ok(chosen)
}

/// Unloads stale `WC<pid>_*` registry hives and clears orphaned DISM mount points.
pub(crate) fn cleanup_stale_state() -> std::result::Result<(), String> {
    unload_stale_hives().map_err(|e| format!("unload_stale_hives: {e}"))?;
    cleanup_mountpoints().map_err(|e| format!("cleanup_mountpoints: {e}"))?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn passing_facts() -> PreflightFacts {
        PreflightFacts {
            elevated: true,
            filesystem: Some("NTFS".to_owned()),
            available_bytes: Some(30_000_000_000),
            source_iso_exists: true,
            source_iso_bytes: 5_000_000_000,
            write_iso_on_work_volume: false,
            updates_total_bytes: 1_000_000_000,
            missing_updates: Vec::new(),
            recipe_error: None,
            dism_build: Some(26_100),
            dism_error: None,
            media_checked: true,
            has_install_image: true,
            has_split_wim: false,
            edition_index: 6,
            edition_id: Some("Professional".to_owned()),
            image_build: Some(26_100),
        }
    }

    #[test]
    fn valid_facts_produce_no_issues() {
        assert!(evaluate(&passing_facts()).is_empty());
    }

    #[test]
    fn a_reused_index_does_not_authorize_another_build_or_edition() {
        let mut image = ImageInfo {
            index: 1, name: "Windows 11 Pro".into(), edition: "Professional".into(),
            architecture: "x64".into(), build: "26100".into(),
        };
        let selected = image.clone();
        assert!(check_edition(Some(&selected), &image).is_ok());
        image.build = "26300".into();
        assert!(check_edition(Some(&selected), &image).is_err());
        image.build = selected.build.clone();
        image.edition = "Core".into();
        assert!(check_edition(Some(&selected), &image).is_err());
    }

    #[test]
    fn non_ntfs_filesystem_is_rejected() {
        for fs_name in ["FAT32", "exFAT", "ReFS"] {
            let facts = PreflightFacts { filesystem: Some(fs_name.to_owned()), ..passing_facts() };
            assert_eq!(evaluate(&facts), vec![PreflightIssue::WorkNotNtfs { filesystem: fs_name.to_owned() }]);
        }
        let unknown = PreflightFacts { filesystem: None, ..passing_facts() };
        assert_eq!(evaluate(&unknown), vec![PreflightIssue::WorkNotNtfs { filesystem: "unknown".to_owned() }]);
    }

    #[test]
    fn disk_space_formula_requires_twice_iso_plus_triple_updates() {
        let required = required_free_bytes(5_000_000_000, 1_000_000_000);
        assert_eq!(required, 13_000_000_000);

        let exact = PreflightFacts { available_bytes: Some(required), ..passing_facts() };
        assert!(evaluate(&exact).is_empty());

        let short = PreflightFacts { available_bytes: Some(required - 1), ..passing_facts() };
        assert_eq!(
            evaluate(&short),
            vec![PreflightIssue::InsufficientSpace { required_bytes: required, available_bytes: required - 1 }]
        );
    }

    #[test]
    fn iso_output_and_work_files_must_fit_together() {
        let dir = tempfile::tempdir().unwrap();
        let work = dir.path().join("work");
        let output = dir.path().join("output").join("new.iso");
        assert!(writes_iso_on_work_volume(&work, &output, None));
        assert!(writes_iso_on_work_volume(&work, Path::new("other.iso"), Some(1)));
        assert!(!writes_iso_on_work_volume(&work, Path::new(""), Some(1)));
        let mut facts = PreflightFacts {
            available_bytes: Some(13_000_000_000), write_iso_on_work_volume: true, ..passing_facts()
        };
        assert_eq!(evaluate(&facts), [PreflightIssue::InsufficientSpace {
            required_bytes: 18_000_000_000, available_bytes: 13_000_000_000,
        }]);
        facts.available_bytes = Some(18_000_000_000);
        assert!(evaluate(&facts).is_empty());
        facts.source_iso_bytes = u64::MAX;
        assert!(matches!(evaluate(&facts).as_slice(), [PreflightIssue::InsufficientSpace { required_bytes: u64::MAX, .. }]));
    }

    #[test]
    fn dism_build_26100_required_only_for_26100_or_newer_images() {
        let old_dism_new_image =
            PreflightFacts { dism_build: Some(22_621), image_build: Some(26_100), ..passing_facts() };
        assert_eq!(
            evaluate(&old_dism_new_image),
            vec![PreflightIssue::DismTooOld { dism_build: 22_621, image_build: 26_100 }]
        );

        let old_dism_old_image =
            PreflightFacts { dism_build: Some(22_621), image_build: Some(22_631), ..passing_facts() };
        assert!(evaluate(&old_dism_old_image).is_empty());
    }

    #[test]
    fn server_editions_and_split_wims_are_rejected() {
        let server = PreflightFacts { edition_id: Some("ServerStandard".to_owned()), ..passing_facts() };
        assert_eq!(
            evaluate(&server),
            vec![PreflightIssue::ServerEdition { edition_id: "ServerStandard".to_owned() }]
        );

        let split = PreflightFacts { has_split_wim: true, ..passing_facts() };
        assert_eq!(evaluate(&split), vec![PreflightIssue::SplitInstallImage]);

        let no_install = PreflightFacts { has_install_image: false, ..passing_facts() };
        assert_eq!(evaluate(&no_install), vec![PreflightIssue::MissingInstallImage]);
    }

    #[test]
    fn non_elevated_and_missing_dism_accumulate_all_issues() {
        let facts = PreflightFacts {
            elevated: false,
            dism_build: None,
            dism_error: Some("missing".to_owned()),
            source_iso_exists: false,
            ..passing_facts()
        };
        let issues = evaluate(&facts);
        assert!(issues.contains(&PreflightIssue::NotElevated));
        assert!(issues.contains(&PreflightIssue::DismMissing { detail: "missing".to_owned() }));
        assert!(issues.contains(&PreflightIssue::SourceIsoMissing));
    }

    #[test]
    fn split_wim_detector_finds_swm_parts_case_insensitively() {
        let dir = tempfile::tempdir().unwrap();
        let sources = dir.path().join("sources");
        fs::create_dir_all(&sources).unwrap();
        assert!(!has_split_install_wim(dir.path()));

        fs::write(sources.join("INSTALL.SWM"), b"x").unwrap();
        assert!(has_split_install_wim(dir.path()));
    }

    #[test]
    fn real_temp_dir_queries_filesystem_and_free_space() {
        let dir = tempfile::tempdir().unwrap();
        let nested = dir.path().join("does-not-exist-yet").join("work");
        assert!(volume_filesystem(&nested).is_some());
        assert!(volume_free_bytes(&nested).is_some_and(|bytes| bytes > 0));
    }
}
