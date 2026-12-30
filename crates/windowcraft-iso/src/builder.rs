// Made by Nordan
//! Offline Windows 11 ISO builder: 13-stage pipeline, checkpoints, resume, recovery and planning.

use crate::answer::{self, AnswerOptions};
use crate::drivers;
use crate::error::{IsoError, Result};
use crate::groups::{self, Mode};
use crate::isowrite::{IsoOptions, windows_boot_images, write_iso};
use crate::mount::MountedIso;
use crate::offline;
use crate::pipeline::{self, IsoStep};
use crate::preflight;
use crate::recipe::{self, Compression, Recipe};
use crate::report::{
    BUILD_STATE_FORMAT, BootWimSizes, BuildReport, BuildStage, BuildState, BuildStatus, EditionSummary, PlannedAction,
    UpdateDigest, report_path_for_iso,
};
use crate::wim::ImageInfo;
use std::fs;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};
use windowcraft_config::{Catalog, Profile};
use windowcraft_engine::EngineError;
use windowcraft_engine::dism::{DismSession, MountedImage, cleanup_mountpoints, state as dism_state};
use windowcraft_engine::dism_exe::{self, Compression as DismCompression, dism_exe, export_image, mui_languages};
use windowcraft_engine::download::{TransferProgress, sha256_file};
use windowcraft_engine::jobs::{CancelToken, JobContext};
use windowcraft_engine::offline_hive::{LoadedHive, unload_stale_hives};
use windowcraft_engine::process;

const BOOT_IMAGE_INDEX: u32 = 2;
const UPDATE_MAX_PASSES: usize = 3;
const DISCARD_TIMEOUT: Duration = Duration::from_secs(10 * 60);

/// Input parameters for a fresh offline ISO build.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BuildRequest {
    pub source_iso: PathBuf,
    pub edition_index: u32,
    pub recipe: Recipe,
    /// Empty for a media-only build that goes to a USB drive.
    pub output: PathBuf,
    pub keep_working_files: bool,
    /// Apps from the Applications page that the installed system gets at first logon.
    pub profile: Option<Profile>,
}

/// Allowed adjustments when resuming an interrupted or size-limited build.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ResumeChanges {
    pub output: Option<PathBuf>,
    pub keep_working_files: Option<bool>,
    pub compression: Option<Compression>,
    pub remove_size_limit: bool,
}

/// Summary of `work/build.json` for the UI to offer Resume or Recover.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ResumeInfo {
    pub status: BuildStatus,
    pub stage_reached: BuildStage,
    pub mode: Mode,
    pub edition: String,
    pub output: PathBuf,
    pub compression: Compression,
    pub keep_working_files: bool,
    pub review_groups: Vec<String>,
    pub has_mounted_image: bool,
    pub oversized_bytes: Option<u64>,
    pub size_limit_bytes: Option<u64>,
    pub can_resume: bool,
    pub needs_recovery: bool,
}

/// Decision for the optional ISO size cap.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SizeLimitDecision {
    Publish,
    ExceedsLimit { actual: u64, limit: u64 },
}

/// Decides whether an ISO of `actual_bytes` may be published under `limit`.
pub fn decide_size_limit(actual_bytes: u64, limit: Option<u64>) -> SizeLimitDecision {
    match limit {
        Some(limit) if actual_bytes > limit => SizeLimitDecision::ExceedsLimit { actual: actual_bytes, limit },
        _ => SizeLimitDecision::Publish,
    }
}

/// Copy thread pool size: Turbo caps at 8, normal mode caps at 4.
pub fn copy_thread_count(turbo: bool, cores: usize) -> usize {
    let cap = if turbo { 8 } else { 4 };
    cores.min(cap).max(1)
}

/// Working image compression for Stage 3 (`work/stage/install.wim`).
pub fn working_image_compression(recipe: &Recipe) -> DismCompression {
    if (recipe.options.turbo && recipe.mode == Mode::Core) || recipe.compression == Compression::Fast {
        DismCompression::Fast
    } else {
        DismCompression::Max
    }
}

/// Final media compression and destination filename for Stage 10.
fn final_export_spec(compression: Compression) -> (&'static str, DismCompression) {
    match compression {
        Compression::Recovery => (r"sources\install.esd", DismCompression::Recovery),
        Compression::Max => (r"sources\install.wim", DismCompression::Max),
        Compression::Fast => (r"sources\install.wim", DismCompression::Fast),
    }
}

/// Orders update files so servicing stack updates (`ssu` in filename) run first.
pub fn order_updates<T, F>(items: Vec<T>, name_of: F) -> Vec<T>
where
    F: Fn(&T) -> &str,
{
    let (mut ssu, rest): (Vec<T>, Vec<T>) =
        items.into_iter().partition(|item| name_of(item).to_ascii_lowercase().contains("ssu"));
    ssu.extend(rest);
    ssu
}

/// `Windows\System32\Winpeshl.ini` staged in `boot.wim` when a selected group needs legacy Setup.
pub fn winpeshl_ini() -> &'static str {
    "[LaunchApps]\r\n%SYSTEMROOT%\\System32\\wpeinit.exe\r\n%SYSTEMROOT%\\System32\\wc-setup.cmd\r\n"
}

/// `Windows\System32\wc-setup.cmd` launched by `Winpeshl.ini` to start classic `sources\setup.exe`.
pub fn legacy_setup_cmd() -> &'static str {
    concat!(
        "@echo off\r\n",
        "for %%D in (C D E F G H I J K L M N O P Q R S T U V W X Y Z) do (\r\n",
        "    if exist \"%%D:\\sources\\install.wim\" if exist \"%%D:\\sources\\setup.exe\" (\r\n",
        "        \"%%D:\\sources\\setup.exe\"\r\n",
        "        exit /b %ERRORLEVEL%\r\n",
        "    )\r\n",
        "    if exist \"%%D:\\sources\\install.esd\" if exist \"%%D:\\sources\\setup.exe\" (\r\n",
        "        \"%%D:\\sources\\setup.exe\"\r\n",
        "        exit /b %ERRORLEVEL%\r\n",
        "    )\r\n",
        ")\r\n",
        "\"X:\\sources\\setup.exe\"\r\n",
    )
}

/// Builds a read-only English plan of every removal group selected by `recipe` for `image`.
pub fn plan(recipe: &Recipe, image: &ImageInfo) -> Vec<PlannedAction> {
    let selected_ids = recipe::selected_groups(recipe);
    let reset_base = offline::should_reset_base(recipe, &selected_ids);
    let mut actions = Vec::with_capacity(selected_ids.len() + usize::from(!reset_base));

    for id in selected_ids {
        let Some(group) = groups::group(id) else { continue };
        let disable_only = offline::is_group_disable_only(group, recipe);
        let title = groups::english_title(&group.id);
        let title = if title.is_empty() { group.id.clone() } else { title.to_owned() };

        let mut items = Vec::new();
        if !disable_only {
            for appx in &group.appx {
                items.push(format!("Remove AppX matching prefix {appx}"));
            }
            for cap in &group.capabilities {
                items.push(format!("Remove capability matching prefix {cap}"));
            }
            for pkg in &group.packages {
                items.push(format!("Remove package matching prefix {pkg}"));
            }
            for task in &group.tasks {
                items.push(format!("Remove scheduled task {task}"));
            }
            if group.id == "winre" {
                for path in &group.paths {
                    items.push(format!("Truncate {path} to 0 bytes"));
                }
            } else {
                for path in &group.paths {
                    items.push(format!("Remove path {path}"));
                }
            }
            if group.id == "winsxs-trim" {
                items.push(format!("Trim Windows\\WinSxS keeping {} whitelist entries", group.winsxs_keep.len()));
            }
            if group.id == "component-reset" && reset_base {
                items.push("Run StartComponentCleanup with /ResetBase".to_owned());
            }
        }
        for feature in &group.features {
            if disable_only {
                items.push(format!("Disable feature {feature} (keep payload)"));
            } else {
                items.push(format!("Disable feature {feature} and remove payload"));
            }
        }
        for service in &group.services {
            items.push(format!("Disable service {service} (Start=4)"));
        }
        let registry_count = group.registry_for_build(&image.build).count();
        if registry_count > 0 {
            items.push(format!("Apply {registry_count} offline registry operations"));
        }

        let summary = if disable_only {
            format!(
                "{title} (disable only) on {} ({}, build {}): {} actions",
                image.edition,
                image.architecture,
                image.build,
                items.len()
            )
        } else {
            format!(
                "{title} on {} ({}, build {}): {} actions",
                image.edition,
                image.architecture,
                image.build,
                items.len()
            )
        };

        actions.push(PlannedAction {
            group_id: group.id.clone(),
            title,
            category: group.category,
            disable_only,
            breaks_servicing: group.breaks_servicing,
            needs_legacy_setup: group.needs_legacy_setup,
            summary,
            items,
        });
    }

    // This stage also runs with an empty Custom selection.
    if !reset_base {
        actions.push(PlannedAction {
            group_id: "component-cleanup".to_owned(),
            title: "Component cleanup".to_owned(),
            category: groups::Category::Servicing,
            disable_only: false,
            breaks_servicing: false,
            needs_legacy_setup: false,
            summary: "Clean up superseded Windows components without resetting the component base.".to_owned(),
            items: vec!["Run StartComponentCleanup without /ResetBase".to_owned()],
        });
    }
    actions
}

