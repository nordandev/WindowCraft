// Made by Nordan
//! Portable JSON recipes for ISO Studio builds.

use crate::groups::{self, Mode, RemovalGroup};
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet, VecDeque};
use thiserror::Error;

/// Current recipe JSON format version.
pub const RECIPE_FORMAT: u32 = 1;

/// WIM/ESD output compression level.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Compression {
    #[default]
    Recovery,
    Max,
    Fast,
}

fn default_true() -> bool {
    true
}

/// Build-time toggles stored alongside the selected removal groups.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct BuildOptions {
    /// Writes `<Compact>true</Compact>` into the answer file.
    #[serde(default = "default_true")]
    pub compact_installation: bool,
    #[serde(default)]
    pub turbo: bool,
    /// Removes update caches, temp folders, CBS/DISM logs, crash dumps, and WER queues inside the image.
    #[serde(default)]
    pub remove_redundant_data: bool,
    /// Leaves `sources\sxs` out of the output ISO.
    #[serde(default)]
    pub omit_netfx3_payload: bool,
    /// Enables .NET Framework 3.5 from `sources\sxs` during the offline build.
    #[serde(default)]
    pub enable_netfx3: bool,
    #[serde(default)]
    pub shrink_boot_image: bool,
    #[serde(default = "default_true")]
    pub prefer_local_account: bool,
    #[serde(default = "default_true")]
    pub dark_mode: bool,
    #[serde(default = "default_true")]
    pub pause_updates_during_oobe: bool,
    #[serde(default)]
    pub inject_drivers: bool,
    #[serde(default)]
    pub bundle_apps: bool,
}

impl Default for BuildOptions {
    fn default() -> Self {
        Self {
            compact_installation: true,
            turbo: false,
            remove_redundant_data: false,
            omit_netfx3_payload: false,
            enable_netfx3: false,
            shrink_boot_image: false,
            prefer_local_account: true,
            dark_mode: true,
            pause_updates_during_oobe: true,
            inject_drivers: false,
            bundle_apps: false,
        }
    }
}

/// Portable ISO Studio recipe file.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Recipe {
    pub format: u32,
    pub mode: Mode,
    /// Starting preset in Custom mode (`lite` or `core`); `None` starts from an empty set.
    #[serde(default)]
    pub base: Option<Mode>,
    /// Selected group ids in Custom mode; ignored on save in Lite/Core where the preset is written.
    #[serde(default)]
    pub groups: Vec<String>,
    /// Groups configured to disable services or features instead of removing payloads.
    #[serde(default)]
    pub disable_only: Vec<String>,
    #[serde(default)]
    pub options: BuildOptions,
    #[serde(default)]
    pub compression: Compression,
    #[serde(default)]
    pub iso_size_limit_bytes: Option<u64>,
    /// Source ISO path; empty keeps the user's current local choice.
    #[serde(default)]
    pub source_iso: String,
    /// Target Windows EditionID (for example `Professional`); empty keeps the current choice.
    #[serde(default)]
    pub edition: String,
    /// Output ISO path; empty keeps the current choice.
    #[serde(default)]
    pub output: String,
    /// Optional `.cab` or `.msu` update files to slipstream.
    #[serde(default)]
    pub updates: Vec<String>,
}

impl Default for Recipe {
    fn default() -> Self {
        Self::new(Mode::Lite)
    }
}

impl Recipe {
    /// Start a new recipe with the preset defaults. Loaded recipes keep their own choices.
    pub fn new(mode: Mode) -> Self {
        Self {
            format: RECIPE_FORMAT,
            mode,
            base: None,
            groups: Vec::new(),
            disable_only: preset_disable_only(mode),
            options: BuildOptions::default(),
            compression: Compression::default(),
            iso_size_limit_bytes: None,
            source_iso: String::new(),
            edition: String::new(),
            output: String::new(),
            updates: Vec::new(),
        }
    }
}

/// Lite disables Recall but keeps its feature files available for servicing.
pub fn preset_disable_only(mode: Mode) -> Vec<String> {
    if mode == Mode::Lite { vec!["recall".to_owned()] } else { Vec::new() }
}

/// Errors returned when loading or validating a recipe.
#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum RecipeError {
    #[error("cannot parse recipe JSON: {0}")]
    Parse(String),
    #[error("unknown or retired field \"{0}\" in recipe; remove \"{0}\" from the JSON file")]
    UnknownField(String),
    #[error("unknown removal group \"{0}\"")]
    UnknownGroup(String),
    #[error("{0}")]
    Invalid(String),
}

