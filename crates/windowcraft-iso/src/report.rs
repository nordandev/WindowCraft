// Made by Nordan
//! Persistent build checkpoint (`build.json`), final report (`report.json`) and build plan types.

use crate::error::{IsoError, Result};
use crate::groups::{Category, Mode};
use crate::recipe::{Compression, Recipe};
use crate::wim::ImageInfo;
use serde::{Deserialize, Serialize};
use std::fs;
use std::path::{Path, PathBuf};
use windowcraft_config::Profile;
use windowcraft_engine::atomicfs::atomic_write;

/// Current `build.json` format version.
pub const BUILD_STATE_FORMAT: u32 = 1;

/// Ordered stages of the offline ISO builder.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum BuildStage {
    Preflight,
    Extract,
    WorkingImage,
    Mount,
    Updates,
    Apply,
    Cleanup,
    Commit,
    BootImage,
    Compress,
    Media,
    WriteIso,
    Report,
}

impl BuildStage {
    /// Returns the next stage in build order, or `None` after `Report`.
    pub fn next(self) -> Option<Self> {
        match self {
            Self::Preflight => Some(Self::Extract),
            Self::Extract => Some(Self::WorkingImage),
            Self::WorkingImage => Some(Self::Mount),
            Self::Mount => Some(Self::Updates),
            Self::Updates => Some(Self::Apply),
            Self::Apply => Some(Self::Cleanup),
            Self::Cleanup => Some(Self::Commit),
            Self::Commit => Some(Self::BootImage),
            Self::BootImage => Some(Self::Compress),
            Self::Compress => Some(Self::Media),
            Self::Media => Some(Self::WriteIso),
            Self::WriteIso => Some(Self::Report),
            Self::Report => None,
        }
    }

    /// Checkpoint label used in logs and reports.
    pub fn label(self) -> &'static str {
        match self {
            Self::Preflight => "preflight",
            Self::Extract => "extract",
            Self::WorkingImage => "working-image",
            Self::Mount => "mount",
            Self::Updates => "updates",
            Self::Apply => "apply",
            Self::Cleanup => "cleanup",
            Self::Commit => "committed",
            Self::BootImage => "boot-image",
            Self::Compress => "compressed",
            Self::Media => "media-ready",
            Self::WriteIso => "write-iso",
            Self::Report => "report",
        }
    }
}

/// Lifecycle state stored in `work/build.json`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum BuildStatus {
    InProgress,
    SizeLimitExceeded,
    Completed,
    Failed,
}

/// Serializable summary of the chosen Windows edition.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct EditionSummary {
    pub index: u32,
    pub name: String,
    pub edition: String,
    pub architecture: String,
    pub build: String,
}

impl From<&ImageInfo> for EditionSummary {
    fn from(info: &ImageInfo) -> Self {
        Self {
            index: info.index,
            name: info.name.clone(),
            edition: info.edition.clone(),
            architecture: info.architecture.clone(),
            build: info.build.clone(),
        }
    }
}

impl EditionSummary {
    /// Answer file `processorArchitecture` token for this image.
    pub fn unattend_arch(&self) -> &'static str {
        if self.architecture.eq_ignore_ascii_case("ARM64") {
            "arm64"
        } else {
            "amd64"
        }
    }
}

/// Staged update file with the SHA-256 recorded at selection time.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct UpdateDigest {
    pub source: PathBuf,
    pub staged: PathBuf,
    pub sha256: String,
}

/// Elapsed wall-clock seconds for one stage.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct StageTiming {
    pub stage: BuildStage,
    pub seconds: f64,
}

/// Per-group outcome counters written to `build.json` and `report.json`.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct GroupCounts {
    pub group_id: String,
    pub removed: usize,
    pub not_present: usize,
    pub deferred: usize,
    pub disabled: usize,
}

impl GroupCounts {
    pub fn new(group_id: impl Into<String>) -> Self {
        Self { group_id: group_id.into(), ..Self::default() }
    }
}

/// Byte sizes of `boot.wim` before and after stage 9.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct BootWimSizes {
    pub before_bytes: u64,
    pub after_bytes: u64,
}

/// Read-only preview of what one removal group will do to an image.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PlannedAction {
    pub group_id: String,
    pub title: String,
    pub category: Category,
    pub disable_only: bool,
    pub breaks_servicing: bool,
    pub needs_legacy_setup: bool,
    pub summary: String,
    pub items: Vec<String>,
}

