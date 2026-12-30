// Made by Nordan
//! Offline Windows image servicing: removal groups, registry hives, WinRE, WinSxS trim and cleanup.

use crate::drivers::{self, DriverPackage};
use crate::error::{IsoError, Result};
use crate::groups::{self, Category, Hive, Mode, RegKind, RegOp, RemovalGroup};
use crate::recipe::{self, Recipe};
use crate::report::GroupCounts;
use std::collections::HashSet;
use std::fs::{self, OpenOptions};
use std::path::{Path, PathBuf};
use std::time::Duration;
use windowcraft_engine::EngineError;
use windowcraft_engine::dism::{
    CapabilityEntry, DismSession, FeatureEntry, PackageEntry, ProvisionedAppx, state as dism_state,
};
use windowcraft_engine::dism_exe::{cleanup_components, dism_exe};
use windowcraft_engine::jobs::{CancelToken, JobContext};
use windowcraft_engine::offline_hive::ImageHives;
use windowcraft_engine::process;
use windowcraft_engine::registry::{Key, RegPath, RegValue, RegistryScope};
use windowcraft_engine::takeown::{force_access, force_remove};
use windowcraft_engine::win::wildcard_match;

const NETFX3_TIMEOUT: Duration = Duration::from_secs(60 * 60);
const EXIT_OK: i32 = 0;
const EXIT_REBOOT_REQUIRED: i32 = 3010;

/// Redundant cache, log, dump and WER paths cleared when `remove_redundant_data` is on.
pub const REDUNDANT_DATA_PATTERNS: [&str; 8] = [
    r"Windows\SoftwareDistribution\Download\*",
    r"Windows\Temp\*",
    r"Windows\Logs\CBS\*",
    r"Windows\Logs\DISM\*",
    r"Windows\Minidump\*",
    r"Windows\LiveKernelReports\*",
    r"ProgramData\Microsoft\Windows\WER\ReportQueue\*",
    r"ProgramData\Microsoft\Windows\WER\ReportArchive\*",
];

/// Replaces `{lang}` placeholders with the image's detected language tag.
pub fn substitute_lang(pattern: &str, language: &str) -> String {
    pattern.replace("{lang}", language)
}

/// ASCII case-insensitive prefix test that never splits UTF-8 code points.
pub fn starts_with_ascii_case_insensitive(text: &str, prefix: &str) -> bool {
    text.get(..prefix.len()).is_some_and(|head| head.eq_ignore_ascii_case(prefix))
}

/// True when `error` indicates a CBS package is pending removal and should be deferred.
pub fn is_pending_error(error: &EngineError) -> bool {
    matches!(error, EngineError::Invalid(message) if message.starts_with("pending:"))
}

/// True when a CBS package or capability state is a live item in the image.
fn is_present_state(state: i32) -> bool {
    !matches!(state, dism_state::STATE_NOT_PRESENT | dism_state::STATE_REMOVED | dism_state::STATE_SUPERSEDED)
}

/// True when an optional feature is enabled, pending enable, or partially installed.
fn is_feature_enabled(state: i32) -> bool {
    matches!(
        state,
        dism_state::STATE_INSTALLED | dism_state::STATE_INSTALL_PENDING | dism_state::STATE_PARTIALLY_INSTALLED
    )
}

/// Matches provisioned AppX packages by case-insensitive `DisplayName` prefix.
pub fn match_appx_by_prefix<'a>(installed: &'a [ProvisionedAppx], prefix: &str) -> Vec<&'a ProvisionedAppx> {
    installed
        .iter()
        .filter(|entry| starts_with_ascii_case_insensitive(&entry.display_name, prefix))
        .collect()
}

/// Matches present CBS packages by case-insensitive name prefix after `{lang}` substitution.
pub fn match_packages_by_prefix<'a>(
    installed: &'a [PackageEntry],
    raw_prefix: &str,
    language: &str,
) -> Vec<&'a PackageEntry> {
    let prefix = substitute_lang(raw_prefix, language);
    installed
        .iter()
        .filter(|entry| is_present_state(entry.state) && starts_with_ascii_case_insensitive(&entry.name, &prefix))
        .collect()
}

/// Matches present capabilities by case-insensitive name prefix after `{lang}` substitution.
pub fn match_capabilities_by_prefix<'a>(
    installed: &'a [CapabilityEntry],
    raw_prefix: &str,
    language: &str,
) -> Vec<&'a CapabilityEntry> {
    let prefix = substitute_lang(raw_prefix, language);
    installed
        .iter()
        .filter(|entry| is_present_state(entry.state) && starts_with_ascii_case_insensitive(&entry.name, &prefix))
        .collect()
}

/// True when `group` runs in disable-only mode under `recipe`.
pub fn is_group_disable_only(group: &RemovalGroup, recipe: &Recipe) -> bool {
    group.disable_only && recipe.disable_only.iter().any(|id| id == &group.id)
}

/// True when DISM component cleanup should pass `/ResetBase`. Lite never uses `/ResetBase`.
pub fn should_reset_base(recipe: &Recipe, selected_ids: &[&str]) -> bool {
    recipe.mode != Mode::Lite && selected_ids.contains(&"component-reset")
}

/// True when `winsxs-trim` must be skipped because deferred packages still need CBS on first boot.
pub fn should_skip_winsxs_trim(deferred_items: &[String]) -> bool {
    !deferred_items.is_empty()
}

/// True when a `Windows\WinSxS` entry name is preserved by `winsxs_keep`.
pub fn should_keep_winsxs_entry(name: &str, keep_list: &[String]) -> bool {
    keep_list.iter().any(|keep| starts_with_ascii_case_insensitive(name, keep))
}