fn extract_unknown_field(message: &str) -> Option<String> {
    let rest = message
        .strip_prefix("unknown field `")
        .or_else(|| message.split_once("unknown field `").map(|(_, tail)| tail))?;
    let (field, _) = rest.split_once('`')?;
    Some(field.to_owned())
}

/// Parses a recipe JSON document and validates it against the catalog.
pub fn load(text: &str) -> Result<Recipe, RecipeError> {
    let clean = text.strip_prefix('\u{FEFF}').unwrap_or(text);
    let mut recipe: Recipe = serde_json::from_str(clean).map_err(|error| {
        let message = error.to_string();
        if let Some(field) = extract_unknown_field(&message) {
            RecipeError::UnknownField(field)
        } else {
            RecipeError::Parse(message)
        }
    })?;
    // Old presets listed Dev Home explicitly. Its package now contains Windows Advanced Settings.
    recipe.groups.retain(|group| group != "dev-home");
    recipe.disable_only.retain(|group| group != "dev-home");
    validate(&recipe)?;
    Ok(recipe)
}

/// Serializes a recipe to pretty JSON with stable field order and a trailing newline.
///
/// In Lite and Core modes, `groups` is replaced with the mode's preset list so
/// the saved file records the exact groups that mode applies.
pub fn save(recipe: &Recipe) -> String {
    let mut output = match recipe.mode {
        Mode::Custom => serde_json::to_string_pretty(recipe).expect("recipe serialization cannot fail"),
        Mode::Lite | Mode::Core => {
            let mut normalized = recipe.clone();
            normalized.groups = groups::preset(recipe.mode).into_iter().map(str::to_owned).collect();
            serde_json::to_string_pretty(&normalized).expect("recipe serialization cannot fail")
        }
    };
    output.push('\n');
    output
}

fn selected_ids_in<'a>(recipe: &Recipe, catalog: &'a [RemovalGroup]) -> Vec<&'a str> {
    let by_id: HashMap<&'a str, &'a RemovalGroup> =
        catalog.iter().map(|entry| (entry.id.as_str(), entry)).collect();

    let mut selected: HashSet<&'a str> = HashSet::new();
    let mut queue: VecDeque<&'a str> = VecDeque::new();

    match recipe.mode {
        Mode::Lite | Mode::Core => {
            for entry in catalog {
                if entry.modes.contains(&recipe.mode) && selected.insert(entry.id.as_str()) {
                    queue.push_back(entry.id.as_str());
                }
            }
        }
        Mode::Custom => {
            if let Some(base) = recipe.base
                && matches!(base, Mode::Lite | Mode::Core)
            {
                for entry in catalog {
                    if entry.modes.contains(&base) && selected.insert(entry.id.as_str()) {
                        queue.push_back(entry.id.as_str());
                    }
                }
            }
            for id in &recipe.groups {
                if let Some(entry) = by_id.get(id.as_str())
                    && selected.insert(entry.id.as_str())
                {
                    queue.push_back(entry.id.as_str());
                }
            }
        }
    }

    while let Some(current) = queue.pop_front() {
        if let Some(entry) = by_id.get(current) {
            for req in &entry.requires {
                if let Some(target) = by_id.get(req.as_str())
                    && selected.insert(target.id.as_str())
                {
                    queue.push_back(target.id.as_str());
                }
            }
        }
    }

    catalog
        .iter()
        .filter(|entry| selected.contains(entry.id.as_str()))
        .map(|entry| entry.id.as_str())
        .collect()
}

/// Resolves the effective removal groups for `recipe`, sorted in catalog order.
///
/// Lite and Core return their preset. Custom combines `base` (if set) with
/// `groups` and adds the transitive `requires` closure.
pub fn selected_groups(recipe: &Recipe) -> Vec<&'static str> {
    selected_ids_in(recipe, groups::all())
}

/// Include sensitive choices from imported recipes in the final build confirmation.
pub fn review_groups(recipe: &Recipe) -> Vec<String> {
    selected_groups(recipe).into_iter()
        .filter(|id| matches!(*id, "bypass-requirements" | "no-device-encryption")
            || groups::group(id).is_some_and(|group| group.breaks_servicing))
        .map(str::to_owned).collect()
}

