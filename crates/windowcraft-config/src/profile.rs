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
    /// Unknown or retired selections omitted from a WinUtil import.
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

    /// CLI runs and ISO first logon use WinGet even when the GUI uses Chocolatey.
    pub fn unavailable_from_winget<'a>(&'a self, catalog: &'a Catalog) -> Vec<&'a str> {
        self.apps.iter().filter_map(|id| match catalog.app(id) {
            Some(app) if app.winget.is_some() => None,
            Some(app) => Some(app.name.as_str()),
            None => Some(id.as_str()),
        }).collect()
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
        let mut groups = BTreeMap::new();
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
            if kind == TweakKind::Check && let Some(group) = &tweak.exclusive
                && let Some(previous) = groups.insert(group, id)
            {
                return Err(ProfileError::Exclusive(previous.clone(), id.clone()));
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
const WINUTIL_KEYS: [&str; 7] = ["WPFTweaks", "WPFToggle", "WPFFeature", "WPFInstall", "Install", "WPFAppx", "WPFAppxPackages"];

fn strip_key<'a>(name: &'a str, prefix: &str) -> Option<&'a str> {
    name.get(..prefix.len())?.eq_ignore_ascii_case(prefix).then(|| &name[prefix.len()..])
}

/// WinUtil checkboxes can occur more than once, including under an older name.
fn select_winutil(profile: &mut Profile, catalog: &Catalog, section: &str, name: &str) -> Option<()> {
    if name.is_empty() {
        return None;
    }
    let (list, id) = match section {
        "WPFTweaks" | "WPFToggle" => {
            let key = if name.eq_ignore_ascii_case("WPFTweaksDisableLockscreen") {
                "WPFToggleDisableLockscreen"
            } else {
                name
            };
            let tweak = catalog.tweak_by_legacy(key)?;
            if section == "WPFToggle" || tweak.kind == TweakKind::Toggle {
                profile.toggles.insert(tweak.id.clone(), true);
                return Some(());
            }
            (&mut profile.tweaks, &tweak.id)
        }
        "WPFFeature" => {
            let feature = catalog.features.iter().find(|f| f.legacy_id.eq_ignore_ascii_case(name))?;
            (&mut profile.features, &feature.id)
        }
        "WPFInstall" => {
            let id = strip_key(name, "WPFInstall").unwrap_or(name);
            let app = catalog.apps.iter().find(|app| app.id.eq_ignore_ascii_case(id))?;
            (&mut profile.apps, &app.id)
        }
        "WPFAppx" | "WPFAppxPackages" => {
            let package = catalog.appx.iter().find(|p| p.legacy_id.eq_ignore_ascii_case(name))?;
            (&mut profile.appx_remove, &package.id)
        }
        _ => return None,
    };
    if !list.contains(id) {
        list.push(id.clone());
    }
    Some(())
}

fn from_winutil(value: &Value, catalog: &Catalog) -> Result<(Profile, Vec<String>), ProfileError> {
    let mut profile = Profile::new();
    let mut skipped = Vec::new();
    if let Some(map) = value.as_object() {
        let unknown: Vec<&str> = map.keys().map(String::as_str).filter(|key| !WINUTIL_KEYS.contains(key)).collect();
        if !unknown.is_empty() {
            return Err(ProfileError::UnknownKeys(unknown.join(", ")));
        }
        for field in WINUTIL_KEYS {
            let Some(items) = map.get(field) else { continue };
            let invalid = || ProfileError::Shape(format!("invalid WinUtil field {field}"));
            for item in items.as_array().ok_or_else(invalid)? {
                if field != "Install" {
                    let name = item.as_str().ok_or_else(invalid)?;
                    if select_winutil(&mut profile, catalog, field, name).is_none() {
                        skipped.push(name.to_owned());
                    }
                    continue;
                }

                // Older exports also list package IDs. "na" means unavailable.
                let package = item.as_object().ok_or_else(invalid)?;
                let winget = package.get("winget").and_then(Value::as_str);
                let choco = package.get("choco").and_then(Value::as_str);
                // Old exports paired some WinGet IDs with another app's Chocolatey ID.
                // In particular, both Process Monitor and Process Explorer used procexp.
                let found = winget.and_then(|id| {
                    if id.eq_ignore_ascii_case("Tonec.InternetDownloadManager") {
                        return catalog.app("internetdownloadmanager");
                    }
                    catalog.apps.iter().find(|app| app.winget.as_deref().is_some_and(|s| s.eq_ignore_ascii_case(id)))
                }).or_else(|| {
                    let id = choco?;
                    for (legacy, app) in [
                        ("microsoft-teams", "teams"), ("git;github-desktop", "githubdesktop"),
                        ("steam-client", "steam"), ("wingetui", "wingetui"),
                    ] {
                        if id.eq_ignore_ascii_case(legacy) {
                            return catalog.app(app);
                        }
                    }
                    catalog.apps.iter().find(|app| app.choco.as_deref().is_some_and(|s| s.eq_ignore_ascii_case(id)))
                });
                if let Some(app) = found {
                    if !profile.apps.contains(&app.id) {
                        profile.apps.push(app.id.clone());
                    }
                } else {
                    let name = [winget, choco].into_iter().flatten().find(|id| !id.is_empty() && *id != "na");
                    skipped.push(name.unwrap_or("Install").to_owned());
                }
            }
        }
    } else {
        // ConvertTo-Json emits a single string for a one-item pipeline.
        let items = match value {
            Value::String(_) => std::slice::from_ref(value),
            Value::Array(items) if !items.is_empty() => items.as_slice(),
            _ => return Err(ProfileError::Shape("expected a profile or WinUtil selections".into())),
        };
        for item in items {
            let name = item.as_str().ok_or_else(|| ProfileError::Shape("expected a WinUtil selection key".into()))?;
            let field = WINUTIL_KEYS.iter().find(|&&key| key != "Install" && strip_key(name, key).is_some())
                .ok_or_else(|| ProfileError::Shape(format!("invalid WinUtil selection '{name}'")))?;
            if select_winutil(&mut profile, catalog, field, name).is_none() {
                skipped.push(name.to_owned());
            }
        }
    }
    Ok((profile, skipped))
}