/// Resolves a relative path pattern under `root`. Wildcards (`*`) are allowed only in the last segment.
pub fn resolve_relative_paths(root: &Path, pattern: &str) -> Result<Vec<PathBuf>> {
    if pattern.is_empty() || pattern.starts_with(['\\', '/']) || pattern.contains("..") {
        return Err(IsoError::Invalid(format!("invalid relative image path \"{pattern}\"")));
    }
    let segments: Vec<&str> = pattern.split(['\\', '/']).collect();
    if segments.iter().any(|s| s.is_empty()) {
        return Err(IsoError::Invalid(format!("empty path segment in \"{pattern}\"")));
    }
    let (last, parents) = segments.split_last().ok_or_else(|| IsoError::Invalid(pattern.to_owned()))?;
    if parents.iter().any(|s| s.contains('*')) {
        return Err(IsoError::Invalid(format!("wildcard outside last segment in \"{pattern}\"")));
    }

    let mut parent_dir = root.to_path_buf();
    for segment in parents {
        parent_dir.push(segment);
    }

    if last.contains('*') {
        let Ok(entries) = fs::read_dir(&parent_dir) else {
            return Ok(Vec::new());
        };
        let mut matched: Vec<PathBuf> = entries
            .flatten()
            .filter(|entry| {
                let name = entry.file_name().to_string_lossy().into_owned();
                wildcard_match(last, &name)
            })
            .map(|entry| entry.path())
            .collect();
        matched.sort();
        Ok(matched)
    } else {
        let target = parent_dir.join(last);
        if fs::symlink_metadata(&target).is_ok() {
            Ok(vec![target])
        } else {
            Ok(Vec::new())
        }
    }
}

/// Converts a catalog `(RegKind, serde_json::Value)` pair into an engine `RegValue`.
pub fn json_to_reg_value(kind: RegKind, value: &serde_json::Value) -> Result<RegValue> {
    match kind {
        RegKind::Dword => {
            let number = value
                .as_u64()
                .and_then(|v| u32::try_from(v).ok())
                .ok_or_else(|| IsoError::Invalid(format!("invalid DWORD registry value: {value}")))?;
            Ok(RegValue::DWord(number))
        }
        RegKind::Qword => {
            let number = value
                .as_u64()
                .ok_or_else(|| IsoError::Invalid(format!("invalid QWORD registry value: {value}")))?;
            Ok(RegValue::QWord(number))
        }
        RegKind::String => {
            let text = value
                .as_str()
                .ok_or_else(|| IsoError::Invalid(format!("invalid String registry value: {value}")))?;
            Ok(RegValue::String(text.to_owned()))
        }
        RegKind::Expand => {
            let text = value
                .as_str()
                .ok_or_else(|| IsoError::Invalid(format!("invalid Expand registry value: {value}")))?;
            Ok(RegValue::ExpandString(text.to_owned()))
        }
        RegKind::Multi => {
            let items = value
                .as_array()
                .ok_or_else(|| IsoError::Invalid(format!("invalid Multi registry value: {value}")))?;
            let mut strings = Vec::with_capacity(items.len());
            for item in items {
                let text = item
                    .as_str()
                    .ok_or_else(|| IsoError::Invalid(format!("non-string entry in Multi registry value: {item}")))?;
                strings.push(text.to_owned());
            }
            Ok(RegValue::MultiString(strings))
        }
        RegKind::Binary => {
            if let Some(items) = value.as_array() {
                let mut bytes = Vec::with_capacity(items.len());
                for item in items {
                    let byte = item
                        .as_u64()
                        .and_then(|v| u8::try_from(v).ok())
                        .ok_or_else(|| IsoError::Invalid(format!("invalid byte in Binary registry value: {item}")))?;
                    bytes.push(byte);
                }
                Ok(RegValue::Binary(bytes))
            } else if let Some(hex) = value.as_str() {
                let clean: String = hex.chars().filter(|c| !c.is_ascii_whitespace() && *c != ',').collect();
                if !clean.len().is_multiple_of(2) {
                    return Err(IsoError::Invalid(format!("odd-length hex string for Binary value: {hex}")));
                }
                let mut bytes = Vec::with_capacity(clean.len() / 2);
                for pair in clean.as_bytes().as_chunks::<2>().0 {
                    let text = std::str::from_utf8(pair).map_err(|_| IsoError::Invalid(hex.to_owned()))?;
                    let byte = u8::from_str_radix(text, 16)
                        .map_err(|_| IsoError::Invalid(format!("invalid hex byte '{text}'")))?;
                    bytes.push(byte);
                }
                Ok(RegValue::Binary(bytes))
            } else {
                Err(IsoError::Invalid(format!("invalid Binary registry value: {value}")))
            }
        }
    }
}

/// True when `op` deletes an Edge uninstall key that must wait until Edge folders are confirmed gone.
pub fn is_edge_uninstall_key(op: &RegOp) -> bool {
    matches!(
        op,
        RegOp::DeleteKey { path, .. }
            if path.to_ascii_lowercase().contains(r"uninstall\microsoft edge")
    )
}

/// Builds `dism.exe` arguments to enable .NET Framework 3.5 from local `sources\sxs`.
pub fn netfx3_arguments(mount: &Path, sxs: &Path, scratch: &Path) -> Vec<String> {
    vec![
        "/English".to_owned(),
        format!("/Image:{}", mount.display()),
        "/Enable-Feature".to_owned(),
        "/FeatureName:NetFx3".to_owned(),
        "/All".to_owned(),
        "/LimitAccess".to_owned(),
        format!("/Source:{}", sxs.display()),
        format!("/ScratchDir:{}", scratch.display()),
    ]
}