fn validate_with_catalog(recipe: &Recipe, catalog: &[RemovalGroup]) -> Result<(), RecipeError> {
    if recipe.format != RECIPE_FORMAT {
        return Err(RecipeError::Invalid(format!(
            "unsupported recipe format {}; expected {RECIPE_FORMAT}",
            recipe.format
        )));
    }
    if recipe.mode != Mode::Custom && recipe.base.is_some() {
        return Err(RecipeError::Invalid(
            "field \"base\" is only valid when mode is \"custom\"".to_owned(),
        ));
    }
    if recipe.base == Some(Mode::Custom) {
        return Err(RecipeError::Invalid(
            "field \"base\" must be \"lite\", \"core\", or null".to_owned(),
        ));
    }
    if recipe.iso_size_limit_bytes == Some(0) {
        return Err(RecipeError::Invalid(
            "iso_size_limit_bytes must be greater than 0".to_owned(),
        ));
    }

    let by_id: HashMap<&str, &RemovalGroup> =
        catalog.iter().map(|entry| (entry.id.as_str(), entry)).collect();

    for id in &recipe.groups {
        if !by_id.contains_key(id.as_str()) {
            return Err(RecipeError::UnknownGroup(id.clone()));
        }
    }
    for id in &recipe.disable_only {
        let Some(entry) = by_id.get(id.as_str()) else {
            return Err(RecipeError::UnknownGroup(id.clone()));
        };
        if !entry.disable_only {
            return Err(RecipeError::Invalid(format!(
                "group \"{id}\" does not support disable_only"
            )));
        }
    }

    let resolved = selected_ids_in(recipe, catalog);
    let resolved_set: HashSet<&str> = resolved.iter().copied().collect();
    for id in &resolved {
        let entry = by_id[id];
        for conflict in &entry.conflicts {
            if resolved_set.contains(conflict.as_str()) {
                return Err(RecipeError::Invalid(format!(
                    "groups \"{id}\" and \"{conflict}\" conflict; remove one of them"
                )));
            }
        }
    }

    Ok(())
}