/// Validates that a candidate recipe differs from `original` only in fields allowed on resume.
pub fn validate_resume_recipe(original: &Recipe, candidate: &Recipe) -> Result<()> {
    let mut allowed_diff = original.clone();
    allowed_diff.compression = candidate.compression;
    allowed_diff.output = candidate.output.clone();
    if candidate.iso_size_limit_bytes.is_none() {
        allowed_diff.iso_size_limit_bytes = None;
    }
    if &allowed_diff != candidate {
        return Err(IsoError::Invalid(
            "resume may change only output path, keep_working_files, compression or removing the size limit".to_owned(),
        ));
    }
    Ok(())
}

/// Applies `changes` to a loaded `BuildState` and returns the stage to resume from.
pub fn apply_resume_changes(state: &mut BuildState, changes: &ResumeChanges) -> Result<BuildStage> {
    if state.status == BuildStatus::Failed {
        return Err(IsoError::Invalid("failed builds cannot be resumed; start a new build".to_owned()));
    }
    if state.mounted_image.is_some() {
        return Err(IsoError::Invalid(
            "an image is still mounted in this work folder; run recover first".to_owned(),
        ));
    }

    let prev_compression = state.recipe.compression;
    if let Some(output) = &changes.output {
        state.output = output.clone();
        state.recipe.output = output.display().to_string();
    }
    if let Some(keep) = changes.keep_working_files {
        state.keep_working_files = keep;
    }
    if changes.remove_size_limit {
        state.recipe.iso_size_limit_bytes = None;
    }
    let compression_changed = match changes.compression {
        Some(new_comp) if new_comp != prev_compression || state.compressed_with != Some(new_comp) => {
            state.recipe.compression = new_comp;
            true
        }
        _ => false,
    };

    if state.status == BuildStatus::SizeLimitExceeded {
        if compression_changed {
            state.oversized_iso = None;
            state.oversized_bytes = None;
            state.status = BuildStatus::InProgress;
            return Ok(BuildStage::Compress);
        }
        if changes.remove_size_limit {
            state.status = BuildStatus::InProgress;
            return Ok(BuildStage::WriteIso);
        }
        let actual = state.oversized_bytes.unwrap_or(0);
        let limit = state.recipe.iso_size_limit_bytes.unwrap_or(0);
        let oversized_path = state.oversized_iso.clone().unwrap_or_default();
        return Err(IsoError::SizeLimit { actual, limit, oversized_path });
    }

    match state.stage_reached {
        BuildStage::Extract => Ok(BuildStage::WorkingImage),
        BuildStage::WorkingImage => Ok(BuildStage::Mount),
        BuildStage::Mount | BuildStage::Updates | BuildStage::Apply | BuildStage::Cleanup => {
            Err(IsoError::Invalid(
                "build stopped while the working image was mounted; run recover and start a new build".to_owned(),
            ))
        }
        BuildStage::Commit => Ok(BuildStage::BootImage),
        BuildStage::BootImage => Ok(BuildStage::Compress),
        BuildStage::Compress => {
            if compression_changed {
                Ok(BuildStage::Compress)
            } else {
                Ok(BuildStage::Media)
            }
        }
        BuildStage::Media => {
            if compression_changed {
                Ok(BuildStage::Compress)
            } else {
                Ok(BuildStage::WriteIso)
            }
        }
        BuildStage::WriteIso => {
            if compression_changed {
                Ok(BuildStage::Compress)
            } else if changes.output.is_some() {
                Ok(BuildStage::WriteIso)
            } else {
                Ok(BuildStage::Report)
            }
        }
        BuildStage::Preflight => Ok(BuildStage::Extract),
        BuildStage::Report => {
            if compression_changed {
                state.status = BuildStatus::InProgress;
                Ok(BuildStage::Compress)
            } else if changes.output.is_some() {
                state.status = BuildStatus::InProgress;
                Ok(BuildStage::WriteIso)
            } else {
                Err(IsoError::Invalid("build is already complete".to_owned()))
            }
        }
    }
}

/// Inspects `work/build.json` and reports whether the UI can resume or must recover.
pub fn resumable(work: &Path) -> Option<ResumeInfo> {
    let state = BuildState::load(work)?;
    if state.status == BuildStatus::Completed {
        return None;
    }
    let has_mounted = state.mounted_image.is_some();
    let stage_resumable = matches!(
        state.stage_reached,
        BuildStage::Preflight
            | BuildStage::Extract
            | BuildStage::WorkingImage
            | BuildStage::Commit
            | BuildStage::BootImage
            | BuildStage::Compress
            | BuildStage::Media
            | BuildStage::WriteIso
    );
    let can_resume = !has_mounted
        && (state.status == BuildStatus::SizeLimitExceeded
            || (state.status == BuildStatus::InProgress && stage_resumable));
    let needs_recovery = has_mounted
        || (state.status == BuildStatus::InProgress
            && matches!(
                state.stage_reached,
                BuildStage::Mount | BuildStage::Updates | BuildStage::Apply | BuildStage::Cleanup
            ));

    Some(ResumeInfo {
        status: state.status,
        stage_reached: state.stage_reached,
        mode: state.recipe.mode,
        edition: state.edition.edition,
        output: state.output,
        compression: state.recipe.compression,
        keep_working_files: state.keep_working_files,
        review_groups: recipe::review_groups(&state.recipe),
        has_mounted_image: has_mounted,
        oversized_bytes: state.oversized_bytes,
        size_limit_bytes: state.recipe.iso_size_limit_bytes,
        can_resume,
        needs_recovery,
    })
}

/// Discards an orphaned DISM mount directory via `dism.exe /Unmount-Image /Discard`.
fn discard_mount_dir(mount: &Path) -> Result<()> {
    if !mount.is_dir() {
        return Ok(());
    }
    let exe = dism_exe()?;
    let args = [
        "/English".to_owned(),
        "/Unmount-Image".to_owned(),
        format!("/MountDir:{}", mount.display()),
        "/Discard".to_owned(),
    ];
    let refs: Vec<&str> = args.iter().map(String::as_str).collect();
    let no_cancel = CancelToken::new();
    let _ = process::run(&exe, &refs, &no_cancel, DISCARD_TIMEOUT, |_| {})?;
    Ok(())
}

/// User-approved recovery: unloads stale hives and discards any mount. When
/// that works, the build can resume from the step after the last checkpoint.
pub fn recover(work: &Path) -> Result<()> {
    let mut errors: Vec<IsoError> = Vec::new();
    if let Err(error) = unload_stale_hives() {
        errors.push(IsoError::Engine(error));
    }

    let mut state = BuildState::load(work);
    let mut candidate_mounts = Vec::new();
    if let Some(ref build_state) = state
        && let Some(ref mounted) = build_state.mounted_image
    {
        candidate_mounts.push(mounted.clone());
    }
    for fallback in [work.join("mount"), work.join("boot_mount")] {
        if !candidate_mounts.contains(&fallback) {
            candidate_mounts.push(fallback);
        }
    }
    for mount in candidate_mounts {
        if mount.is_dir()
            && let Err(error) = discard_mount_dir(&mount)
        {
            errors.push(error);
        }
    }
    if let Err(error) = cleanup_mountpoints() {
        errors.push(IsoError::Engine(error));
    }

    if let Some(ref mut build_state) = state {
        build_state.mounted_image = None;
        if errors.is_empty() {
            // A discarded mount leaves work/stage/install.wim as it was after
            // the export, so the build can go on from the mount step.
            if matches!(
                build_state.stage_reached,
                BuildStage::Mount | BuildStage::Updates | BuildStage::Apply | BuildStage::Cleanup
            ) {
                build_state.stage_reached = BuildStage::WorkingImage;
            }
            if build_state.status != BuildStatus::SizeLimitExceeded {
                build_state.status = BuildStatus::InProgress;
            }
        } else {
            build_state.status = BuildStatus::Failed;
        }
        if let Err(error) = build_state.save(work) {
            errors.push(error);
        }
    }

    match errors.into_iter().next() {
        Some(error) => Err(error),
        None => Ok(()),
    }
}

