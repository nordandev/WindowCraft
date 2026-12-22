// Made by Nordan
//! Extensions from the WindowCraftExtensions repository.
//!
//! The repository keeps an `index.json` with one entry per extension. The
//! file comes from the internet, so every entry is checked here and an entry
//! that breaks a rule is left out instead of failing the whole list. Fields
//! this version does not know are ignored.
//!
//! An extension is one exe from a release of that repository. Installing
//! downloads it, checks it against the SHA-256 in the list, and keeps it
//! with a copy of its list entry in `extensions\<id>` of WindowCraft's data
//! folder, which uninstalling WindowCraft removes. WindowCraft runs elevated
//! and starts these programs, so the folder is locked to Administrators and
//! SYSTEM, and an extension whose files anyone else could have changed does
//! not run.
//!
//! WindowCraft runs an extension as `<entry> --json --lang <tag> -- <file>...`
//! and reads one JSON object per line from its output: `progress` with
//! `step`, then `summary` on success or `error` on failure. An extension
//! with a `choices` list gets `--to <value>` before `--`. An extension
//! with a `link` field takes a web link instead of files and runs as
//! `<entry> --json --lang <tag> [--to <value>] --out <folder> -- <link>`.
//!
//! An extension may keep what it fetches or writes for itself in a `data`
//! folder next to its exe. An update keeps that folder; uninstalling the
//! extension deletes it with everything else.

use crate::download::{block_on, download, download_accepting, fetch_text, fetch_text_accepting};
use crate::error::{EngineError, Result};
use crate::jobs::CancelToken;
use serde::Deserialize;
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::time::Duration;

pub const REPOSITORY: &str = "https://github.com/nordandev/WindowCraftExtensions";
/// The REST API first: the raw and release hosts of github.com answered 504
/// for hours from some edges, while the API kept working.
const INDEX_API: &str = "https://api.github.com/repos/nordandev/WindowCraftExtensions/contents/index.json?ref=main";
const INDEX_RAW: &str = "https://raw.githubusercontent.com/nordandev/WindowCraftExtensions/main/index.json";
const RELEASES_API: &str = "https://api.github.com/repos/nordandev/WindowCraftExtensions/releases/tags/";
const RELEASE_DOWNLOADS: &str = "https://github.com/nordandev/WindowCraftExtensions/releases/download/";
/// The account before the rename. The list keeps these links while
/// WindowCraft 1.6.0, which accepts only them, is still in use; GitHub
/// forwards them to the new account.
const OLD_RELEASE_DOWNLOADS: &str = "https://github.com/windowcraftdev/WindowCraftExtensions/releases/download/";
/// The newest index format this version reads.
pub const SCHEMA: u32 = 1;
/// The error text `run` gives when the files of an extension are not locked.
pub const UNTRUSTED: &str = "extension-untrusted";
/// The build this computer needs.
pub const ARCH: &str = if cfg!(target_arch = "aarch64") { "arm64" } else { "x64" };
const LANGUAGES: [&str; 8] = ["en", "pl", "de", "fr", "es", "it", "pt-BR", "uk"];
const MANIFEST: &str = "extension.json";
const MAX_NAME: usize = 48;
const MAX_SUMMARY: usize = 280;
const MAX_AUTHOR: usize = 48;
const MAX_LICENSE: usize = 64;
const MAX_CHOICES: usize = 40;
const MAX_CHOICE_VALUE: usize = 16;
const MAX_CHOICE_LABEL: usize = 40;
const MAX_HOSTS: usize = 8;
const MAX_PLACEHOLDER: usize = 60;
/// Longest link passed to an extension.
const MAX_LINK: usize = 2048;
/// The folder of an installed extension that an update keeps.
const DATA: &str = "data";
/// A real index is a few kilobytes; anything far bigger is not one.
const MAX_INDEX_BYTES: usize = 1 << 20;
/// Longest text taken from an extension's output.
const MAX_OUTPUT_TEXT: usize = 500;
const RUN_TIMEOUT: Duration = Duration::from_secs(4 * 3600);
/// GitHub's release CDN sometimes answers 502 or 504 for a moment.
const ATTEMPTS: u32 = 4;
const FIRST_RETRY_WAIT: Duration = Duration::from_secs(2);
const OCTET: Option<&str> = Some("application/octet-stream");

pub type Texts = BTreeMap<String, String>;

/// The row of an installed extension: a button that opens a file picker
/// and runs the extension on the chosen files, or, with `link`, a field for
/// a web link and a folder to save into.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Ui {
    pub title: Texts,
    pub button: Texts,
    pub note: Option<Texts>,
    /// Title of the file picker. Empty with `link`.
    pub dialog: Texts,
    /// Name of the file type filter in the picker. Empty with `link`.
    pub files: Texts,
    /// `*.jpg;*.png` and so on. Empty with `link`.
    pub patterns: String,
    /// The extension takes a link instead of files.
    pub link: Option<Link>,
    /// A list next to the button, for an extension that does one of several
    /// things, such as a converter and its target format.
    pub choices: Option<Choices>,
}

/// The list next to the button. The chosen value goes to the extension as
/// `--to <value>`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Choices {
    pub label: Texts,
    /// At least one; the first is chosen until the user picks another.
    pub options: Vec<ChoiceOption>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ChoiceOption {
    pub value: String,
    pub label: Texts,
    /// Files the picker shows for this option, else the `patterns` of the
    /// whole extension.
    pub patterns: Option<String>,
}

/// The link field of an extension that works on a web page.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Link {
    /// Shown in the empty field.
    pub placeholder: Texts,
    /// Sites the extension accepts, such as `youtube.com`. A subdomain of
    /// one counts too.
    pub hosts: Vec<String>,
}

impl Link {
    /// `text` is an http or https link to one of the hosts, with a path or
    /// query after the host.
    pub fn accepts(&self, text: &str) -> bool {
        let text = text.trim();
        if text.is_empty() || text.len() > MAX_LINK || text.chars().any(|c| c.is_whitespace() || c.is_control()) {
            return false;
        }
        let Some(rest) = text.strip_prefix("https://").or_else(|| text.strip_prefix("http://")) else {
            return false;
        };
        let end = rest.find(['/', '?', '#']).unwrap_or(rest.len());
        let authority = &rest[..end];
        if authority.contains('@') {
            return false;
        }
        let host = authority.split(':').next().unwrap_or_default().to_ascii_lowercase();
        let known = self.hosts.iter().any(|allowed| {
            host == *allowed || host.strip_suffix(allowed.as_str()).is_some_and(|sub| sub.len() > 1 && sub.ends_with('.'))
        });
        known && rest.len() - end > 1
    }
}

impl Ui {
    pub fn choice(&self, value: &str) -> Option<&ChoiceOption> {
        self.choices.as_ref()?.options.iter().find(|option| option.value == value)
    }

    /// The patterns for the file picker with `value` chosen.
    pub fn patterns_for(&self, value: Option<&str>) -> &str {
        value.and_then(|value| self.choice(value)).and_then(|option| option.patterns.as_deref()).unwrap_or(&self.patterns)
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Download {
    pub url: String,
    pub sha256: String,
}

/// One extension from the list, already checked.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Listing {
    pub id: String,
    pub version: String,
    /// By language tag; always has "en".
    pub names: Texts,
    pub summaries: Texts,
    pub author: String,
    pub license: String,
    pub min_app: Option<String>,
    /// Always a github.com page.
    pub homepage: Option<String>,
    /// File name of the exe.
    pub entry: Option<String>,
    pub ui: Option<Ui>,
    /// By architecture, "x64" and "arm64".
    pub downloads: BTreeMap<String, Download>,
    /// The entry as it came, kept beside the installed exe.
    raw: String,
}

impl Listing {
    pub fn name(&self, tag: &str) -> &str {
        localized(&self.names, tag)
    }

    pub fn summary(&self, tag: &str) -> &str {
        localized(&self.summaries, tag)
    }

    /// The extension asks for a newer WindowCraft than `app_version`.
    pub fn needs_newer_app(&self, app_version: &str) -> bool {
        match (self.min_app.as_deref().and_then(parse_version), parse_version(app_version)) {
            (Some(needed), Some(current)) => needed > current,
            _ => false,
        }
    }

    /// The build for this computer, when the list has one.
    pub fn download_here(&self) -> Option<&Download> {
        self.entry.as_ref().and(self.downloads.get(ARCH))
    }