/// Outcome of a single registry operation against a loaded offline hive.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RegOutcome {
    Set,
    Removed,
    NotPresent,
}

/// Applies one `RegOp` against a loaded hive mounted at `hive_root` (for example `HKLM\WC1234_SYSTEM`).
pub fn apply_reg_op(hive_root: &str, op: &RegOp) -> Result<RegOutcome> {
    let reg_path = RegPath::parse(&format!("{hive_root}\\{}", op.path()))?;
    match op {
        RegOp::Set { name, kind, value, .. } => {
            let encoded = json_to_reg_value(*kind, value)?;
            Key::create(&reg_path)?.write(name, &encoded)?;
            Ok(RegOutcome::Set)
        }
        RegOp::DeleteKey { .. } => {
            let exists = Key::open(&reg_path)?.is_some();
            if exists {
                RegistryScope::System.delete_tree(&reg_path)?;
                Ok(RegOutcome::Removed)
            } else {
                Ok(RegOutcome::NotPresent)
            }
        }
        RegOp::DeleteValue { name, .. } => {
            let Some(key) = Key::open_writable(&reg_path)? else {
                return Ok(RegOutcome::NotPresent);
            };
            if key.read(name)?.is_some() {
                key.delete_value(name)?;
                Ok(RegOutcome::Removed)
            } else {
                Ok(RegOutcome::NotPresent)
            }
        }
    }
}

/// Result returned by Stage 7 (`apply_groups`).
pub struct ApplyOutput {
    pub groups: Vec<GroupCounts>,
    pub removed_logical_bytes: u64,
    pub deferred_items: Vec<String>,
    pub warnings: Vec<String>,
}

fn push_unique_ci(list: &mut Vec<String>, item: String) {
    if !list.iter().any(|existing| existing.eq_ignore_ascii_case(&item)) {
        list.push(item);
    }
}

fn push_unique(list: &mut Vec<String>, item: String) {
    if !list.contains(&item) {
        list.push(item);
    }
}

fn needs_netfx3(features: &[FeatureEntry], requested: bool) -> Result<bool> {
    if !requested {
        return Ok(false);
    }
    let feature = features.iter().find(|f| f.name.eq_ignore_ascii_case("NetFx3"))
        .ok_or_else(windowcraft_engine::dism::netfx3_unavailable)?;
    Ok(!is_feature_enabled(feature.state))
}

/// Runs `dism.exe /Enable-Feature /FeatureName:NetFx3` from `media\sources\sxs`.
fn enable_netfx3(mount: &Path, media: &Path, scratch: &Path, cancel: &CancelToken) -> Result<()> {
    let sxs = media.join(r"sources\sxs");
    if !sxs.is_dir() {
        return Err(IsoError::Invalid(format!(
            "cannot enable .NET Framework 3.5: {} does not exist",
            sxs.display()
        )));
    }
    let exe = dism_exe()?;
    let args = netfx3_arguments(mount, &sxs, scratch);
    let refs: Vec<&str> = args.iter().map(String::as_str).collect();
    let output = process::run(&exe, &refs, cancel, NETFX3_TIMEOUT, |_| {})?;
    if matches!(output.code, EXIT_OK | EXIT_REBOOT_REQUIRED) {
        return Ok(());
    }
    Err(IsoError::Engine(EngineError::Process {
        program: exe.display().to_string(),
        code: output.code,
        detail: output.text.lines().rev().take(20).collect::<Vec<_>>().into_iter().rev().collect::<Vec<_>>().join("\n"),
    }))
}

/// Truncates `Windows\System32\Recovery\winre.wim` to 0 bytes, returning original byte length.
fn truncate_winre(path: &Path) -> Result<Option<u64>> {
    let Ok(meta) = fs::symlink_metadata(path) else {
        return Ok(None);
    };
    let original_bytes = meta.len();
    force_access(path)?;
    let file = OpenOptions::new().write(true).open(path).map_err(|e| IsoError::io(path.display().to_string(), e))?;
    file.set_len(0).map_err(|e| IsoError::io(path.display().to_string(), e))?;
    Ok(Some(original_bytes))
}

fn remove_matches(root: &Path, patterns: &[String], counts: &mut GroupCounts, bytes: &mut u64) -> Result<()> {
    for pattern in patterns {
        let matches = resolve_relative_paths(root, pattern)?;
        if matches.is_empty() {
            counts.not_present += 1;
        }
        for target in matches {
            *bytes = bytes.saturating_add(force_remove(&target)?);
            counts.removed += 1;
        }
    }
    Ok(())
}

