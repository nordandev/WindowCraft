// Made by Nordan
//! ISO inputs must survive extraction, publication and work folder cleanup.

use super::{PreflightIssue, existing_anchor, volume_free_bytes};
use crate::report::report_path_for_iso;
use std::fs;
use std::os::windows::fs::MetadataExt;
use std::os::windows::io::AsRawHandle;
use std::path::{Path, PathBuf};
use windows::Win32::Foundation::HANDLE;
use windows::Win32::Storage::FileSystem::{
    BY_HANDLE_FILE_INFORMATION, FILE_ATTRIBUTE_REPARSE_POINT, GetFileInformationByHandle,
};

pub(crate) const WORK_DIRS: &[&str] = &["media", "stage", "mount", "boot_mount", "scratch", "updates", "drivers", "inventory"];
pub(crate) const WORK_FILES: &[&str] = &["oversized.iso", "build.json", "build.json.bak", "report.json", "report.json.bak"];

fn conflict(path: &Path) -> PreflightIssue {
    PreflightIssue::UnsafePath { path: path.display().to_string() }
}

fn resolved(path: &Path) -> Result<PathBuf, PreflightIssue> {
    let full = std::path::absolute(path).map_err(|_| conflict(path))?;
    let anchor = existing_anchor(&full);
    let mut resolved = fs::canonicalize(&anchor).map_err(|_| conflict(path))?;
    resolved.push(full.strip_prefix(&anchor).map_err(|_| conflict(path))?);
    Ok(PathBuf::from(resolved.to_string_lossy().to_lowercase()))
}

fn identity(path: &Path) -> Result<Option<(u32, u32, u32)>, PreflightIssue> {
    let file = match fs::File::open(path) {
        Ok(file) => file,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(_) => return Err(conflict(path)),
    };
    let mut info = BY_HANDLE_FILE_INFORMATION::default();
    // SAFETY: file owns this handle until the call returns and info is writable.
    unsafe { GetFileInformationByHandle(HANDLE(file.as_raw_handle()), &mut info) }.map_err(|_| conflict(path))?;
    Ok(Some((info.dwVolumeSerialNumber, info.nFileIndexHigh, info.nFileIndexLow)))
}

fn reserved(path: &Path, work: &Path) -> bool {
    let Ok(relative) = path.strip_prefix(work) else { return false };
    let Some(name) = relative.iter().next().and_then(|s| s.to_str()) else { return true };
    WORK_DIRS.contains(&name) || WORK_FILES.contains(&name)
        || matches!(name, "install.wim.parked" | "oversized.iso.partial")
}

/// Check an export before creating or cleaning any of the working directories.
pub fn check_export<'a>(
    work: &Path,
    inputs: impl IntoIterator<Item = &'a Path>,
    output: &Path,
    extension: &str,
) -> Result<(), PreflightIssue> {
    if !output.extension().is_some_and(|ext| ext.eq_ignore_ascii_case(extension)) {
        return Err(conflict(output));
    }
    check_paths(work, inputs, output, None)
}

pub(crate) fn check(
    work: &Path,
    source: &Path,
    updates: &[String],
    output: &Path,
    required: u64,
) -> Result<(), PreflightIssue> {
    let inputs = std::iter::once(source).chain(updates.iter().map(Path::new));
    crate::report::check_report_path(&work.join("report.json"))?;
    if output.as_os_str().is_empty() {
        return check_paths(work, inputs, output, None);
    }
    if !output.extension().is_some_and(|ext| ext.eq_ignore_ascii_case("iso")) {
        return Err(conflict(output));
    }
    let report = report_path_for_iso(output);
    check_paths(work, inputs, output, Some(&report))?;
    crate::report::check_report_path(&report)?;
    check_output_space(output, required)
}

pub(crate) fn check_output_space(output: &Path, required: u64) -> Result<(), PreflightIssue> {
    let parent = std::path::absolute(output).map_err(|_| conflict(output))?;
    let parent = parent.parent().ok_or_else(|| conflict(output))?;
    let available = volume_free_bytes(parent).ok_or_else(|| conflict(output))?;
    check_space(required, available)
}

