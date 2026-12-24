// Made by Nordan
//! WindowCraft profiles and legacy WinUtil JSON compatibility.

use crate::catalog::Catalog;
use crate::schema::*;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::{BTreeMap, BTreeSet};
use thiserror::Error;

pub const PROFILE_VERSION: u32 = 1;

#[derive(Debug, Error)]
pub enum ProfileError {
    #[error("the file is not valid JSON: {0}")]
    Malformed(String),
    #[error("the profile does not match the expected shape: {0}")]
    Shape(String),
    #[error("unknown key(s) in WinUtil config: {0}")]
    UnknownKeys(String),
    #[error("unknown {kind} '{id}'")]
    UnknownId { kind: &'static str, id: String },
    #[error("profile version {0} is newer than this build supports")]
    Version(u32),
    #[error("tweaks '{0}' and '{1}' exclude each other; keep one of them")]
    Exclusive(String, String),
    #[error("the profile has no \"version\" field; add \"version\": 1 at the top")]
    MissingVersion,
}

/// Parses JSON written by any editor. PowerShell 5.1 and older Notepad start
/// UTF-8 files with a byte order mark, which serde_json does not accept.
pub fn parse_json(text: &str) -> serde_json::Result<Value> {
    serde_json::from_str(text.strip_prefix('\u{FEFF}').unwrap_or(text))
}

fn unique_map<'de, D, V>(input: D) -> Result<BTreeMap<String, V>, D::Error>
where
    D: serde::Deserializer<'de>,
    V: Deserialize<'de>,
{
    struct Unique<V>(std::marker::PhantomData<V>);
    impl<'de, V: Deserialize<'de>> serde::de::Visitor<'de> for Unique<V> {
        type Value = BTreeMap<String, V>;

        fn expecting(&self, out: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
            out.write_str("a map of unique setting IDs")
        }

        fn visit_map<A: serde::de::MapAccess<'de>>(self, mut map: A) -> Result<Self::Value, A::Error> {
            let mut values = BTreeMap::new();
            while let Some((id, value)) = map.next_entry::<String, V>()? {
                if values.insert(id.clone(), value).is_some() {
                    return Err(serde::de::Error::custom(format!("duplicate setting '{id}'")));
                }
            }
            Ok(values)
        }
    }
    input.deserialize_map(Unique(std::marker::PhantomData))
}

/// Extended WindowCraft configuration. Every field is optional except the
/// version so hand-written profiles stay short.
#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct Profile {
    pub version: u32,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub tweaks: Vec<String>,
    #[serde(default, deserialize_with = "unique_map", skip_serializing_if = "BTreeMap::is_empty")]
    pub toggles: BTreeMap<String, bool>,
    #[serde(default, deserialize_with = "unique_map", skip_serializing_if = "BTreeMap::is_empty")]
    pub segmented: BTreeMap<String, String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub features: Vec<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub apps: Vec<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub appx_remove: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub dns: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub update_mode: Option<String>,
    /// Extra service rules. The engine still enforces its protected list.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub services: Vec<ServiceRule>,
}

/// Ids checked against the catalog.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ResolvedProfile {
    pub profile: Profile,
    /// WinUtil ids with no counterpart in the catalog, left out of `profile`.
    pub skipped: Vec<String>,
}

impl Profile {
    pub fn new() -> Self {
        Self { version: PROFILE_VERSION, ..Self::default() }
    }

    pub fn apps_only(&self) -> bool {
        !self.apps.is_empty() && self.tweaks.is_empty() && self.toggles.is_empty()
            && self.segmented.is_empty() && self.features.is_empty() && self.appx_remove.is_empty()
            && self.dns.is_none() && self.update_mode.is_none() && self.services.is_empty()
    }