/// Removes all `sources\install.*` files from `media` after exporting the working WIM.
fn remove_media_install_images(media: &Path) -> Result<()> {
    let sources = media.join("sources");
    let Ok(entries) = fs::read_dir(&sources) else {
        return Ok(());
    };
    for entry in entries.flatten() {
        let name = entry.file_name().to_string_lossy().to_ascii_lowercase();
        if name.starts_with("install.") {
            let path = entry.path();
            if let Ok(meta) = fs::metadata(&path)
                && meta.permissions().readonly()
            {
                let mut perms = meta.permissions();
                #[allow(clippy::permissions_set_readonly_false)]
                perms.set_readonly(false);
                let _ = fs::set_permissions(&path, perms);
            }
            fs::remove_file(&path).map_err(|e| IsoError::io(path.display().to_string(), e))?;
        }
    }
    Ok(())
}

/// Moves `src` to `dst`, falling back to copy + remove across volumes.
fn move_file_across_volumes(src: &Path, dst: &Path, cancel: &CancelToken) -> Result<()> {
    cancel.check().map_err(IsoError::Engine)?;
    if let Some(parent) = dst.parent()
        && !parent.as_os_str().is_empty()
    {
        fs::create_dir_all(parent).map_err(|e| IsoError::io(parent.display().to_string(), e))?;
    }
    match fs::rename(src, dst) {
        Ok(()) => Ok(()),
        Err(error) if error.kind() == std::io::ErrorKind::CrossesDevices => {
            copy_then_publish(src, dst, cancel)?;
            fs::remove_file(src).map_err(|e| IsoError::io(src.display().to_string(), e))
        }
        Err(error) => Err(IsoError::io(dst.display().to_string(), error)),
    }
}

fn copy_then_publish(src: &Path, dst: &Path, cancel: &CancelToken) -> Result<()> {
    use std::io::{Read, Write};
    use std::os::windows::fs::OpenOptionsExt;
    use windows::Win32::Storage::FileSystem::FILE_SHARE_READ;

    let source_error = |e| IsoError::io(src.display().to_string(), e);
    let mut source = fs::OpenOptions::new().read(true).share_mode(FILE_SHARE_READ.0).open(src).map_err(source_error)?;
    let expected = source.metadata().map_err(source_error)?.len();
    preflight::paths::check_output_space(dst, expected).map_err(|issue| IsoError::Preflight(vec![issue]))?;
    crate::isowrite::publish_file(dst, cancel, |output, partial| {
        let mut copied = 0;
        let mut buffer = vec![0; 4 * 1024 * 1024];
        loop {
            cancel.check().map_err(IsoError::Engine)?;
            let n = source.read(&mut buffer).map_err(source_error)?;
            if n == 0 {
                break;
            }
            output.write_all(&buffer[..n]).map_err(|e| IsoError::io(partial.display().to_string(), e))?;
            copied += n as u64;
        }
        if copied != expected {
            return Err(IsoError::Invalid(format!("Copied {copied} of {expected} bytes from {}", src.display())));
        }
        Ok(())
    })
}

fn check_update_sources(paths: &[String], expected: &[UpdateDigest]) -> Result<()> {
    if expected.len() != paths.len() {
        return Err(IsoError::Invalid("Select the update files again to verify their contents".into()));
    }
    for (path, entry) in paths.iter().zip(expected) {
        if entry.source != Path::new(path) {
            return Err(IsoError::Invalid(format!("Update selection changed at {path}")));
        }
        let hash = sha256_file(&entry.source)?;
        if !hash.eq_ignore_ascii_case(&entry.sha256) {
            return Err(IsoError::Engine(EngineError::Checksum {
                file: path.clone(),
                expected: entry.sha256.clone(),
                actual: hash,
            }));
        }
    }
    Ok(())
}

/// Stages update files into `work/updates` and verifies SHA-256 against selection-time digests.
fn stage_updates(state: &mut BuildState, work: &Path) -> Result<()> {
    check_update_sources(&state.recipe.updates, &state.update_digests)?;
    let updates_dir = work.join("updates");
    if updates_dir.exists() {
        fs::remove_dir_all(&updates_dir).map_err(|e| IsoError::io(updates_dir.display().to_string(), e))?;
    }
    fs::create_dir_all(&updates_dir).map_err(|e| IsoError::io(updates_dir.display().to_string(), e))?;

    let mut staged = Vec::with_capacity(state.recipe.updates.len());

    for (index, raw_path) in state.recipe.updates.iter().enumerate() {
        let source = PathBuf::from(raw_path);
        let source_hash = state.update_digests[index].sha256.clone();
        let file_name = source
            .file_name()
            .ok_or_else(|| IsoError::Invalid(format!("invalid update path: {}", source.display())))?
            .to_string_lossy();
        let dest = updates_dir.join(format!("{index}_{file_name}"));
        fs::copy(&source, &dest).map_err(|e| IsoError::io(dest.display().to_string(), e))?;
        let dest_hash = sha256_file(&dest)?;
        if !dest_hash.eq_ignore_ascii_case(&source_hash) {
            let _ = fs::remove_file(&dest);
            return Err(IsoError::Engine(EngineError::Checksum {
                file: source.display().to_string(),
                expected: source_hash,
                actual: dest_hash,
            }));
        }
        staged.push(UpdateDigest { source, staged: dest, sha256: dest_hash });
    }

    state.update_digests = staged;
    state.save(work)
}

/// Applies staged `.cab`/`.msu` updates to a mounted image in SSU-first order, up to 3 passes.
fn apply_updates(state: &mut BuildState, mount: &Path, scratch: &Path, context: &JobContext) -> Result<()> {
    if state.recipe.updates.is_empty() {
        return Ok(());
    }
    let mut remaining = order_updates(state.update_digests.clone(), |entry| {
        entry.staged.file_name().and_then(|n| n.to_str()).unwrap_or_default()
    });
    let mut last_error: Option<IsoError> = None;

    for _pass in 0..UPDATE_MAX_PASSES {
        context.cancel.check().map_err(IsoError::Engine)?;
        let mut next_remaining = Vec::new();
        let mut added_in_pass = 0usize;

        for item in remaining {
            context.cancel.check().map_err(IsoError::Engine)?;
            let current_hash = sha256_file(&item.staged)?;
            if !current_hash.eq_ignore_ascii_case(&item.sha256) {
                return Err(IsoError::Engine(EngineError::Checksum {
                    file: item.staged.display().to_string(),
                    expected: item.sha256,
                    actual: current_hash,
                }));
            }

            let is_cab = item
                .staged
                .extension()
                .and_then(|e| e.to_str())
                .is_some_and(|e| e.eq_ignore_ascii_case("cab"));
            let add_result = if is_cab {
                let api_try = DismSession::image(mount).and_then(|session| session.add_package(&item.staged, false));
                match api_try {
                    Ok(()) => Ok(()),
                    Err(_) => dism_exe::add_package_exe(mount, &item.staged, scratch, &context.cancel)
                        .map_err(IsoError::Engine),
                }
            } else {
                dism_exe::add_package_exe(mount, &item.staged, scratch, &context.cancel).map_err(IsoError::Engine)
            };

            match add_result {
                Ok(()) => added_in_pass += 1,
                Err(IsoError::Engine(EngineError::Cancelled)) => return Err(IsoError::Engine(EngineError::Cancelled)),
                Err(err) => {
                    last_error = Some(err);
                    next_remaining.push(item);
                }
            }
        }

        remaining = next_remaining;
        if remaining.is_empty() || added_in_pass == 0 {
            break;
        }
    }

    if !remaining.is_empty() {
        let names: Vec<String> = remaining
            .iter()
            .map(|entry| entry.source.file_name().unwrap_or_default().to_string_lossy().into_owned())
            .collect();
        let detail = last_error.map_or_else(|| "unknown error".to_owned(), |e| e.to_string());
        return Err(IsoError::Invalid(format!(
            "failed to integrate update(s) [{}]: {detail}",
            names.join(", ")
        )));
    }

    // Report any packages left in UNINSTALL_PENDING after updates.
    let pending: Vec<String> = {
        let session = DismSession::image(mount)?;
        session
            .packages()?
            .into_iter()
            .filter(|pkg| pkg.state == dism_state::STATE_UNINSTALL_PENDING)
            .map(|pkg| pkg.name)
            .collect()
    };
    for name in pending {
        state.push_deferred(name.clone());
        state.push_warning(format!("Package {name} is in UNINSTALL_PENDING after updates."));
    }
    Ok(())
}

