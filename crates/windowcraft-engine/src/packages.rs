// Made by Nordan
//! WinGet and Chocolatey, plus a fast scan of installed programs.

use crate::download::{block_on, download, fetch_text};
use crate::error::{EngineError, Result};
use crate::jobs::CancelToken;
use crate::process::{Output, run};
use crate::registry::{Hive, RegPath, RegValue, RegistryScope};
use crate::win::system32;
use rayon::prelude::*;
use serde::Deserialize;
use std::collections::BTreeMap;
use std::ops::Range;
use std::path::{Path, PathBuf};
use std::time::Duration;
use windowcraft_config::App;

const INSTALL_TIMEOUT: Duration = Duration::from_secs(60 * 60);
const POWERSHELL_ID: &str = "Microsoft.PowerShell";
pub const INSTALL_LOCATION_REQUIRED: u32 = 0x8A15_005F;
pub const WINGET_TIMEOUT: &str =
    "WinGet reported a network timeout (0x80072EE2). Check the connection, proxy and firewall before retrying.";
/// App Installer registers itself shortly after a first logon.
const WINGET_WAIT_SECONDS: u64 = 300;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum PackageManager {
    #[default]
    Winget,
    Chocolatey,
}

impl PackageManager {
    pub fn package_id(self, app: &App) -> Option<&str> {
        match self {
            Self::Winget => app.winget.as_deref(),
            Self::Chocolatey => app.choco.as_deref(),
        }
    }

    fn require_id(self, app: &App) -> Result<&str> {
        self.package_id(app).ok_or_else(|| {
            let manager = match self {
                Self::Winget => "WinGet",
                Self::Chocolatey => "Chocolatey",
            };
            EngineError::NotFound(format!("{manager} id for {}", app.name))
        })
    }
}

pub fn winget_path() -> Option<PathBuf> {
    let local = std::env::var_os("LOCALAPPDATA")?;
    let path = PathBuf::from(local).join(r"Microsoft\WindowsApps\winget.exe");
    path.exists().then_some(path)
}

pub fn choco_path() -> Option<PathBuf> {
    let root = std::env::var_os("ProgramData")?;
    let path = PathBuf::from(root).join(r"chocolatey\bin\choco.exe");
    path.is_file().then_some(path)
}

/// Exit codes WinGet uses for outcomes that are not failures.
fn winget_succeeded(code: i32) -> bool {
    const NO_APPLICABLE_UPDATE: u32 = 0x8A15_002B;
    const ALREADY_INSTALLED: u32 = 0x8A15_0061;
    const REBOOT_REQUIRED: i32 = 3010;
    let unsigned = code.cast_unsigned();
    code == 0 || code == REBOOT_REQUIRED || unsigned == NO_APPLICABLE_UPDATE || unsigned == ALREADY_INSTALLED
}

fn execute(program: &Path, args: &[&str], cancel: &CancelToken, log: &mut dyn FnMut(&str)) -> Result<Output> {
    run(program, args, cancel, INSTALL_TIMEOUT, |line| log(line))
}

fn fail(program: &str, output: &Output) -> EngineError {
    const TIMEOUT: u32 = 0x8007_2EE2;
    let mut detail = output.text.lines().rev().find(|line| !line.is_empty()).unwrap_or_default().to_owned();
    // WinGet prints this code as "unknown error", often above its last line.
    if program == "winget"
        && (output.code.cast_unsigned() == TIMEOUT || output.text.to_ascii_lowercase().contains("0x80072ee2"))
    {
        if !detail.is_empty() {
            detail.push_str(if detail.ends_with('.') { " " } else { ". " });
        }
        detail.push_str(WINGET_TIMEOUT);
    }
    EngineError::Process { program: program.to_owned(), code: output.code, detail }
}

/// Finds WinGet, repairing App Installer and waiting for it when needed.
pub fn ensure_winget(cancel: &CancelToken) -> Result<PathBuf> {
    if let Some(path) = winget_path() {
        return Ok(path);
    }
    // Absent on a brand-new profile, and repairable when only unregistered.
    let _ = crate::fixes::repair_winget();
    for _ in 0..WINGET_WAIT_SECONDS {
        cancel.check()?;
        if let Some(path) = winget_path() {
            return Ok(path);
        }
        std::thread::sleep(Duration::from_secs(1));
    }
    Err(EngineError::NotFound("winget.exe".to_owned()))
}