    pub fn is_newer_than(&self, other: &Listing) -> bool {
        parse_version(&self.version) > parse_version(&other.version)
    }
}

/// The text for `tag`, else the English one.
pub fn localized<'a>(texts: &'a Texts, tag: &str) -> &'a str {
    texts.get(tag).or_else(|| texts.get("en")).map_or("", String::as_str)
}

#[derive(Deserialize)]
struct RawIndex {
    schema: u32,
    #[serde(default)]
    extensions: Vec<serde_json::Value>,
}

#[derive(Deserialize)]
struct RawListing {
    id: String,
    version: String,
    name: Texts,
    summary: Texts,
    author: String,
    license: String,
    #[serde(default)]
    min_app: Option<String>,
    #[serde(default)]
    homepage: Option<String>,
    #[serde(default)]
    entry: Option<String>,
    #[serde(default)]
    ui: Option<RawUi>,
    #[serde(default)]
    downloads: Option<BTreeMap<String, RawDownload>>,
}

#[derive(Deserialize)]
struct RawUi {
    title: Texts,
    button: Texts,
    #[serde(default)]
    note: Option<Texts>,
    #[serde(default)]
    dialog: Option<Texts>,
    #[serde(default)]
    files: Option<Texts>,
    #[serde(default)]
    patterns: Option<String>,
    #[serde(default)]
    choices: Option<RawChoices>,
    #[serde(default)]
    link: Option<RawLink>,
}

#[derive(Deserialize)]
struct RawLink {
    placeholder: Texts,
    hosts: Vec<String>,
}

#[derive(Deserialize)]
struct RawChoices {
    label: Texts,
    options: Vec<RawChoiceOption>,
}

#[derive(Deserialize)]
struct RawChoiceOption {
    value: String,
    label: Texts,
    #[serde(default)]
    patterns: Option<String>,
}

#[derive(Deserialize)]
struct RawDownload {
    url: String,
    sha256: String,
}

/// Downloads the list and returns the valid entries, sorted by id.
/// `EngineError::Unsupported` means the list needs a newer WindowCraft.
pub fn fetch_index() -> Result<Vec<Listing>> {
    let text = block_on(async {
        match fetch_text_accepting(INDEX_API, Some("application/vnd.github.raw+json")).await {
            Ok(text) => Ok(text),
            Err(_) => fetch_text(INDEX_RAW).await,
        }
    })??;
    parse_index(&text)
}

pub fn parse_index(text: &str) -> Result<Vec<Listing>> {
    if text.len() > MAX_INDEX_BYTES {
        return Err(EngineError::Invalid("the extension list is too large".to_owned()));
    }
    let raw: RawIndex = serde_json::from_str(text.trim_start_matches('\u{feff}'))
        .map_err(|error| EngineError::Invalid(format!("extension list: {error}")))?;
    if raw.schema > SCHEMA {
        return Err(EngineError::Unsupported(format!("extension list schema {}", raw.schema)));
    }
    let mut listings: Vec<Listing> = Vec::new();
    for value in raw.extensions {
        let Some(listing) = listing_from(value) else {
            continue;
        };
        if !listings.iter().any(|known| known.id == listing.id) {
            listings.push(listing);
        }
    }
    listings.sort_by(|a, b| a.id.cmp(&b.id));
    Ok(listings)
}

fn listing_from(value: serde_json::Value) -> Option<Listing> {
    let raw_text = value.to_string();
    let raw: RawListing = serde_json::from_value(value).ok()?;
    check(raw, raw_text)
}

fn valid_id(id: &str) -> bool {
    (1..=48).contains(&id.len())
        && id.bytes().all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
        && !id.starts_with('-')
}

/// A plain file name ending in `.exe`, so it cannot point anywhere else.
fn valid_entry(entry: &str) -> bool {
    (5..=64).contains(&entry.len())
        && entry.ends_with(".exe")
        && !entry.starts_with('.')
        && entry.bytes().all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'_' | b'-'))
        && !entry.contains("..")
}

fn valid_patterns(patterns: &str) -> bool {
    patterns.len() <= 1000
        && patterns.split(';').all(|pattern| {
            pattern.strip_prefix("*.").is_some_and(|extension| {
                (1..=10).contains(&extension.len())
                    && extension.bytes().all(|b| b.is_ascii_lowercase() || b.is_ascii_digit())
            })
        })
}

fn check(raw: RawListing, raw_text: String) -> Option<Listing> {
    if !valid_id(&raw.id) || parse_version(&raw.version).is_none() {
        return None;
    }
    let min_app = match raw.min_app {
        Some(version) if parse_version(&version).is_none() => return None,
        other => other,
    };
    let homepage = match raw.homepage {
        Some(url) if !url.starts_with("https://github.com/") || url.chars().any(char::is_whitespace) => return None,
        other => other,
    };
    if raw.entry.as_deref().is_some_and(|entry| !valid_entry(entry)) {
        return None;
    }
    if (raw.ui.is_some() || raw.downloads.is_some()) && raw.entry.is_none() {
        return None;
    }
    let ui = match raw.ui {
        None => None,
        Some(ui) => {
            let choices = match ui.choices {
                Some(raw) => Some(choices(raw)?),
                None => None,
            };
            // A link row has no file picker, so nothing of one may be there,
            // and a file row needs all of it.
            let (dialog, files, patterns, link) = match (ui.link, ui.dialog, ui.files, ui.patterns) {
                (Some(raw), None, None, None) => {
                    if choices.as_ref().is_some_and(|choices| choices.options.iter().any(|option| option.patterns.is_some())) {
                        return None;
                    }
                    (Texts::new(), Texts::new(), String::new(), Some(link(raw)?))
                }
                (None, Some(dialog), Some(files), Some(patterns)) if valid_patterns(&patterns) => {
                    (texts(dialog, 80)?, texts(files, 60)?, patterns, None)
                }
                _ => return None,
            };
            Some(Ui {
                title: texts(ui.title, 80)?,
                button: texts(ui.button, 32)?,
                note: match ui.note {
                    Some(note) => Some(texts(note, 280)?),
                    None => None,
                },
                dialog,
                files,
                patterns,
                link,
                choices,
            })
        }
    };
    let mut downloads = BTreeMap::new();
    for (arch, download) in raw.downloads.unwrap_or_default() {
        // The release workflow names every file this way, so any other URL
        // is not one of its builds.
        let file = format!("{id}-v{version}/{id}-{arch}.exe", id = raw.id, version = raw.version);
        let url_ok = [RELEASE_DOWNLOADS, OLD_RELEASE_DOWNLOADS]
            .iter()
            .any(|prefix| download.url.strip_prefix(prefix) == Some(file.as_str()));
        let hash_ok = download.sha256.len() == 64
            && download.sha256.bytes().all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b));
        if !matches!(arch.as_str(), "x64" | "arm64") || !url_ok || !hash_ok {
            return None;
        }
        downloads.insert(arch, Download { url: download.url, sha256: download.sha256 });
    }
    Some(Listing {
        id: raw.id,
        version: raw.version,
        names: texts(raw.name, MAX_NAME)?,
        summaries: texts(raw.summary, MAX_SUMMARY)?,
        author: text(&raw.author, MAX_AUTHOR)?,
        license: text(&raw.license, MAX_LICENSE)?,
        min_app,
        homepage,
        entry: raw.entry,
        ui,
        downloads,
        raw: raw_text,
    })
}

/// A value goes on the extension's command line, so it is a short word that
/// cannot look like an option.
fn valid_choice_value(value: &str) -> bool {
    (1..=MAX_CHOICE_VALUE).contains(&value.len())
        && value.bytes().all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
        && !value.starts_with('-')
}

fn choices(raw: RawChoices) -> Option<Choices> {
    if !(1..=MAX_CHOICES).contains(&raw.options.len()) {
        return None;
    }
    let mut options: Vec<ChoiceOption> = Vec::with_capacity(raw.options.len());
    for option in raw.options {
        let unique = !options.iter().any(|known| known.value == option.value);
        if !valid_choice_value(&option.value) || !unique || option.patterns.as_deref().is_some_and(|patterns| !valid_patterns(patterns)) {
            return None;
        }
        options.push(ChoiceOption { value: option.value, label: texts(option.label, MAX_CHOICE_LABEL)?, patterns: option.patterns });
    }
    Some(Choices { label: texts(raw.label, MAX_CHOICE_LABEL)?, options })
}

/// A plain lowercase domain name with at least one dot.
fn valid_host(host: &str) -> bool {
    (4..=253).contains(&host.len())
        && host.bytes().all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'.' || b == b'-')
        && host.contains('.')
        && host.split('.').all(|label| !label.is_empty() && !label.starts_with('-') && !label.ends_with('-'))
}