    pub fn parse(source: &str) -> Result<Self, ProfileError> {
        let profile: Self = serde_json::from_str(source.strip_prefix('\u{feff}').unwrap_or(source)).map_err(|error| {
            if error.is_data() {
                ProfileError::Shape(error.to_string())
            } else {
                ProfileError::Malformed(error.to_string())
            }
        })?;
        if profile.version > PROFILE_VERSION {
            return Err(ProfileError::Version(profile.version));
        }
        Ok(profile)
    }

    pub fn to_json(&self) -> String {
        serde_json::to_string_pretty(self).unwrap_or_else(|_| "{}".to_owned())
    }

    /// Preserve the user's order after moving the restore point ahead of all writes.
    pub fn order_tweaks(&mut self) {
        if let Some(position) = self.tweaks.iter().position(|id| id == "restore-point") {
            self.tweaks[..=position].rotate_right(1);
        }
    }

    pub fn omit_retired(&mut self, catalog: &Catalog) -> Vec<String> {
        let mut omitted = Vec::new();
        for tweak in catalog.tweaks.iter().filter(|t| t.is_retired()) {
            let id = &tweak.id;
            if self.tweaks.contains(id) || self.toggles.contains_key(id) || self.segmented.contains_key(id) {
                self.tweaks.retain(|other| other != id);
                self.toggles.remove(id);
                self.segmented.remove(id);
                omitted.push(id.clone());
            }
        }
        self.features.retain(|id| {
            if id == "install" {
                omitted.push(id.clone());
                return false;
            }
            true
        });
        self.appx_remove.retain(|id| {
            if catalog.appx_package(id).is_some_and(|p| p.is_protected()) {
                omitted.push(id.clone());
                return false;
            }
            true
        });
        omitted
    }

    pub fn resolve(mut self, catalog: &Catalog) -> Result<ResolvedProfile, ProfileError> {
        if self.version != PROFILE_VERSION {
            return Err(ProfileError::Shape(format!("unsupported profile version {}", self.version)));
        }
        let check = |known: bool, kind: &'static str, id: &str| {
            known.then_some(()).ok_or_else(|| ProfileError::UnknownId { kind, id: id.to_owned() })
        };
        for (section, ids) in [
            ("tweaks", &self.tweaks), ("features", &self.features),
            ("apps", &self.apps), ("appx_remove", &self.appx_remove),
        ] {
            let mut seen = BTreeSet::new();
            if let Some(id) = ids.iter().find(|id| !seen.insert(*id)) {
                return Err(ProfileError::Shape(format!("duplicate {section} entry '{id}'")));
            }
        }
        let mut services = BTreeSet::new();
        for rule in &self.services {
            if rule.name.trim().is_empty() || rule.name.contains('\0') || !services.insert(rule.name.to_lowercase()) {
                return Err(ProfileError::Shape(format!("invalid or duplicate service '{}'", rule.name)));
            }
        }
        for (id, kind, section) in self.tweaks.iter().map(|id| (id, TweakKind::Check, "tweaks"))
            .chain(self.toggles.keys().map(|id| (id, TweakKind::Toggle, "toggles")))
            .chain(self.segmented.keys().map(|id| (id, TweakKind::Segmented, "segmented")))
        {
            let Some(tweak) = catalog.tweak(id) else {
                return Err(ProfileError::UnknownId { kind: "tweak", id: id.clone() });
            };
            if tweak.kind != kind {
                return Err(ProfileError::Shape(format!("'{id}' is a {:?} and cannot appear in {section}", tweak.kind)));
            }
        }
        for (position, id) in self.tweaks.iter().enumerate() {
            if let Some(other) = self.tweaks[position + 1..].iter().find(|other| catalog.exclusive_peers(id).any(|peer| peer == *other)) {
                return Err(ProfileError::Exclusive(id.clone(), other.clone()));
            }
        }
        for (id, option) in &self.segmented {
            let known = catalog.tweak(id).is_some_and(|tweak| tweak.options.iter().any(|o| o.value() == option));
            check(known, "option", option)?;
        }
        for id in &self.features {
            check(catalog.feature(id).is_some_and(|f| f.kind == FeatureKind::Feature && (f.has_work() || id == "install")), "feature", id)?;
        }
        if self.features.iter().any(|id| id == "enable-legacy-recovery")
            && self.features.iter().any(|id| id == "disable-legacy-recovery")
        {
            return Err(ProfileError::Exclusive("enable-legacy-recovery".into(), "disable-legacy-recovery".into()));
        }
        for id in &self.apps {
            check(catalog.app(id).is_some(), "application", id)?;
        }
        for id in &self.appx_remove {
            check(catalog.appx_package(id).is_some(), "AppX package", id)?;
        }
        if let Some(mode) = &self.update_mode {
            check(catalog.update_mode(mode).is_some(), "update mode", mode)?;
        }
        if let Some(dns) = &self.dns {
            let known = matches!(dns.as_str(), "Default" | "DHCP" | "Fastest") || catalog.dns_provider(dns).is_some();
            check(known, "DNS provider", dns)?;
        }
        self.order_tweaks();
        Ok(ResolvedProfile { profile: self, skipped: Vec::new() })
    }
}