/// Deletes known working directories and checkpoint files unless `keep_working_files` is set.
/// Never deletes `source_iso`, `output` or `report.json` next to `output`.
fn cleanup_work_files(work: &Path, source_iso: &Path, output: &Path) {
    let report_next_to_iso = report_path_for_iso(output);
    let protected = [source_iso, output, report_next_to_iso.as_path()];

    for name in preflight::paths::WORK_DIRS {
        let path = work.join(name);
        if protected.iter().any(|p| p.starts_with(&path)) {
            continue;
        }
        let _ = pipeline::remove_media(&path);
    }

    for name in preflight::paths::WORK_FILES {
        let path = work.join(name);
        if protected.iter().any(|p| *p == path) {
            continue;
        }
        let _ = fs::remove_file(&path);
    }
}

fn temporary_update_pause(recipe: &Recipe) -> bool {
    // The Windows Update group already sets NoAutoUpdate in the offline hive.
    recipe.options.pause_updates_during_oobe && !recipe::selected_groups(recipe).contains(&"windows-update")
}

/// Keep the original error code and include the versions involved in a failed mount.
fn mount_image(path: &Path, index: u32, directory: &Path, edition: &EditionSummary) -> Result<MountedImage> {
    MountedImage::mount(path, index, directory).map_err(|mut error| {
        if let EngineError::Win32 { message, .. } = &mut error {
            let host = windowcraft_engine::sysinfo::query().map_or("?", |info| info.architecture);
            let exe = dism_exe().and_then(|path| dism_exe::dism_version(&path))
                .map_or_else(|_| "?".to_owned(), |(_, _, build, _)| build.to_string());
            let api = preflight::dism_api_build().map_or_else(|_| "?".to_owned(), |build| build.to_string());
            *message = format!(
                "{} [Windows {host}, WindowCraft {}, ISO {} {}, dismapi.dll {api}, dism.exe {exe}]",
                message.trim_end(), preflight::APP_ARCH, edition.architecture, edition.build
            );
        }
        IsoError::Engine(error)
    })
}