/// Use the installed executable directly, including immediately after setup.
fn ensure_chocolatey(cancel: &CancelToken, log: &mut dyn FnMut(&str)) -> Result<PathBuf> {
    if let Some(path) = choco_path() {
        return Ok(path);
    }
    let winget = ensure_winget(cancel)?;
    let args = winget_args("install", "Chocolatey.Chocolatey");
    let output = execute(&winget, &args, cancel, log)?;
    if !winget_succeeded(output.code) {
        return Err(fail("winget", &output));
    }
    choco_path().ok_or_else(|| EngineError::NotFound("choco.exe after installation".to_owned()))
}

fn choco_result(output: &Output, uninstall: bool) -> Result<()> {
    // Chocolatey can propagate the package's Windows Installer status.
    match output.code {
        0 | 1641 | 3010 => Ok(()),
        1605 | 1614 if uninstall => Ok(()),
        _ => Err(fail("choco", output)),
    }
}

/// PowerShell 7 from the MSI, which must not be replaced by the Store build.
fn powershell_is_msi_based() -> bool {
    installed_programs().iter().any(|program| program.name.starts_with("PowerShell 7"))
}

fn winget_args<'a>(verb: &'a str, id: &'a str) -> Vec<&'a str> {
    let store = id.strip_prefix("msstore:").or_else(|| {
        (matches!(id.len(), 12 | 14) && id.starts_with(['9', 'X']) && id.bytes().all(|c| c.is_ascii_alphanumeric()))
            .then_some(id)
    });
    let mut args = vec![verb, "--id", store.unwrap_or(id), "--exact", "--silent", "--disable-interactivity"];
    args.extend(["--source", if store.is_some() { "msstore" } else { "winget" }]);
    if verb == "install" {
        args.extend(["--accept-package-agreements", "--accept-source-agreements"]);
    }
    args
}

fn install_winget(id: &str, cancel: &CancelToken, mut run_install: impl FnMut(&[&str]) -> Result<Output>) -> Result<()> {
    let mut args = winget_args("install", id);
    let mut output = run_install(&args)?;
    // Let WinGet honor defaultInstallRoot first. Only retry a missing location
    // with the Battle.net manifest's default, before an installer has run.
    if id == "Blizzard.BattleNet" && output.code.cast_unsigned() == INSTALL_LOCATION_REQUIRED
        && let Some(root) = std::env::var_os("ProgramFiles(x86)").map(PathBuf::from).filter(|path| path.is_absolute())
    {
        cancel.check()?;
        let location = root.join("Battle.net");
        if let Some(path) = location.to_str() {
            args.extend(["--location", path]);
            output = run_install(&args)?;
        }
    }
    if winget_succeeded(output.code) { Ok(()) } else { Err(fail("winget", &output)) }
}

pub fn install(manager: PackageManager, app: &App, cancel: &CancelToken, log: &mut dyn FnMut(&str)) -> Result<()> {
    let id = manager.require_id(app)?;
    match manager {
        PackageManager::Winget => {
            if id == POWERSHELL_ID && powershell_is_msi_based() {
                let architecture = crate::sysinfo::query()?.architecture;
                return upgrade_powershell_msi(architecture, cancel, log);
            }
            let winget = ensure_winget(cancel)?;
            install_winget(id, cancel, |args| execute(&winget, args, cancel, log))
        }
        PackageManager::Chocolatey => {
            let choco = ensure_chocolatey(cancel, log)?;
            let output = execute(&choco, &["install", id, "--yes", "--no-progress"], cancel, log)?;
            choco_result(&output, false)
        }
    }
}

