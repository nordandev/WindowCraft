// Made by Nordan
//! Media helpers of ISO Studio: progress steps, reading editions, copying
//! media trees, bundling apps and writing a built tree to a USB drive. The
//! build itself is in `builder`.

use crate::error::{IsoError, Result};
use crate::mount::MountedIso;
use crate::usb::{DiskIdentity, SWM_PART_BYTES, prepare_disk};
use crate::wim::{ImageInfo, WimFile};
use rayon::prelude::*;
use std::fs;
use std::os::windows::fs::MetadataExt;
use windows::Win32::Storage::FileSystem::FILE_ATTRIBUTE_REPARSE_POINT;
use std::path::{Path, PathBuf};
use windowcraft_config::Profile;
use windowcraft_engine::download::{block_on, download};
use windowcraft_engine::jobs::JobContext;

/// A progress step of ISO Studio. The app names it in the user's language
/// through `set_step_names`; without that, for example in tests, it is English.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum IsoStep {
    Mounting,
    CopyingMedia,
    WritingAnswerFile,
    ExportingDrivers,
    InjectingBoot(usize),
    ConvertingEsd,
    InjectingInstall(usize),
    BuildingIso,
    SplittingWim,
    CopyingToUsb,
    Partitioning,
    Preflight,
    WorkingImage,
    MountingImage,
    ApplyingUpdates,
    ApplyingGroups,
    CleaningComponents,
    CommittingImage,
    ServicingBootImage,
    CompressingImage,
    WritingReport,
    ExportingInventory,
}

impl IsoStep {
    pub fn english(self) -> String {
        match self {
            Self::Mounting => "Mounting ISO".to_owned(),
            Self::CopyingMedia => "Copying installation media".to_owned(),
            Self::WritingAnswerFile => "Writing answer file and first-boot scripts".to_owned(),
            Self::ExportingDrivers => "Exporting system drivers".to_owned(),
            Self::InjectingBoot(count) => format!("Injecting {count} storage drivers into boot.wim"),
            Self::ConvertingEsd => "Converting install.esd to install.wim".to_owned(),
            Self::InjectingInstall(count) => format!("Injecting {count} drivers into install.wim"),
            Self::BuildingIso => "Building ISO".to_owned(),
            Self::SplittingWim => "Splitting install.wim".to_owned(),
            Self::CopyingToUsb => "Copying files to USB".to_owned(),
            Self::Partitioning => "Partitioning USB drive".to_owned(),
            Self::Preflight => "Running preflight checks".to_owned(),
            Self::WorkingImage => "Exporting working edition image".to_owned(),
            Self::MountingImage => "Mounting Windows image".to_owned(),
            Self::ApplyingUpdates => "Integrating updates".to_owned(),
            Self::ApplyingGroups => "Applying removal groups".to_owned(),
            Self::CleaningComponents => "Cleaning component store".to_owned(),
            Self::CommittingImage => "Committing image changes".to_owned(),
            Self::ServicingBootImage => "Updating boot image".to_owned(),
            Self::CompressingImage => "Compressing final install image".to_owned(),
            Self::WritingReport => "Writing build report".to_owned(),
            Self::ExportingInventory => "Exporting image inventory".to_owned(),
        }
    }
}

static STEP_NAMES: std::sync::OnceLock<fn(IsoStep) -> String> = std::sync::OnceLock::new();

/// Sets how steps are named in progress and in the job log. The first call wins.
pub fn set_step_names(names: fn(IsoStep) -> String) {
    let _ = STEP_NAMES.set(names);
}

pub(crate) fn report_step(context: &JobContext, fraction: f32, step: IsoStep) {
    let name = STEP_NAMES.get().map_or_else(|| step.english(), |names| names(step));
    context.progress(fraction, name);
}

fn step(context: &JobContext, fraction: f32, iso_step: IsoStep) {
    report_step(context, fraction, iso_step);
}


/// Finds the install image in an extracted media tree.
pub fn install_image(media: &Path) -> Option<PathBuf> {
    ["install.wim", "install.esd"].iter().map(|name| media.join("sources").join(name)).find(|path| path.exists())
}