fn link(raw: RawLink) -> Option<Link> {
    if !(1..=MAX_HOSTS).contains(&raw.hosts.len()) || !raw.hosts.iter().all(|host| valid_host(host)) {
        return None;
    }
    let mut hosts = raw.hosts;
    hosts.sort();
    hosts.dedup();
    Some(Link { placeholder: texts(raw.placeholder, MAX_PLACEHOLDER)?, hosts })
}

/// Language map with only known tags, each text valid, and "en" present.
fn texts(raw: Texts, max: usize) -> Option<Texts> {
    let mut checked = BTreeMap::new();
    for (tag, value) in raw {
        if !LANGUAGES.contains(&tag.as_str()) {
            return None;
        }
        checked.insert(tag, text(&value, max)?);
    }
    checked.contains_key("en").then_some(checked)
}

/// Trimmed text of 1 to `max` characters with no control characters.
fn text(value: &str, max: usize) -> Option<String> {
    let trimmed = value.trim();
    let count = trimmed.chars().count();
    ((1..=max).contains(&count) && !trimmed.chars().any(char::is_control)).then(|| trimmed.to_owned())
}

/// "1.5.0" as numbers; anything else is not a version.
fn parse_version(version: &str) -> Option<(u32, u32, u32)> {
    let mut parts = version.split('.');
    let mut next = || parts.next().filter(|part| !part.is_empty() && part.bytes().all(|b| b.is_ascii_digit()))?.parse().ok();
    let parsed = (next()?, next()?, next()?);
    parts.next().is_none().then_some(parsed)
}

// Installed extensions

/// An installed extension and its exe.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Installed {
    pub listing: Listing,
    pub exe: PathBuf,
}

pub fn extensions_dir() -> PathBuf {
    crate::win::local_app_dir().join("extensions")
}

/// Installed extensions, sorted by id. A folder without a valid entry or
/// without its exe is skipped.
pub fn installed() -> Vec<Installed> {
    installed_in(&extensions_dir())
}

fn installed_in(root: &Path) -> Vec<Installed> {
    let _lock = UPDATE_LOCK.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
    if !crate::cleaner::plain_root(root) {
        return Vec::new();
    }
    if let Ok(entries) = std::fs::read_dir(root) {
        for entry in entries.flatten() {
            if let Some(id) = entry.file_name().to_str().and_then(|name| name.strip_suffix(".previous"))
                && valid_id(id)
            {
                let _ = recover_install(root, id);
            }
        }
    }
    let Ok(entries) = std::fs::read_dir(root) else {
        return Vec::new();
    };
    let mut found: Vec<Installed> = entries
        .filter_map(std::result::Result::ok)
        .filter(|entry| entry.file_type().is_ok_and(|kind| kind.is_dir()))
        .filter_map(|entry| {
            let folder = entry.file_name().to_str()?.to_owned();
            if !valid_id(&folder) || is_link(&entry.path()) || is_link(&entry.path().join(DATA))
                || present(&root.join(format!("{folder}.previous")).join(DATA)).unwrap_or(true)
            {
                return None;
            }
            let text = std::fs::read_to_string(entry.path().join(MANIFEST)).ok()?;
            let listing = listing_from(serde_json::from_str(&text).ok()?)?;
            let exe = entry.path().join(listing.entry.as_deref()?);
            (listing.id == folder && exe.is_file() && !is_link(&exe)).then_some(Installed { listing, exe })
        })
        .collect();
    found.sort_by(|a, b| a.listing.id.cmp(&b.listing.id));
    found
}

/// Where an installation stands, for the progress line.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Stage {
    /// Bytes received and the total, when known.
    Fetching(u64, Option<u64>),
    /// GitHub failed; this attempt starts after a short wait.
    Retrying(u32),
}

/// Downloads the build for this computer, checks its SHA-256 and puts it in
/// place. An installed older version is replaced only once the new one is
/// complete.
pub fn install(listing: &Listing, cancel: &CancelToken, mut progress: impl FnMut(Stage)) -> Result<()> {
    install_in(&extensions_dir(), listing, cancel, |download, file| {
        with_retries(cancel, &mut progress, FIRST_RETRY_WAIT, |progress| fetch(download, file, cancel, progress))
    })
}

fn install_in(
    root: &Path,
    listing: &Listing,
    cancel: &CancelToken,
    fetch: impl FnOnce(&Download, &Path) -> Result<()>,
) -> Result<()> {
    let (Some(entry), Some(download)) = (listing.entry.as_deref(), listing.download_here()) else {
        return Err(EngineError::Unsupported(format!("{} has no {ARCH} build", listing.id)));
    };
    if !valid_id(&listing.id) || !valid_entry(entry) {
        return Err(EngineError::Invalid(listing.id.clone()));
    }
    let _install = INSTALL_LOCK.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
    {
        let _swap = UPDATE_LOCK.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        lock_dir(root)?;
        recover_install(root, &listing.id)?;
    }
    let staging = root.join(format!("{}.download", listing.id));
    discard_build(&staging)?;
    let result = (|| {
        std::fs::create_dir_all(&staging).map_err(io_error(&staging))?;
        fetch(download, &staging.join(entry))?;
        let manifest = staging.join(MANIFEST);
        std::fs::write(&manifest, &listing.raw).map_err(io_error(&manifest))?;
        let _swap = UPDATE_LOCK.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        cancel.check()?;
        swap_build(root, &listing.id, &staging)
    })();
    if result.is_err() {
        let _ = discard_build(&staging);
    }
    result
}

// Listing waits for a directory swap, never for a network request.
static INSTALL_LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());
static UPDATE_LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());

fn present(path: &Path) -> Result<bool> {
    match std::fs::symlink_metadata(path) {
        Ok(_) => Ok(true),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(false),
        Err(error) => Err(io_error(path)(error)),
    }
}

fn discard_build(path: &Path) -> Result<()> {
    if is_link(path) || present(&path.join(DATA))? {
        return Err(EngineError::Invalid(format!("Kept extension data at {}", path.display())));
    }
    remove_dir(path)
}

fn recover_install(root: &Path, id: &str) -> Result<()> {
    let target = root.join(id);
    let previous = root.join(format!("{id}.previous"));
    if !present(&previous)? {
        return Ok(());
    }
    if is_link(root) || is_link(&previous) || is_link(&target) || is_link(&previous.join(DATA)) {
        return Err(EngineError::Invalid(format!("Redirected extension folder for {id}")));
    }
    if !present(&target)? {
        return std::fs::rename(&previous, &target).map_err(io_error(&target));
    }
    let data = previous.join(DATA);
    if present(&data)? {
        let destination = target.join(DATA);
        if present(&destination)? {
            return Err(EngineError::Invalid(format!("Both versions of {id} contain data. Both were kept.")));
        }
        std::fs::rename(&data, &destination).map_err(io_error(&destination))?;
    }
    discard_build(&previous)
}

fn swap_build(root: &Path, id: &str, staging: &Path) -> Result<()> {
    let target = root.join(id);
    let previous = root.join(format!("{id}.previous"));
    if !crate::cleaner::plain_root(root) || is_link(&target) || is_link(&target.join(DATA))
        || is_link(staging) || present(&staging.join(DATA))? || present(&previous)?
    {
        return Err(EngineError::Invalid(format!("Unsafe extension folder for {id}")));
    }
    if present(&target)? {
        std::fs::rename(&target, &previous).map_err(io_error(&target))?;
    }
    if let Err(error) = std::fs::rename(staging, &target) {
        recover_install(root, id)?;
        return Err(io_error(&target)(error));
    }
    if let Err(error) = recover_install(root, id) {
        if present(&previous.join(DATA))? && !present(&target.join(DATA))? {
            std::fs::rename(&target, staging).map_err(io_error(&target))?;
            std::fs::rename(&previous, &target).map_err(io_error(&previous))?;
        }
        return Err(error);
    }
    Ok(())
}

pub fn uninstall(id: &str) -> Result<()> {
    uninstall_in(&extensions_dir(), id)
}

fn uninstall_in(root: &Path, id: &str) -> Result<()> {
    if !valid_id(id) {
        return Err(EngineError::Invalid(format!("extension id {id}")));
    }
    let _install = INSTALL_LOCK.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
    let _swap = UPDATE_LOCK.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
    if present(root)? && !crate::cleaner::plain_root(root) {
        return Err(EngineError::Invalid("Redirected extensions folder".into()));
    }
    recover_install(root, id)?;
    remove_dir(&root.join(id))
}