/// Reads UTF-8 profiles and the UTF-16LE files written by Windows PowerShell.
pub fn import_file(path: &std::path::Path, catalog: &Catalog) -> Result<ResolvedProfile, String> {
    let bytes = std::fs::read(path).map_err(|error| format!("{}: {error}", path.display()))?;
    let text = if let Some(body) = bytes.strip_prefix(&[0xff, 0xfe]) {
        let (pairs, rest) = body.as_chunks::<2>();
        if !rest.is_empty() {
            return Err("Truncated UTF-16 profile".into());
        }
        let units: Vec<_> = pairs.iter().copied().map(u16::from_le_bytes).collect();
        String::from_utf16(&units).map_err(|e| e.to_string())?
    } else {
        String::from_utf8(bytes).map_err(|e| e.to_string())?
    };
    import_any(&text, catalog).map_err(|e| e.to_string())
}

/// Accepts a WindowCraft profile or a flat or grouped WinUtil export.
pub fn import_any(source: &str, catalog: &Catalog) -> Result<ResolvedProfile, ProfileError> {
    let value = parse_json(source).map_err(|e| ProfileError::Malformed(e.to_string()))?;
    if let Some(map) = value.as_object() {
        if map.contains_key("version") {
            // Parse the original text to detect duplicate fields.
            return Profile::parse(source)?.resolve(catalog);
        }
        const PROFILE_KEYS: [&str; 9] =
            ["tweaks", "toggles", "segmented", "features", "apps", "appx_remove", "dns", "update_mode", "services"];
        if map.keys().any(|key| PROFILE_KEYS.contains(&key.as_str())) {
            return Err(ProfileError::MissingVersion);
        }
    }
    let (mut profile, mut skipped) = from_winutil(&value, catalog)?;
    // WinUtil can export an active tweak together with its retired alternative.
    skipped.extend(profile.omit_retired(catalog));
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
    fn flat_winutil_exports_keep_order_and_select_each_item_once() {
        let catalog = catalog();
        let profile = import_any(r#"[
            "WPFInstall7zip", "wpfinstall7ZIP", "WPFInstallFirefox",
            "WPFTweaksTelemetry", "WPFTweaksActivity", "WPFTweaksTelemetry", "WPFTweaksRestorePoint",
            "WPFTweaksDisableLockscreen", "WPFToggleDisableLockscreen",
            "WPFFeaturewsl", "WPFFeaturewsl", "WPFAppxMSTeams", "WPFAPPXMSTEAMS", "WPFTweaksRetired"
        ]"#, &catalog).unwrap();
        assert_eq!(profile.skipped, ["WPFTweaksRetired"]);
        assert_eq!(profile.profile.apps, ["7zip", "firefox"]);
        assert_eq!(profile.profile.tweaks, ["restore-point", "telemetry", "activity"]);
        assert_eq!(profile.profile.toggles, BTreeMap::from([("disable-lockscreen".to_owned(), true)]));
        assert_eq!(profile.profile.features, ["wsl"]);
        assert_eq!(profile.profile.appx_remove, ["msteams"]);
        assert_eq!(import_any(r#""WPFToggleDarkMode""#, &catalog).unwrap().profile.toggles.get("dark-mode"), Some(&true));
        for invalid in [r#"["WPFTweaksActivity",42]"#, r#"["activity"]"#, r#"["WPFToggleActivity",null]"#] {
            assert!(import_any(invalid, &catalog).is_err(), "{invalid}");
        }
        let pair = import_any(r#"["WPFTweaksIPv46","WPFTweaksDisableIPv6"]"#, &catalog).unwrap();
        assert_eq!(pair.profile.tweaks, ["ipv46"]);
        assert_eq!(pair.skipped, ["disable-ipv6"]);
        let native = r#"{"version":1,"tweaks":["ipv46","disable-ipv6"]}"#;
        assert!(matches!(import_any(native, &catalog), Err(ProfileError::Exclusive(_, _))));
    }

    #[test]
    fn imports_legacy_winutil_json_and_deduplicates_applications() {
        let catalog = catalog();
        let winutil = r#"{
            "WPFTweaks": ["WPFTweaksActivity", "WPFToggleDarkMode", "WPFTweaksActivity"],
            "WPFToggle": ["WPFToggleShowExt", "WPFToggleDarkMode"],
            "WPFFeature": ["WPFFeaturewsl", "WPFFeaturewsl"],
            "WPFInstall": ["WPFInstall7zip", "bitwarden", "7zip"],
            "Install": [
                {"winget": "7zip.7zip"},
                {"choco": "audacity"},
                {"winget": "NoSuch.Package"}
            ],
            "WPFAppx": ["WPFAppxMicrosoft_WindowsFeedbackHub"],
            "WPFAppxPackages": ["WPFAppxMSTeams", "WPFAppxMicrosoft_WindowsFeedbackHub"]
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
    fn retired_package_ids_still_select_the_matching_apps() {
        let catalog = catalog();
        let source = r#"{"Install":[
            {"choco":"steam-client"},{"choco":"wingetui"},
            {"winget":"Tonec.InternetDownloadManager"},{"choco":"unigetui"},{"choco":"steam"}
        ]}"#;
        let resolved = import_any(source, &catalog).unwrap();
        assert_eq!(resolved.profile.apps, ["steam", "wingetui", "internetdownloadmanager"]);
        assert!(resolved.skipped.is_empty());
        assert_eq!(resolved.profile.unavailable_from_winget(&catalog), ["Internet Download Manager"]);
        assert_eq!(catalog.app("steam").unwrap().choco.as_deref(), Some("steam"));
        assert_eq!(catalog.app("wingetui").unwrap().choco.as_deref(), Some("unigetui"));
    }

    #[test]
    fn importing_a_runtime_needs_an_unambiguous_architecture() {
        let catalog = catalog();
        let source = r#"{"Install":[
            {"winget":"Microsoft.VCRedist.2015+.x64","choco":"vcredist2015"},
            {"choco":"vcredist2015"}
        ]}"#;
        let resolved = import_any(source, &catalog).unwrap();
        assert_eq!(resolved.profile.apps, ["vc2015_64"]);
        assert_eq!(resolved.skipped, ["vcredist2015"]);
    }

    #[test]
    fn legacy_package_pairs_prefer_the_winget_id_and_keep_teams_on_winget() {
        let catalog = catalog();
        let source = r#"{"Install":[
            {"winget":"microsoft.sysinternals.processmonitor","choco":"procexp"},
            {"choco":"microsoft-teams"},
            {"winget":"Microsoft.Teams","choco":"na"}
        ]}"#;
        let resolved = import_any(source, &catalog).unwrap();
        assert_eq!(resolved.profile.apps, ["processmonitor", "teams"]);
        assert!(resolved.skipped.is_empty());
        let teams = catalog.app("teams").unwrap();
        assert_eq!(teams.winget.as_deref(), Some("Microsoft.Teams"));
        assert!(teams.choco.is_none());
    }

    #[test]
    fn github_desktop_import_does_not_select_or_uninstall_git() {
        let catalog = catalog();
        let source = r#"{"Install":[{"choco":"git;github-desktop"},{"choco":"github-desktop"}]}"#;
        let resolved = import_any(source, &catalog).unwrap();
        assert_eq!(resolved.profile.apps, ["githubdesktop"]);
        assert_eq!(catalog.app("githubdesktop").unwrap().choco.as_deref(), Some("github-desktop"));
        assert!(resolved.skipped.is_empty());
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