fn check_paths<'a>(
    work: &Path,
    inputs: impl IntoIterator<Item = &'a Path>,
    output: &Path,
    report: Option<&Path>,
) -> Result<(), PreflightIssue> {
    let root = resolved(work)?;
    for item in WORK_DIRS.iter().chain(WORK_FILES) {
        let path = work.join(item);
        if fs::symlink_metadata(&path).is_ok_and(|m| m.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT.0 != 0) {
            return Err(conflict(&path));
        }
    }

    let mut targets = Vec::new();
    if !output.as_os_str().is_empty() {
        for target in std::iter::once(output).chain(report) {
            let path = resolved(target)?;
            if target == output && reserved(&path, &root) {
                return Err(conflict(output));
            }
            targets.push((target, path, identity(target)?));
        }
    }
    for input in inputs {
        let path = resolved(input)?;
        if reserved(&path, &root) {
            return Err(conflict(input));
        }
        let key = identity(input)?;
        for (target, destination, id) in &targets {
            if path == *destination || (key.is_some() && key == *id) {
                return Err(conflict(target));
            }
        }
    }
    Ok(())
}

fn check_space(required_bytes: u64, available_bytes: u64) -> Result<(), PreflightIssue> {
    if required_bytes > available_bytes {
        return Err(PreflightIssue::OutputSpace { required_bytes, available_bytes });
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rejects_aliases_and_cleanup_targets_but_allows_the_download_folder() {
        let dir = tempfile::tempdir().unwrap();
        let work = dir.path();
        let source = work.join("Win11.iso");
        fs::write(&source, b"source").unwrap();
        let alias = work.join("linked.iso");
        fs::hard_link(&source, &alias).unwrap();
        for output in ["linked.iso", r"temp\..\WIN11.iso", r"MEDIA\out.iso", "oversized.iso", "report.json"] {
            assert!(check(work, &source, &[], &work.join(output), 1).is_err(), "{output}");
        }
        assert!(check(work, &source, &[], &work.join("out").join("lite.iso"), 1).is_ok());
        assert!(check(work, &source, &[], Path::new(""), 0).is_ok());
        assert!(check(work, &work.join(r"stage\source.iso"), &[], Path::new(""), 0).is_err());
        assert!(check(work, &source, &[work.join(r"updates\kb.cab").display().to_string()], Path::new(""), 0).is_err());
        assert_eq!(fs::read(source).unwrap(), b"source");
    }

    #[test]
    fn exports_cannot_replace_the_image_updates_or_checkpoint_files() {
        let dir = tempfile::tempdir().unwrap();
        let work = dir.path();
        let image = work.join("Windows.iso");
        let update = work.join("patch.cab");
        fs::write(&image, b"image").unwrap();
        fs::write(&update, b"update").unwrap();
        fs::hard_link(&image, work.join("alias.txt")).unwrap();
        fs::hard_link(&update, work.join("alias.json")).unwrap();
        let check = |file: &str, ext: &str| check_export(work, [image.as_path(), &update], &work.join(file), ext);
        for (file, ext) in [
            ("Windows.iso", "txt"), ("alias.txt", "txt"), ("alias.json", "json"),
            ("build.json", "json"), (r"Inventory\data.txt", "txt"), ("recipe.iso", "json"),
        ] {
            assert!(check(file, ext).is_err(), "{file}");
        }
        assert!(check("inventory.TXT", "txt").is_ok());
        assert!(check("settings.json", "json").is_ok());
        assert_eq!(fs::read(image).unwrap(), b"image");
        assert_eq!(fs::read(update).unwrap(), b"update");
    }

    #[test]
    fn a_build_cannot_replace_an_unrelated_report_in_the_output_folder() {
        let dir = tempfile::tempdir().unwrap();
        let source = dir.path().join("source.iso");
        let output = dir.path().join("custom.iso");
        let report = report_path_for_iso(&output);
        fs::write(&source, b"source").unwrap();
        fs::write(&report, b"{}").unwrap();
        let check = check(&dir.path().join("work"), &source, &[], &output, 1);
        assert!(matches!(check, Err(PreflightIssue::ReportConflict { .. })));
        assert_eq!(fs::read(report).unwrap(), b"{}");
    }

    #[test]
    fn output_space_is_checked_independently_of_the_work_volume() {
        assert!(check_space(20, 100).is_ok());
        assert!(matches!(check_space(20, 10), Err(PreflightIssue::OutputSpace { .. })));
    }
}
