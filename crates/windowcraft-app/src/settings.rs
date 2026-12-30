// Made by Nordan
//! What the user chose on the Settings page, kept in
//! `%LOCALAPPDATA%\WindowCraft\settings.json` next to the language.
//!
//! The file is read and written as loose JSON, so keys this version does not
//! know survive a save.

use crate::app::Appearance;
use serde_json::{Value, json};
use std::path::PathBuf;
use windowcraft_config::Tips;

const SECONDS_PER_DAY: u64 = 86_400;

/// How often the scheduled task compares applied tweaks with the system.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum CheckInterval {
    Off,
    Daily,
    Weekly,
    Monthly,
}

impl CheckInterval {
    pub const ALL: [Self; 4] = [Self::Off, Self::Daily, Self::Weekly, Self::Monthly];

    pub fn days(self) -> u64 {
        match self {
            Self::Off => 0,
            Self::Daily => 1,
            Self::Weekly => 7,
            Self::Monthly => 30,
        }
    }

    fn from_days(days: u64) -> Self {
        match days {
            0 => Self::Off,
            1 => Self::Daily,
            2..=7 => Self::Weekly,
            _ => Self::Monthly,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Settings {
    pub appearance: Appearance,
    pub interval: CheckInterval,
    pub after_updates: bool,
    /// Unix time of the last finished check, 0 before the first.
    pub last_check: u64,
    /// Windows build and UBR seen by the last check, for example `26300.7171`.
    pub last_build: String,
    /// Fingerprint of the drift list whose banner the user closed. The banner
    /// comes back when the list changes.
    pub drift_dismissed: String,
    pub tips: Tips,
    /// What WindowCraft does about its own new versions, under `app_update`.
    pub update_mode: UpdateMode,
    /// Unix time of the last scheduled update check, 0 before the first.
    pub update_last_run: u64,
    /// The version the last notification was about, so each one is shown once.
    pub update_notified: String,
    /// The version Install mode last started the setup for by itself.
    pub update_attempted: String,
    /// The sidebar is folded to its rail of icons, under `sidebar.collapsed`.
    pub sidebar_collapsed: bool,
}

/// What WindowCraft does when GitHub has a newer release of it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum UpdateMode {
    /// No automatic check. "Check now" in Settings still asks.
    Off,
    /// Checks at each start and once a day, and tells the user.
    Notify,
    /// As `Notify`, and the installed copy also downloads and runs the setup.
    Install,
}

impl UpdateMode {
    pub const ALL: [Self; 3] = [Self::Off, Self::Notify, Self::Install];

    fn tag(self) -> &'static str {
        match self {
            Self::Off => "off",
            Self::Notify => "notify",
            Self::Install => "install",
        }
    }

    fn from_tag(tag: Option<&str>) -> Self {
        match tag {
            Some("off") => Self::Off,
            Some("install") => Self::Install,
            _ => Self::Notify,
        }
    }
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            appearance: Appearance::System,
            interval: CheckInterval::Off,
            after_updates: false,
            last_check: 0,
            last_build: String::new(),
            drift_dismissed: String::new(),
            tips: Tips::default(),
            update_mode: UpdateMode::Notify,
            update_last_run: 0,
            update_notified: String::new(),
            update_attempted: String::new(),
            sidebar_collapsed: false,
        }
    }
}

fn appearance_tag(appearance: Appearance) -> &'static str {
    match appearance {
        Appearance::System => "system",
        Appearance::Dark => "dark",
        Appearance::Light => "light",
    }
}

fn appearance_from(tag: &str) -> Appearance {
    match tag {
        "dark" => Appearance::Dark,
        "light" => Appearance::Light,
        _ => Appearance::System,
    }
}

impl Settings {
    /// True when the scheduled task should exist. The update check adds it
    /// only for the installed copy; a portable copy leaves nothing behind.
    pub fn wants_schedule(&self) -> bool {
        self.interval != CheckInterval::Off
            || self.after_updates
            || (self.update_mode != UpdateMode::Off && windowcraft_engine::app_update::is_installed_copy())
    }

    /// True when Install mode should start the setup of `version` by itself:
    /// only in the installed copy and only once per version.
    pub fn auto_install_due(&self, version: &str, installed_copy: bool) -> bool {
        self.update_mode == UpdateMode::Install && installed_copy && self.update_attempted != version
    }