/// Persistent build checkpoint written atomically to `work/build.json`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct BuildState {
    pub format: u32,
    pub status: BuildStatus,
    pub source_iso: PathBuf,
    pub edition_index: u32,
    pub output: PathBuf,
    pub keep_working_files: bool,
    pub recipe: Recipe,
    pub edition: EditionSummary,
    pub language: String,
    pub stage_reached: BuildStage,
    pub mounted_image: Option<PathBuf>,
    #[serde(default)]
    pub update_digests: Vec<UpdateDigest>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub drivers: Vec<crate::drivers::DriverTarget>,
    #[serde(default)]
    pub deferred_items: Vec<String>,
    #[serde(default)]
    pub warnings: Vec<String>,
    #[serde(default)]
    pub stages: Vec<StageTiming>,
    #[serde(default)]
    pub groups: Vec<GroupCounts>,
    #[serde(default)]
    pub removed_logical_bytes: u64,
    #[serde(default)]
    pub boot_wim: Option<BootWimSizes>,
    #[serde(default)]
    pub compressed_with: Option<Compression>,
    #[serde(default)]
    pub oversized_iso: Option<PathBuf>,
    #[serde(default)]
    pub oversized_bytes: Option<u64>,
    #[serde(default)]
    pub iso_size_bytes: Option<u64>,
    #[serde(default)]
    pub iso_sha256: Option<String>,
    #[serde(default)]
    pub profile: Option<Profile>,
}

impl BuildState {
    pub fn path(work: &Path) -> PathBuf {
        work.join("build.json")
    }

    /// Writes `work/build.json` atomically.
    pub fn save(&self, work: &Path) -> Result<()> {
        fs::create_dir_all(work).map_err(|e| IsoError::io(work.display().to_string(), e))?;
        let mut text = serde_json::to_string_pretty(self).map_err(|e| IsoError::Invalid(e.to_string()))?;
        text.push('\n');
        atomic_write(&Self::path(work), text.as_bytes())?;
        Ok(())
    }

    /// Reads `work/build.json` if present and valid.
    pub fn load(work: &Path) -> Option<Self> {
        let text = fs::read_to_string(Self::path(work)).ok()?;
        let clean = text.strip_prefix('\u{FEFF}').unwrap_or(&text);
        serde_json::from_str(clean).ok()
    }

    /// Records or replaces timing for `stage`.
    pub fn record_timing(&mut self, stage: BuildStage, seconds: f64) {
        if let Some(existing) = self.stages.iter_mut().find(|entry| entry.stage == stage) {
            existing.seconds = seconds;
        } else {
            self.stages.push(StageTiming { stage, seconds });
        }
    }

    /// Adds a warning once, avoiding duplicates.
    pub fn push_warning(&mut self, message: impl Into<String>) {
        let message = message.into();
        if !self.warnings.contains(&message) {
            self.warnings.push(message);
        }
    }

    /// Adds a deferred package name once, preserving order.
    pub fn push_deferred(&mut self, package_name: impl Into<String>) {
        let package_name = package_name.into();
        if !self.deferred_items.iter().any(|existing| existing.eq_ignore_ascii_case(&package_name)) {
            self.deferred_items.push(package_name);
        }
    }
}

/// Final build report written next to the ISO and inside the work directory.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct BuildReport {
    pub version: String,
    pub mode: Mode,
    pub recipe: Recipe,
    pub edition: String,
    pub build: String,
    pub language: String,
    pub stages: Vec<StageTiming>,
    pub groups: Vec<GroupCounts>,
    pub removed_logical_bytes: u64,
    pub boot_wim: Option<BootWimSizes>,
    pub iso_path: PathBuf,
    pub iso_size_bytes: u64,
    pub iso_sha256: String,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub drivers: Vec<crate::drivers::DriverTarget>,
    pub deferred_items: Vec<String>,
    pub warnings: Vec<String>,
}

impl BuildReport {
    /// Builds a report from a completed `BuildState`.
    pub fn from_state(state: &BuildState) -> Self {
        Self {
            version: env!("CARGO_PKG_VERSION").to_owned(),
            mode: state.recipe.mode,
            recipe: state.recipe.clone(),
            edition: state.edition.edition.clone(),
            build: state.edition.build.clone(),
            language: state.language.clone(),
            stages: state.stages.clone(),
            groups: state.groups.clone(),
            removed_logical_bytes: state.removed_logical_bytes,
            boot_wim: state.boot_wim,
            iso_path: state.output.clone(),
            iso_size_bytes: state.iso_size_bytes.unwrap_or(0),
            iso_sha256: state.iso_sha256.clone().unwrap_or_default(),
            drivers: state.drivers.clone(),
            deferred_items: state.deferred_items.clone(),
            warnings: state.warnings.clone(),
        }
    }

    /// Writes `report.json` atomically to `path`.
    pub fn save(&self, path: &Path) -> Result<()> {
        check_report_path(path).map_err(|issue| IsoError::Preflight(vec![issue]))?;
        if let Some(parent) = path.parent()
            && !parent.as_os_str().is_empty()
        {
            fs::create_dir_all(parent).map_err(|e| IsoError::io(parent.display().to_string(), e))?;
        }
        let mut text = serde_json::to_string_pretty(self).map_err(|e| IsoError::Invalid(e.to_string()))?;
        text.push('\n');
        atomic_write(path, text.as_bytes())?;
        Ok(())
    }
}