/// Runs the offline build pipeline from `start_stage` through `BuildStage::Report`.
fn run_from(
    state: &mut BuildState,
    start_stage: BuildStage,
    work: &Path,
    context: &JobContext,
) -> Result<BuildReport> {
    let media = work.join("media");
    let stage_dir = work.join("stage");
    let stage_wim = stage_dir.join("install.wim");
    let mount_dir = work.join("mount");
    let boot_mount_dir = work.join("boot_mount");
    let scratch_dir = work.join("scratch");
    if start_stage <= BuildStage::BootImage
        && state.edition.build.parse::<u32>().is_ok_and(|build| build >= u32::from(preflight::MIN_DISM_BUILD_FOR_26100))
    {
        let warning = match preflight::dism_api_build() {
            Ok(build) if build < preflight::MIN_DISM_BUILD_FOR_26100 => Some(format!(
                "Mounting image {} uses System32\\dismapi.dll build {build}. A newer ADK dism.exe does not update this library.",
                state.edition.build
            )),
            Err(error) => Some(format!("Could not read the System32\\dismapi.dll version. {error}")),
            _ => None,
        };
        if let Some(warning) = warning {
            context.log(&warning);
            state.push_warning(warning);
        }
    }
    fs::create_dir_all(&scratch_dir).map_err(|e| IsoError::io(scratch_dir.display().to_string(), e))?;

    // Stage 2: Extract ISO into work/media.
    if start_stage <= BuildStage::Extract {
        context.cancel.check().map_err(IsoError::Engine)?;
        let started = Instant::now();
        pipeline::report_step(context, 0.05, IsoStep::Mounting);
        let mounted_iso = MountedIso::attach(&state.source_iso)?;
        let cores = std::thread::available_parallelism().map_or(4, usize::from);
        let threads = copy_thread_count(state.recipe.options.turbo, cores);
        pipeline::report_step(context, 0.10, IsoStep::CopyingMedia);
        pipeline::remove_media(&media)?;
        pipeline::copy_tree_with_threads(mounted_iso.root(), &media, threads, Some(context))?;
        drop(mounted_iso);

        let images = pipeline::validate_media(&media)?;
        let chosen = images.iter().find(|img| img.index == state.edition_index)
            .ok_or_else(|| IsoError::Invalid("The selected edition is missing from the ISO".into()))?;
        if state.edition != EditionSummary::from(chosen) {
            return Err(IsoError::Invalid("The ISO changed during extraction. Open it again.".into()));
        }
        state.record_timing(BuildStage::Extract, started.elapsed().as_secs_f64());
        state.stage_reached = BuildStage::Extract;
        state.save(work)?;
    }

    // Stage 3: Export chosen edition into work/stage/install.wim and delete sources\install.* from work/media.
    if start_stage <= BuildStage::WorkingImage {
        context.cancel.check().map_err(IsoError::Engine)?;
        let started = Instant::now();
        pipeline::report_step(context, 0.18, IsoStep::WorkingImage);
        fs::create_dir_all(&stage_dir).map_err(|e| IsoError::io(stage_dir.display().to_string(), e))?;
        if stage_wim.exists() {
            fs::remove_file(&stage_wim).map_err(|e| IsoError::io(stage_wim.display().to_string(), e))?;
        }
        let source_install = pipeline::install_image(&media)
            .ok_or_else(|| IsoError::Invalid("no sources\\install.wim or install.esd in work/media".to_owned()))?;
        let comp = working_image_compression(&state.recipe);
        export_image(&source_install, state.edition_index, &stage_wim, comp, false, &scratch_dir, &context.cancel)?;
        remove_media_install_images(&media)?;
        state.record_timing(BuildStage::WorkingImage, started.elapsed().as_secs_f64());
        state.stage_reached = BuildStage::WorkingImage;
        state.save(work)?;
    }

    // Stages 4..=8: Mount -> Updates -> Language -> Apply -> Cleanup -> Commit.
    if start_stage <= BuildStage::Commit {
        // Export drivers before mounting the image so DismSession::online never competes with offline sessions.
        let install_drivers = if state.recipe.options.inject_drivers {
            context.cancel.check().map_err(IsoError::Engine)?;
            pipeline::report_step(context, 0.24, IsoStep::ExportingDrivers);
            drivers::stage(state, &work.join("drivers"), context)?
        } else {
            Vec::new()
        };

        if !state.recipe.updates.is_empty() {
            stage_updates(state, work)?;
        }
        // Stage 4: Mount work/stage/install.wim read-write (never cancel inside mount).
        context.cancel.check().map_err(IsoError::Engine)?;
        let mount_started = Instant::now();
        pipeline::report_step(context, 0.26, IsoStep::MountingImage);
        fs::create_dir_all(&mount_dir).map_err(|e| IsoError::io(mount_dir.display().to_string(), e))?;
        // A resumed build starts this image work again, so results of a
        // discarded earlier attempt must not be counted twice.
        state.groups.clear();
        state.deferred_items.clear();
        state.removed_logical_bytes = 0;
        state.mounted_image = Some(mount_dir.clone());
        state.save(work)?;
        let mounted = mount_image(&stage_wim, 1, &mount_dir, &state.edition)?;
        state.record_timing(BuildStage::Mount, mount_started.elapsed().as_secs_f64());
        state.stage_reached = BuildStage::Mount;
        state.save(work)?;

        // Stage 5: Slipstream updates before any removal.
        context.cancel.check().map_err(IsoError::Engine)?;
        let updates_started = Instant::now();
        if !state.recipe.updates.is_empty() {
            pipeline::report_step(context, 0.34, IsoStep::ApplyingUpdates);
            apply_updates(state, &mount_dir, &scratch_dir, context)?;
        }
        state.record_timing(BuildStage::Updates, updates_started.elapsed().as_secs_f64());
        state.stage_reached = BuildStage::Updates;
        state.save(work)?;

        // Stage 6: Detect image language for `{lang}` placeholders.
        let languages = mui_languages(&mount_dir);
        if let Some(first) = languages.first() {
            state.language = first.clone();
        } else {
            state.language = "en-US".to_owned();
            state.push_warning("No MUI language folder found under Windows\\System32; defaulting to en-US.");
        }

        // Stage 7a: Apply removal groups, .NET 3.5, tasks/paths, and offline registry hives.
        context.cancel.check().map_err(IsoError::Engine)?;
        let apply_started = Instant::now();
        pipeline::report_step(context, 0.45, IsoStep::ApplyingGroups);
        let apply_out = offline::apply_groups(
            &mount_dir,
            &media,
            &scratch_dir,
            &state.recipe,
            &state.edition.build,
            &state.language,
            &install_drivers,
            &state.deferred_items,
            context,
        )?;
        state.groups = apply_out.groups;
        state.removed_logical_bytes = state.removed_logical_bytes.saturating_add(apply_out.removed_logical_bytes);
        for item in apply_out.deferred_items {
            state.push_deferred(item);
        }
        for warning in apply_out.warnings {
            state.push_warning(warning);
        }
        state.record_timing(BuildStage::Apply, apply_started.elapsed().as_secs_f64());
        state.stage_reached = BuildStage::Apply;
        state.save(work)?;

        // Stage 7b: Component cleanup, payload path removals, winsxs-trim, and redundant data cleanup.
        context.cancel.check().map_err(IsoError::Engine)?;
        let cleanup_started = Instant::now();
        pipeline::report_step(context, 0.58, IsoStep::CleaningComponents);
        let cleanup_bytes = offline::cleanup_and_trim(
            &mount_dir,
            &scratch_dir,
            &state.recipe,
            &mut state.groups,
            &state.deferred_items,
            &mut state.warnings,
            context,
        )?;
        state.removed_logical_bytes = state.removed_logical_bytes.saturating_add(cleanup_bytes);
        state.record_timing(BuildStage::Cleanup, cleanup_started.elapsed().as_secs_f64());
        state.stage_reached = BuildStage::Cleanup;
        state.save(work)?;

        // Stage 8: Commit and unmount (check cancel before commit; never cancel inside commit).
        context.cancel.check().map_err(IsoError::Engine)?;
        let commit_started = Instant::now();
        pipeline::report_step(context, 0.68, IsoStep::CommittingImage);
        mounted.commit()?;
        state.mounted_image = None;
        state.record_timing(BuildStage::Commit, commit_started.elapsed().as_secs_f64());
        state.stage_reached = BuildStage::Commit;
        state.save(work)?;
    }

    // Stage 9: Boot image (boot.wim index 2).
    if start_stage <= BuildStage::BootImage {
        context.cancel.check().map_err(IsoError::Engine)?;
        let started = Instant::now();
        pipeline::report_step(context, 0.74, IsoStep::ServicingBootImage);
        let boot_wim = media.join(r"sources\boot.wim");
        let before_bytes = fs::metadata(&boot_wim).map(|m| m.len()).unwrap_or(0);

        let boot_ops = offline::boot_system_ops(&state.recipe);
        let needs_legacy = offline::recipe_needs_legacy_setup(&state.recipe);
        let boot_drivers = if state.recipe.options.inject_drivers {
            drivers::boot_packages(&state.drivers, &work.join("drivers"))?
        } else {
            Vec::new()
        };

        if !boot_ops.is_empty() || !boot_drivers.is_empty() || needs_legacy {
            fs::create_dir_all(&boot_mount_dir).map_err(|e| IsoError::io(boot_mount_dir.display().to_string(), e))?;
            state.mounted_image = Some(boot_mount_dir.clone());
            state.save(work)?;
            let mounted_boot = mount_image(&boot_wim, BOOT_IMAGE_INDEX, &boot_mount_dir, &state.edition)?;

            if !boot_ops.is_empty() {
                let hive_file = boot_mount_dir.join(r"Windows\System32\config\SYSTEM");
                let hive_name = format!("WC{}_BOOT_SYSTEM", std::process::id());
                let loaded = LoadedHive::load(&hive_file, &hive_name)?;
                offline::apply_boot_registry_ops(&loaded.root(), &boot_ops)?;
                loaded.unload()?;
            }

            if !boot_drivers.is_empty() {
                drivers::inject(&boot_mount_dir, &boot_drivers)?;
            }

            if needs_legacy {
                let sys32 = boot_mount_dir.join(r"Windows\System32");
                fs::write(sys32.join("Winpeshl.ini"), winpeshl_ini())
                    .map_err(|e| IsoError::io("Winpeshl.ini", e))?;
                fs::write(sys32.join("wc-setup.cmd"), legacy_setup_cmd())
                    .map_err(|e| IsoError::io("wc-setup.cmd", e))?;
            }

            mounted_boot.commit()?;
            state.mounted_image = None;
        }

        if state.recipe.options.shrink_boot_image {
            context.cancel.check().map_err(IsoError::Engine)?;
            let boot_new = stage_dir.join("boot.new.wim");
            if boot_new.exists() {
                let _ = fs::remove_file(&boot_new);
            }
            export_image(
                &boot_wim,
                BOOT_IMAGE_INDEX,
                &boot_new,
                DismCompression::Max,
                true,
                &scratch_dir,
                &context.cancel,
            )?;
            move_file_across_volumes(&boot_new, &boot_wim, &context.cancel)?;
        }

        let after_bytes = fs::metadata(&boot_wim).map(|m| m.len()).unwrap_or(0);
        state.boot_wim = Some(BootWimSizes { before_bytes, after_bytes });
        state.record_timing(BuildStage::BootImage, started.elapsed().as_secs_f64());
        state.stage_reached = BuildStage::BootImage;
        state.save(work)?;
    }

    // Stage 10: Final export from work/stage/install.wim to work/media/sources/install.{esd|wim}.
    if start_stage <= BuildStage::Compress {
        context.cancel.check().map_err(IsoError::Engine)?;
        let started = Instant::now();
        pipeline::report_step(context, 0.80, IsoStep::CompressingImage);
        remove_media_install_images(&media)?;
        let (rel_dest, dism_comp) = final_export_spec(state.recipe.compression);
        let dest = media.join(rel_dest);
        export_image(&stage_wim, 1, &dest, dism_comp, false, &scratch_dir, &context.cancel)?;
        state.compressed_with = Some(state.recipe.compression);
        state.record_timing(BuildStage::Compress, started.elapsed().as_secs_f64());
        state.stage_reached = BuildStage::Compress;
        state.save(work)?;
    }

    // Stage 11: Media files (autounattend.xml, ei.cfg, SetupComplete.cmd, bundle, optional sxs removal).
    if start_stage <= BuildStage::Media {
        context.cancel.check().map_err(IsoError::Engine)?;
        let started = Instant::now();
        pipeline::report_step(context, 0.86, IsoStep::WritingAnswerFile);

        let answer_opts = AnswerOptions {
            image_index: 1,
            edition_id: state.edition.edition.clone(),
            architecture: state.edition.unattend_arch().to_owned(),
            local_account: state.recipe.options.prefer_local_account,
            dark_mode: state.recipe.options.dark_mode,
            pause_updates_during_oobe: temporary_update_pause(&state.recipe),
            compact_installation: state.recipe.options.compact_installation,
            run_profile_at_logon: state.profile.is_some(),
        };

        fs::write(media.join("autounattend.xml"), answer::autounattend(&answer_opts))
            .map_err(|e| IsoError::io("autounattend.xml", e))?;
        let ei_path = media.join(r"sources\ei.cfg");
        fs::write(&ei_path, answer::ei_cfg(&answer_opts.edition_id))
            .map_err(|e| IsoError::io(ei_path.display().to_string(), e))?;
        match fs::remove_file(media.join(r"sources\PID.txt")) {
            Err(err) if err.kind() != std::io::ErrorKind::NotFound => {
                return Err(IsoError::io(r"sources\PID.txt", err));
            }
            _ => {}
        }

        let scripts = media.join(r"sources\$OEM$\$$\Setup\Scripts");
        fs::create_dir_all(&scripts).map_err(|e| IsoError::io(scripts.display().to_string(), e))?;
        let deferred_fragment = answer::deferred_removal_fragment(&state.deferred_items);
        let setup_cmd = answer::setup_complete_for_build(&answer_opts, &deferred_fragment);
        fs::write(scripts.join("SetupComplete.cmd"), setup_cmd)
            .map_err(|e| IsoError::io("SetupComplete.cmd", e))?;

        if let Some(profile) = &state.profile {
            pipeline::stage_bundle(&scripts, profile)?;
        }

        if state.recipe.options.omit_netfx3_payload {
            pipeline::remove_media(&media.join(r"sources\sxs"))?;
        }

        state.record_timing(BuildStage::Media, started.elapsed().as_secs_f64());
        state.stage_reached = BuildStage::Media;
        state.save(work)?;
    }

    // Stage 12: Write ISO with pure Rust UDF 1.50 + El Torito writer and enforce iso_size_limit_bytes.
    // An empty output path asks for the media tree only, for a USB drive.
    let media_only = state.output.as_os_str().is_empty();
    if start_stage <= BuildStage::WriteIso && !media_only {
        context.cancel.check().map_err(IsoError::Engine)?;
        let started = Instant::now();
        pipeline::report_step(context, 0.90, IsoStep::BuildingIso);

        let limit = state.recipe.iso_size_limit_bytes;
        let publishable = state.oversized_iso.take_if(|path| {
            path.is_file()
                && fs::metadata(&*path)
                    .is_ok_and(|meta| decide_size_limit(meta.len(), limit) == SizeLimitDecision::Publish)
        });

        if let Some(oversized) = publishable {
            move_file_across_volumes(&oversized, &state.output, &context.cancel)?;
            state.oversized_bytes = None;
            state.status = BuildStatus::InProgress;
        } else {
            let boot = windows_boot_images(&media, false)?;
            let iso_opts = IsoOptions { volume_label: "WIN11".to_owned(), boot, dedupe: true };

            let mut throttle = TransferProgress::default();
            let mut progress = |written: u64, total: u64| {
                if throttle.due(Instant::now(), written, Some(total)) {
                    let frac = 0.90 + 0.08 * (written as f32 / total as f32);
                    pipeline::report_step(context, frac, IsoStep::BuildingIso);
                }
            };
            if let Some(limit) = state.recipe.iso_size_limit_bytes {
                let staged_iso = work.join("oversized.iso");
                write_iso(&media, &staged_iso, &iso_opts, &mut progress, &context.cancel)?;
                let actual = fs::metadata(&staged_iso)
                    .map_err(|e| IsoError::io(staged_iso.display().to_string(), e))?
                    .len();
                match decide_size_limit(actual, Some(limit)) {
                    SizeLimitDecision::ExceedsLimit { actual, limit } => {
                        state.status = BuildStatus::SizeLimitExceeded;
                        state.oversized_iso = Some(staged_iso.clone());
                        state.oversized_bytes = Some(actual);
                        state.record_timing(BuildStage::WriteIso, started.elapsed().as_secs_f64());
                        state.save(work)?;
                        return Err(IsoError::SizeLimit { actual, limit, oversized_path: staged_iso });
                    }
                    SizeLimitDecision::Publish => {
                        move_file_across_volumes(&staged_iso, &state.output, &context.cancel)?;
                    }
                }
            } else {
                if let Some(parent) = state.output.parent()
                    && !parent.as_os_str().is_empty()
                {
                    fs::create_dir_all(parent).map_err(|e| IsoError::io(parent.display().to_string(), e))?;
                }
                write_iso(&media, &state.output, &iso_opts, &mut progress, &context.cancel)?;
            }
        }

        let iso_size = fs::metadata(&state.output)
            .map_err(|e| IsoError::io(state.output.display().to_string(), e))?
            .len();
        let sha256 = sha256_file(&state.output)?;
        state.iso_size_bytes = Some(iso_size);
        state.iso_sha256 = Some(sha256);
        state.record_timing(BuildStage::WriteIso, started.elapsed().as_secs_f64());
        state.stage_reached = BuildStage::WriteIso;
        state.save(work)?;
    }

    // Stage 13: Write report.json next to the ISO and in work; remove work files unless kept.
    let started = Instant::now();
    pipeline::report_step(context, 0.99, IsoStep::WritingReport);
    state.status = BuildStatus::Completed;
    state.stage_reached = BuildStage::Report;
    state.record_timing(BuildStage::Report, started.elapsed().as_secs_f64());

    let report = BuildReport::from_state(state);
    if !media_only {
        report.save(&report_path_for_iso(&state.output))?;
    }
    report.save(&work.join("report.json"))?;
    state.save(work)?;

    // The USB writer still needs work/media, so a media-only build keeps it.
    if !state.keep_working_files && !media_only {
        cleanup_work_files(work, &state.source_iso, &state.output);
    }

    pipeline::report_step(context, 1.0, IsoStep::WritingReport);
    Ok(report)
}