/// Applies DISM removals, optional .NET 3.5, non-payload paths/tasks, and offline registry hives.
///
/// Payload-group path deletions, component cleanup, `winsxs-trim`, and redundant data
/// removal run in [`cleanup_and_trim`] after hives are unloaded.
#[allow(clippy::too_many_arguments)]
pub fn apply_groups(
    mount: &Path,
    media: &Path,
    scratch: &Path,
    recipe: &Recipe,
    image_build: &str,
    language: &str,
    install_drivers: &[DriverPackage],
    existing_deferred: &[String],
    context: &JobContext,
) -> Result<ApplyOutput> {
    let selected_ids = recipe::selected_groups(recipe);
    let selected: Vec<&RemovalGroup> = selected_ids.iter().filter_map(|id| groups::group(id)).collect();
    let mut counts: Vec<GroupCounts> = selected.iter().map(|group| GroupCounts::new(group.id.clone())).collect();
    let mut deferred_items: Vec<String> = existing_deferred.to_vec();
    let mut warnings: Vec<String> = Vec::new();
    let mut removed_logical_bytes = 0u64;

    let enable_framework;
    // Phase 1: DISM API (one DismSession per mounted image, dropped before hives or dism.exe).
    {
        let session = DismSession::image(mount)?;
        let installed_appx = session.provisioned_appx()?;
        let installed_caps = session.capabilities()?;
        let installed_pkgs = session.packages()?;
        let installed_features = session.features()?;
        enable_framework = needs_netfx3(&installed_features, recipe.options.enable_netfx3)?;

        let mut removed_appx: HashSet<String> = HashSet::new();
        let mut removed_caps: HashSet<String> = HashSet::new();
        let mut handled_pkgs: HashSet<String> = HashSet::new();

        for (index, group) in selected.iter().enumerate() {
            context.cancel.check().map_err(IsoError::Engine)?;
            let disable_only = is_group_disable_only(group, recipe);
            let group_counts = &mut counts[index];

            if !disable_only {
                for prefix in &group.appx {
                    let matches = match_appx_by_prefix(&installed_appx, prefix);
                    if matches.is_empty() {
                        group_counts.not_present += 1;
                        continue;
                    }
                    for app in matches {
                        let key = app.package_name.to_ascii_lowercase();
                        if !removed_appx.insert(key) {
                            continue;
                        }
                        match session.remove_provisioned_appx(&app.package_name) {
                            Ok(()) => group_counts.removed += 1,
                            Err(err) if err.is_not_found() => group_counts.not_present += 1,
                            Err(err) => return Err(IsoError::Engine(err)),
                        }
                    }
                }

                for raw_prefix in &group.capabilities {
                    let matches = match_capabilities_by_prefix(&installed_caps, raw_prefix, language);
                    if matches.is_empty() {
                        group_counts.not_present += 1;
                        continue;
                    }
                    for cap in matches {
                        let key = cap.name.to_ascii_lowercase();
                        if !removed_caps.insert(key) {
                            continue;
                        }
                        match session.remove_capability(&cap.name) {
                            Ok(()) => group_counts.removed += 1,
                            Err(err) if err.is_not_found() => group_counts.not_present += 1,
                            Err(err) => return Err(IsoError::Engine(err)),
                        }
                    }
                }

                for raw_prefix in &group.packages {
                    let matches = match_packages_by_prefix(&installed_pkgs, raw_prefix, language);
                    if matches.is_empty() {
                        group_counts.not_present += 1;
                        continue;
                    }
                    for pkg in matches {
                        let key = pkg.name.to_ascii_lowercase();
                        if !handled_pkgs.insert(key) {
                            continue;
                        }
                        if pkg.state == dism_state::STATE_UNINSTALL_PENDING {
                            push_unique_ci(&mut deferred_items, pkg.name.clone());
                            group_counts.deferred += 1;
                            continue;
                        }
                        match session.remove_package(&pkg.name) {
                            Ok(()) => group_counts.removed += 1,
                            Err(err) if is_pending_error(&err) => {
                                push_unique_ci(&mut deferred_items, pkg.name.clone());
                                group_counts.deferred += 1;
                            }
                            Err(err) if err.is_not_found() => group_counts.not_present += 1,
                            Err(err) => return Err(IsoError::Engine(err)),
                        }
                    }
                }
            }

            for feature_name in &group.features {
                let entry = installed_features
                    .iter()
                    .find(|item| item.name.eq_ignore_ascii_case(feature_name));
                let Some(entry) = entry else {
                    group_counts.not_present += 1;
                    continue;
                };
                if disable_only && !is_feature_enabled(entry.state) {
                    group_counts.not_present += 1;
                    continue;
                }
                if !disable_only && !is_present_state(entry.state) {
                    group_counts.not_present += 1;
                    continue;
                }
                let result = if disable_only {
                    session.disable_feature(&entry.name)
                } else {
                    session.disable_feature_and_payload(&entry.name)
                };
                match result {
                    Ok(()) => {
                        if disable_only {
                            group_counts.disabled += 1;
                        } else {
                            group_counts.removed += 1;
                        }
                    }
                    Err(err) if err.is_not_found() => group_counts.not_present += 1,
                    Err(err) => return Err(IsoError::Engine(err)),
                }
            }
        }
        // `session` drops here before calling dism.exe or loading offline hives.
    }

    // Phase 2: Optional .NET Framework 3.5 enable (must run before component cleanup and WinSxS trim).
    if enable_framework {
        context.cancel.check().map_err(IsoError::Engine)?;
        enable_netfx3(mount, media, scratch, &context.cancel)?;
        if !DismSession::image(mount)?.feature_enabled("NetFx3")? {
            return Err(IsoError::Invalid("DISM did not enable NetFx3 in the image".into()));
        }
    }

    // Phase 3: Optional install-image driver injection.
    if !install_drivers.is_empty() {
        context.cancel.check().map_err(IsoError::Engine)?;
        drivers::inject(mount, install_drivers)?;
    }

    // Phase 4: Scheduled tasks and non-payload file removals (including Edge and WinRE).
    // Payload-category path removals run after DISM component cleanup so CBS stays consistent.
    let mut edge_folders_gone = true;
    let tasks_root = mount.join(r"Windows\System32\Tasks");
    for (index, group) in selected.iter().enumerate() {
        context.cancel.check().map_err(IsoError::Engine)?;
        if is_group_disable_only(group, recipe) {
            continue;
        }
        let group_counts = &mut counts[index];

        remove_matches(&tasks_root, &group.tasks, group_counts, &mut removed_logical_bytes)?;

        if group.category == Category::Payload {
            continue;
        }

        if group.id == "winre" {
            for rel in &group.paths {
                let target = mount.join(rel);
                match truncate_winre(&target)? {
                    Some(bytes) => {
                        removed_logical_bytes = removed_logical_bytes.saturating_add(bytes);
                        group_counts.removed += 1;
                    }
                    None => group_counts.not_present += 1,
                }
            }
            continue;
        }

        remove_matches(mount, &group.paths, group_counts, &mut removed_logical_bytes)?;

        if group.id == "edge" {
            edge_folders_gone = group.paths.iter().all(|rel| fs::symlink_metadata(mount.join(rel)).is_err());
            if !edge_folders_gone {
                push_unique(
                    &mut warnings,
                    "Edge folders were still present after removal; Edge uninstall registry keys were kept.".to_owned(),
                );
            }
        }
    }

    // Phase 5: Offline registry hives (services Start=4 and registry ops; BootSystem kept for stage 9).
    let hives = ImageHives::load(mount)?;
    for (index, group) in selected.iter().enumerate() {
        context.cancel.check().map_err(IsoError::Engine)?;
        let group_counts = &mut counts[index];

        for service in &group.services {
            let path = RegPath::parse(&format!("{}\\ControlSet001\\Services\\{service}", hives.system.root()))?;
            match Key::open_writable(&path)? {
                Some(key) => {
                    key.write("Start", &RegValue::DWord(4))?;
                    group_counts.disabled += 1;
                }
                None => group_counts.not_present += 1,
            }
        }

        for op in group.registry_for_build(image_build) {
            if op.hive() == Hive::BootSystem {
                continue;
            }
            if group.id == "edge" && is_edge_uninstall_key(op) && !edge_folders_gone {
                continue;
            }
            let root = match op.hive() {
                Hive::Software => hives.software.root(),
                Hive::System => hives.system.root(),
                Hive::Default => hives.default.root(),
                Hive::NtUser => hives.ntuser.root(),
                Hive::BootSystem => unreachable!(),
            };
            match apply_reg_op(&root, op)? {
                RegOutcome::Set => group_counts.disabled += 1,
                RegOutcome::Removed => group_counts.removed += 1,
                RegOutcome::NotPresent => group_counts.not_present += 1,
            }
        }
    }
    // Hives must be completely unloaded before component cleanup and commit.
    hives.unload()?;

    Ok(ApplyOutput { groups: counts, removed_logical_bytes, deferred_items, warnings })
}