pub fn uninstall(manager: PackageManager, app: &App, cancel: &CancelToken, log: &mut dyn FnMut(&str)) -> Result<()> {
    let id = manager.require_id(app)?;
    match manager {
        PackageManager::Winget => {
            let winget = ensure_winget(cancel)?;
            let args = winget_args("uninstall", id);
            let output = execute(&winget, &args, cancel, log)?;
            if output.code == 0 { Ok(()) } else { Err(fail("winget", &output)) }
        }
        PackageManager::Chocolatey => {
            let choco = choco_path().ok_or_else(|| EngineError::NotFound("choco.exe".to_owned()))?;
            let output = execute(&choco, &["uninstall", id, "--yes"], cancel, log)?;
            choco_result(&output, true)
        }
    }
}

pub fn upgrade_all(manager: PackageManager, cancel: &CancelToken, log: &mut dyn FnMut(&str)) -> Result<()> {
    match manager {
        PackageManager::Winget => {
            let winget = ensure_winget(cancel)?;
            let args = [
                "upgrade", "--all", "--silent", "--accept-package-agreements", "--accept-source-agreements",
                "--disable-interactivity",
            ];
            let output = execute(&winget, &args, cancel, log)?;
            if winget_succeeded(output.code) { Ok(()) } else { Err(fail("winget", &output)) }
        }
        PackageManager::Chocolatey => {
            let choco = choco_path().ok_or_else(|| EngineError::NotFound("choco.exe".to_owned()))?;
            let output = execute(&choco, &["upgrade", "all", "--yes", "--no-progress"], cancel, log)?;
            choco_result(&output, false)
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct InstalledProgram {
    pub name: String,
    pub version: String,
}

fn read_uninstall_entry(hive: Hive, base: &str, subkey: &str) -> Option<InstalledProgram> {
    let path = RegPath { hive, subkey: format!(r"{base}\{subkey}") };
    let key = RegistryScope::System.open(&path).ok()??;
    let text = |name: &str| match key.read(name) {
        Ok(Some(RegValue::String(value) | RegValue::ExpandString(value))) => value,
        _ => String::new(),
    };
    let name = text("DisplayName");
    if name.is_empty() || matches!(key.read("SystemComponent"), Ok(Some(RegValue::DWord(1)))) {
        return None;
    }
    Some(InstalledProgram { name, version: text("DisplayVersion") })
}

/// Scans the machine and user Uninstall keys on the rayon pool.
pub fn installed_programs() -> Vec<InstalledProgram> {
    const LOCATIONS: [(Hive, &str); 3] = [
        (Hive::LocalMachine, r"SOFTWARE\Microsoft\Windows\CurrentVersion\Uninstall"),
        (Hive::LocalMachine, r"SOFTWARE\WOW6432Node\Microsoft\Windows\CurrentVersion\Uninstall"),
        (Hive::CurrentUser, r"Software\Microsoft\Windows\CurrentVersion\Uninstall"),
    ];
    let mut programs: Vec<InstalledProgram> = LOCATIONS
        .par_iter()
        .flat_map(|(hive, base)| {
            let path = RegPath { hive: *hive, subkey: (*base).to_owned() };
            let names = RegistryScope::System
                .open(&path)
                .ok()
                .flatten()
                .and_then(|key| key.subkeys().ok())
                .unwrap_or_default();
            names.into_par_iter().filter_map(|name| read_uninstall_entry(*hive, base, &name)).collect::<Vec<_>>()
        })
        .collect();
    programs.sort_by_cached_key(|program| program.name.to_lowercase());
    programs.dedup_by(|a, b| a.name == b.name && a.version == b.version);
    programs
}

/// Places where `needle` appears in `text` as whole words.
fn word_matches<'a>(text: &'a str, needle: &'a str) -> impl Iterator<Item = Range<usize>> + 'a {
    text.match_indices(needle).map(|(start, found)| start..start + found.len()).filter(move |span| {
        let before = text[..span.start].chars().next_back();
        let after = text[span.end..].chars().next();
        !before.is_some_and(char::is_alphanumeric) && !after.is_some_and(char::is_alphanumeric)
    })
}

/// Normalize each uninstall entry once per scan. Exact names take priority
/// over whole words in longer names like "Mozilla Firefox (x64 en-US)".
/// Words that belong to a longer catalog name count only for that app, so
/// "Mozilla Firefox ESR" is not reported as Firefox.
pub fn installed_versions(apps: &[App], programs: &[InstalledProgram]) -> BTreeMap<String, String> {
    let names: Vec<_> = programs.iter().map(|program| program.name.to_lowercase()).collect();
    let catalog: Vec<_> = apps.iter().map(|app| app.name.to_lowercase()).collect();
    apps.iter().zip(&catalog).filter_map(|(app, wanted)| {
        let index = names.iter().position(|name| name == wanted).or_else(|| {
            if wanted.chars().count() < 3 {
                return None;
            }
            // Only search for a longer name once a whole-word match exists.
            let longer = std::cell::LazyCell::new(|| {
                catalog.iter().filter(|other| other.len() > wanted.len() && word_matches(other, wanted).next().is_some()).collect::<Vec<_>>()
            });
            names.iter().position(|name| word_matches(name, wanted).any(|span| {
                !longer.iter().any(|other| {
                    word_matches(name, other).any(|outer| outer.start <= span.start && span.end <= outer.end)
                })
            }))
        })?;
        Some((app.id.clone(), programs[index].version.clone()))
    }).collect()
}

/// Parses `winget upgrade` table output into `(id, available version)`.
pub fn parse_winget_upgrades(text: &str) -> Vec<(String, String)> {
    // Spinner output shares a line with the header, split by carriage returns.
    let mut lines = text.lines().map(|line| line.rsplit('\r').next().unwrap_or(line).trim_end());
    // Column titles are translated, so the dashed rule is the only stable marker.
    let mut header = "";
    for line in lines.by_ref() {
        if line.len() >= 8 && line.bytes().all(|c| c == b'-') {
            break;
        }
        header = line;
    }
    if !header.contains(char::is_whitespace) {
        return Vec::new();
    }

    let mut upgrades = Vec::new();
    for line in lines {
        // The last four fields are fixed even when a translated column
        // heading or the product name contains spaces.
        let mut fields = line.split_whitespace().rev();
        let (Some(source), Some(available), Some(current), Some(id)) =
            (fields.next(), fields.next(), fields.next(), fields.next()) else { continue };
        if fields.next().is_none()
            || id.contains('…') || id.ends_with("...") || current == available
            || !id.chars().all(|c| c.is_alphanumeric() || matches!(c, '.' | '-' | '_' | '+'))
            || !(source.eq_ignore_ascii_case("winget") || source.eq_ignore_ascii_case("msstore"))
        {
            continue;
        }
        let id = if source.eq_ignore_ascii_case("msstore") { format!("msstore:{id}") } else { id.to_owned() };
        upgrades.push((id, available.to_owned()));
    }
    upgrades
}

fn upgrade_result(output: &Output, text: &str) -> Result<Vec<(String, String)>> {
    match output.code.cast_unsigned() {
        0x8A15_002B | 0x8A15_0014 => return Ok(Vec::new()),
        0 => {}
        _ => return Err(fail("winget", output)),
    }
    let packages = parse_winget_upgrades(text);
    if packages.is_empty() {
        return Err(EngineError::Invalid("WinGet returned no readable upgrade table".into()));
    }
    Ok(packages)
}

pub fn available_upgrades(cancel: &CancelToken) -> Result<Vec<(String, String)>> {
    let winget = winget_path().ok_or_else(|| EngineError::NotFound("winget.exe".to_owned()))?;
    let args = ["upgrade", "--include-unknown", "--accept-source-agreements", "--disable-interactivity"];
    let mut text = String::new();
    let output = run(&winget, &args, cancel, Duration::from_secs(120), |line| {
        text.push_str(line);
        text.push('\n');
    })?;
    upgrade_result(&output, &text)
}

#[derive(Debug, Deserialize)]
struct Release {
    tag_name: String,
    assets: Vec<Asset>,
}

#[derive(Debug, Deserialize)]
struct Asset {
    name: String,
    browser_download_url: String,
}

/// Picks the architecture-matched MSI from a release's assets.
fn pick_msi<'a>(assets: &'a [Asset], architecture: &str) -> Option<&'a Asset> {
    let suffix = format!("-win-{}.msi", architecture.to_lowercase());
    assets.iter().find(|asset| asset.name.to_lowercase().ends_with(&suffix))
}

/// True when `winget pin` holds a package back, which must be honored.
fn is_pinned(id: &str, cancel: &CancelToken) -> Result<bool> {
    let Some(winget) = winget_path() else { return Ok(false) };
    let output = run(&winget, &["pin", "list", "--disable-interactivity"], cancel, Duration::from_secs(30), |_| {})?;
    Ok(output.text.lines().any(|line| line.contains(id)))
}

/// Updates stable PowerShell 7 from the signed MSI on GitHub, avoiding the
/// Store MSIX and its COM/DISM activation problems.
pub fn upgrade_powershell_msi(architecture: &str, cancel: &CancelToken, log: &mut dyn FnMut(&str)) -> Result<()> {
    if is_pinned("Microsoft.PowerShell", cancel)? {
        log("Microsoft.PowerShell is pinned; leaving it unchanged");
        return Ok(());
    }
    let release: Release = block_on(async {
        let text = fetch_text("https://api.github.com/repos/PowerShell/PowerShell/releases/latest").await?;
        serde_json::from_str::<Release>(&text).map_err(|e| EngineError::Network(e.to_string()))
    })??;
    let asset = pick_msi(&release.assets, architecture)
        .ok_or_else(|| EngineError::NotFound(format!("{architecture} MSI in {}", release.tag_name)))?;

    let destination = crate::win::local_app_dir().join(&asset.name);
    log(&format!("Downloading {}", asset.name));
    block_on(download(&asset.browser_download_url, &destination, None, cancel, |_, _| {}))??;

    let trust = crate::authenticode::verify_file(&destination);
    if !trust.trusted {
        let _ = std::fs::remove_file(&destination);
        return Err(EngineError::Invalid(format!("{} failed signature verification", asset.name)));
    }

    let path = destination.display().to_string();
    let output = run(&system32("msiexec.exe"), &["/i", &path, "/qn", "/norestart"], cancel, INSTALL_TIMEOUT, |line| {
        log(line);
    });
    // The installer is about 100 MB and Windows keeps its own copy.
    let _ = std::fs::remove_file(&destination);
    let output = output?;
    if output.code == 0 || output.code == 3010 { Ok(()) } else { Err(fail("msiexec", &output)) }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn app(name: &str) -> App {
        App {
            id: name.to_owned(),
            name: name.to_owned(),
            category: String::new(),
            description: String::new(),
            link: String::new(),
            foss: false,
            winget: None,
            choco: None,
        }
    }

    fn program(name: &str) -> InstalledProgram {
        InstalledProgram { name: name.to_owned(), version: "1.0".to_owned() }
    }

    #[test]
    fn battle_net_retries_only_a_missing_install_location() {
        let missing = INSTALL_LOCATION_REQUIRED.cast_signed();
        let root = PathBuf::from(std::env::var_os("ProgramFiles(x86)").unwrap());
        for (id, code, retry) in [
            ("Blizzard.BattleNet", missing, true),
            ("Blizzard.BattleNet", 0, false),
            ("Blizzard.BattleNet", 1, false),
            ("7zip.7zip", missing, false),
        ] {
            let mut calls = 0;
            let result = install_winget(id, &CancelToken::new(), |args| {
                calls += 1;
                let mut expected = winget_args("install", id);
                let location = root.join("Battle.net");
                if calls == 2 {
                    expected.extend(["--location", location.to_str().unwrap()]);
                }
                assert_eq!(args, expected);
                assert!(args.contains(&"--disable-interactivity"));
                Ok(Output { code: if calls == 1 { code } else { 0 }, text: String::new() })
            });
            assert_eq!(calls, if retry { 2 } else { 1 });
            assert_eq!(result.is_ok(), retry || code == 0);
        }
    }

    #[test]
    fn cancelling_battle_net_skips_the_location_retry() {
        let cancel = CancelToken::new();
        let result = install_winget("Blizzard.BattleNet", &cancel, |_| {
            assert!(!cancel.is_cancelled());
            cancel.cancel();
            Ok(Output { code: INSTALL_LOCATION_REQUIRED.cast_signed(), text: String::new() })
        });
        assert!(matches!(result, Err(EngineError::Cancelled)));
    }

    #[test]
    fn accepts_long_upgrade_lists_and_multiword_headers_and_rejects_errors() {
        let mut list = "Product name   Package ID   Installed version   Available version   Source\n---------------------\n".to_owned();
        for index in 0..600 {
            list.push_str(&format!("Example program {index}   Name.App{index}   1.0   2.0   winget\n"));
        }
        let mut output = Output { code: 0, text: String::new() };
        assert_eq!(upgrade_result(&output, &list).unwrap().len(), 600);
        assert!(upgrade_result(&output, "unexpected format").is_err());
        output.code = 1;
        assert!(upgrade_result(&output, &list).is_err());
        output.code = 0x8A15_002Bu32 as i32;
        assert!(upgrade_result(&output, "").unwrap().is_empty());
        for verb in ["install", "uninstall"] {
            let ordinary = winget_args(verb, "7zip.7zip");
            assert!(ordinary.windows(2).any(|pair| pair == ["--source", "winget"]));
            let args = winget_args(verb, "msstore:9NKSQGP7F2NH");
            assert_eq!(args, winget_args(verb, "9NKSQGP7F2NH"));
            assert!(winget_args(verb, "XP8BT8DW290MPQ").contains(&"msstore"));
            assert!(args.windows(2).any(|pair| pair == ["--source", "msstore"]));
            assert!(args.windows(2).any(|pair| pair == ["--id", "9NKSQGP7F2NH"]));
        }
    }

    #[test]
    fn winget_table_is_parsed_by_column() {
        let text = "\
Name               Id                  Version  Available  Source
-----------------------------------------------------------------
Git                Git.Git             2.44.0   2.45.1     winget
Node.js LTS        OpenJS.NodeJS.LTS   20.11.0  22.2.0     winget
2 upgrades available.";
        assert_eq!(
            parse_winget_upgrades(text),
            [("Git.Git".to_owned(), "2.45.1".to_owned()), ("OpenJS.NodeJS.LTS".to_owned(), "22.2.0".to_owned())]
        );
        assert!(parse_winget_upgrades("No installed package found").is_empty());
    }

    #[test]
    fn winget_table_with_non_ascii_names_does_not_panic() {
        let text = "Name   Id      Version Available Source\n--------\nÄÖÜÄÖÜÄÖÜÄÖÜÄÖÜÄÖÜÄÖÜ x 1 2 winget";
        let _ = parse_winget_upgrades(text);
    }

    #[test]
    fn translated_winget_headers_parse_the_same() {
        let polish = "\
Nazwa              Identyfikator       Wersja   Dostępne   Źródło
-----------------------------------------------------------------
Żółć Edytor        Zolc.Edytor         1.0.0    2.0.0      winget
Git                Git.Git             2.44.0   2.45.1     winget
Dostępne uaktualnienia: 2.";
        assert_eq!(
            parse_winget_upgrades(polish),
            [("Zolc.Edytor".to_owned(), "2.0.0".to_owned()), ("Git.Git".to_owned(), "2.45.1".to_owned())]
        );
    }

    #[test]
    fn spinner_output_before_the_header_is_ignored() {
        let text = "\r   -\r   \\\rName Id Version Available Source\n--------------------\nGit  G.G 1.0     2.0       winget\n";
        assert_eq!(parse_winget_upgrades(text), [("G.G".to_owned(), "2.0".to_owned())]);
    }

    #[test]
    fn chocolatey_can_report_a_reboot_or_a_previous_removal() {
        let output = |code| Output { code, text: "installer message".to_owned() };
        for uninstall in [false, true] {
            for code in [0, 1641, 3010] {
                assert!(choco_result(&output(code), uninstall).is_ok());
            }
            for code in [1605, 1614] {
                assert_eq!(choco_result(&output(code), uninstall).is_ok(), uninstall);
            }
            for code in [-1, 1, 1603, 1618] {
                assert!(matches!(choco_result(&output(code), uninstall),
                    Err(EngineError::Process { code: actual, detail, .. }) if actual == code && detail == "installer message"));
            }
        }
    }

    #[test]
    fn nonfatal_winget_codes_are_success() {
        assert!(winget_succeeded(0));
        assert!(winget_succeeded(3010));
        assert!(winget_succeeded(0x8A15_002B_u32.cast_signed()));
        assert!(!winget_succeeded(1));
    }

    #[test]
    fn installed_scan_returns_quickly_with_names() {
        let programs = installed_programs();
        assert!(programs.iter().all(|program| !program.name.is_empty()));
    }

    #[test]
    fn matching_uses_whole_words() {
        let programs = [
            program("7-Zip 24.07 (x64)"),
            program("Git"),
            program("Mozilla Firefox (x64 en-US)"),
            program("Google Chrome"),
        ];
        for name in ["7-Zip", "Git", "Firefox", "Chrome"] {
            assert_eq!(installed_versions(&[app(name)], &programs).len(), 1, "{name}");
        }
        assert!(installed_versions(&[app("Vivaldi")], &programs).is_empty());
    }

    #[test]
    fn exact_names_win_even_when_a_longer_name_sorts_first() {
        let mut exact = program("fIrEfOx");
        exact.version = "2".into();
        let firefox = app("Firefox");
        let versions = installed_versions(std::slice::from_ref(&firefox), &[program("A Firefox"), exact]);
        assert_eq!(versions[&firefox.id], "2");
        assert!(installed_versions(&[app("Go")], &[program("Vendor Go")]).is_empty());
        assert_eq!(installed_versions(&[app("Go")], &[program("GO")]).len(), 1);
    }

    #[test]
    fn a_longer_product_name_is_not_a_match() {
        let programs = [program("GitHub Desktop"), program("Gitea"), program("Notepad++")];
        assert!(installed_versions(&[app("Git")], &programs).is_empty());
        assert!(installed_versions(&[app("Go")], &[program("Google Chrome")]).is_empty());
    }

    #[test]
    fn a_longer_catalog_name_claims_its_own_entry() {
        let apps = ["Firefox", "Firefox ESR", "Git", "Git Extensions"].map(app);
        let mut esr = program("Mozilla Firefox ESR (x64 en-US)");
        esr.version = "2".into();
        let versions = installed_versions(&apps, &[program("Git Extensions 5.2"), esr.clone()]);
        assert_eq!(versions.keys().collect::<Vec<_>>(), ["Firefox ESR", "Git Extensions"]);

        let versions = installed_versions(&apps, &[esr, program("Mozilla Firefox (x64 en-US)")]);
        assert_eq!((versions["Firefox"].as_str(), versions["Firefox ESR"].as_str()), ("1.0", "2"));

        // Other words in the same entry and variants outside the catalog still count.
        let versions = installed_versions(&apps, &[program("Git Extensions with Git"), program("Firefox Nightly")]);
        assert_eq!(versions.keys().collect::<Vec<_>>(), ["Firefox", "Git", "Git Extensions"]);
    }

    #[test]
    fn a_winget_timeout_is_explained_without_hiding_its_last_line() {
        let detail = |program: &str, code: u32, text: &str| {
            let EngineError::Process { detail, .. } = fail(program, &Output { code: code.cast_signed(), text: text.into() })
                else { panic!("unexpected error kind") };
            detail
        };
        let text = "InternetOpenUrl() failed.\n0x80072ee2 : unknown error\nInstaller log is available at: log.txt";
        let explained = detail("winget", 0x8A15_0008, text);
        assert!(explained.starts_with("Installer log is available at: log.txt. WinGet reported a network timeout"));
        assert!(detail("winget", 0x8007_2EE2, "").starts_with("WinGet reported a network timeout"));
        assert_eq!(detail("winget", 1, "No package found."), "No package found.");
        assert_eq!(detail("choco", 1, text), "Installer log is available at: log.txt");
    }

    #[test]
    fn msi_selection_matches_architecture() {
        let asset = |name: &str| Asset { name: name.to_owned(), browser_download_url: String::new() };
        let assets = [asset("PowerShell-7.5.0-win-x64.msi"), asset("PowerShell-7.5.0-win-arm64.msi")];
        assert_eq!(pick_msi(&assets, "ARM64").unwrap().name, "PowerShell-7.5.0-win-arm64.msi");
        assert_eq!(pick_msi(&assets, "x64").unwrap().name, "PowerShell-7.5.0-win-x64.msi");
        assert!(pick_msi(&assets, "x86").is_none());
    }
}