/// Confirms the media holds a Windows 11 install image and lists its editions.
pub fn validate_media(media: &Path) -> Result<Vec<ImageInfo>> {
    let image = install_image(media)
        .ok_or_else(|| IsoError::Invalid("no sources\\install.wim or install.esd on this media".to_owned()))?;
    let images = WimFile::open(&image)?.images()?;
    if images.iter().any(ImageInfo::is_windows_11) {
        Ok(images)
    } else {
        Err(IsoError::Invalid("this media does not contain a Windows 11 image".to_owned()))
    }
}

/// Picks the Pro image when present, otherwise the first one.
pub fn default_edition(images: &[ImageInfo]) -> Option<&ImageInfo> {
    images.iter().find(|image| image.edition == "Professional").or_else(|| images.first())
}

/// Copies a directory tree in parallel, reporting bytes as they land.
pub fn copy_tree(source: &Path, destination: &Path, context: Option<&JobContext>) -> Result<()> {
    fs::create_dir_all(destination).map_err(|e| IsoError::io(destination.display().to_string(), e))?;
    for path in [source, destination] {
        let metadata = fs::symlink_metadata(path).map_err(|e| IsoError::io(path.display().to_string(), e))?;
        if metadata.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT.0 != 0 {
            return Err(IsoError::Invalid(format!("Refusing to follow {}", path.display())));
        }
    }
    let entries: Vec<_> = fs::read_dir(source).and_then(Iterator::collect)
        .map_err(|e| IsoError::io(source.display().to_string(), e))?;
    entries.par_iter().try_for_each(|entry| {
        if let Some(context) = context {
            context.cancel.check().map_err(IsoError::Engine)?;
        }
        let target = destination.join(entry.file_name());
        let metadata = entry.metadata().map_err(|e| IsoError::io(entry.path().display().to_string(), e))?;
        if metadata.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT.0 != 0
            || fs::symlink_metadata(&target).is_ok_and(|m| m.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT.0 != 0)
        {
            return Err(IsoError::Invalid(format!("Cannot copy a link at {}", entry.path().display())));
        }
        if metadata.is_dir() {
            copy_tree(&entry.path(), &target, context)
        } else {
            fs::copy(entry.path(), &target).map(drop).map_err(|e| IsoError::io(target.display().to_string(), e))?;
            clear_read_only(&target)
        }
    })
}

/// Files copied from an ISO arrive read-only.
fn clear_read_only(path: &Path) -> Result<()> {
    let metadata = fs::metadata(path).map_err(|e| IsoError::io(path.display().to_string(), e))?;
    let mut permissions = metadata.permissions();
    if !permissions.readonly() {
        return Ok(());
    }
    #[allow(clippy::permissions_set_readonly_false)]
    permissions.set_readonly(false);
    fs::set_permissions(path, permissions).map_err(|e| IsoError::io(path.display().to_string(), e))
}

/// Copies a directory tree in parallel using a dedicated rayon thread pool.
pub fn copy_tree_with_threads(
    source: &Path,
    destination: &Path,
    threads: usize,
    context: Option<&JobContext>,
) -> Result<()> {
    let pool = rayon::ThreadPoolBuilder::new()
        .num_threads(threads.max(1))
        .build()
        .map_err(|e| IsoError::Invalid(format!("failed to create copy thread pool: {e}")))?;
    pool.install(|| copy_tree(source, destination, context))
}

/// Deletes a media tree left by an earlier ISO. Read-only flags are cleared
/// first, and links are removed without entering them.
pub(crate) fn remove_media(media: &Path) -> Result<()> {
    fn clear(path: &Path) -> Result<()> {
        let metadata = fs::symlink_metadata(path).map_err(|e| IsoError::io(path.display().to_string(), e))?;
        if metadata.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT.0 != 0 {
            return Err(IsoError::Invalid(format!("Refusing to follow {}", path.display())));
        }
        if metadata.is_dir() {
            for entry in fs::read_dir(path).map_err(|e| IsoError::io(path.display().to_string(), e))? {
                let entry = entry.map_err(|e| IsoError::io(path.display().to_string(), e))?;
                clear(&entry.path())?;
            }
        } else if metadata.permissions().readonly() {
            clear_read_only(path)?;
        }
        Ok(())
    }
    match fs::symlink_metadata(media) {
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(()),
        Err(error) => return Err(IsoError::io(media.display().to_string(), error)),
        Ok(_) => {}
    }
    clear(media)?;
    fs::remove_dir_all(media).map_err(|e| IsoError::io(media.display().to_string(), e))
}

