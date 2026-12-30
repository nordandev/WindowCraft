// Made by Nordan
//! Removal groups catalog and build modes for offline Windows 11 images.

use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};
use std::sync::OnceLock;

const GROUPS_JSON: &str = include_str!("../catalog/groups.json");

static CATALOG: OnceLock<Vec<RemovalGroup>> = OnceLock::new();

/// Build preset or custom selection mode.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Mode {
    Lite,
    Core,
    Custom,
}

/// Offline registry hive targeted by a [`RegOp`].
///
/// Paths in [`RegOp`] are relative to the hive root: `Software` omits the
/// leading `Software\` prefix, while `NtUser` and `Default` keep it because
/// `Software` is a subkey inside user hives.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Hive {
    Software,
    System,
    Default,
    NtUser,
    /// `SYSTEM` hive of `boot.wim` index 2 (Windows Setup).
    BootSystem,
}

/// Registry value type written by [`RegOp::Set`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum RegKind {
    Dword,
    Qword,
    String,
    Expand,
    Multi,
    Binary,
}

/// Single offline registry change in a removal group.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "op", rename_all = "snake_case", deny_unknown_fields)]
pub enum RegOp {
    Set {
        hive: Hive,
        path: String,
        name: String,
        kind: RegKind,
        value: serde_json::Value,
    },
    DeleteKey {
        hive: Hive,
        path: String,
    },
    DeleteValue {
        hive: Hive,
        path: String,
        name: String,
    },
}

impl RegOp {
    /// Registry subkey path relative to the target hive root.
    pub fn path(&self) -> &str {
        match self {
            Self::Set { path, .. } | Self::DeleteKey { path, .. } | Self::DeleteValue { path, .. } => path,
        }
    }

    /// Target hive for this operation.
    pub fn hive(&self) -> Hive {
        match self {
            Self::Set { hive, .. } | Self::DeleteKey { hive, .. } | Self::DeleteValue { hive, .. } => *hive,
        }
    }
}

/// Top-level grouping used in the ISO Studio UI and logs.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Category {
    Apps,
    System,
    Privacy,
    Setup,
    Servicing,
    Payload,
}

/// Declarative set of offline image removals and registry edits.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RemovalGroup {
    /// Kebab-case identifier used in recipes and translations.
    pub id: String,
    pub category: Category,
    /// Presets that include this group: `[]`, `["lite", "core"]`, or `["core"]`.
    #[serde(default)]
    pub modes: Vec<Mode>,
    /// True when the group requires an explicit choice in Custom mode.
    #[serde(default)]
    pub custom_only: bool,
    /// True when applying the group stops future Windows updates or repair.
    #[serde(default)]
    pub breaks_servicing: bool,
    /// True when modern SetupHost rejects the image and Winpeshl.ini must launch legacy setup.
    #[serde(default)]
    pub needs_legacy_setup: bool,
    /// True when the group supports disabling services or features without removing payload.
    #[serde(default)]
    pub disable_only: bool,
    /// Provisioned AppX `DisplayName` prefixes matched case-insensitively.
    #[serde(default)]
    pub appx: Vec<String>,
    /// CBS package name prefixes; may contain `{lang}`.
    #[serde(default)]
    pub packages: Vec<String>,
    /// Capability name prefixes; may contain `{lang}`.
    #[serde(default)]
    pub capabilities: Vec<String>,
    /// Optional features to disable.
    #[serde(default)]
    pub features: Vec<String>,
    /// Service names set to `Start = 4` in `SYSTEM\ControlSet001\Services\<name>`.
    #[serde(default)]
    pub services: Vec<String>,
    /// Relative paths under the image root to remove; `*` is allowed only in the last segment.
    #[serde(default)]
    pub paths: Vec<String>,
    /// Scheduled task files or folders under `Windows\System32\Tasks` to remove.
    #[serde(default)]
    pub tasks: Vec<String>,
    /// Offline registry operations.
    #[serde(default)]
    pub registry: Vec<RegOp>,
    /// WinSxS folder names and prefixes kept by `winsxs-trim`.
    #[serde(default)]
    pub winsxs_keep: Vec<String>,
    /// Other group ids this group requires.
    #[serde(default)]
    pub requires: Vec<String>,
    /// Other group ids that cannot be combined with this group.
    #[serde(default)]
    pub conflicts: Vec<String>,
    /// Plain English build compatibility or risk notes.
    #[serde(default)]
    pub notes: String,
}