/// Keys WinUtil writes in exported configs.
const WINUTIL_KEYS: [&str; 7] = ["WPFTweaks", "WPFFeature", "WPFInstall", "Install", "WPFToggle", "WPFAppx", "WPFAppxPackages"];

fn strings(value: &Value) -> Vec<String> {
    value.as_array().map_or_else(Vec::new, |items| {
        items.iter().filter_map(|item| item.as_str().map(str::to_owned)).collect()
    })
}

/// Current name of a setting that WinUtil has renamed.
fn renamed(legacy: &str) -> &str {
    match legacy {
        "WPFTweaksDisableLockscreen" => "WPFToggleDisableLockscreen",
        other => other,
    }
}

/// Converts a legacy WinUtil config, mapping ids through `legacy_id`. WinUtil
/// adds and drops settings between releases, so unknown ids are returned
/// instead of failing the whole file.
fn from_winutil(map: &serde_json::Map<String, Value>, catalog: &Catalog) -> Result<(Profile, Vec<String>), ProfileError> {
    let unknown: Vec<&str> =
        map.keys().map(String::as_str).filter(|key| !WINUTIL_KEYS.contains(key)).collect();
    if !unknown.is_empty() {
        return Err(ProfileError::UnknownKeys(unknown.join(", ")));
    }

    for (field, values) in map {
        if !values.as_array().is_some_and(|items| items.iter().all(|value| {
            if field == "Install" { value.is_object() } else { value.is_string() }
        })) {
            return Err(ProfileError::Shape(format!("invalid WinUtil field {field}")));
        }
    }
    let mut profile = Profile::new();
    let mut skipped = Vec::new();
    for legacy in map.get("WPFTweaks").map(strings).unwrap_or_default() {
        let Some(tweak) = catalog.tweak_by_legacy(renamed(&legacy)) else {
            skipped.push(legacy);
            continue;
        };
        match tweak.kind {
            TweakKind::Toggle => {
                if profile.toggles.insert(tweak.id.clone(), true).is_some() {
                    return Err(ProfileError::Shape(format!("duplicate toggle '{}'", tweak.id)));
                }
            }
            _ => profile.tweaks.push(tweak.id.clone()),
        }
    }
    for legacy in map.get("WPFToggle").map(strings).unwrap_or_default() {
        let Some(tweak) = catalog.tweak_by_legacy(renamed(&legacy)) else {
            skipped.push(legacy);
            continue;
        };
        if profile.toggles.insert(tweak.id.clone(), true).is_some() {
            return Err(ProfileError::Shape(format!("duplicate toggle '{}'", tweak.id)));
        }
    }
    for legacy in map.get("WPFFeature").map(strings).unwrap_or_default() {
        let Some(feature) = catalog.features.iter().find(|feature| feature.legacy_id == legacy) else {
            skipped.push(legacy);
            continue;
        };
        profile.features.push(feature.id.clone());
    }

    // `WPFInstall` holds WPFInstall<id> names; `Install` holds package objects.
    for name in map.get("WPFInstall").map(strings).unwrap_or_default() {
        let id = name.strip_prefix("WPFInstall").unwrap_or(&name);
        let Some(app) = catalog.app(id) else {
            skipped.push(name);
            continue;
        };
        profile.apps.push(app.id.clone());
    }
    for item in map.get("Install").and_then(Value::as_array).into_iter().flatten() {
        let winget = item.get("winget").and_then(Value::as_str);
        let choco = item.get("choco").and_then(Value::as_str);
        let found = catalog.apps.iter().find(|app| {
            (winget.is_some() && app.winget.as_deref() == winget) || (choco.is_some() && app.choco.as_deref() == choco)
        });
        let Some(app) = found else {
            // WinUtil writes "na" when a manager does not carry the package.
            let name = [winget, choco].into_iter().flatten().find(|id| !id.is_empty() && *id != "na");
            skipped.push(name.unwrap_or("Install").to_owned());
            continue;
        };
        if !profile.apps.contains(&app.id) {
            profile.apps.push(app.id.clone());
        }
    }
    for key in ["WPFAppx", "WPFAppxPackages"] {
        for legacy in map.get(key).map(strings).unwrap_or_default() {
            let Some(package) = catalog.appx.iter().find(|package| package.legacy_id == legacy) else {
                skipped.push(legacy);
                continue;
            };
            profile.appx_remove.push(package.id.clone());
        }
    }
    Ok((profile, skipped))
}