/// The user picks the ISO name, but the adjacent report name is fixed.
pub(crate) fn check_report_path(path: &Path) -> std::result::Result<(), crate::PreflightIssue> {
    match fs::File::open(path) {
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(()),
        Ok(file) if serde_json::from_reader::<_, BuildReport>(std::io::BufReader::new(&file)).is_ok() => return Ok(()),
        _ => {}
    }
    Err(crate::PreflightIssue::ReportConflict { path: path.display().to_string() })
}

/// Path of `report.json` next to the published ISO.
pub fn report_path_for_iso(iso_path: &Path) -> PathBuf {
    iso_path.with_file_name("report.json")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample_state() -> BuildState {
        BuildState {
            format: BUILD_STATE_FORMAT,
            status: BuildStatus::InProgress,
            source_iso: PathBuf::from(r"D:\ISOs\Win11_24H2.iso"),
            edition_index: 6,
            output: PathBuf::from(r"D:\ISOs\Win11_Lite.iso"),
            keep_working_files: false,
            recipe: Recipe::default(),
            edition: EditionSummary {
                index: 6,
                name: "Windows 11 Pro".to_owned(),
                edition: "Professional".to_owned(),
                architecture: "x64".to_owned(),
                build: "26100".to_owned(),
            },
            language: "en-US".to_owned(),
            stage_reached: BuildStage::Commit,
            mounted_image: None,
            drivers: Vec::new(),
            update_digests: vec![UpdateDigest {
                source: PathBuf::from(r"D:\updates\ssu.cab"),
                staged: PathBuf::from(r"D:\work\updates\0_ssu.cab"),
                sha256: "abc123".to_owned(),
            }],
            deferred_items: vec!["Microsoft-Windows-Test-Package".to_owned()],
            warnings: vec!["skipped winsxs-trim".to_owned()],
            stages: vec![
                StageTiming { stage: BuildStage::Preflight, seconds: 0.4 },
                StageTiming { stage: BuildStage::Commit, seconds: 14.2 },
            ],
            groups: vec![GroupCounts {
                group_id: "copilot".to_owned(),
                removed: 2,
                not_present: 1,
                deferred: 0,
                disabled: 3,
            }],
            removed_logical_bytes: 512_000_000,
            boot_wim: Some(BootWimSizes { before_bytes: 600_000_000, after_bytes: 420_000_000 }),
            compressed_with: Some(Compression::Recovery),
            oversized_iso: None,
            oversized_bytes: None,
            iso_size_bytes: Some(3_800_000_000),
            iso_sha256: Some("deadbeef".to_owned()),
            profile: None,
        }
    }

    #[test]
    fn build_json_round_trips_atomically() {
        let dir = tempfile::tempdir().unwrap();
        let state = sample_state();
        state.save(dir.path()).unwrap();

        let loaded = BuildState::load(dir.path()).expect("build.json must load");
        assert_eq!(loaded, state);

        // Corrupt JSON returns None instead of panicking.
        fs::write(BuildState::path(dir.path()), "{not json").unwrap();
        assert!(BuildState::load(dir.path()).is_none());
    }

    #[test]
    fn build_stages_follow_strict_pipeline_order() {
        let expected = [
            BuildStage::Preflight,
            BuildStage::Extract,
            BuildStage::WorkingImage,
            BuildStage::Mount,
            BuildStage::Updates,
            BuildStage::Apply,
            BuildStage::Cleanup,
            BuildStage::Commit,
            BuildStage::BootImage,
            BuildStage::Compress,
            BuildStage::Media,
            BuildStage::WriteIso,
            BuildStage::Report,
        ];
        for pair in expected.windows(2) {
            assert!(pair[0] < pair[1], "{:?} must come before {:?}", pair[0], pair[1]);
            assert_eq!(pair[0].next(), Some(pair[1]));
        }
        assert_eq!(BuildStage::Report.next(), None);
        assert_eq!(BuildStage::Commit.label(), "committed");
        assert_eq!(BuildStage::Compress.label(), "compressed");
        assert_eq!(BuildStage::Media.label(), "media-ready");
    }

    #[test]
    fn report_json_saves_next_to_iso() {
        let dir = tempfile::tempdir().unwrap();
        let iso = dir.path().join("custom.iso");
        let report_path = report_path_for_iso(&iso);
        assert_eq!(report_path, dir.path().join("report.json"));

        let report = BuildReport::from_state(&sample_state());
        report.save(&report_path).unwrap();
        report.save(&report_path).unwrap();
        let text = fs::read_to_string(&report_path).unwrap();
        let parsed: BuildReport = serde_json::from_str(&text).unwrap();
        assert_eq!(parsed, report);
        fs::write(&report_path, b"unrelated").unwrap();
        assert!(report.save(&report_path).is_err());
        assert_eq!(fs::read(report_path).unwrap(), b"unrelated");
    }
}