/// Removes a directory on drop unless disarmed.
struct CleanupDirGuard {
    path: PathBuf,
    armed: bool,
}

impl CleanupDirGuard {
    fn new(path: PathBuf) -> Self {
        Self { path, armed: true }
    }

    fn disarm(&mut self) {
        self.armed = false;
    }
}

impl Drop for CleanupDirGuard {
    fn drop(&mut self) {
        if self.armed {
            let _ = fs::remove_dir_all(&self.path);
        }
    }
}

/// Recursively copies a kept WinSxS entry without following reparse points out of the image.
fn copy_winsxs_entry(source: &Path, destination: &Path) -> Result<u64> {
    let meta = fs::symlink_metadata(source).map_err(|e| IsoError::io(source.display().to_string(), e))?;
    if meta.file_type().is_symlink() {
        return Ok(0);
    }
    if meta.is_dir() {
        fs::create_dir_all(destination).map_err(|e| IsoError::io(destination.display().to_string(), e))?;
        let mut total = 0u64;
        for entry in fs::read_dir(source).map_err(|e| IsoError::io(source.display().to_string(), e))? {
            let entry = entry.map_err(|e| IsoError::io(source.display().to_string(), e))?;
            total = total.saturating_add(copy_winsxs_entry(&entry.path(), &destination.join(entry.file_name()))?);
        }
        return Ok(total);
    }
    if let Some(parent) = destination.parent() {
        fs::create_dir_all(parent).map_err(|e| IsoError::io(parent.display().to_string(), e))?;
    }
    let copied = match fs::copy(source, destination) {
        Ok(bytes) => bytes,
        Err(err) if err.kind() == std::io::ErrorKind::PermissionDenied => {
            force_access(source)?;
            fs::copy(source, destination).map_err(|e| IsoError::io(destination.display().to_string(), e))?
        }
        Err(err) => return Err(IsoError::io(destination.display().to_string(), err)),
    };
    Ok(copied)
}

/// Trims `Windows\WinSxS` to the entries matching `keep_list`, using `remove_tree` to delete the old store.
///
/// Skips with a warning when `deferred_items` is non-empty.
pub(crate) fn trim_winsxs_with<F>(
    windows_dir: &Path,
    keep_list: &[String],
    deferred_items: &[String],
    warnings: &mut Vec<String>,
    remove_tree: F,
) -> Result<(usize, u64)>
where
    F: Fn(&Path) -> Result<u64>,
{
    if should_skip_winsxs_trim(deferred_items) {
        push_unique(
            warnings,
            "Skipped winsxs-trim because deferred packages are pending first-boot removal.".to_owned(),
        );
        return Ok((0, 0));
    }
    let winsxs = windows_dir.join("WinSxS");
    if !winsxs.is_dir() {
        return Ok((0, 0));
    }
    let staging = windows_dir.join("WinSxS.wc-keep");
    if fs::symlink_metadata(&staging).is_ok() {
        let _ = remove_tree(&staging);
    }
    fs::create_dir_all(&staging).map_err(|e| IsoError::io(staging.display().to_string(), e))?;
    let mut guard = CleanupDirGuard::new(staging.clone());

    let mut kept_bytes = 0u64;
    let mut removed_entries = 0usize;
    for entry in fs::read_dir(&winsxs).map_err(|e| IsoError::io(winsxs.display().to_string(), e))? {
        let entry = entry.map_err(|e| IsoError::io(winsxs.display().to_string(), e))?;
        let name = entry.file_name().to_string_lossy().into_owned();
        if should_keep_winsxs_entry(&name, keep_list) {
            kept_bytes = kept_bytes.saturating_add(copy_winsxs_entry(&entry.path(), &staging.join(entry.file_name()))?);
        } else {
            removed_entries += 1;
        }
    }

    let total_removed = remove_tree(&winsxs)?;
    fs::rename(&staging, &winsxs).map_err(|e| IsoError::io(winsxs.display().to_string(), e))?;
    guard.disarm();

    let net_removed_bytes = total_removed.saturating_sub(kept_bytes);
    Ok((removed_entries, net_removed_bytes))
}