impl RemovalGroup {
    pub(crate) fn registry_for_build(&self, build: &str) -> impl Iterator<Item = &RegOp> {
        // Windows 11 23H2 replaced the taskbar Chat button with a pinned Teams app.
        let skip_chat_icon = self.id == "teams" && build.parse::<u32>().is_ok_and(|n| n >= 22_631);
        self.registry.iter().filter(move |op| {
            !(skip_chat_icon && matches!(op, RegOp::Set { name, .. } if name == "ChatIcon"))
        })
    }
}

/// Returns every removal group in catalog order.
pub fn all() -> &'static [RemovalGroup] {
    CATALOG.get_or_init(|| {
        serde_json::from_str(GROUPS_JSON).expect("embedded catalog/groups.json is invalid")
    })
}

/// Looks up a removal group by id.
pub fn group(id: &str) -> Option<&'static RemovalGroup> {
    all().iter().find(|entry| entry.id == id)
}

/// Returns group ids enabled by default for `mode`, in catalog order.
pub fn preset(mode: Mode) -> Vec<&'static str> {
    match mode {
        Mode::Custom => Vec::new(),
        Mode::Lite | Mode::Core => all()
            .iter()
            .filter(|entry| entry.modes.contains(&mode))
            .map(|entry| entry.id.as_str())
            .collect(),
    }
}

/// Group names and descriptions per language tag of the app.
const GROUP_TEXTS: [(&str, &str); 8] = [
    ("en", include_str!("../catalog/i18n/en.json")),
    ("pl", include_str!("../catalog/i18n/pl.json")),
    ("de", include_str!("../catalog/i18n/de.json")),
    ("fr", include_str!("../catalog/i18n/fr.json")),
    ("es", include_str!("../catalog/i18n/es.json")),
    ("it", include_str!("../catalog/i18n/it.json")),
    ("pt-BR", include_str!("../catalog/i18n/pt-BR.json")),
    ("uk", include_str!("../catalog/i18n/uk.json")),
];

#[derive(Deserialize)]
struct GroupText {
    name: String,
    description: String,
}

#[derive(Deserialize)]
struct GroupTextFile {
    groups: HashMap<String, GroupText>,
}

type TextTable = HashMap<&'static str, HashMap<String, GroupText>>;

static TEXTS: OnceLock<TextTable> = OnceLock::new();

fn texts() -> &'static TextTable {
    TEXTS.get_or_init(|| {
        GROUP_TEXTS
            .iter()
            .map(|(tag, json)| {
                let file: GroupTextFile = serde_json::from_str(json).expect("embedded group texts are invalid");
                (*tag, file.groups)
            })
            .collect()
    })
}

/// The name and description of a group in the language with app tag `tag`
/// ("pl", "pt-BR" and so on). English fills any gap.
pub fn localized(id: &str, tag: &str) -> (&'static str, &'static str) {
    let table = texts();
    let found =
        table.get(tag).and_then(|groups| groups.get(id)).or_else(|| table.get("en").and_then(|groups| groups.get(id)));
    found.map_or((english_title(id), ""), |text| (text.name.as_str(), text.description.as_str()))
}