/// Runs a full 13-stage offline Windows 11 ISO build.
pub fn build(request: &BuildRequest, work: &Path, catalog: &Catalog, context: &JobContext) -> Result<BuildReport> {
    let updates = request.recipe.updates.iter().map(|path| {
        let source = PathBuf::from(path);
        let sha256 = sha256_file(&source)?;
        Ok(UpdateDigest { source, staged: PathBuf::new(), sha256 })
    }).collect::<Result<Vec<_>>>()?;
    build_checked(request, work, catalog, context, None, updates)
}

fn check_bundle(profile: Option<&Profile>, catalog: &Catalog) -> Result<()> {
    if let Some(profile) = profile {
        let unavailable = profile.unavailable_from_winget(catalog);
        if !unavailable.is_empty() {
            return Err(IsoError::Preflight(vec![preflight::PreflightIssue::MissingWingetApps {
                names: unavailable.join(", "),
            }]));
        }
    }
    Ok(())
}

/// Compares the selected edition and update files with the current source before touching the work tree.
pub fn build_checked(
    request: &BuildRequest,
    work: &Path,
    catalog: &Catalog,
    context: &JobContext,
    selected: Option<&ImageInfo>,
    updates: Vec<UpdateDigest>,
) -> Result<BuildReport> {
    let preflight_started = Instant::now();
    pipeline::report_step(context, 0.01, IsoStep::Preflight);
    check_bundle(request.profile.as_ref(), catalog)?;

    let chosen = preflight::run_stage_preflight(request, work).map_err(IsoError::Preflight)?;
    let chosen = chosen.ok_or_else(|| IsoError::Invalid("Could not read the selected edition".into()))?;
    preflight::check_edition(selected, &chosen)?;
    check_update_sources(&request.recipe.updates, &updates)?;
    let edition = EditionSummary::from(&chosen);

    let mut state = BuildState {
        format: BUILD_STATE_FORMAT,
        status: BuildStatus::InProgress,
        source_iso: request.source_iso.clone(),
        edition_index: request.edition_index,
        output: request.output.clone(),
        keep_working_files: request.keep_working_files,
        recipe: request.recipe.clone(),
        edition,
        language: String::new(),
        stage_reached: BuildStage::Preflight,
        mounted_image: None,
        update_digests: updates,
        drivers: Vec::new(),
        deferred_items: Vec::new(),
        warnings: Vec::new(),
        stages: Vec::new(),
        groups: Vec::new(),
        removed_logical_bytes: 0,
        boot_wim: None,
        compressed_with: None,
        oversized_iso: None,
        oversized_bytes: None,
        iso_size_bytes: None,
        iso_sha256: None,
        profile: request.profile.clone(),
    };
    state.record_timing(BuildStage::Preflight, preflight_started.elapsed().as_secs_f64());
    state.save(work)?;

    run_from(&mut state, BuildStage::Extract, work, context)
}