/// Deletes a folder; one that is not there is fine. `remove_dir_all` does
/// not follow links or junctions.
fn remove_dir(path: &Path) -> Result<()> {
    match std::fs::remove_dir_all(path) {
        Err(error) if error.kind() != std::io::ErrorKind::NotFound => Err(EngineError::io(path.display().to_string(), error)),
        _ => Ok(()),
    }
}

fn io_error(path: &Path) -> impl FnOnce(std::io::Error) -> EngineError + '_ {
    move |error| EngineError::io(path.display().to_string(), error)
}

/// A symbolic link or a junction.
fn is_link(path: &Path) -> bool {
    use std::os::windows::fs::MetadataExt;
    std::fs::symlink_metadata(path).is_ok_and(|meta| meta.file_attributes() & 0x400 != 0)
}

/// Locks the extensions folder to Administrators and SYSTEM. A link in place
/// of the folder is removed first, so the lock cannot land somewhere else.
/// Extensions found in a folder that was not locked could have been changed,
/// so they are deleted.
fn lock_dir(root: &Path) -> Result<()> {
    if let Some(parent) = root.parent()
        && let Some(base) = parent.ancestors().find(|p| p.exists())
        && !crate::cleaner::plain_root(base)
    {
        return Err(EngineError::Invalid("Redirected extensions folder".into()));
    }
    if is_link(root) {
        std::fs::remove_dir(root).or_else(|_| std::fs::remove_file(root)).map_err(io_error(root))?;
    }
    std::fs::create_dir_all(root).map_err(io_error(root))?;
    if !crate::sysinfo::is_elevated() {
        return Ok(());
    }
    let sddl = crate::security::owner_and_dacl_sddl(root)?;
    if crate::security::admin_only(&sddl, true) {
        return Ok(());
    }
    if let Ok(entries) = std::fs::read_dir(root) {
        for entry in entries.filter_map(std::result::Result::ok) {
            discard_build(&entry.path())?;
        }
    }
    crate::security::apply_owner_and_dacl(root, crate::security::ADMIN_ONLY_SDDL)
}

/// The folder, the extension's folder and its exe can be changed only by
/// administrators. Without elevation a changed exe gains nothing, so there
/// the check is skipped.
fn trusted(installed: &Installed) -> bool {
    if !crate::sysinfo::is_elevated() {
        return true;
    }
    let locked = |path: &Path, protected: bool| {
        !is_link(path)
            && crate::security::owner_and_dacl_sddl(path).is_ok_and(|sddl| crate::security::admin_only(&sddl, protected))
    };
    let folder = installed.exe.parent();
    let root = folder.and_then(Path::parent);
    root.is_some_and(|root| locked(root, true))
        && folder.is_some_and(|folder| locked(folder, false))
        && locked(&installed.exe, false)
}

/// Server errors and dropped connections are worth another try; a 404 or a
/// checksum mismatch is not.
fn transient(error: &EngineError) -> bool {
    matches!(error, EngineError::Network(detail) if !detail.contains("client error"))
}

/// Waits in short steps so Cancel still answers at once.
fn pause(wait: Duration, cancel: &CancelToken) -> Result<()> {
    let until = std::time::Instant::now() + wait;
    while std::time::Instant::now() < until {
        cancel.check()?;
        std::thread::sleep(Duration::from_millis(100));
    }
    cancel.check()
}

fn with_retries<T>(
    cancel: &CancelToken,
    progress: &mut impl FnMut(Stage),
    wait: Duration,
    mut attempt: impl FnMut(&mut dyn FnMut(Stage)) -> Result<T>,
) -> Result<T> {
    let mut wait = wait;
    let mut number = 1;
    loop {
        match attempt(progress) {
            Err(error) if number < ATTEMPTS && transient(&error) => {
                number += 1;
                progress(Stage::Retrying(number));
                pause(wait, cancel)?;
                wait *= 3;
            }
            other => return other,
        }
    }
}

/// Through the API first, then the release link. Both check the SHA-256
/// from the list.
fn fetch(download: &Download, file: &Path, cancel: &CancelToken, progress: &mut dyn FnMut(Stage)) -> Result<()> {
    match fetch_through_api(download, file, cancel, progress) {
        Ok(()) => Ok(()),
        Err(EngineError::Cancelled) => Err(EngineError::Cancelled),
        Err(error @ EngineError::Checksum { .. }) => Err(error),
        Err(_) => block_on(download_file(download, file, cancel, progress))?,
    }
}

async fn download_file(download_info: &Download, file: &Path, cancel: &CancelToken, progress: &mut dyn FnMut(Stage)) -> Result<()> {
    download(&download_info.url, file, Some(&download_info.sha256), cancel, |received, total| {
        progress(Stage::Fetching(received, total));
    })
    .await
}

fn fetch_through_api(download: &Download, file: &Path, cancel: &CancelToken, progress: &mut dyn FnMut(Stage)) -> Result<()> {
    let (tag, asset) = download
        .url
        .strip_prefix(RELEASE_DOWNLOADS)
        .or_else(|| download.url.strip_prefix(OLD_RELEASE_DOWNLOADS))
        .and_then(|rest| rest.split_once('/'))
        .ok_or_else(|| EngineError::Invalid(download.url.clone()))?;
    let release = block_on(fetch_text_accepting(&format!("{RELEASES_API}{tag}"), Some("application/vnd.github+json")))??;
    let api_url = asset_url(&release, asset).ok_or_else(|| EngineError::NotFound(asset.to_owned()))?;
    block_on(download_accepting(&api_url, OCTET, file, Some(&download.sha256), cancel, |received, total| {
        progress(Stage::Fetching(received, total));
    }))?
}

/// The API address of a release asset, from the release as the REST API
/// lists it.
fn asset_url(release_json: &str, name: &str) -> Option<String> {
    let release: serde_json::Value = serde_json::from_str(release_json).ok()?;
    let asset = release
        .get("assets")?
        .as_array()?
        .iter()
        .find(|asset| asset.get("name").and_then(serde_json::Value::as_str) == Some(name))?;
    let url = asset.get("url")?.as_str()?;
    url.starts_with("https://api.github.com/").then(|| url.to_owned())
}

// Running

/// What one line of an extension's output says.
#[derive(Debug, Clone, PartialEq)]
enum Line {
    Progress(f32, String),
    Summary(String),
    Error(String),
    Other,
}

fn parse_line(line: &str) -> Line {
    let Ok(serde_json::Value::Object(object)) = serde_json::from_str::<serde_json::Value>(line.trim()) else {
        return Line::Other;
    };
    let text_of = |key: &str| object.get(key).and_then(serde_json::Value::as_str).map(clean_output);
    if let Some(summary) = text_of("summary") {
        return Line::Summary(summary);
    }
    if let Some(error) = text_of("error") {
        return Line::Error(error);
    }
    match object.get("progress").and_then(serde_json::Value::as_f64) {
        Some(share) if share.is_finite() => Line::Progress(share.clamp(0.0, 1.0) as f32, text_of("step").unwrap_or_default()),
        _ => Line::Other,
    }
}

/// Text from an extension, shown in the app: no control characters, and
/// short.
fn clean_output(text: &str) -> String {
    text.chars().filter(|c| !c.is_control()).take(MAX_OUTPUT_TEXT).collect::<String>().trim().to_owned()
}

/// What an extension works on.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Target<'a> {
    Files(&'a [PathBuf]),
    /// A link and the folder to save into.
    Link(&'a str, &'a Path),
}

/// The arguments before the files or the link. A choice the extension's
/// list does not have is left out.
fn leading_args<'a>(installed: &Installed, lang: &'a str, choice: Option<&'a str>, folder: Option<&'a str>) -> Vec<&'a str> {
    let mut args = vec!["--json", "--lang", lang];
    if let Some(value) = choice.filter(|value| installed.listing.ui.as_ref().is_some_and(|ui| ui.choice(value).is_some())) {
        args.extend(["--to", value]);
    }
    if let Some(folder) = folder {
        args.extend(["--out", folder]);
    }
    args.push("--");
    args
}