/// Short English title for logs and tests.
pub fn english_title(id: &str) -> &'static str {
    match id {
        "copilot" => "Copilot",
        "outlook-new" => "New Outlook",
        "teams" => "Microsoft Teams",
        "cortana" => "Cortana",
        "clipchamp" => "Clipchamp",
        "bing-apps" => "Bing News, Weather and Search",
        "solitaire" => "Solitaire Collection",
        "office-hub" => "Microsoft 365 (Office Hub)",
        "onenote" => "OneNote",
        "power-automate" => "Power Automate",
        "todo" => "Microsoft To Do",
        "people" => "People",
        "alarms" => "Clock and Alarms",
        "mail-calendar" => "Mail and Calendar",
        "feedback-hub" => "Feedback Hub",
        "maps" => "Maps",
        "sound-recorder" => "Sound Recorder",
        "phone-link" => "Phone Link",
        "media-apps" => "Media Player and Movies & TV",
        "quick-assist" => "Quick Assist",
        "family" => "Microsoft Family",
        "skype" => "Skype",
        "sticky-notes" => "Sticky Notes",
        "mixed-reality" => "3D Viewer and Mixed Reality",
        "wallet" => "Microsoft Wallet",
        "get-help" => "Get Help and Tips",
        "oem-extras" => "OEM extras",
        "xbox" => "Xbox apps",
        "terminal" => "Windows Terminal",
        "paint" => "Paint",
        "camera" => "Camera",
        "edge" => "Microsoft Edge",
        "webview2" => "Edge WebView2 Runtime",
        "onedrive" => "OneDrive setup",
        "recall" => "Windows Recall",
        "telemetry" => "Telemetry and diagnostics",
        "telemetry-tasks" => "Telemetry scheduled tasks",
        "ads-and-suggestions" => "Ads and suggestions",
        "clean-start-pins" => "Clean Start menu pins",
        "app-reinstall-block" => "Block app reinstalls",
        "bypass-requirements" => "Bypass hardware checks",
        "reserved-storage-off" => "Disable reserved storage",
        "no-device-encryption" => "Disable device encryption",
        "local-account" => "Allow local account",
        "component-reset" => "Reset component base",
        "winre" => "Remove WinRE",
        "windows-update" => "Disable Windows Update",
        "defender" => "Remove Windows Defender",
        "winsxs-trim" => "Trim WinSxS store",
        "core-packages" => "Remove optional packages",
        "remove-wow64" => "Remove 32-bit support (WOW64)",
        "remove-desktop-netfx" => "Remove .NET Framework",
        "remove-ime-files" => "Remove IME files",
        "remove-speech-files" => "Remove speech and OCR files",
        "remove-print-drivers" => "Remove printer drivers",
        "remove-extra-media" => "Remove extra media and Help",
        _ => "",
    }
}

/// Validates the embedded `catalog/groups.json`.
pub fn validate_catalog() -> Result<(), String> {
    let groups: Vec<RemovalGroup> = serde_json::from_str(GROUPS_JSON)
        .map_err(|error| format!("cannot parse catalog/groups.json: {error}"))?;
    validate_groups(&groups, true)
}

fn is_kebab_case(id: &str) -> bool {
    !id.is_empty()
        && !id.starts_with('-')
        && !id.ends_with('-')
        && !id.contains("--")
        && id.bytes().all(|byte| byte.is_ascii_lowercase() || byte.is_ascii_digit() || byte == b'-')
}

fn validate_relative_path(group_id: &str, field: &str, path: &str, allow_last_wildcard: bool) -> Result<(), String> {
    if path.is_empty() {
        return Err(format!("group \"{group_id}\" has an empty entry in {field}"));
    }
    if path.starts_with('\\') || path.starts_with('/') {
        return Err(format!("group \"{group_id}\" {field} path \"{path}\" starts with a slash"));
    }
    if path.contains("..") {
        return Err(format!("group \"{group_id}\" {field} path \"{path}\" contains \"..\""));
    }
    if path.contains("{lang}") {
        return Err(format!("group \"{group_id}\" {field} path \"{path}\" contains \"{{lang}}\""));
    }
    let segments: Vec<&str> = path.split(['\\', '/']).collect();
    for (index, segment) in segments.iter().enumerate() {
        if segment.is_empty() {
            return Err(format!("group \"{group_id}\" {field} path \"{path}\" has an empty path segment"));
        }
        if segment.contains('*') {
            if !allow_last_wildcard {
                return Err(format!("group \"{group_id}\" {field} path \"{path}\" cannot use \"*\""));
            }
            if index + 1 != segments.len() {
                return Err(format!(
                    "group \"{group_id}\" {field} path \"{path}\" uses \"*\" outside the last segment"
                ));
            }
        }
    }
    Ok(())
}