/// Runs DISM component cleanup, payload path removals, `winsxs-trim`, and redundant data cleanup.
///
/// Component cleanup uses a fresh `CancelToken` so DISM is never killed mid-cleanup.
pub fn cleanup_and_trim(
    mount: &Path,
    scratch: &Path,
    recipe: &Recipe,
    groups_report: &mut [GroupCounts],
    deferred_items: &[String],
    warnings: &mut Vec<String>,
    context: &JobContext,
) -> Result<u64> {
    let selected_ids = recipe::selected_groups(recipe);
    let reset_base = should_reset_base(recipe, &selected_ids);

    // Never cancel inside DISM component cleanup.
    let no_cancel = CancelToken::new();
    cleanup_components(mount, reset_base, scratch, &no_cancel)?;

    let mut removed_logical_bytes = 0u64;

    // Apply Payload-category path removals now that component cleanup finished.
    for id in &selected_ids {
        context.cancel.check().map_err(IsoError::Engine)?;
        let Some(group) = groups::group(id) else { continue };
        if group.category != Category::Payload || is_group_disable_only(group, recipe) {
            continue;
        }
        let mut counts = groups_report.iter_mut().find(|entry| entry.group_id == group.id);
        for pattern in &group.paths {
            let matches = resolve_relative_paths(mount, pattern)?;
            if matches.is_empty() {
                if let Some(c) = counts.as_deref_mut() {
                    c.not_present += 1;
                }
                continue;
            }
            for target in matches {
                let bytes = force_remove(&target)?;
                removed_logical_bytes = removed_logical_bytes.saturating_add(bytes);
                if let Some(c) = counts.as_deref_mut() {
                    c.removed += 1;
                }
            }
        }
    }

    // Apply winsxs-trim after component cleanup (skipped when any package is deferred).
    if selected_ids.contains(&"winsxs-trim")
        && let Some(trim_group) = groups::group("winsxs-trim")
    {
        context.cancel.check().map_err(IsoError::Engine)?;
        let (removed_entries, bytes) = trim_winsxs_with(
            &mount.join("Windows"),
            &trim_group.winsxs_keep,
            deferred_items,
            warnings,
            |path| force_remove(path).map_err(IsoError::Engine),
        )?;
        removed_logical_bytes = removed_logical_bytes.saturating_add(bytes);
        if let Some(c) = groups_report.iter_mut().find(|entry| entry.group_id == "winsxs-trim") {
            c.removed += removed_entries;
        }
    }

    // Clear redundant caches, logs, crash dumps and WER queues last.
    if recipe.options.remove_redundant_data {
        context.cancel.check().map_err(IsoError::Engine)?;
        for pattern in REDUNDANT_DATA_PATTERNS {
            for target in resolve_relative_paths(mount, pattern)? {
                let bytes = force_remove(&target)?;
                removed_logical_bytes = removed_logical_bytes.saturating_add(bytes);
            }
        }
    }

    Ok(removed_logical_bytes)
}

/// Collects every `Hive::BootSystem` registry op from the selected groups in catalog order.
pub fn boot_system_ops(recipe: &Recipe) -> Vec<&'static RegOp> {
    let mut ops = Vec::new();
    for id in recipe::selected_groups(recipe) {
        if let Some(group) = groups::group(id) {
            for op in &group.registry {
                if op.hive() == Hive::BootSystem {
                    ops.push(op);
                }
            }
        }
    }
    ops
}

/// True when any selected group sets `needs_legacy_setup`.
pub fn recipe_needs_legacy_setup(recipe: &Recipe) -> bool {
    recipe::selected_groups(recipe)
        .iter()
        .filter_map(|id| groups::group(id))
        .any(|group| group.needs_legacy_setup)
}