/// Runs an installed extension on `target` and returns its summary.
/// `choice` is the value picked in the extension's list. A sentence from
/// the extension comes back as `EngineError::Message`.
pub fn run(
    installed: &Installed,
    lang: &str,
    choice: Option<&str>,
    target: Target<'_>,
    cancel: &CancelToken,
    mut progress: impl FnMut(f32, String),
) -> Result<String> {
    if !trusted(installed) {
        return Err(EngineError::Invalid(UNTRUSTED.to_owned()));
    }
    let (inputs, folder) = inputs(installed, target)?;
    let mut args = leading_args(installed, lang, choice, folder.as_deref());
    args.extend(inputs.iter().map(String::as_str));
    let (mut summary, mut error, mut last) = (None, None, String::new());
    let output = crate::process::run(&installed.exe, &args, cancel, RUN_TIMEOUT, |line| match parse_line(line) {
        Line::Progress(share, step) => progress(share, step),
        Line::Summary(text) => summary = Some(text),
        Line::Error(text) => error = Some(text),
        Line::Other => {
            if !line.trim().is_empty() {
                last = clean_output(line);
            }
        }
    })?;
    match (output.code, summary, error) {
        (0, Some(summary), _) => Ok(summary),
        (_, _, Some(error)) => Err(EngineError::Message(error)),
        (code, _, None) => Err(EngineError::Process { program: installed.listing.id.clone(), code, detail: last }),
    }
}

/// The values after `--`, and the folder for `--out`. A link goes only to
/// an extension with a link field that accepts it, and files only to one
/// without.
fn inputs(installed: &Installed, target: Target<'_>) -> Result<(Vec<String>, Option<String>)> {
    let link = installed.listing.ui.as_ref().and_then(|ui| ui.link.as_ref());
    match (target, link) {
        (Target::Files(files), None) => Ok((files.iter().map(|file| file.display().to_string()).collect(), None)),
        (Target::Link(text, folder), Some(link)) if link.accepts(text) => {
            Ok((vec![text.trim().to_owned()], Some(folder.display().to_string())))
        }
        _ => Err(EngineError::Invalid(format!("input for {}", installed.listing.id))),
    }
}