/// Accepts either a WindowCraft profile or a legacy WinUtil config.
pub fn import_any(source: &str, catalog: &Catalog) -> Result<ResolvedProfile, ProfileError> {
    let value = parse_json(source).map_err(|e| ProfileError::Malformed(e.to_string()))?;
    let Value::Object(map) = &value else {
        return Err(ProfileError::Shape("the top level must be an object".to_owned()));
    };
    // Keys of a WindowCraft profile, so one that only lacks its version is not
    // read as a WinUtil config.
    const PROFILE_KEYS: [&str; 9] =
        ["tweaks", "toggles", "segmented", "features", "apps", "appx_remove", "dns", "update_mode", "services"];
    let (profile, skipped) = if map.contains_key("version") {
        (Profile::parse(source)?, Vec::new())
    } else if map.keys().any(|key| PROFILE_KEYS.contains(&key.as_str())) {
        return Err(ProfileError::MissingVersion);
    } else {
        from_winutil(map, catalog)?
    };
    Ok(ResolvedProfile { skipped, ..profile.resolve(catalog)? })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn catalog() -> Catalog {
        Catalog::load().unwrap()
    }

    #[test]
    fn roundtrips_a_populated_profile_through_json_and_resolves() {
        let catalog = catalog();
        let mut profile = Profile::new();
        profile.tweaks = vec!["activity".to_owned(), "telemetry".to_owned()];
        profile.toggles.insert("dark-mode".to_owned(), true);
        profile.segmented.insert("multiplane-overlay".to_owned(), "Fully Disabled".to_owned());
        profile.features = vec!["wsl".to_owned()];
        profile.apps = vec!["7zip".to_owned()];
        profile.appx_remove = vec!["microsoft-windows-feedback-hub".to_owned()];
        profile.dns = Some("Cloudflare".to_owned());
        profile.update_mode = Some("security".to_owned());
        profile.services = vec![ServiceRule {
            name: "DiagTrack".to_owned(),
            startup: StartupType::Disabled,
            original: StartupType::Automatic,
            optional: true,
        }];

        let json = profile.to_json();
        let parsed = Profile::parse(&json).unwrap();
        assert_eq!(parsed, profile);

        let resolved = import_any(&json, &catalog).unwrap();
        assert_eq!(resolved.profile, profile);

        let minimal = Profile::new().to_json();
        assert_eq!(minimal, "{\n  \"version\": 1\n}");
    }

    #[test]
    fn only_a_pure_app_install_can_skip_history() {
        let mut profile = Profile::new();
        assert!(!profile.apps_only());
        profile.apps.push("7zip".into());
        assert!(profile.apps_only());
        for other in [
            r#""tweaks":["activity"]"#,
            r#""toggles":{"game-mode":false}"#,
            r#""segmented":{"taskbar-combine":"Never"}"#,
            r#""features":["wsl"]"#,
            r#""appx_remove":["microsoft-get-help"]"#,
            r#""dns":"DHCP""#,
            r#""update_mode":"security""#,
        ] {
            let input = format!(r#"{{"version":1,"apps":["7zip"],{other}}}"#);
            assert!(!Profile::parse(&input).unwrap().apps_only());
        }
    }

    #[test]
    fn invalid_sections_and_duplicate_fields_fail_before_execution() {
        let catalog = catalog();
        for input in [
            r#"{"version":1,"toggles":{"delete-temp-files":true}}"#,
            r#"{"version":1,"tweaks":["show-ext"]}"#,
            r#"{"version":1,"tweaks":["activity","activity"]}"#,
            r#"{"version":1,"toggles":{"show-ext":true,"show-ext":false}}"#,
            r#"{"version":1,"tweaks":[],"tweaks":["activity"]}"#,
            r#"{"WPFToggle":["WPFTweaksActivity"]}"#,
            r#"{"WPFTweaks":[42]}"#,
        ] {
            assert!(import_any(input, &catalog).is_err(), "{input}");
        }
        let source = r#"{"version":1,"tweaks":["activity","restore-point","disable-ipv6","telemetry"]}"#;
        let mut profile = import_any(source, &catalog).unwrap().profile;
        assert_eq!(profile.omit_retired(&catalog), ["disable-ipv6"]);
        assert_eq!(profile.tweaks, ["restore-point", "activity", "telemetry"]);
        let source = r#"{"version":1,"features":["install","wsl"],"appx_remove":["microsoft-windows-dev-home"]}"#;
        let mut profile = import_any(source, &catalog).unwrap().profile;
        assert_eq!(profile.omit_retired(&catalog), ["install", "microsoft-windows-dev-home"]);
        assert_eq!(profile.features, ["wsl"]);
        assert!(profile.appx_remove.is_empty());
    }

    #[test]
    fn imports_legacy_winutil_json_and_deduplicates_applications() {
        let catalog = catalog();
        let winutil = r#"{
            "WPFTweaks": ["WPFTweaksActivity", "WPFToggleDarkMode"],
            "WPFToggle": ["WPFToggleShowExt"],
            "WPFFeature": ["WPFFeaturewsl"],
            "WPFInstall": ["WPFInstall7zip", "bitwarden"],
            "Install": [
                {"winget": "7zip.7zip"},
                {"choco": "audacity"},
                {"winget": "NoSuch.Package"}
            ],
            "WPFAppx": ["WPFAppxMicrosoft_WindowsFeedbackHub"],
            "WPFAppxPackages": ["WPFAppxMSTeams"]
        }"#;

        let resolved = import_any(winutil, &catalog).unwrap().profile;
        assert_eq!(resolved.version, PROFILE_VERSION);
        assert_eq!(resolved.tweaks, ["activity"]);
        assert_eq!(resolved.toggles.get("dark-mode"), Some(&true));
        assert_eq!(resolved.toggles.get("show-ext"), Some(&true));
        assert_eq!(resolved.features, ["wsl"]);
        assert_eq!(resolved.apps, ["7zip", "bitwarden", "audacity"]);
        assert_eq!(resolved.appx_remove, ["microsoft-windows-feedback-hub", "msteams"]);
    }

    #[test]
    fn a_winutil_import_skips_unknown_ids_and_follows_renamed_ones() {
        let catalog = catalog();
        let winutil = r#"{
            "WPFTweaks": ["WPFTweaksActivity", "WPFTweaksRevertStartMenu", "WPFTweaksDisableLockscreen"],
            "WPFToggle": ["WPFNoSuchToggle"],
            "WPFFeature": ["WPFNoSuchFeature"],
            "WPFInstall": ["WPFInstallNoSuchApp"],
            "Install": [{"winget": "NoSuch.Package", "choco": "na"}, {"winget": "na", "choco": "no-such-package"}],
            "WPFAppx": ["WPFAppxNoSuch"]
        }"#;
        let resolved = import_any(winutil, &catalog).unwrap();
        assert_eq!(resolved.profile.tweaks, ["activity"]);
        assert_eq!(resolved.profile.toggles.get("disable-lockscreen"), Some(&true));
        assert_eq!(
            resolved.skipped,
            [
                "WPFTweaksRevertStartMenu", "WPFNoSuchToggle", "WPFNoSuchFeature", "WPFInstallNoSuchApp",
                "NoSuch.Package", "no-such-package", "WPFAppxNoSuch",
            ]
        );
    }

    #[test]
    fn rejects_malformed_json_bad_shapes_unknown_keys_and_future_versions() {
        let catalog = catalog();
        assert!(matches!(Profile::parse("{not json"), Err(ProfileError::Malformed(_))));
        assert!(matches!(import_any("{not json", &catalog), Err(ProfileError::Malformed(_))));
        assert!(matches!(import_any("[]", &catalog), Err(ProfileError::Shape(_))));
        assert!(matches!(import_any("\"text\"", &catalog), Err(ProfileError::Shape(_))));
        assert!(matches!(Profile::parse(r#"{"version":1,"bogus":true}"#), Err(ProfileError::Shape(_))));
        assert!(matches!(Profile::parse(r#"{"version":"one"}"#), Err(ProfileError::Shape(_))));
        assert!(matches!(Profile::parse(r#"{"version":99}"#), Err(ProfileError::Version(99))));
        assert!(matches!(import_any(r#"{"version":2}"#, &catalog), Err(ProfileError::Version(2))));
        assert!(matches!(
            import_any(r#"{"WPFTweaks":[],"ExtraKey":[]}"#, &catalog),
            Err(ProfileError::UnknownKeys(keys)) if keys == "ExtraKey"
        ));
    }

    #[test]
    fn rejects_unknown_catalog_references_in_profiles() {
        let catalog = catalog();
        let cases = [
            (r#"{"version":1,"tweaks":["no-such-tweak"]}"#, "tweak", "no-such-tweak"),
            (r#"{"version":1,"toggles":{"no-such-toggle":true}}"#, "tweak", "no-such-toggle"),
            (r#"{"version":1,"segmented":{"no-such-seg":"Enabled"}}"#, "tweak", "no-such-seg"),
            (r#"{"version":1,"segmented":{"multiplane-overlay":"Bogus"}}"#, "option", "Bogus"),
            (r#"{"version":1,"features":["no-such-feature"]}"#, "feature", "no-such-feature"),
            (r#"{"version":1,"apps":["no-such-app"]}"#, "application", "no-such-app"),
            (r#"{"version":1,"appx_remove":["no-such-appx"]}"#, "AppX package", "no-such-appx"),
            (r#"{"version":1,"update_mode":"turbo"}"#, "update mode", "turbo"),
            (r#"{"version":1,"dns":"BogusDns"}"#, "DNS provider", "BogusDns"),
        ];
        for (source, expected_kind, expected_id) in cases {
            match import_any(source, &catalog) {
                Err(ProfileError::UnknownId { kind, id }) => {
                    assert_eq!((kind, id.as_str()), (expected_kind, expected_id), "for {source}");
                }
                other => panic!("expected UnknownId({expected_kind}, {expected_id}) for {source}, got {other:?}"),
            }
        }

        for builtin_dns in ["Default", "DHCP", "Fastest"] {
            let mut profile = Profile::new();
            profile.dns = Some(builtin_dns.to_owned());
            assert!(profile.resolve(&catalog).is_ok(), "{builtin_dns} must resolve");
        }
    }
}