/// Validates a recipe against the embedded removal groups catalog.
pub fn validate(recipe: &Recipe) -> Result<(), RecipeError> {
    validate_with_catalog(recipe, groups::all())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::groups::Category;

    const MINIMAL_CD_JSON: &str = include_str!("../catalog/recipes/minimal-cd.json");

    #[test]
    fn recipe_round_trip() {
        let recipe = Recipe {
            format: RECIPE_FORMAT,
            mode: Mode::Custom,
            base: Some(Mode::Lite),
            groups: vec!["webview2".to_owned(), "remove-extra-media".to_owned()],
            disable_only: vec!["recall".to_owned()],
            options: BuildOptions {
                turbo: true,
                remove_redundant_data: true,
                ..BuildOptions::default()
            },
            compression: Compression::Max,
            iso_size_limit_bytes: Some(4_000_000_000),
            source_iso: String::new(),
            edition: "Professional".to_owned(),
            output: String::new(),
            updates: vec!["updates/kb12345.msu".to_owned()],
        };

        let serialized = save(&recipe);
        assert!(serialized.ends_with('\n'));
        let loaded = load(&serialized).expect("saved recipe must load");
        assert_eq!(loaded, recipe);
    }

    #[test]
    fn lite_save_writes_preset_groups() {
        let mut recipe = Recipe::default();
        recipe.groups.push("remove-wow64".to_owned());
        let saved = save(&recipe);
        let loaded = load(&saved).expect("lite recipe must load");
        let expected: Vec<String> = groups::preset(Mode::Lite).into_iter().map(str::to_owned).collect();
        assert_eq!(loaded.groups, expected);
        assert_eq!(selected_groups(&loaded), groups::preset(Mode::Lite));
    }

    #[test]
    fn unknown_field_error_names_the_field() {
        let json = r#"{
            "format": 1,
            "mode": "lite",
            "retired_toggle": true
        }"#;
        let error = load(json).expect_err("unknown field must fail");
        assert_eq!(error, RecipeError::UnknownField("retired_toggle".to_owned()));
        let text = error.to_string();
        assert!(text.contains("retired_toggle"), "message missing field name: {text}");
        assert!(text.contains("remove"), "message should tell how to migrate: {text}");

        let nested = r#"{
            "format": 1,
            "mode": "lite",
            "options": { "old_option": false }
        }"#;
        let nested_error = load(nested).expect_err("unknown option must fail");
        assert_eq!(nested_error, RecipeError::UnknownField("old_option".to_owned()));
    }

    #[test]
    fn unknown_group_error() {
        let json = r#"{
            "format": 1,
            "mode": "custom",
            "groups": ["not-a-real-group"]
        }"#;
        let error = load(json).expect_err("unknown group must fail");
        assert_eq!(error, RecipeError::UnknownGroup("not-a-real-group".to_owned()));
    }

    #[test]
    fn selected_groups_adds_requires_closure() {
        let recipe = Recipe {
            mode: Mode::Custom,
            base: None,
            groups: vec!["outlook-new".to_owned()],
            ..Recipe::default()
        };
        validate(&recipe).expect("valid custom recipe");
        let selected = selected_groups(&recipe);
        assert_eq!(selected, vec!["outlook-new", "app-reinstall-block"]);
    }

    #[test]
    fn validation_rejects_bad_format_disable_only_size_limit_and_conflicts() {
        let bad_format = Recipe { format: 2, ..Recipe::default() };
        assert!(matches!(validate(&bad_format), Err(RecipeError::Invalid(_))));

        let bad_disable = Recipe {
            mode: Mode::Custom,
            disable_only: vec!["copilot".to_owned()],
            ..Recipe::default()
        };
        assert!(matches!(validate(&bad_disable), Err(RecipeError::Invalid(_))));

        let zero_limit = Recipe { iso_size_limit_bytes: Some(0), ..Recipe::default() };
        assert!(matches!(validate(&zero_limit), Err(RecipeError::Invalid(_))));

        let bad_base = Recipe { mode: Mode::Lite, base: Some(Mode::Core), ..Recipe::default() };
        assert!(matches!(validate(&bad_base), Err(RecipeError::Invalid(_))));

        let make_group = |id: &str, conflicts: &[&str]| RemovalGroup {
            id: id.to_owned(),
            category: Category::System,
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
            conflicts: conflicts.iter().map(|s| (*s).to_owned()).collect(),
            notes: String::new(),
        };
        let mock_catalog = vec![
            make_group("keep-webview", &["remove-webview"]),
            make_group("remove-webview", &["keep-webview"]),
        ];
        let conflicting = Recipe {
            groups: vec!["keep-webview".to_owned(), "remove-webview".to_owned()],
            ..Recipe::new(Mode::Custom)
        };
        let error = validate_with_catalog(&conflicting, &mock_catalog)
            .expect_err("conflicting groups must fail validation");
        assert!(matches!(error, RecipeError::Invalid(_)));
        assert!(error.to_string().contains("conflict"));
    }

    #[test]
    fn minimal_cd_requires_explicit_consent_to_change_security_settings() {
        let recipe = load(MINIMAL_CD_JSON).expect("minimal-cd.json must load and validate");
        assert_eq!(recipe.format, 1);
        assert_eq!(recipe.mode, Mode::Custom);
        assert_eq!(recipe.base, Some(Mode::Core));
        assert!(recipe.options.compact_installation);
        assert!(recipe.options.turbo);
        assert!(recipe.options.remove_redundant_data);
        assert!(recipe.options.omit_netfx3_payload);
        assert!(recipe.options.shrink_boot_image);
        assert!(recipe.options.prefer_local_account);
        assert_eq!(recipe.compression, Compression::Recovery);
        assert_eq!(recipe.iso_size_limit_bytes, Some(700_000_000));
        assert!(recipe.source_iso.is_empty());
        assert!(recipe.edition.is_empty());
        assert!(recipe.output.is_empty());
        assert!(recipe.updates.is_empty());

        let selected = selected_groups(&recipe);
        assert_eq!(selected.len(), groups::all().len() - 2);
        for id in ["no-device-encryption", "bypass-requirements"] {
            assert!(!selected.contains(&id));
        }
        for payload in [
            "remove-wow64",
            "remove-desktop-netfx",
            "remove-ime-files",
            "remove-speech-files",
            "remove-print-drivers",
            "remove-extra-media",
        ] {
            assert!(selected.contains(&payload), "minimal-cd missing {payload}");
        }

        let round_trip = load(&save(&recipe)).expect("resaved minimal-cd must load");
        assert_eq!(round_trip, recipe);
    }
}