fn validate_reg_op(group_id: &str, op: &RegOp) -> Result<(), String> {
    let path = op.path();
    validate_relative_path(group_id, "registry", path, false)?;

    let lower = path.to_ascii_lowercase();
    match op.hive() {
        Hive::Software if lower.starts_with("software\\") => {
            return Err(format!(
                "group \"{group_id}\" Software hive path \"{path}\" must not repeat the leading \"Software\\\\\""
            ));
        }
        Hive::System | Hive::BootSystem if lower.starts_with("system\\") => {
            return Err(format!(
                "group \"{group_id}\" System hive path \"{path}\" must not repeat the leading \"System\\\\\""
            ));
        }
        _ => {}
    }

    match op {
        RegOp::Set { name, kind, value, .. } => {
            if name.contains("{lang}") {
                return Err(format!("group \"{group_id}\" registry value \"{name}\" contains \"{{lang}}\""));
            }
            if let Some(text) = value.as_str()
                && text.contains("{lang}")
            {
                return Err(format!("group \"{group_id}\" registry string \"{text}\" contains \"{{lang}}\""));
            }
            let valid = match kind {
                RegKind::Dword => value.as_u64().is_some_and(|number| number <= u64::from(u32::MAX)),
                RegKind::Qword => value.as_u64().is_some(),
                RegKind::String | RegKind::Expand => value.is_string(),
                RegKind::Multi => value.as_array().is_some_and(|items| items.iter().all(|item| item.is_string())),
                RegKind::Binary => {
                    value.as_array().is_some_and(|items| {
                        items.iter().all(|item| item.as_u64().is_some_and(|byte| byte <= 255))
                    }) || value.is_string()
                }
            };
            if !valid {
                return Err(format!(
                    "group \"{group_id}\" registry value \"{name}\" does not match kind {kind:?}"
                ));
            }
        }
        RegOp::DeleteValue { name, .. } => {
            if name.contains("{lang}") {
                return Err(format!("group \"{group_id}\" registry value \"{name}\" contains \"{{lang}}\""));
            }
        }
        RegOp::DeleteKey { .. } => {}
    }
    Ok(())
}