/// WindowCraft 1.2 to 1.4 kept yt-dlp, ffmpeg and Deno for its built-in
/// extensions in these folders. 1.5 has none of those extensions, so the
/// folders are deleted. `remove_dir_all` does not follow links or junctions.
/// It fails without elevation, because 1.4 locked the folder to
/// Administrators; the next elevated start tries again.
pub fn remove_legacy_tools() {
    let base = crate::win::local_app_dir();
    for name in ["tools", "youtube-staging"] {
        let _ = std::fs::remove_dir_all(base.join(name));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const HASH: &str = "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855";

    fn entry(id: &str) -> serde_json::Value {
        serde_json::json!({
            "id": id,
            "version": "1.0.0",
            "name": { "en": "Hello", "pl": "Cześć" },
            "summary": { "en": "Says hello." },
            "author": "Nordan",
            "license": "MIT",
            "min_app": "1.5.0",
            "homepage": "https://github.com/nordandev/WindowCraftExtensions/tree/main/extensions/hello",
            "entry": "hello.exe",
            "ui": {
                "title": { "en": "Say hello" },
                "button": { "en": "Choose files" },
                "note": { "en": "Any file." },
                "dialog": { "en": "Choose files" },
                "files": { "en": "Files" },
                "patterns": "*.txt;*.md"
            },
            "downloads": {
                "x64": { "url": format!("{RELEASE_DOWNLOADS}{id}-v1.0.0/{id}-x64.exe"), "sha256": HASH },
                "arm64": { "url": format!("{RELEASE_DOWNLOADS}{id}-v1.0.0/{id}-arm64.exe"), "sha256": HASH }
            },
            "later": "a field from a newer list"
        })
    }

    fn index(entries: Vec<serde_json::Value>) -> String {
        serde_json::json!({ "schema": 1, "extensions": entries }).to_string()
    }

    fn hello() -> Listing {
        parse_index(&index(vec![entry("hello")])).unwrap().remove(0)
    }

    #[test]
    fn reads_a_valid_entry_and_ignores_unknown_fields() {
        let hello = hello();
        assert_eq!((hello.id.as_str(), hello.version.as_str(), hello.author.as_str()), ("hello", "1.0.0", "Nordan"));
        assert_eq!(hello.name("pl"), "Cześć");
        assert_eq!(hello.name("de"), "Hello");
        assert_eq!(hello.summary("pl"), "Says hello.");
        let ui = hello.ui.as_ref().unwrap();
        assert_eq!((localized(&ui.button, "pl"), ui.patterns.as_str()), ("Choose files", "*.txt;*.md"));
        assert_eq!(hello.download_here().unwrap().sha256, HASH);
    }

    #[test]
    fn an_empty_list_is_valid() {
        assert!(parse_index(r#"{"schema": 1, "extensions": []}"#).unwrap().is_empty());
        assert!(parse_index("\u{feff}{\"schema\": 1}").unwrap().is_empty());
    }

    #[test]
    fn a_newer_schema_asks_for_a_newer_app() {
        let result = parse_index(r#"{"schema": 2, "extensions": []}"#);
        assert!(matches!(result, Err(EngineError::Unsupported(_))));
    }

    #[test]
    fn links_from_before_the_account_rename_still_count() {
        let mut old = entry("old-links");
        old["downloads"] = serde_json::json!({
            "x64": { "url": format!("{OLD_RELEASE_DOWNLOADS}old-links-v1.0.0/old-links-x64.exe"), "sha256": HASH }
        });
        let text = serde_json::json!({ "schema": 1, "extensions": [old] }).to_string();
        let listings = parse_index(&text).unwrap();
        assert_eq!(listings.len(), 1);
        assert!(listings[0].downloads["x64"].url.starts_with(OLD_RELEASE_DOWNLOADS));
    }

    #[test]
    fn broken_json_is_an_error() {
        assert!(matches!(parse_index("<html>"), Err(EngineError::Invalid(_))));
    }

    #[test]
    fn entries_that_break_a_rule_are_dropped_and_the_rest_stay() {
        let mut bad = Vec::new();
        let other_url = serde_json::json!({ "x64": { "url": "https://github.com/someone/else/releases/download/a/hello-x64.exe", "sha256": HASH } });
        for (key, value) in [
            ("id", serde_json::json!("Bad_Id")),
            ("id", serde_json::json!("-dash")),
            ("version", serde_json::json!("1.0")),
            ("min_app", serde_json::json!("soon")),
            ("homepage", serde_json::json!("https://example.com/")),
            ("homepage", serde_json::json!("http://github.com/x")),
            ("name", serde_json::json!({ "pl": "Bez angielskiego" })),
            ("name", serde_json::json!({ "en": "x".repeat(49) })),
            ("name", serde_json::json!({ "en": "Hello", "xx": "Unknown tag" })),
            ("summary", serde_json::json!({ "en": "Line\nbreak" })),
            ("summary", serde_json::json!({ "en": "   " })),
            ("author", serde_json::json!("")),
            ("entry", serde_json::json!("..\\evil.exe")),
            ("entry", serde_json::json!("sub/hello.exe")),
            ("entry", serde_json::json!("hello.bat")),
            ("entry", serde_json::Value::Null),
            ("downloads", other_url),
            ("downloads", serde_json::json!({ "x64": { "url": format!("{RELEASE_DOWNLOADS}broken-v1.0.0/broken-x64.exe"), "sha256": "AB" } })),
            ("downloads", serde_json::json!({ "x86": { "url": format!("{RELEASE_DOWNLOADS}broken-v1.0.0/broken-x86.exe"), "sha256": HASH } })),
            ("ui", serde_json::json!({ "title": { "en": "T" }, "button": { "en": "B" }, "dialog": { "en": "D" }, "files": { "en": "F" }, "patterns": "*.JPG" })),
            ("ui", serde_json::json!({ "title": { "en": "T" }, "button": { "en": "B" }, "dialog": { "en": "D" }, "files": { "en": "F" }, "patterns": "*.jpg;evil" })),
            ("ui", serde_json::json!({ "title": { "en": "T" }, "dialog": { "en": "D" }, "files": { "en": "F" }, "patterns": "*.jpg" })),
        ] {
            let mut broken = entry("broken");
            broken[key] = value;
            bad.push(broken);
        }
        bad.push(serde_json::json!({ "id": "partial" }));
        bad.push(serde_json::json!("not an object"));
        bad.push(entry("good"));
        let listings = parse_index(&index(bad)).unwrap();
        assert_eq!(listings.iter().map(|l| l.id.as_str()).collect::<Vec<_>>(), ["good"]);
    }

    #[test]
    fn an_entry_without_downloads_or_ui_is_listed() {
        let mut plain = entry("plain");
        let object = plain.as_object_mut().unwrap();
        object.remove("downloads");
        object.remove("ui");
        object.remove("entry");
        let listing = parse_index(&index(vec![plain])).unwrap().remove(0);
        assert!(listing.download_here().is_none() && listing.ui.is_none());
    }

    fn with_choices(options: serde_json::Value) -> serde_json::Value {
        let mut listing = entry("convert");
        listing["ui"]["choices"] = serde_json::json!({ "label": { "en": "Convert to", "pl": "Konwertuj na" }, "options": options });
        listing
    }

    fn converter() -> Listing {
        let options = serde_json::json!([
            { "value": "png", "label": { "en": "PNG image", "pl": "Obraz PNG" }, "patterns": "*.jpg;*.bmp" },
            { "value": "mp3", "label": { "en": "MP3 audio" } }
        ]);
        parse_index(&index(vec![with_choices(options)])).unwrap().remove(0)
    }

    #[test]
    fn reads_choices_and_their_patterns() {
        let listing = converter();
        let ui = listing.ui.as_ref().unwrap();
        let choices = ui.choices.as_ref().unwrap();
        assert_eq!(localized(&choices.label, "pl"), "Konwertuj na");
        assert_eq!(choices.options.iter().map(|option| option.value.as_str()).collect::<Vec<_>>(), ["png", "mp3"]);
        assert_eq!(localized(&choices.options[0].label, "pl"), "Obraz PNG");
        assert_eq!(ui.patterns_for(Some("png")), "*.jpg;*.bmp");
        assert_eq!(ui.patterns_for(Some("mp3")), "*.txt;*.md");
        assert_eq!(ui.patterns_for(Some("missing")), "*.txt;*.md");
        assert_eq!(ui.patterns_for(None), "*.txt;*.md");
        assert!(hello().ui.unwrap().choices.is_none());
    }

    #[test]
    fn choices_that_break_a_rule_drop_the_entry() {
        let option = |value: &str| serde_json::json!({ "value": value, "label": { "en": "Label" } });
        let too_many: Vec<_> = (0..41).map(|number| option(&format!("v{number}"))).collect();
        for options in [
            serde_json::json!([]),
            serde_json::Value::Array(too_many),
            serde_json::json!([option("png"), option("png")]),
            serde_json::json!([option("--evil")]),
            serde_json::json!([option("-x")]),
            serde_json::json!([option("PNG")]),
            serde_json::json!([option("a b")]),
            serde_json::json!([option(&"x".repeat(17))]),
            serde_json::json!([{ "value": "png", "label": { "pl": "Bez angielskiego" } }]),
            serde_json::json!([{ "value": "png", "label": { "en": "x".repeat(41) } }]),
            serde_json::json!([{ "value": "png", "label": { "en": "PNG" }, "patterns": "*.JPG" }]),
        ] {
            assert!(parse_index(&index(vec![with_choices(options.clone())])).unwrap().is_empty(), "{options}");
        }
        let mut no_label = with_choices(serde_json::json!([option("png")]));
        no_label["ui"]["choices"].as_object_mut().unwrap().remove("label");
        assert!(parse_index(&index(vec![no_label])).unwrap().is_empty());
        let forty: Vec<_> = (0..40).map(|number| option(&format!("v{number}"))).collect();
        assert_eq!(parse_index(&index(vec![with_choices(serde_json::Value::Array(forty))])).unwrap().len(), 1);
    }

    #[test]
    fn only_a_listed_choice_reaches_the_command_line() {
        let installed = Installed { listing: converter(), exe: PathBuf::from("convert.exe") };
        assert_eq!(leading_args(&installed, "pl", Some("mp3"), None), ["--json", "--lang", "pl", "--to", "mp3", "--"]);
        assert_eq!(leading_args(&installed, "pl", Some("--help"), None), ["--json", "--lang", "pl", "--"]);
        assert_eq!(leading_args(&installed, "en", None, None), ["--json", "--lang", "en", "--"]);
        let plain = Installed { listing: hello(), exe: PathBuf::from("hello.exe") };
        assert_eq!(leading_args(&plain, "en", Some("mp3"), None), ["--json", "--lang", "en", "--"]);
    }

    fn with_link(link: serde_json::Value) -> serde_json::Value {
        let mut listing = entry("youtube-downloader");
        let ui = listing["ui"].as_object_mut().unwrap();
        for key in ["dialog", "files", "patterns"] {
            ui.remove(key);
        }
        ui.insert("link".to_owned(), link);
        ui.insert(
            "choices".to_owned(),
            serde_json::json!({ "label": { "en": "Save as" }, "options": [
                { "value": "mp4", "label": { "en": "MP4 video" } },
                { "value": "mp3", "label": { "en": "MP3 sound" } }
            ] }),
        );
        listing
    }

    fn downloader() -> Listing {
        let link = serde_json::json!({ "placeholder": { "en": "Paste a YouTube link", "pl": "Wklej link do YouTube" }, "hosts": ["youtu.be", "youtube.com"] });
        parse_index(&index(vec![with_link(link)])).unwrap().remove(0)
    }

    #[test]
    fn a_link_row_reads_its_hosts_and_has_no_file_picker() {
        let ui = downloader().ui.unwrap();
        let link = ui.link.as_ref().unwrap();
        assert_eq!(localized(&link.placeholder, "pl"), "Wklej link do YouTube");
        assert_eq!(link.hosts, ["youtu.be", "youtube.com"]);
        assert!(ui.patterns.is_empty() && ui.dialog.is_empty() && ui.files.is_empty());
        assert!(hello().ui.unwrap().link.is_none());
    }

    #[test]
    fn a_link_row_that_breaks_a_rule_drops_the_entry() {
        let placeholder = serde_json::json!({ "en": "Paste a link" });
        for hosts in [
            serde_json::json!([]),
            serde_json::json!(["YouTube.com"]),
            serde_json::json!(["localhost"]),
            serde_json::json!(["youtube.com/watch"]),
            serde_json::json!([".youtube.com"]),
            serde_json::json!(["-a.com"]),
            serde_json::json!(["a.com", "b.com", "c.com", "d.com", "e.com", "f.com", "g.com", "h.com", "i.com"]),
        ] {
            let listing = with_link(serde_json::json!({ "placeholder": placeholder, "hosts": hosts }));
            assert!(parse_index(&index(vec![listing])).unwrap().is_empty(), "{hosts}");
        }
        let mut no_placeholder = with_link(serde_json::json!({ "hosts": ["youtube.com"] }));
        assert!(parse_index(&index(vec![no_placeholder.clone()])).unwrap().is_empty());
        no_placeholder["ui"]["link"]["placeholder"] = placeholder;
        assert_eq!(parse_index(&index(vec![no_placeholder.clone()])).unwrap().len(), 1);
        // A link row with file picker fields, or a choice with patterns, is
        // neither kind of row.
        let mut both = no_placeholder.clone();
        both["ui"]["patterns"] = serde_json::json!("*.txt");
        assert!(parse_index(&index(vec![both])).unwrap().is_empty());
        let mut patterned = no_placeholder.clone();
        patterned["ui"]["choices"]["options"][0]["patterns"] = serde_json::json!("*.mp4");
        assert!(parse_index(&index(vec![patterned])).unwrap().is_empty());
        let mut half = entry("hello");
        half["ui"].as_object_mut().unwrap().remove("files");
        assert!(parse_index(&index(vec![half])).unwrap().is_empty());
    }

    #[test]
    fn only_links_to_the_listed_hosts_are_accepted() {
        let ui = downloader().ui.unwrap();
        let link = ui.link.as_ref().unwrap();
        for good in [
            "https://www.youtube.com/watch?v=jNQXAC9IVRw",
            "https://youtu.be/jNQXAC9IVRw",
            "http://m.youtube.com/watch?v=a",
            "  https://music.youtube.com/watch?v=a  ",
            "https://WWW.YOUTUBE.COM:443/shorts/a",
            "https://youtube.com/?v=a",
        ] {
            assert!(link.accepts(good), "{good}");
        }
        for bad in [
            "",
            "youtube.com/watch?v=a",
            "https://youtube.com",
            "https://youtube.com/",
            "https://notyoutube.com/watch?v=a",
            "https://youtube.com.evil.example/watch?v=a",
            "https://evil.example/youtube.com/watch",
            "https://user@youtube.com/watch?v=a",
            "https://.youtube.com/watch?v=a",
            "https://youtu.be/a b",
            "--exec calc",
            "file:///C:/Windows/win.ini",
            "ftp://youtube.com/watch",
        ] {
            assert!(!link.accepts(bad), "{bad}");
        }
        assert!(!link.accepts(&format!("https://youtu.be/{}", "a".repeat(MAX_LINK))));
    }

    #[test]
    fn a_link_goes_after_the_folder_and_only_to_a_link_extension() {
        let installed = Installed { listing: downloader(), exe: PathBuf::from("youtube-downloader.exe") };
        let folder = Path::new(r"C:UsersaDownloads");
        let (values, out) = inputs(&installed, Target::Link(" https://youtu.be/a ", folder)).unwrap();
        assert_eq!((values, out.as_deref()), (vec!["https://youtu.be/a".to_owned()], Some(r"C:UsersaDownloads")));
        assert_eq!(
            leading_args(&installed, "pl", Some("mp3"), Some(r"C:UsersaDownloads")),
            ["--json", "--lang", "pl", "--to", "mp3", "--out", r"C:UsersaDownloads", "--"]
        );
        assert!(inputs(&installed, Target::Link("https://example.com/a", folder)).is_err());
        assert!(inputs(&installed, Target::Files(&[PathBuf::from("a.mp4")])).is_err());
        let plain = Installed { listing: hello(), exe: PathBuf::from("hello.exe") };
        assert!(inputs(&plain, Target::Link("https://youtu.be/a", folder)).is_err());
        assert_eq!(inputs(&plain, Target::Files(&[PathBuf::from("a.txt")])).unwrap(), (vec!["a.txt".to_owned()], None));
    }

    #[test]
    fn a_failed_swap_and_a_restart_preserve_extension_data() {
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path();
        let target = root.join("hello");
        let previous = root.join("hello.previous");
        std::fs::create_dir_all(target.join(DATA)).unwrap();
        let data = target.join(DATA).join("user.txt");
        std::fs::write(&data, b"saved").unwrap();
        assert!(swap_build(root, "hello", &root.join("missing")).is_err());
        assert_eq!(std::fs::read(&data).unwrap(), b"saved");
        std::fs::rename(&target, &previous).unwrap();
        std::fs::create_dir(&target).unwrap();
        installed_in(root);
        assert_eq!(std::fs::read(&data).unwrap(), b"saved");
        assert!(!previous.exists());
        assert!(discard_build(&target).is_err());
    }

    #[test]
    fn a_conflicting_data_folder_blocks_activation_and_preserves_both_copies() {
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path().join("extensions");
        install_in(&root, &hello(), &CancelToken::new(), |_, path| {
            std::fs::write(path, b"exe").map_err(io_error(path))
        }).unwrap();
        for name in ["hello", "hello.previous"] {
            let folder = root.join(name).join(DATA);
            std::fs::create_dir_all(&folder).unwrap();
            std::fs::write(folder.join("prefs"), name).unwrap();
        }
        assert!(recover_install(&root, "hello").is_err());
        assert!(installed_in(&root).is_empty());
        assert!(uninstall_in(&root, "hello").is_err());
        for name in ["hello", "hello.previous"] {
            assert_eq!(std::fs::read_to_string(root.join(name).join(DATA).join("prefs")).unwrap(), name);
        }
    }

    #[test]
    fn an_update_keeps_the_data_folder_and_uninstall_removes_it() {
        let temp = tempfile::tempdir().unwrap();
        let root = temp.path().join("extensions");
        let listing = hello();
        install_in(&root, &listing, &CancelToken::new(), |_, file| std::fs::write(file, b"old").map_err(io_error(file))).unwrap();
        let data = root.join("hello").join(DATA);
        std::fs::create_dir_all(data.join("tools")).unwrap();
        std::fs::write(data.join("tools").join("yt-dlp.exe"), b"tool").unwrap();
        std::fs::write(root.join("hello").join("left.txt"), b"x").unwrap();
        let mut newer = hello();
        newer.version = "2.0.0".to_owned();
        install_in(&root, &newer, &CancelToken::new(), |_, file| std::fs::write(file, b"new").map_err(io_error(file))).unwrap();
        assert_eq!(std::fs::read(data.join("tools").join("yt-dlp.exe")).unwrap(), b"tool");
        assert_eq!(std::fs::read(root.join("hello").join("hello.exe")).unwrap(), b"new");
        assert!(!root.join("hello").join("left.txt").exists());
        uninstall_in(&root, "hello").unwrap();
        assert!(!root.join("hello").exists());
    }

    #[test]
    fn duplicates_keep_the_first_and_the_list_is_sorted() {
        let mut second = entry("alpha");
        second["name"] = serde_json::json!({ "en": "Second" });
        let listings = parse_index(&index(vec![entry("zeta"), entry("alpha"), second])).unwrap();
        assert_eq!(listings.iter().map(|l| (l.id.as_str(), l.name("en"))).collect::<Vec<_>>(), [("alpha", "Hello"), ("zeta", "Hello")]);
    }

    #[test]
    fn texts_are_trimmed() {
        let mut padded = entry("hello");
        padded["author"] = serde_json::json!("  Nordan  ");
        assert_eq!(parse_index(&index(vec![padded])).unwrap()[0].author, "Nordan");
    }

    #[test]
    fn min_app_and_versions_are_compared_as_numbers() {
        let mut listing = hello();
        assert!(!listing.needs_newer_app("1.5.0"));
        assert!(listing.needs_newer_app("1.4.1"));
        listing.min_app = Some("1.10.0".to_owned());
        assert!(listing.needs_newer_app("1.9.9"));
        assert!(!listing.needs_newer_app("1.10.0"));
        listing.min_app = None;
        assert!(!listing.needs_newer_app("0.1.0"));
        let mut newer = hello();
        newer.version = "1.10.0".to_owned();
        assert!(newer.is_newer_than(&listing) && !listing.is_newer_than(&newer));
    }

    #[test]
    fn versions_parse_strictly() {
        assert_eq!(parse_version("1.5.0"), Some((1, 5, 0)));
        for bad in ["1.5", "1.5.0.1", "1..0", "v1.5.0", "1.5.0-rc1", ""] {
            assert_eq!(parse_version(bad), None, "{bad}");
        }
    }

    #[test]
    fn install_keeps_the_entry_beside_the_exe_and_uninstall_removes_both() {
        let temp = tempfile::tempdir().unwrap();
        let root = temp.path().join("extensions");
        let listing = hello();
        install_in(&root, &listing, &CancelToken::new(), |download, file| {
            assert_eq!(download.sha256, HASH);
            std::fs::write(file, b"MZ").map_err(io_error(file))
        })
        .unwrap();
        let found = installed_in(&root);
        assert_eq!(found.len(), 1);
        assert_eq!(found[0].listing, listing);
        assert_eq!(found[0].exe, root.join("hello").join("hello.exe"));
        assert!(!root.join("hello.download").exists());

        uninstall_in(&root, "hello").unwrap();
        assert!(installed_in(&root).is_empty());
        uninstall_in(&root, "hello").unwrap();
        assert!(uninstall_in(&root, "..").is_err());
    }

    #[test]
    fn a_failed_download_keeps_the_installed_version() {
        let temp = tempfile::tempdir().unwrap();
        let root = temp.path().join("extensions");
        let listing = hello();
        install_in(&root, &listing, &CancelToken::new(), |_, file| std::fs::write(file, b"old").map_err(io_error(file))).unwrap();
        let mut newer = hello();
        newer.version = "2.0.0".to_owned();
        let result = install_in(&root, &newer, &CancelToken::new(), |_, _| Err(EngineError::Network("down".to_owned())));
        assert!(result.is_err());
        let found = installed_in(&root);
        assert_eq!(found[0].listing.version, "1.0.0");
        assert_eq!(std::fs::read(&found[0].exe).unwrap(), b"old");
        assert!(!root.join("hello.download").exists());
    }

    #[test]
    fn a_listing_without_a_build_for_this_computer_cannot_be_installed() {
        let mut listing = hello();
        listing.downloads.remove(ARCH);
        let temp = tempfile::tempdir().unwrap();
        let result = install_in(temp.path(), &listing, &CancelToken::new(), |_, _| Ok(()));
        assert!(matches!(result, Err(EngineError::Unsupported(_))));
    }

    #[test]
    fn installed_skips_folders_that_do_not_match_their_entry() {
        let temp = tempfile::tempdir().unwrap();
        let root = temp.path();
        let write = |folder: &str, manifest: &str, exe: bool| {
            let dir = root.join(folder);
            std::fs::create_dir_all(&dir).unwrap();
            std::fs::write(dir.join(MANIFEST), manifest).unwrap();
            if exe {
                std::fs::write(dir.join("hello.exe"), b"MZ").unwrap();
            }
        };
        let good = entry("hello").to_string();
        write("hello", &good, true);
        write("renamed", &good, true);
        write("noexe", &entry("noexe").to_string(), false);
        write("broken", "{", true);
        assert_eq!(installed_in(root).iter().map(|i| i.listing.id.as_str()).collect::<Vec<_>>(), ["hello"]);
    }

    #[test]
    fn output_lines_are_read_and_cleaned() {
        assert_eq!(parse_line(r#"{"progress": 0.5, "step": "1 / 2: a.jpg"}"#), Line::Progress(0.5, "1 / 2: a.jpg".to_owned()));
        assert_eq!(parse_line(r#"{"progress": 7}"#), Line::Progress(1.0, String::new()));
        assert_eq!(parse_line(r#"{"summary": "Done\u0007 "}"#), Line::Summary("Done".to_owned()));
        assert_eq!(parse_line(r#"{"error": "No"}"#), Line::Error("No".to_owned()));
        assert_eq!(parse_line("plain text"), Line::Other);
        assert_eq!(parse_line(r#"{"progress": "x"}"#), Line::Other);
        let long = format!(r#"{{"summary": "{}"}}"#, "a".repeat(2000));
        assert!(matches!(parse_line(&long), Line::Summary(text) if text.len() == MAX_OUTPUT_TEXT));
    }

    #[test]
    fn asset_urls_come_only_from_the_api() {
        let release = r#"{"assets": [
            {"name": "hello-x64.exe", "url": "https://api.github.com/repos/nordandev/WindowCraftExtensions/releases/assets/1"},
            {"name": "evil-x64.exe", "url": "https://example.com/evil"}
        ]}"#;
        assert_eq!(asset_url(release, "hello-x64.exe").as_deref(), Some("https://api.github.com/repos/nordandev/WindowCraftExtensions/releases/assets/1"));
        assert_eq!(asset_url(release, "evil-x64.exe"), None);
        assert_eq!(asset_url(release, "missing.exe"), None);
    }

    /// Installs a locally built extension exe and runs it on a test JPEG:
    /// `WINDOWCRAFT_EXTENSION_EXE=<path to metadata-stripper.exe>
    /// cargo test -p windowcraft-engine live_extension_run -- --ignored --nocapture`.
    #[test]
    #[ignore = "needs a built metadata-stripper.exe"]
    fn live_extension_run() {
        let built = PathBuf::from(std::env::var_os("WINDOWCRAFT_EXTENSION_EXE").expect("WINDOWCRAFT_EXTENSION_EXE"));
        let temp = tempfile::tempdir().unwrap();
        let root = temp.path().join("extensions");
        let mut listing = entry("metadata-stripper");
        listing["entry"] = serde_json::json!("metadata-stripper.exe");
        let listing = listing_from(listing).unwrap();
        install_in(&root, &listing, &CancelToken::new(), |_, file| std::fs::copy(&built, file).map(|_| ()).map_err(io_error(file))).unwrap();
        let installed = installed_in(&root).remove(0);

        let photo = temp.path().join("photo.jpg");
        std::fs::write(&photo, [0xFF, 0xD8, 0xFF, 0xE1, 0x00, 0x0A, b'E', b'x', b'i', b'f', 0, 0, 1, 2, 0xFF, 0xD9]).unwrap();
        let mut steps = Vec::new();
        let summary = run(&installed, "pl", None, Target::Files(std::slice::from_ref(&photo)), &CancelToken::new(), |share, step| steps.push((share, step))).unwrap();
        println!("steps {steps:?}\nsummary {summary}");
        assert_eq!(steps, [(0.0, "1 / 1: photo.jpg".to_owned())]);
        assert!(summary.contains("photo-clean.jpg"), "{summary}");
        assert!(temp.path().join("photo-clean.jpg").is_file());

        let error = run(&installed, "en", None, Target::Files(&[temp.path().join("clip.flv")]), &CancelToken::new(), |_, _| {}).unwrap_err();
        println!("error {error}");
        assert!(matches!(error, EngineError::Message(_)), "{error:?}");
    }

    /// Installs a locally built file converter and runs it with a value from
    /// its list: `WINDOWCRAFT_CONVERTER_EXE=<path to file-converter.exe>
    /// cargo test -p windowcraft-engine live_converter_run -- --ignored --nocapture`.
    #[test]
    #[ignore = "needs a built file-converter.exe"]
    fn live_converter_run() {
        let built = PathBuf::from(std::env::var_os("WINDOWCRAFT_CONVERTER_EXE").expect("WINDOWCRAFT_CONVERTER_EXE"));
        let temp = tempfile::tempdir().unwrap();
        let root = temp.path().join("extensions");
        let mut listing = entry("file-converter");
        listing["entry"] = serde_json::json!("file-converter.exe");
        listing["ui"]["choices"] = serde_json::json!({
            "label": { "en": "Convert to" },
            "options": [{ "value": "yaml", "label": { "en": "YAML" } }, { "value": "toml", "label": { "en": "TOML" } }]
        });
        let listing = listing_from(listing).unwrap();
        install_in(&root, &listing, &CancelToken::new(), |_, file| std::fs::copy(&built, file).map(|_| ()).map_err(io_error(file))).unwrap();
        let installed = installed_in(&root).remove(0);

        let data = temp.path().join("data.json");
        std::fs::write(&data, r#"{"name": "WindowCraft", "list": [1, 2]}"#).unwrap();
        let summary = run(&installed, "pl", Some("toml"), Target::Files(std::slice::from_ref(&data)), &CancelToken::new(), |_, _| {}).unwrap();
        println!("summary {summary}");
        assert!(summary.contains("data.toml"), "{summary}");
        assert!(std::fs::read_to_string(temp.path().join("data.toml")).unwrap().contains("name = \"WindowCraft\""));

        // Without a value the converter has nothing to do and says so.
        let error = run(&installed, "en", None, Target::Files(std::slice::from_ref(&data)), &CancelToken::new(), |_, _| {}).unwrap_err();
        println!("error {error}");
        assert!(matches!(error, EngineError::Message(_)), "{error:?}");
    }

    /// Installs every listed extension from GitHub into a temporary folder, the
    /// way the app does, and runs the metadata stripper on a small JPEG.
    #[test]
    #[ignore = "needs the internet"]
    fn live_install_from_github() {
        let temp = tempfile::tempdir().unwrap();
        let root = temp.path().join("extensions");
        let cancel = CancelToken::new();
        for listing in fetch_index().unwrap() {
            let mut stages = 0;
            install_in(&root, &listing, &cancel, |download, file| {
                with_retries(&cancel, &mut |_| stages += 1, FIRST_RETRY_WAIT, |progress| fetch(download, file, &cancel, progress))
            })
            .unwrap();
            println!("{} {} installed, {stages} progress reports", listing.id, listing.version);
        }
        let stripper = installed_in(&root).into_iter().find(|installed| installed.listing.id == "metadata-stripper").unwrap();
        let photo = temp.path().join("photo.jpg");
        std::fs::write(&photo, [0xFF, 0xD8, 0xFF, 0xE1, 0x00, 0x0A, b'E', b'x', b'i', b'f', 0, 0, 1, 2, 0xFF, 0xD9]).unwrap();
        let summary = run(&stripper, "pl", None, Target::Files(std::slice::from_ref(&photo)), &cancel, |_, _| {}).unwrap();
        println!("{summary}");
        assert!(temp.path().join("photo-clean.jpg").is_file());

        if crate::sysinfo::is_elevated() {
            let root_sddl = crate::security::owner_and_dacl_sddl(&root).unwrap();
            println!("extensions folder: {root_sddl}");
            assert!(crate::security::admin_only(&root_sddl, true));
            // Users may now change the exe, so it must not run any more.
            let grant = std::process::Command::new(crate::win::system32("icacls.exe"))
                .arg(&stripper.exe)
                .args(["/grant", "*S-1-5-32-545:(M)"])
                .output()
                .unwrap();
            assert!(grant.status.success());
            let refused = run(&stripper, "en", None, Target::Files(std::slice::from_ref(&photo)), &cancel, |_, _| {});
            println!("after icacls: {refused:?}");
            assert!(matches!(refused, Err(EngineError::Invalid(kind)) if kind == UNTRUSTED));
            println!("elevated: folder locked, changed exe refused");
        }
    }

    #[test]
    #[ignore = "needs the internet"]
    fn live_index_downloads_and_parses() {
        fetch_index().unwrap();
    }
}