/// Resumes a previously interrupted or size-limited build from its last checkpoint.
pub fn resume(work: &Path, changes: ResumeChanges, catalog: &Catalog, context: &JobContext) -> Result<BuildReport> {
    let mut state = BuildState::load(work)
        .ok_or_else(|| IsoError::Invalid(format!("no valid build.json found in {}", work.display())))?;
    let next_stage = apply_resume_changes(&mut state, &changes)?;
    if next_stage <= BuildStage::Media {
        check_bundle(state.profile.as_ref(), catalog)?;
        if state.profile.is_some()
            && let Some(issue) = preflight::profile_architecture(preflight::APP_ARCH, &state.edition.architecture)
        {
            return Err(IsoError::Preflight(vec![issue]));
        }
    }
    if let Some(path) = &state.oversized_iso
        && path != &work.join("oversized.iso")
    {
        return Err(IsoError::Invalid("Unexpected staged ISO path in build.json".into()));
    }
    if next_stage <= BuildStage::Commit {
        check_update_sources(&state.recipe.updates, &state.update_digests)?;
    }
    // Publishing a staged ISO on the same volume only renames it.
    let bytes = if state.oversized_iso.is_some() && preflight::same_volume(work, &state.output) {
        0
    } else {
        state.oversized_bytes.unwrap_or_else(|| fs::metadata(&state.source_iso).map_or(0, |info| info.len()))
    };
    preflight::paths::check(work, &state.source_iso, &state.recipe.updates, &state.output, bytes)
        .map_err(|issue| IsoError::Preflight(vec![issue]))?;
    state.save(work)?;
    run_from(&mut state, next_stage, work, context)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::recipe::BuildOptions;

    #[test]
    fn bundled_apps_need_a_winget_source_before_servicing_starts() {
        let catalog = Catalog::load().unwrap();
        let mut profile = Profile::new();
        profile.apps.push("7zip".to_owned());
        assert!(check_bundle(None, &catalog).is_ok());
        assert!(check_bundle(Some(&profile), &catalog).is_ok());
        profile.apps.push("internetdownloadmanager".to_owned());
        let Err(IsoError::Preflight(issues)) = check_bundle(Some(&profile), &catalog) else {
            panic!("expected rejection")
        };
        assert_eq!(
            issues[0].english(),
            "WinGet cannot install Internet Download Manager at first logon."
        );
    }

    #[test]
    fn setup_does_not_undo_the_windows_update_group() {
        let mut recipe = Recipe::default();
        assert!(temporary_update_pause(&recipe));
        recipe.mode = Mode::Core;
        assert!(!temporary_update_pause(&recipe));
        recipe.mode = Mode::Custom;
        recipe.groups.push("windows-update".to_owned());
        assert!(!temporary_update_pause(&recipe));
        recipe.groups.clear();
        recipe.options.pause_updates_during_oobe = false;
        assert!(!temporary_update_pause(&recipe));
    }

    #[test]
    fn publishing_a_copy_preserves_an_existing_image_and_foreign_partial() {
        use std::os::windows::fs::OpenOptionsExt;
        let temp = tempfile::tempdir().unwrap();
        let source = temp.path().join("new.iso");
        let target = temp.path().join("final.iso");
        let partial = temp.path().join("final.iso.partial");
        let cancel = CancelToken::new();
        fs::write(&source, b"new").unwrap();
        fs::write(&target, b"old").unwrap();
        fs::write(&partial, b"other").unwrap();
        assert!(copy_then_publish(&source, &target, &cancel).is_err());
        assert_eq!(fs::read(&partial).unwrap(), b"other");
        fs::remove_file(&partial).unwrap();
        let lock = fs::OpenOptions::new().read(true).share_mode(0).open(&target).unwrap();
        assert!(move_file_across_volumes(&source, &target, &cancel).is_err());
        assert!(copy_then_publish(&source, &target, &cancel).is_err());
        drop(lock);
        assert!(!partial.exists());
        assert_eq!(fs::read(&target).unwrap(), b"old");
        assert_eq!(fs::read(&source).unwrap(), b"new");
        copy_then_publish(&source, &target, &cancel).unwrap();
        assert_eq!(fs::read(&target).unwrap(), b"new");
        assert_eq!(fs::read(&source).unwrap(), b"new");
    }

    #[test]
    fn cancelling_or_failing_a_copy_never_publishes_partial_data() {
        use std::io::Write;
        let dir = tempfile::tempdir().unwrap();
        let output = dir.path().join("boot.wim");
        fs::write(&output, b"previous").unwrap();
        for stop in [false, true] {
            let cancel = CancelToken::new();
            let result = crate::isowrite::publish_file(&output, &cancel, |file, _| {
                file.write_all(b"first block").unwrap();
                if stop {
                    cancel.cancel();
                    Ok(())
                } else {
                    Err(IsoError::Invalid("simulated full drive".into()))
                }
            });
            assert!(result.is_err());
            assert_eq!(fs::read(&output).unwrap(), b"previous");
            assert!(!dir.path().join("boot.wim.partial").exists());
        }
    }

    fn sample_image() -> ImageInfo {
        ImageInfo {
            index: 6,
            name: "Windows 11 Pro".to_owned(),
            edition: "Professional".to_owned(),
            architecture: "x64".to_owned(),
            build: "26100".to_owned(),
        }
    }

    fn sample_state(stage: BuildStage, status: BuildStatus) -> BuildState {
        BuildState {
            format: BUILD_STATE_FORMAT,
            status,
            source_iso: PathBuf::from(r"D:\Win11.iso"),
            edition_index: 6,
            output: PathBuf::from(r"D:\out.iso"),
            keep_working_files: false,
            recipe: Recipe {
                compression: Compression::Recovery,
                iso_size_limit_bytes: Some(700_000_000),
                ..Recipe::default()
            },
            edition: EditionSummary::from(&sample_image()),
            language: "en-US".to_owned(),
            stage_reached: stage,
            mounted_image: None,
            update_digests: Vec::new(),
            drivers: Vec::new(),
            deferred_items: Vec::new(),
            warnings: Vec::new(),
            stages: Vec::new(),
            groups: Vec::new(),
            removed_logical_bytes: 0,
            boot_wim: None,
            compressed_with: Some(Compression::Recovery),
            oversized_iso: None,
            oversized_bytes: None,
            iso_size_bytes: None,
            iso_sha256: None,
            profile: None,
        }
    }

    #[test]
    fn plan_covers_lite_core_and_custom_presets() {
        let image = sample_image();

        let lite_recipe = Recipe::new(Mode::Lite);
        let lite_plan = plan(&lite_recipe, &image);
        assert_eq!(lite_plan.len(), groups::preset(Mode::Lite).len() + 1);
        assert!(lite_plan.iter().any(|action| action.group_id == "component-cleanup"));
        assert!(lite_plan.iter().any(|action| action.group_id == "recall" && action.disable_only));
        assert!(lite_plan.iter().all(|action| !action.breaks_servicing));
        assert!(lite_plan.iter().all(|action| !action.summary.is_empty()));

        let core_recipe = Recipe::new(Mode::Core);
        let core_plan = plan(&core_recipe, &image);
        assert_eq!(core_plan.len(), groups::preset(Mode::Core).len());
        assert!(core_plan.iter().any(|action| action.group_id == "recall" && !action.disable_only));
        assert!(core_plan.len() > lite_plan.len());
        assert!(core_plan.iter().any(|action| action.group_id == "winsxs-trim" && action.needs_legacy_setup));

        let custom_recipe = Recipe {
            mode: Mode::Custom,
            base: None,
            groups: vec!["recall".to_owned(), "defender".to_owned()],
            disable_only: vec!["defender".to_owned()],
            ..Recipe::default()
        };
        let custom_plan = plan(&custom_recipe, &image);
        assert_eq!(custom_plan.len(), 3);
        assert!(custom_plan.iter().any(|action| action.group_id == "component-cleanup"));
        let defender = custom_plan.iter().find(|a| a.group_id == "defender").unwrap();
        assert!(defender.disable_only);
        assert!(defender.items.iter().all(|line| !line.starts_with("Remove package")));
        assert!(defender.items.iter().any(|line| line.contains("Disable service WinDefend")));
    }

    #[test]
    fn resume_rules_enforce_allowed_changes_and_compression_reexport() {
        let mut state = sample_state(BuildStage::Compress, BuildStatus::InProgress);
        let next = apply_resume_changes(
            &mut state,
            &ResumeChanges {
                output: Some(PathBuf::from(r"D:\new.iso")),
                keep_working_files: Some(true),
                compression: Some(Compression::Max),
                remove_size_limit: false,
            },
        )
        .unwrap();
        assert_eq!(next, BuildStage::Compress, "changing compression must re-export from committed WIM");
        assert_eq!(state.output, PathBuf::from(r"D:\new.iso"));
        assert!(state.keep_working_files);
        assert_eq!(state.recipe.compression, Compression::Max);

        // Same compression advances to Media instead of re-exporting.
        let mut same_comp = sample_state(BuildStage::Compress, BuildStatus::InProgress);
        let next = apply_resume_changes(&mut same_comp, &ResumeChanges::default()).unwrap();
        assert_eq!(next, BuildStage::Media);

        // Mounted or failed builds cannot resume.
        let mut mounted = sample_state(BuildStage::Apply, BuildStatus::InProgress);
        mounted.mounted_image = Some(PathBuf::from(r"D:\work\mount"));
        assert!(apply_resume_changes(&mut mounted, &ResumeChanges::default()).is_err());

        let mut failed = sample_state(BuildStage::Compress, BuildStatus::Failed);
        assert!(apply_resume_changes(&mut failed, &ResumeChanges::default()).is_err());

        // Recipe diff validator rejects group/mode changes on resume.
        let orig = Recipe { mode: Mode::Lite, compression: Compression::Recovery, ..Recipe::default() };
        let allowed = Recipe { compression: Compression::Max, output: r"D:\other.iso".to_owned(), ..orig.clone() };
        assert!(validate_resume_recipe(&orig, &allowed).is_ok());

        let disallowed_mode = Recipe { mode: Mode::Core, ..orig.clone() };
        assert!(validate_resume_recipe(&orig, &disallowed_mode).is_err());

        let disallowed_groups = Recipe { groups: vec!["copilot".to_owned()], ..orig.clone() };
        assert!(validate_resume_recipe(&orig, &disallowed_groups).is_err());
    }

    #[test]
    fn size_limit_decision_and_resume_with_remove_limit() {
        assert_eq!(decide_size_limit(700_000_000, Some(700_000_000)), SizeLimitDecision::Publish);
        assert_eq!(
            decide_size_limit(700_000_001, Some(700_000_000)),
            SizeLimitDecision::ExceedsLimit { actual: 700_000_001, limit: 700_000_000 }
        );
        assert_eq!(decide_size_limit(9_999_999_999, None), SizeLimitDecision::Publish);

        let mut state = sample_state(BuildStage::Media, BuildStatus::SizeLimitExceeded);
        state.oversized_iso = Some(PathBuf::from(r"D:\work\oversized.iso"));
        state.oversized_bytes = Some(750_000_000);

        // Resuming without removing limit or changing compression keeps SizeLimit error.
        let err = apply_resume_changes(&mut state, &ResumeChanges::default()).unwrap_err();
        assert!(matches!(err, IsoError::SizeLimit { actual: 750_000_000, limit: 700_000_000, .. }));

        // Resuming with remove_size_limit advances straight to WriteIso to publish without rebuilding.
        let next = apply_resume_changes(
            &mut state,
            &ResumeChanges { remove_size_limit: true, ..ResumeChanges::default() },
        )
        .unwrap();
        assert_eq!(next, BuildStage::WriteIso);
        assert_eq!(state.recipe.iso_size_limit_bytes, None);
    }

    #[test]
    fn resumable_reports_recovery_needed_and_hides_completed_builds() {
        let dir = tempfile::tempdir().unwrap();
        assert!(resumable(dir.path()).is_none());

        let mut mounted = sample_state(BuildStage::Apply, BuildStatus::InProgress);
        mounted.mounted_image = Some(dir.path().join("mount"));
        mounted.save(dir.path()).unwrap();
        let info = resumable(dir.path()).unwrap();
        assert!(info.needs_recovery);
        assert!(!info.can_resume);

        let completed = sample_state(BuildStage::Report, BuildStatus::Completed);
        completed.save(dir.path()).unwrap();
        assert!(resumable(dir.path()).is_none());
    }

    #[test]
    fn winpeshl_ini_and_legacy_setup_cmd_match_expected_launch_sequence() {
        let ini = winpeshl_ini();
        assert!(ini.starts_with("[LaunchApps]\r\n"));
        let wpeinit = ini.find(r"%SYSTEMROOT%\System32\wpeinit.exe").unwrap();
        let setup = ini.find(r"%SYSTEMROOT%\System32\wc-setup.cmd").unwrap();
        assert!(wpeinit < setup, "wpeinit.exe must run before wc-setup.cmd");

        let cmd = legacy_setup_cmd();
        assert!(cmd.starts_with("@echo off\r\n"));
        assert!(cmd.contains("C D E F G H I J K L M N O P Q R S T U V W X Y Z"));
        assert!(cmd.contains(r"%%D:\sources\install.wim"));
        assert!(cmd.contains(r"%%D:\sources\install.esd"));
        assert!(cmd.contains(r"%%D:\sources\setup.exe"));
        assert!(cmd.contains(r"X:\sources\setup.exe"));
    }

    #[test]
    fn copy_threads_working_compression_and_ssu_ordering() {
        assert_eq!(copy_thread_count(false, 16), 4);
        assert_eq!(copy_thread_count(true, 16), 8);
        assert_eq!(copy_thread_count(true, 6), 6);
        assert_eq!(copy_thread_count(false, 2), 2);

        let lite_rec = Recipe { mode: Mode::Lite, compression: Compression::Recovery, ..Recipe::default() };
        assert_eq!(working_image_compression(&lite_rec), DismCompression::Max);

        let core_turbo = Recipe {
            mode: Mode::Core,
            compression: Compression::Recovery,
            options: BuildOptions { turbo: true, ..BuildOptions::default() },
            ..Recipe::default()
        };
        assert_eq!(working_image_compression(&core_turbo), DismCompression::Fast);

        let fast_recipe = Recipe { mode: Mode::Lite, compression: Compression::Fast, ..Recipe::default() };
        assert_eq!(working_image_compression(&fast_recipe), DismCompression::Fast);

        let ordered = order_updates(
            vec!["kb5001-lcu.msu", "windows11-SSU-26100.cab", "kb5002.cab", "ssu-second.msu"],
            |name| name,
        );
        assert_eq!(ordered, ["windows11-SSU-26100.cab", "ssu-second.msu", "kb5001-lcu.msu", "kb5002.cab"]);
    }

    #[test]
    fn update_selection_cannot_change_before_staging() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("update.msu");
        fs::write(&file, b"first").unwrap();
        let paths = vec![file.display().to_string()];
        let expected = vec![UpdateDigest { source: file.clone(), staged: PathBuf::new(), sha256: sha256_file(&file).unwrap() }];
        assert!(check_update_sources(&paths, &[]).is_err());
        assert!(check_update_sources(&["another.msu".to_owned()], &expected).is_err());
        fs::write(&file, b"other").unwrap();
        let mut state = sample_state(BuildStage::Mount, BuildStatus::InProgress);
        state.recipe.updates = paths;
        state.update_digests = expected;
        let work = dir.path().join("work");
        assert!(matches!(stage_updates(&mut state, &work), Err(IsoError::Engine(EngineError::Checksum { .. }))));
        assert!(!work.exists());
    }

    #[test]
    fn stage_updates_records_sha256_and_refuses_tampered_file() {
        let dir = tempfile::tempdir().unwrap();
        let work = dir.path().join("work");
        let update = dir.path().join("kb5001.cab");
        fs::write(&update, b"original-cab-bytes").unwrap();

        let mut state = sample_state(BuildStage::Mount, BuildStatus::InProgress);
        state.recipe.updates = vec![update.display().to_string()];
        state.update_digests.push(UpdateDigest { source: update.clone(), staged: PathBuf::new(), sha256: sha256_file(&update).unwrap() });
        stage_updates(&mut state, &work).unwrap();
        assert_eq!(state.update_digests.len(), 1);
        assert!(state.update_digests[0].staged.is_file());

        // Mutating the source file after its selection digest was stored must be refused.
        fs::write(&update, b"tampered-cab-bytes").unwrap();
        let err = stage_updates(&mut state, &work).unwrap_err();
        assert!(matches!(err, IsoError::Engine(EngineError::Checksum { .. })));
    }

    /// Runs only in the Hyper-V test VM. Executes a full Lite offline build from
    /// `WINDOWCRAFT_TEST_ISO` into a temporary work folder and verifies the output ISO and report.
    #[test]
    #[ignore = "runs only in the Hyper-V test VM; requires WINDOWCRAFT_TEST_ISO and elevation"]
    fn live_build_lite_from_iso() {
        let iso = std::env::var("WINDOWCRAFT_TEST_ISO")
            .expect("set WINDOWCRAFT_TEST_ISO to a Windows 11 ISO path");
        let work = tempfile::tempdir().unwrap();
        let out_dir = tempfile::tempdir().unwrap();
        let output = out_dir.path().join("win11-lite.iso");

        let request = BuildRequest {
            source_iso: PathBuf::from(iso),
            edition_index: 1,
            recipe: Recipe { mode: Mode::Lite, compression: Compression::Fast, ..Recipe::default() },
            output: output.clone(),
            keep_working_files: false,
            profile: None,
        };
        let catalog = Catalog::load().unwrap();
        let work_path = work.path().to_path_buf();
        let job = windowcraft_engine::jobs::spawn("live-lite-build", move |ctx| {
            let report = build(&request, &work_path, &catalog, ctx)
                .map_err(|e| EngineError::Invalid(e.to_string()))?;
            assert!(report.iso_size_bytes > 0);
            assert_eq!(report.iso_sha256.len(), 64);
            Ok("ok".to_owned())
        });
        job.join();

        assert!(output.is_file());
        assert!(report_path_for_iso(&output).is_file());
    }
}