    /// True when a scheduled run at `now` should ask GitHub, at most once a day.
    pub fn update_due(&self, now: u64) -> bool {
        self.update_mode != UpdateMode::Off && now.saturating_sub(self.update_last_run) >= SECONDS_PER_DAY - 3600
    }

    /// True when a scheduled run at `now` on Windows build `build` should check.
    pub fn check_due(&self, now: u64, build: &str) -> bool {
        let interval = self.interval.days() * SECONDS_PER_DAY;
        let elapsed = interval > 0 && now.saturating_sub(self.last_check) >= interval;
        let updated = self.after_updates && build != self.last_build;
        elapsed || updated
    }

    pub fn parse(content: &str) -> Self {
        let Ok(value) = windowcraft_config::parse_json(content) else { return Self::default() };
        Self::from_value(&value)
    }

    fn from_value(value: &Value) -> Self {
        let check = &value["drift_check"];
        let state = &value["drift_check_state"];
        Self {
            appearance: appearance_from(value["appearance"].as_str().unwrap_or_default()),
            interval: CheckInterval::from_days(check["interval_days"].as_u64().unwrap_or(0)),
            after_updates: check["after_updates"].as_bool().unwrap_or(false),
            last_check: state["last_run"].as_u64().unwrap_or(0),
            last_build: state["build"].as_str().unwrap_or_default().to_owned(),
            drift_dismissed: state["dismissed"].as_str().unwrap_or_default().to_owned(),
            tips: read_tips(value),
            update_mode: UpdateMode::from_tag(value["app_update"]["mode"].as_str()),
            update_last_run: value["app_update"]["last_run"].as_u64().unwrap_or(0),
            update_notified: value["app_update"]["notified"].as_str().unwrap_or_default().to_owned(),
            update_attempted: value["app_update"]["attempted"].as_str().unwrap_or_default().to_owned(),
            sidebar_collapsed: value["sidebar"]["collapsed"].as_bool().unwrap_or(false),
        }
    }

    /// Writes these values into `value`, leaving other keys alone.
    fn merge_into(&self, value: &mut Value) {
        value["appearance"] = json!(appearance_tag(self.appearance));
        value["drift_check"] = json!({ "interval_days": self.interval.days(), "after_updates": self.after_updates });
        value["drift_check_state"] = json!({ "last_run": self.last_check, "build": self.last_build, "dismissed": self.drift_dismissed });
        value["tips"] = json!(self.tips);
        if let Some(keys) = value.as_object_mut() {
            keys.remove("onboarding");
            keys.remove("intro");
        }
        value["sidebar"] = json!({ "collapsed": self.sidebar_collapsed });
        value["app_update"] = json!({
            "mode": self.update_mode.tag(),
            "last_run": self.update_last_run,
            "notified": self.update_notified,
            "attempted": self.update_attempted,
        });
    }
}

/// Keep previously dismissed tips when migrating older settings.
fn read_tips(value: &Value) -> Tips {
    if let Some(tips) = value.get("tips") {
        return serde_json::from_value(tips.clone()).unwrap_or_else(|_| Tips::quiet());
    }
    let old = &value["onboarding"];
    if old.is_null() {
        return Tips::default();
    }
    if old["version"] != 1 {
        return Tips::quiet();
    }
    let mut tips = json!({});
    if let Some(seen) = old.get("tips_seen") {
        tips["seen"] = seen.clone();
    }
    if let Some(off) = old.get("tips_off") {
        tips["off"] = off.clone();
    }
    serde_json::from_value(tips).unwrap_or_else(|_| Tips::quiet())
}

#[cfg(test)]
thread_local! {
    /// A settings file for the current test thread only, see `use_test_file`.
    static TEST_FILE: std::cell::RefCell<Option<PathBuf>> = const { std::cell::RefCell::new(None) };
}

/// Points `path` at `file` for the calling test thread.
#[cfg(test)]
pub fn use_test_file(file: Option<PathBuf>) {
    TEST_FILE.with(|slot| *slot.borrow_mut() = file);
}

/// Unit tests write to a file of their own, never to the user's settings.
pub fn path() -> PathBuf {
    #[cfg(test)]
    if let Some(file) = TEST_FILE.with(|slot| slot.borrow().clone()) {
        return file;
    }
    if cfg!(test) {
        return std::env::temp_dir().join(format!("windowcraft-test-settings-{}.json", std::process::id()));
    }
    windowcraft_engine::win::local_app_dir().join("settings.json")
}