pub(crate) fn validate_groups(groups: &[RemovalGroup], check_titles: bool) -> Result<(), String> {
    let mut by_id: HashMap<&str, &RemovalGroup> = HashMap::with_capacity(groups.len());
    for entry in groups {
        if !is_kebab_case(&entry.id) {
            return Err(format!("group id \"{}\" must be kebab-case", entry.id));
        }
        if by_id.insert(entry.id.as_str(), entry).is_some() {
            return Err(format!("duplicate group id \"{}\"", entry.id));
        }
        if check_titles && english_title(&entry.id).is_empty() {
            return Err(format!("missing english_title entry for group \"{}\"", entry.id));
        }
    }

    for entry in groups {
        let mut seen_modes = HashSet::new();
        for &mode in &entry.modes {
            if mode == Mode::Custom {
                return Err(format!("group \"{}\" must not list \"custom\" in modes", entry.id));
            }
            if !seen_modes.insert(mode) {
                return Err(format!("group \"{}\" lists mode {mode:?} more than once", entry.id));
            }
        }
        if entry.custom_only && !entry.modes.is_empty() {
            return Err(format!("custom_only group \"{}\" must have empty modes", entry.id));
        }
        if entry.breaks_servicing && entry.modes.contains(&Mode::Lite) {
            return Err(format!("group \"{}\" breaks servicing and cannot be in Lite mode", entry.id));
        }

        for req in &entry.requires {
            if req == &entry.id {
                return Err(format!("group \"{}\" cannot require itself", entry.id));
            }
            let Some(target) = by_id.get(req.as_str()) else {
                return Err(format!("group \"{}\" requires unknown group \"{req}\"", entry.id));
            };
            for &mode in &entry.modes {
                if !target.modes.contains(&mode) {
                    return Err(format!(
                        "group \"{}\" is in {mode:?} but requires \"{req}\" which is not",
                        entry.id
                    ));
                }
            }
        }
        for conflict in &entry.conflicts {
            if conflict == &entry.id {
                return Err(format!("group \"{}\" cannot conflict with itself", entry.id));
            }
            if !by_id.contains_key(conflict.as_str()) {
                return Err(format!("group \"{}\" conflicts with unknown group \"{conflict}\"", entry.id));
            }
            if entry.requires.contains(conflict) {
                return Err(format!("group \"{}\" both requires and conflicts with \"{conflict}\"", entry.id));
            }
        }

        for item in &entry.appx {
            if item.is_empty() || item.contains("{lang}") {
                return Err(format!("group \"{}\" has invalid appx entry \"{item}\"", entry.id));
            }
        }
        for item in &entry.features {
            if item.is_empty() || item.contains("{lang}") {
                return Err(format!("group \"{}\" has invalid feature entry \"{item}\"", entry.id));
            }
        }
        for item in &entry.services {
            if item.is_empty() || item.contains("{lang}") {
                return Err(format!("group \"{}\" has invalid service entry \"{item}\"", entry.id));
            }
        }
        for item in &entry.packages {
            if item.is_empty() {
                return Err(format!("group \"{}\" has an empty package entry", entry.id));
            }
        }
        for item in &entry.capabilities {
            if item.is_empty() {
                return Err(format!("group \"{}\" has an empty capability entry", entry.id));
            }
        }
        for path in &entry.paths {
            validate_relative_path(&entry.id, "paths", path, true)?;
        }
        for task in &entry.tasks {
            validate_relative_path(&entry.id, "tasks", task, false)?;
        }
        for keep in &entry.winsxs_keep {
            if keep.is_empty()
                || keep == "."
                || keep == ".."
                || keep.contains(['\\', '/', '*'])
                || keep.contains("{lang}")
            {
                return Err(format!("group \"{}\" has invalid winsxs_keep entry \"{keep}\"", entry.id));
            }
        }
        if entry.notes.contains("{lang}") {
            return Err(format!("group \"{}\" notes must not contain \"{{lang}}\"", entry.id));
        }
        for op in &entry.registry {
            validate_reg_op(&entry.id, op)?;
        }
    }

    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn catalog_validates() {
        validate_catalog().expect("embedded catalog must pass validation");
        assert_eq!(all().len(), 56);
        assert!(all().iter().flat_map(|g| &g.appx).all(|p| !p.eq_ignore_ascii_case("Microsoft.Windows.DevHome")));
    }

    #[test]
    fn chat_icon_policy_only_applies_to_images_with_the_old_button() {
        let teams = group("teams").unwrap();
        for build in ["22000", "22621", ""] {
            assert_eq!(teams.registry_for_build(build).count(), teams.registry.len());
        }
        for build in ["22631", "26100", "26300"] {
            let ops: Vec<_> = teams.registry_for_build(build).collect();
            assert!(matches!(ops.as_slice(), [RegOp::Set { name, .. }] if name == "DisableInstallation"));
        }
    }

    #[test]
    fn lite_excludes_servicing_breakers_and_custom_only() {
        let lite = preset(Mode::Lite);
        assert!(!lite.is_empty());
        for id in &lite {
            let entry = group(id).expect("preset id must exist");
            assert!(!entry.breaks_servicing, "Lite includes breaks_servicing group {id}");
            assert!(!entry.custom_only, "Lite includes custom_only group {id}");
        }
    }

    #[test]
    fn core_is_superset_of_lite() {
        let lite: HashSet<&str> = preset(Mode::Lite).into_iter().collect();
        let core: HashSet<&str> = preset(Mode::Core).into_iter().collect();
        assert!(lite.is_subset(&core), "Core must include every Lite group");
        assert!(core.len() > lite.len(), "Core must include extra groups beyond Lite");
    }

    #[test]
    fn custom_only_groups_appear_in_no_preset() {
        let lite: HashSet<&str> = preset(Mode::Lite).into_iter().collect();
        let core: HashSet<&str> = preset(Mode::Core).into_iter().collect();
        let custom = preset(Mode::Custom);
        assert!(custom.is_empty());

        let custom_only_groups: Vec<&RemovalGroup> = all().iter().filter(|entry| entry.custom_only).collect();
        assert_eq!(custom_only_groups.len(), 8);
        for entry in custom_only_groups {
            assert!(entry.modes.is_empty(), "{} has non-empty modes", entry.id);
            assert!(!lite.contains(entry.id.as_str()), "{} is in Lite", entry.id);
            assert!(!core.contains(entry.id.as_str()), "{} is in Core", entry.id);
        }
    }

    #[test]
    fn lang_placeholder_appears_only_in_packages_and_capabilities() {
        let mut saw_lang = false;
        for entry in all() {
            assert!(!entry.id.contains("{lang}"));
            assert!(!entry.notes.contains("{lang}"));
            assert!(entry.appx.iter().all(|value| !value.contains("{lang}")));
            assert!(entry.features.iter().all(|value| !value.contains("{lang}")));
            assert!(entry.services.iter().all(|value| !value.contains("{lang}")));
            assert!(entry.paths.iter().all(|value| !value.contains("{lang}")));
            assert!(entry.tasks.iter().all(|value| !value.contains("{lang}")));
            assert!(entry.winsxs_keep.iter().all(|value| !value.contains("{lang}")));
            for op in &entry.registry {
                assert!(!op.path().contains("{lang}"));
                match op {
                    RegOp::Set { name, value, .. } => {
                        assert!(!name.contains("{lang}"));
                        assert!(!value.to_string().contains("{lang}"));
                    }
                    RegOp::DeleteValue { name, .. } => assert!(!name.contains("{lang}")),
                    RegOp::DeleteKey { .. } => {}
                }
            }
            if entry.packages.iter().any(|value| value.contains("{lang}"))
                || entry.capabilities.iter().any(|value| value.contains("{lang}"))
            {
                saw_lang = true;
            }
        }
        assert!(saw_lang, "catalog should contain {{lang}} placeholders in packages or capabilities");
    }

    #[test]
    fn every_language_names_and_describes_every_group() {
        for (tag, _) in GROUP_TEXTS {
            let groups = &texts()[tag];
            assert_eq!(groups.len(), all().len(), "{tag} has groups that are not in the catalog");
            for entry in all() {
                let text = groups.get(&entry.id).unwrap_or_else(|| panic!("{tag} lacks {}", entry.id));
                assert!(!text.name.is_empty() && !text.description.is_empty(), "{tag}: {} is empty", entry.id);
            }
        }
        assert_eq!(localized("edge", "pl").0, "Microsoft Edge");
        assert_eq!(localized("edge", "xx"), localized("edge", "en"));
    }

    #[test]
    fn every_group_has_english_title() {
        for entry in all() {
            assert!(!english_title(&entry.id).is_empty(), "missing title for {}", entry.id);
        }
        assert_eq!(english_title("no-such-group"), "");
    }

    #[test]
    fn winsxs_trim_has_expected_whitelist() {
        let trim = group("winsxs-trim").expect("winsxs-trim must exist");
        assert!(trim.needs_legacy_setup);
        assert!(trim.breaks_servicing);
        assert!(trim.winsxs_keep.contains(&"Catalogs".to_owned()));
        assert!(trim.winsxs_keep.contains(&"amd64_microsoft.windows.common-controls".to_owned()));
        assert!(trim.winsxs_keep.contains(&"arm64_microsoft.vc90.crt".to_owned()));
        for entry in all() {
            if entry.id != "winsxs-trim" {
                assert!(entry.winsxs_keep.is_empty(), "{} should not have winsxs_keep", entry.id);
            }
        }
    }

    #[test]
    fn validator_rejects_bad_paths_and_references() {
        let base = RemovalGroup {
            id: "test-group".to_owned(),
            category: Category::Apps,
            modes: Vec::new(),
            custom_only: false,
            breaks_servicing: false,
            needs_legacy_setup: false,
            disable_only: false,
            appx: Vec::new(),
            packages: Vec::new(),
            capabilities: Vec::new(),
            features: Vec::new(),
            services: Vec::new(),
            paths: Vec::new(),
            tasks: Vec::new(),
            registry: Vec::new(),
            winsxs_keep: Vec::new(),
            requires: Vec::new(),
            conflicts: Vec::new(),
            notes: String::new(),
        };

        let mut leading_slash = base.clone();
        leading_slash.paths.push("\\Windows\\Temp".to_owned());
        assert!(validate_groups(&[leading_slash], false).is_err());

        let mut traversal = base.clone();
        traversal.paths.push("Windows\\..\\System32".to_owned());
        assert!(validate_groups(&[traversal], false).is_err());

        let mut mid_wildcard = base.clone();
        mid_wildcard.paths.push("Windows\\*\\foo".to_owned());
        assert!(validate_groups(&[mid_wildcard], false).is_err());

        let mut bad_req = base.clone();
        bad_req.requires.push("missing-group".to_owned());
        assert!(validate_groups(&[bad_req], false).is_err());

        let mut custom_with_mode = base.clone();
        custom_with_mode.custom_only = true;
        custom_with_mode.modes.push(Mode::Core);
        assert!(validate_groups(&[custom_with_mode], false).is_err());

        let mut empty_reg = base;
        empty_reg.registry.push(RegOp::DeleteKey { hive: Hive::Software, path: String::new() });
        assert!(validate_groups(&[empty_reg], false).is_err());
    }
}