fn write_text(path: &Path, text: &str) -> Result<()> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).map_err(|e| IsoError::io(parent.display().to_string(), e))?;
    }
    fs::write(path, text).map_err(|e| IsoError::io(path.display().to_string(), e))
}

/// Stages the WindowCraft executable and profile under `scripts\WindowCraft`.
pub(crate) fn stage_bundle(scripts: &Path, profile: &Profile) -> Result<()> {
    let bundle = scripts.join("WindowCraft");
    write_text(&bundle.join("profile.json"), &profile.to_json())?;
    let executable = std::env::current_exe().map_err(|e| IsoError::io("current executable", e))?;
    fs::copy(&executable, bundle.join("windowcraft.exe"))
        .map_err(|e| IsoError::io(bundle.display().to_string(), e))?;
    Ok(())
}

/// Copies the media tree to a prepared stick, splitting a large install image
/// so the FAT32 file size limit never applies.
pub fn copy_to_usb(media: &Path, root: &Path, context: &JobContext) -> Result<()> {
    copy_to_prepared_usb(media, || Ok(root.to_owned()), context)
}

fn copy_to_prepared_usb(
    media: &Path,
    prepare: impl FnOnce() -> Result<PathBuf>,
    context: &JobContext,
) -> Result<()> {
    context.cancel.check().map_err(IsoError::Engine)?;
    let image = media.join(r"sources\install.wim");
    let oversized = fs::metadata(&image).is_ok_and(|metadata| metadata.len() > SWM_PART_BYTES);
    // Parked beside the media tree, because a file above 4 GB cannot be
    // copied to FAT32 at all.
    let parked = media.with_file_name("install.wim.parked");

    if oversized {
        step(context, 0.73, IsoStep::SplittingWim);
        let sources = media.join("sources");
        remove_split_parts(&sources)?;
        let split_target = sources.join("install.swm");
        WimFile::open(&image)?.split(&split_target, SWM_PART_BYTES)?;
        fs::rename(&image, &parked).map_err(|e| IsoError::io(image.display().to_string(), e))?;
    }

    let copied = context.cancel.check().map_err(IsoError::Engine).and_then(|()| {
        let root = prepare()?;
        context.cancel.check().map_err(IsoError::Engine)?;
        step(context, 0.8, IsoStep::CopyingToUsb);
        copy_tree(media, &root, Some(context))
    });

    if oversized {
        // The work tree must stay usable whatever the copy did. Parts left in
        // it would go into the next ISO next to install.wim.
        fs::rename(&parked, &image).map_err(|e| IsoError::io(image.display().to_string(), e))?;
        remove_split_parts(&media.join("sources"))?;
    }
    copied
}

/// Deletes `install.swm`, `install2.swm` and the other parts of a split image.
fn remove_split_parts(sources: &Path) -> Result<()> {
    let Ok(entries) = fs::read_dir(sources) else { return Ok(()) };
    for entry in entries.flatten() {
        let path = entry.path();
        let name = entry.file_name().to_string_lossy().to_ascii_lowercase();
        if name.starts_with("install") && name.ends_with(".swm") {
            fs::remove_file(&path).map_err(|e| IsoError::io(path.display().to_string(), e))?;
        }
    }
    Ok(())
}

/// Lists the editions of an ISO without copying it: the ISO is mounted read-only
/// for the time of the read.
pub fn read_editions(iso: &Path) -> Result<Vec<ImageInfo>> {
    let mounted = MountedIso::attach(iso)?;
    validate_media(mounted.root())
}

/// Writes the media tree of a media-only build to a USB drive, then deletes
/// the tree. An ESD cannot be split, so an install.esd above the FAT32 file
/// size limit becomes install.wim first.
pub fn write_built_media_to_usb(work: &Path, disk: u32, identity: &DiskIdentity, context: &JobContext) -> Result<()> {
    context.cancel.check().map_err(IsoError::Engine)?;
    let media = work.join("media");
    validate_media(&media)?;
    let esd = media.join(r"sources\install.esd");
    if fs::metadata(&esd).is_ok_and(|metadata| metadata.len() > SWM_PART_BYTES) {
        step(context, 0.72, IsoStep::ConvertingEsd);
        let wim = media.join(r"sources\install.wim");
        WimFile::open(&esd)?.export_image(1, &WimFile::create(&wim)?)?;
        fs::remove_file(&esd).map_err(|e| IsoError::io(esd.display().to_string(), e))?;
    }
    copy_to_prepared_usb(&media, || {
        step(context, 0.74, IsoStep::Partitioning);
        prepare_disk(disk, identity, "WIN11", &context.cancel)
    }, context)?;
    remove_media(&media)
}