/// Applies `Hive::BootSystem` registry ops against a loaded `boot.wim` `SYSTEM` hive.
pub fn apply_boot_registry_ops(hive_root: &str, ops: &[&RegOp]) -> Result<usize> {
    let mut applied = 0usize;
    for op in ops {
        if apply_reg_op(hive_root, op)? != RegOutcome::NotPresent {
            applied += 1;
        }
    }
    Ok(applied)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::groups::Mode;
    use serde_json::json;

    #[test]
    fn prefix_matching_is_case_insensitive_for_appx_packages_and_capabilities() {
        let appx = vec![
            ProvisionedAppx {
                display_name: "Microsoft.BingNews".to_owned(),
                package_name: "Microsoft.BingNews_4.0_x64".to_owned(),
            },
            ProvisionedAppx {
                display_name: "microsoft.windowscommunicationsapps".to_owned(),
                package_name: "microsoft.windowscommunicationsapps_1.0".to_owned(),
            },
            ProvisionedAppx {
                display_name: "Microsoft.WindowsStore".to_owned(),
                package_name: "Microsoft.WindowsStore_1.0".to_owned(),
            },
        ];
        assert_eq!(match_appx_by_prefix(&appx, "microsoft.bing").len(), 1);
        assert_eq!(match_appx_by_prefix(&appx, "Microsoft.WindowsCommunicationsApps").len(), 1);
        assert!(match_appx_by_prefix(&appx, "Clipchamp").is_empty());

        let pkgs = vec![
            PackageEntry {
                name: "Microsoft-Windows-LanguageFeatures-OCR-pl-PL-Package~31bf3856ad364e35~amd64~~10.0.26100.1"
                    .to_owned(),
                state: dism_state::STATE_INSTALLED,
                release_type: 0,
            },
            PackageEntry {
                name: "Microsoft-Windows-LanguageFeatures-OCR-en-US-Package~31bf3856ad364e35~amd64~~10.0.26100.1"
                    .to_owned(),
                state: dism_state::STATE_REMOVED,
                release_type: 0,
            },
            PackageEntry {
                name: "Windows-Defender-Client-Package~31bf3856ad364e35~amd64~~10.0.26100.1".to_owned(),
                state: dism_state::STATE_UNINSTALL_PENDING,
                release_type: 0,
            },
        ];
        let matched = match_packages_by_prefix(&pkgs, "Microsoft-Windows-LanguageFeatures-OCR-{lang}-Package", "pl-PL");
        assert_eq!(matched.len(), 1);
        assert!(matched[0].name.contains("pl-PL"));

        // Removed packages are ignored; UninstallPending packages remain visible so they can be deferred.
        assert!(match_packages_by_prefix(&pkgs, "Microsoft-Windows-LanguageFeatures-OCR-{lang}-Package", "en-US").is_empty());
        assert_eq!(match_packages_by_prefix(&pkgs, "Windows-Defender-Client-Package", "pl-PL").len(), 1);

        let caps = vec![
            CapabilityEntry { name: "Language.Speech~~~pl-PL~0.0.1.0".to_owned(), state: dism_state::STATE_INSTALLED },
            CapabilityEntry { name: "Language.OCR~~~pl-PL~0.0.1.0".to_owned(), state: dism_state::STATE_NOT_PRESENT },
        ];
        assert_eq!(match_capabilities_by_prefix(&caps, "Language.Speech~~~{lang}", "pl-PL").len(), 1);
        assert!(match_capabilities_by_prefix(&caps, "Language.OCR~~~{lang}", "pl-PL").is_empty());
    }

    #[test]
    fn lang_substitution_replaces_every_placeholder() {
        assert_eq!(
            substitute_lang("Microsoft-Windows-LanguageFeatures-Speech-{lang}-Package", "de-DE"),
            "Microsoft-Windows-LanguageFeatures-Speech-de-DE-Package"
        );
        assert_eq!(substitute_lang("Language.OCR~~~{lang}", "sr-Latn-RS"), "Language.OCR~~~sr-Latn-RS");
        assert_eq!(substitute_lang("NoPlaceholder", "en-US"), "NoPlaceholder");
    }

    #[test]
    fn deferred_package_skips_winsxs_trim_with_warning() {
        let dir = tempfile::tempdir().unwrap();
        let windows_dir = dir.path().join("Windows");
        let winsxs = windows_dir.join("WinSxS");
        fs::create_dir_all(winsxs.join("Catalogs")).unwrap();
        fs::create_dir_all(winsxs.join("extra_folder")).unwrap();
        fs::write(winsxs.join("extra_folder/data.bin"), b"123456").unwrap();

        let keep = vec!["Catalogs".to_owned()];
        let deferred = vec!["Windows-Defender-Client-Package~1".to_owned()];
        let mut warnings = Vec::new();

        let (removed, bytes) = trim_winsxs_with(&windows_dir, &keep, &deferred, &mut warnings, |_| {
            panic!("remover must not run when deferred packages exist");
        })
        .unwrap();

        assert_eq!((removed, bytes), (0, 0));
        assert!(winsxs.join("extra_folder").exists(), "WinSxS must remain untouched");
        assert_eq!(warnings.len(), 1);
        assert!(warnings[0].contains("winsxs-trim"));
    }

    #[test]
    fn winsxs_trim_keeps_whitelist_and_reports_net_removed_bytes() {
        let dir = tempfile::tempdir().unwrap();
        let windows_dir = dir.path().join("Windows");
        let winsxs = windows_dir.join("WinSxS");
        fs::create_dir_all(winsxs.join("Catalogs")).unwrap();
        fs::create_dir_all(winsxs.join("amd64_microsoft.windows.common-controls_1234")).unwrap();
        fs::create_dir_all(winsxs.join("amd64_unused_pkg_9999")).unwrap();
        fs::write(winsxs.join("Catalogs/cat.dat"), b"abcd").unwrap();
        fs::write(winsxs.join("amd64_microsoft.windows.common-controls_1234/comctl.dll"), b"123456").unwrap();
        fs::write(winsxs.join("amd64_unused_pkg_9999/big.dll"), vec![0u8; 500]).unwrap();

        let keep = vec!["Catalogs".to_owned(), "amd64_microsoft.windows.common-controls".to_owned()];
        let mut warnings = Vec::new();
        let (removed, bytes) = trim_winsxs_with(&windows_dir, &keep, &[], &mut warnings, |path| {
            fn dir_bytes(p: &Path) -> u64 {
                let Ok(meta) = fs::symlink_metadata(p) else { return 0 };
                if meta.is_file() {
                    return meta.len();
                }
                if meta.is_dir() {
                    return fs::read_dir(p)
                        .map(|entries| entries.flatten().map(|e| dir_bytes(&e.path())).sum())
                        .unwrap_or(0);
                }
                0
            }
            let total = dir_bytes(path);
            fs::remove_dir_all(path).map_err(|e| IsoError::io(path.display().to_string(), e))?;
            Ok(total)
        })
        .unwrap();

        assert!(warnings.is_empty());
        assert_eq!(removed, 1);
        assert_eq!(bytes, 500);
        assert!(winsxs.join("Catalogs/cat.dat").exists());
        assert!(winsxs.join("amd64_microsoft.windows.common-controls_1234/comctl.dll").exists());
        assert!(!winsxs.join("amd64_unused_pkg_9999").exists());
        assert!(!windows_dir.join("WinSxS.wc-keep").exists());
    }

    #[test]
    fn resolve_relative_paths_handles_exact_and_last_segment_wildcards() {
        let dir = tempfile::tempdir().unwrap();
        let repo = dir.path().join(r"Windows\System32\DriverStore\FileRepository");
        fs::create_dir_all(repo.join("prnms001.inf_amd64")).unwrap();
        fs::create_dir_all(repo.join("prnms002.inf_amd64")).unwrap();
        fs::create_dir_all(repo.join("nvme.inf_amd64")).unwrap();

        let matched =
            resolve_relative_paths(dir.path(), r"Windows\System32\DriverStore\FileRepository\prn*").unwrap();
        assert_eq!(matched.len(), 2);
        assert!(matched.iter().all(|p| p.file_name().unwrap().to_string_lossy().starts_with("prn")));

        assert!(resolve_relative_paths(dir.path(), r"Windows\NoSuchDir\*").unwrap().is_empty());
        assert!(resolve_relative_paths(dir.path(), r"Windows\..\Escape").is_err());
        assert!(resolve_relative_paths(dir.path(), r"\LeadingSlash").is_err());
        assert!(resolve_relative_paths(dir.path(), r"Windows\*\Middle").is_err());
    }

    #[test]
    fn lite_never_uses_reset_base_and_core_enables_it() {
        let lite = Recipe { mode: Mode::Lite, ..Recipe::default() };
        assert!(!should_reset_base(&lite, &["component-reset"]));

        let core = Recipe { mode: Mode::Core, ..Recipe::default() };
        let core_ids = recipe::selected_groups(&core);
        assert!(should_reset_base(&core, &core_ids));

        let custom_no_reset = Recipe { mode: Mode::Custom, groups: vec!["copilot".to_owned()], ..Recipe::default() };
        assert!(!should_reset_base(&custom_no_reset, &recipe::selected_groups(&custom_no_reset)));
    }

    #[test]
    fn json_to_reg_value_handles_every_kind() {
        assert_eq!(json_to_reg_value(RegKind::Dword, &json!(42)).unwrap(), RegValue::DWord(42));
        assert_eq!(json_to_reg_value(RegKind::Qword, &json!(1000)).unwrap(), RegValue::QWord(1000));
        assert_eq!(json_to_reg_value(RegKind::String, &json!("abc")).unwrap(), RegValue::String("abc".to_owned()));
        assert_eq!(
            json_to_reg_value(RegKind::Expand, &json!("%WINDIR%")).unwrap(),
            RegValue::ExpandString("%WINDIR%".to_owned())
        );
        assert_eq!(
            json_to_reg_value(RegKind::Multi, &json!(["a", "b"])).unwrap(),
            RegValue::MultiString(vec!["a".to_owned(), "b".to_owned()])
        );
        assert_eq!(
            json_to_reg_value(RegKind::Binary, &json!([0xDE, 0xAD])).unwrap(),
            RegValue::Binary(vec![0xDE, 0xAD])
        );
        assert_eq!(
            json_to_reg_value(RegKind::Binary, &json!("dead")).unwrap(),
            RegValue::Binary(vec![0xDE, 0xAD])
        );
    }

    #[test]
    fn netfx3_checks_the_actual_image_before_running_dism() {
        assert!(!needs_netfx3(&[], false).unwrap());
        assert!(matches!(needs_netfx3(&[], true), Err(IsoError::Engine(EngineError::Unsupported(_)))));
        let mut image = [FeatureEntry { name: "NetFx3".into(), state: dism_state::STATE_REMOVED }];
        assert!(needs_netfx3(&image, true).unwrap());
        image[0].state = dism_state::STATE_INSTALLED;
        assert!(!needs_netfx3(&image, true).unwrap());
    }

    #[test]
    fn netfx3_arguments_include_english_all_limit_access_and_sxs_source() {
        let args = netfx3_arguments(
            Path::new(r"D:\work\mount"),
            Path::new(r"D:\work\media\sources\sxs"),
            Path::new(r"D:\work\scratch"),
        );
        assert_eq!(
            args,
            [
                "/English",
                r"/Image:D:\work\mount",
                "/Enable-Feature",
                "/FeatureName:NetFx3",
                "/All",
                "/LimitAccess",
                r"/Source:D:\work\media\sources\sxs",
                r"/ScratchDir:D:\work\scratch",
            ]
        );
    }

    #[test]
    fn pending_error_and_boot_ops_detection() {
        assert!(is_pending_error(&EngineError::Invalid("pending: pkg".to_owned())));
        assert!(!is_pending_error(&EngineError::Invalid("other error".to_owned())));

        let lite = Recipe { mode: Mode::Lite, ..Recipe::default() };
        assert!(boot_system_ops(&lite).is_empty());
        let custom = Recipe { mode: Mode::Custom, groups: vec!["bypass-requirements".into()], ..Recipe::default() };
        assert!(!boot_system_ops(&custom).is_empty());
        assert!(!recipe_needs_legacy_setup(&lite));

        let core = Recipe { mode: Mode::Core, ..Recipe::default() };
        assert!(recipe_needs_legacy_setup(&core), "Core includes winsxs-trim which needs legacy setup");
    }
}