pub fn load() -> Settings {
    std::fs::read_to_string(path()).map(|content| Settings::parse(&content)).unwrap_or_default()
}

pub(crate) fn read_json() -> Value {
    std::fs::read_to_string(path()).ok()
        .and_then(|text| windowcraft_config::parse_json(&text).ok()).unwrap_or_default()
}

pub(crate) fn load_for_gui() -> (Settings, crate::i18n::Language) {
    let value = read_json();
    (Settings::from_value(&value), crate::i18n::language_from_settings(&value))
}

pub fn save(settings: &Settings) -> Result<(), String> {
    edit_file(|value| settings.merge_into(value))
}

/// The one way settings.json is written: read it, change it, and replace it
/// in one step through `atomic_write`. A file that does not parse as a JSON
/// object is kept as `settings.json.bad` before a new one is started.
pub fn edit_file(edit: impl FnOnce(&mut Value)) -> Result<(), String> {
    let path = path();
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    }
    let existing = match std::fs::read(&path) {
        Ok(bytes) => bytes,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Vec::new(),
        Err(error) => return Err(format!("{}: {error}", path.display())),
    };
    let parsed = std::str::from_utf8(&existing).ok().and_then(|text| windowcraft_config::parse_json(text).ok());
    let mut value = match parsed {
        Some(value) if value.is_object() => value,
        _ if existing.iter().all(u8::is_ascii_whitespace) => json!({}),
        _ => {
            windowcraft_engine::atomicfs::replace(&path.with_extension("json.bad"), &existing)
                .map_err(|e| e.to_string())?;
            json!({})
        }
    };
    edit(&mut value);
    let content = serde_json::to_string_pretty(&value).map_err(|e| e.to_string())?;
    windowcraft_engine::atomicfs::atomic_write(&path, content.as_bytes()).map_err(|e| e.to_string())
}

/// Arguments the scheduled task passes to `windowcraft.exe`.
pub const SCHEDULED_CHECK_ARGUMENT: &str = "--scheduled-check";

/// Creates or removes this user's scheduled check to match `settings`. The
/// task starts the executable that is running now.
pub fn apply_schedule(settings: &Settings, description: &str) -> Result<(), String> {
    let program = std::env::current_exe().map_err(|e| e.to_string())?;
    apply_schedule_for(settings, description, &program)
}