/// Downloads an ISO and verifies it when an expected hash is available.
pub fn download_iso(url: &str, destination: &Path, sha256: Option<&str>, context: &JobContext) -> Result<()> {
    block_on(download(url, destination, sha256, &context.cancel, |received, total| {
        if let Some(total) = total.filter(|&total| total > 0) {
            context.progress(received as f32 / total as f32, format!("{} / {} MB", received >> 20, total >> 20));
        }
    }))
    .map_err(IsoError::Engine)?
    .map_err(IsoError::Engine)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn split_parts_are_removed_and_the_rest_of_sources_stays() {
        let dir = tempfile::tempdir().unwrap();
        for name in ["install.swm", "INSTALL2.SWM", "install.wim", "boot.wim", "other.swm"] {
            fs::write(dir.path().join(name), b"x").unwrap();
        }
        remove_split_parts(dir.path()).unwrap();
        let mut left: Vec<String> =
            fs::read_dir(dir.path()).unwrap().map(|entry| entry.unwrap().file_name().to_string_lossy().into_owned()).collect();
        left.sort();
        assert_eq!(left, ["boot.wim", "install.wim", "other.swm"]);
        remove_split_parts(&dir.path().join("missing")).unwrap();
    }

    fn media() -> tempfile::TempDir {
        let dir = tempfile::tempdir().unwrap();
        fs::create_dir_all(dir.path().join("sources")).unwrap();
        dir
    }

    #[test]
    fn media_without_an_install_image_is_rejected() {
        let dir = media();
        assert!(validate_media(dir.path()).is_err());
    }

    #[test]
    fn edition_defaults_to_pro() {
        let image = |index, edition: &str| ImageInfo {
            index,
            name: String::new(),
            edition: edition.to_owned(),
            architecture: "x64".to_owned(),
            build: "26100".to_owned(),
        };
        let images = [image(1, "Core"), image(6, "Professional")];
        assert_eq!(default_edition(&images).unwrap().index, 6);
        assert_eq!(default_edition(&images[..1]).unwrap().index, 1);
        assert!(default_edition(&[]).is_none());
    }

    #[test]
    fn a_small_image_is_copied_without_splitting_and_stays_in_the_work_tree() {
        let work = tempfile::tempdir().unwrap();
        let media = work.path().join("media");
        fs::create_dir_all(media.join("sources")).unwrap();
        fs::write(media.join(r"sources\install.wim"), b"wim").unwrap();
        fs::write(media.join("setup.exe"), b"exe").unwrap();
        let usb = tempfile::tempdir().unwrap();

        let job = windowcraft_engine::jobs::spawn("usb", {
            let (media, root) = (media.clone(), usb.path().to_path_buf());
            move |context| {
                copy_to_usb(&media, &root, context).map_err(|e| windowcraft_engine::EngineError::Invalid(e.to_string()))?;
                Ok(String::new())
            }
        });
        job.join();

        assert_eq!(fs::read(usb.path().join(r"sources\install.wim")).unwrap(), b"wim");
        assert!(media.join(r"sources\install.wim").exists());
        assert!(!usb.path().join("install.wim.parked").exists());
    }

    #[test]
    fn copy_clears_read_only_attributes() {
        let source = tempfile::tempdir().unwrap();
        let target = tempfile::tempdir().unwrap();
        let file = source.path().join("f");
        fs::write(&file, b"x").unwrap();
        let mut permissions = fs::metadata(&file).unwrap().permissions();
        permissions.set_readonly(true);
        fs::set_permissions(&file, permissions).unwrap();

        copy_tree(source.path(), target.path(), None).unwrap();
        assert!(!fs::metadata(target.path().join("f")).unwrap().permissions().readonly());
    }

}