/// `apply_schedule` with the program the task starts given explicitly.
pub fn apply_schedule_for(settings: &Settings, description: &str, program: &std::path::Path) -> Result<(), String> {
    use windowcraft_engine::tasks;
    let name = tasks::drift_check_task();
    if !settings.wants_schedule() {
        return tasks::delete(&format!("\\{name}")).map(drop).map_err(|e| e.to_string());
    }
    tasks::register_user_check(&name, description, &program.to_string_lossy(), SCHEDULED_CHECK_ARGUMENT)
        .map_err(|e| e.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn missing_or_broken_files_give_the_defaults() {
        assert_eq!(Settings::parse(""), Settings::default());
        assert_eq!(Settings::parse("{not json"), Settings::default());
        assert_eq!(Settings::parse(r#"{"language":"pl"}"#), Settings::default());
    }

    #[test]
    fn a_save_keeps_the_language_and_unknown_keys() {
        let settings = Settings {
            appearance: Appearance::Dark,
            interval: CheckInterval::Weekly,
            after_updates: true,
            last_check: 1_700_000_000,
            last_build: "26300.7171".into(),
            drift_dismissed: "9c0d2f1e7a3b4c5d".into(),
            tips: Tips::quiet(),
            update_mode: UpdateMode::Install,
            update_last_run: 1_700_000_100,
            update_notified: "1.7.0".into(),
            update_attempted: "1.7.0".into(),
            sidebar_collapsed: true,
        };
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("settings.json");
        use_test_file(Some(file.clone()));
        // PowerShell 5.1 writes UTF-8 with a byte order mark.
        std::fs::write(&file, "\u{FEFF}{\"language\":\"pl\",\"intro\":false,\"future\":{\"x\":1}}").unwrap();
        save(&settings).unwrap();
        let text = std::fs::read_to_string(&file).unwrap();
        let value: Value = serde_json::from_str(&text).unwrap();
        assert_eq!(value["language"], "pl");
        assert_eq!(value["future"]["x"], 1);
        assert!(value.get("intro").is_none());
        assert_eq!(Settings::parse(&text), settings);
        assert_eq!(load(), settings);
        assert!(!file.with_extension("json.bad").exists());
        use_test_file(None);
    }

    #[test]
    fn updates_notify_until_the_user_picks_another_mode() {
        assert_eq!(Settings::default().update_mode, UpdateMode::Notify);
        assert_eq!(Settings::parse(r#"{"appearance":"dark"}"#).update_mode, UpdateMode::Notify);
        assert_eq!(Settings::parse(r#"{"app_update":{"mode":"off"}}"#).update_mode, UpdateMode::Off);
        assert_eq!(Settings::parse(r#"{"app_update":{"mode":"install"}}"#).update_mode, UpdateMode::Install);
        assert_eq!(Settings::parse(r#"{"app_update":{"mode":"later"}}"#).update_mode, UpdateMode::Notify);
    }

    #[test]
    fn install_mode_tries_each_version_once_and_only_when_installed() {
        let mut settings = Settings { update_mode: UpdateMode::Install, ..Settings::default() };
        assert!(settings.auto_install_due("1.7.0", true));
        assert!(!settings.auto_install_due("1.7.0", false), "a portable copy never installs");
        settings.update_attempted = "1.7.0".into();
        assert!(!settings.auto_install_due("1.7.0", true), "a failed or declined setup is not retried");
        assert!(settings.auto_install_due("1.7.1", true));
        settings.update_mode = UpdateMode::Notify;
        assert!(!settings.auto_install_due("1.7.1", true));
        let text = {
            let mut value = json!({});
            Settings { update_attempted: "1.7.0".into(), ..Settings::default() }.merge_into(&mut value);
            value.to_string()
        };
        assert_eq!(Settings::parse(&text).update_attempted, "1.7.0");
    }

    #[test]
    fn the_scheduled_update_check_runs_at_most_once_a_day() {
        let day = SECONDS_PER_DAY;
        let settings = Settings { update_last_run: 10 * day, ..Settings::default() };
        assert!(!settings.update_due(10 * day + 3600));
        assert!(settings.update_due(11 * day));
        let off = Settings { update_mode: UpdateMode::Off, ..Settings::default() };
        assert!(!off.update_due(400 * day));
    }

    #[test]
    fn a_file_with_a_bom_is_read() {
        let parsed = Settings::parse("\u{FEFF}{\"appearance\":\"dark\"}");
        assert_eq!(parsed.appearance, Appearance::Dark);
    }

    #[test]
    fn invalid_utf8_is_preserved_before_settings_are_replaced() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("settings.json");
        use_test_file(Some(file.clone()));
        let bytes = [0xff, 0xfe, 0x7b, 0];
        std::fs::write(&file, bytes).unwrap();
        save(&Settings::default()).unwrap();
        assert_eq!(std::fs::read(file.with_extension("json.bad")).unwrap(), bytes);
        use_test_file(None);
    }

    #[test]
    fn a_broken_file_is_kept_aside_before_a_save_replaces_it() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("settings.json");
        use_test_file(Some(file.clone()));
        for broken in ["{\"language\":\"de\", broken", "[1, 2]"] {
            std::fs::write(&file, broken).unwrap();
            save(&Settings::default()).unwrap();
            assert_eq!(std::fs::read_to_string(file.with_extension("json.bad")).unwrap(), broken);
            assert_eq!(load(), Settings::default());
        }
        use_test_file(None);
    }

    #[test]
    fn page_tips_migrate_without_replaying_seen_or_disabled_cards() {
        use windowcraft_config::Area;
        let mut value = json!({
            "language": "de",
            "onboarding": {"version": 1, "status": "finished", "answers": {"goal": "gaming"}, "tips_seen": ["iso"]},
        });
        let settings = Settings::from_value(&value);
        assert!(!settings.tips.due(Area::Iso));
        assert!(settings.tips.due(Area::Applications));
        settings.merge_into(&mut value);
        assert!(value.get("onboarding").is_none());
        assert_eq!(value["language"], "de");
        assert_eq!(value["tips"]["seen"], json!(["iso"]));
        assert_eq!(Settings::from_value(&value), settings);

        let off = Settings::parse(r#"{"onboarding":{"version":1,"tips_off":true}}"#);
        assert_eq!(off.tips, Tips::quiet());
        let pending = Settings::parse(r#"{"onboarding":{"version":1,"status":"pending"}}"#);
        assert!(pending.tips.due(Area::Applications));
    }

    #[test]
    fn current_tip_settings_take_precedence_and_unreadable_states_stay_quiet() {
        let saved = Settings::parse(r#"{"tips":{"off":true},"onboarding":{"version":1}}"#);
        assert_eq!(saved.tips, Tips::quiet());
        for broken in [r#"{"onboarding":{"version":9}}"#, r#"{"onboarding":"yes"}"#, r#"{"tips":{"seen":["other"]}}"#] {
            assert_eq!(Settings::parse(broken).tips, Tips::quiet(), "{broken}");
        }
    }

    #[test]
    fn save_and_load_use_the_test_file_and_report_a_failed_write() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("settings.json");
        use_test_file(Some(file.clone()));
        let settings = Settings::default();
        save(&settings).unwrap();
        assert_eq!(load(), settings);
        assert!(!file.with_extension("json.tmp").exists(), "the temporary file is renamed");

        // A file where the folder should be: the folder cannot be created.
        let blocked = dir.path().join("blocked");
        std::fs::write(&blocked, "").unwrap();
        use_test_file(Some(blocked.join("settings.json")));
        assert!(save(&settings).is_err());
        assert_eq!(load(), Settings::default(), "nothing could be read either");
        use_test_file(None);
    }

    #[test]
    fn interval_days_round_trip_and_odd_values_snap() {
        for interval in CheckInterval::ALL {
            assert_eq!(CheckInterval::from_days(interval.days()), interval);
        }
        assert_eq!(CheckInterval::from_days(3), CheckInterval::Weekly);
        assert_eq!(CheckInterval::from_days(90), CheckInterval::Monthly);
    }

    #[test]
    fn a_check_is_due_after_the_interval_or_a_new_build() {
        let day = SECONDS_PER_DAY;
        let mut settings = Settings {
            interval: CheckInterval::Weekly,
            last_check: 10 * day,
            last_build: "26300.1".into(),
            ..Settings::default()
        };
        assert!(!settings.check_due(16 * day, "26300.1"));
        assert!(settings.check_due(17 * day, "26300.1"));
        assert!(!settings.check_due(11 * day, "26300.2"), "a new build counts only with after_updates");

        settings.after_updates = true;
        assert!(settings.check_due(11 * day, "26300.2"));
        settings.interval = CheckInterval::Off;
        assert!(!settings.check_due(400 * day, "26300.1"));
        assert!(settings.check_due(400 * day, "26300.2"));
    }

    #[test]
    fn the_first_run_checks_when_anything_is_on() {
        let weekly = Settings { interval: CheckInterval::Weekly, ..Settings::default() };
        assert!(weekly.check_due(1_700_000_000, "26300.1"));
        let updates = Settings { after_updates: true, ..Settings::default() };
        assert!(updates.check_due(1_700_000_000, "26300.1"));
        assert!(!Settings::default().check_due(1_700_000_000, "26300.1"));
        assert!(!Settings::default().wants_schedule());
        assert!(weekly.wants_schedule() && updates.wants_schedule());
    }

    #[test]
    fn drift_dismissed_round_trips_and_defaults_empty_in_older_files() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("settings.json");
        use_test_file(Some(file.clone()));

        let older = r#"{"appearance":"dark","drift_check_state":{"last_run":1700000000,"build":"26300.1"}}"#;
        std::fs::write(&file, older).unwrap();
        let loaded = load();
        assert_eq!(loaded.last_check, 1_700_000_000);
        assert_eq!(loaded.last_build, "26300.1");
        assert!(loaded.drift_dismissed.is_empty());
        assert!(Settings::parse(r#"{"appearance":"light"}"#).drift_dismissed.is_empty());

        let mut updated = loaded;
        updated.drift_dismissed = "a1b2c3d4e5f60718".into();
        save(&updated).unwrap();

        let text = std::fs::read_to_string(&file).unwrap();
        let value: Value = serde_json::from_str(&text).unwrap();
        assert_eq!(value["drift_check_state"]["dismissed"], "a1b2c3d4e5f60718");
        assert_eq!(Settings::parse(&text).drift_dismissed, "a1b2c3d4e5f60718");
        assert_eq!(load().drift_dismissed, "a1b2c3d4e5f60718");

        use_test_file(None);
    }
}
