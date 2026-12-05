// Made by Nordan
//! Official Windows 11 ISO download flow against Microsoft's software download API.

use crate::error::{IsoError, Result};
use serde::Deserialize;
use std::collections::hash_map::DefaultHasher;
use std::hash::{Hash, Hasher};
use std::path::Path;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};
use windowcraft_engine::EngineError;
use windowcraft_engine::download::{block_on, download, http_client};
use windowcraft_engine::dynlib::DynLib;
use windowcraft_engine::jobs::JobContext;
use windowcraft_engine::win::from_wide;
use windows::Win32::Security::Cryptography::{BCRYPT_USE_SYSTEM_PREFERRED_RNG, BCryptGenRandom};

const PROFILE_ID: &str = "606624d44113";
const TAGS_ORG_ID: &str = "y6jn8c31";
const TAGS_URL: &str = "https://vlscppe.microsoft.com/tags";
const SKU_API_URL: &str =
    "https://www.microsoft.com/software-download-connector/api/getskuinformationbyproductedition";
const LINKS_API_URL: &str =
    "https://www.microsoft.com/software-download-connector/api/GetProductDownloadLinksBySku";

const X64_PAGE_URL: &str = "https://www.microsoft.com/en-us/software-download/windows11";
const ARM64_PAGE_URL: &str = "https://www.microsoft.com/en-us/software-download/windows11arm64";

const BLOCKED_ERROR_MESSAGE: &str =
    "Microsoft refused the download request for this network (code 715-123130). Paste a direct ISO link instead.";

/// All 38 Windows 11 ISO languages mapped from Windows UI language tags to Microsoft's English names.
/// Base tags appear before regional variants so primary-subtag fallback picks the default variant.
const LANGUAGES: &[(&str, &str)] = &[
    ("ar-SA", "Arabic"),
    ("bg-BG", "Bulgarian"),
    ("cs-CZ", "Czech"),
    ("da-DK", "Danish"),
    ("de-DE", "German"),
    ("el-GR", "Greek"),
    ("en-US", "English"),
    ("en-GB", "English International"),
    ("es-ES", "Spanish"),
    ("es-MX", "Spanish (Mexico)"),
    ("et-EE", "Estonian"),
    ("fi-FI", "Finnish"),
    ("fr-FR", "French"),
    ("fr-CA", "French Canadian"),
    ("he-IL", "Hebrew"),
    ("hr-HR", "Croatian"),
    ("hu-HU", "Hungarian"),
    ("it-IT", "Italian"),
    ("ja-JP", "Japanese"),
    ("ko-KR", "Korean"),
    ("lt-LT", "Lithuanian"),
    ("lv-LV", "Latvian"),
    ("nb-NO", "Norwegian"),
    ("nl-NL", "Dutch"),
    ("pl-PL", "Polish"),
    ("pt-PT", "Portuguese"),
    ("pt-BR", "Brazilian Portuguese"),
    ("ro-RO", "Romanian"),
    ("ru-RU", "Russian"),
    ("sk-SK", "Slovak"),
    ("sl-SI", "Slovenian"),
    ("sr-Latn-RS", "Serbian Latin"),
    ("sv-SE", "Swedish"),
    ("th-TH", "Thai"),
    ("tr-TR", "Turkish"),
    ("uk-UA", "Ukrainian"),
    ("zh-CN", "Chinese Simplified"),
    ("zh-TW", "Chinese Traditional"),
];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Arch {
    X64,
    Arm64,
}

impl Arch {
    fn page_url(self) -> &'static str {
        match self {
            Self::X64 => X64_PAGE_URL,
            Self::Arm64 => ARM64_PAGE_URL,
        }
    }

    fn fallback_file_name(self) -> &'static str {
        match self {
            Self::X64 => "Windows11_x64.iso",
            Self::Arm64 => "Windows11_ARM64.iso",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Language {
    pub sku_id: String,
    pub name: String,
    pub localized: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Release {
    pub product_edition_id: String,
    pub session_id: String,
    pub languages: Vec<Language>,
    pub hashes: Vec<(String, String)>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DownloadLink {
    pub url: String,
    pub file_name: String,
    pub expires: Option<String>,
    pub sha256: Option<String>,
}

#[derive(Debug, Default, Deserialize)]
#[serde(rename_all = "PascalCase")]
struct ApiError {
    #[serde(default)]
    key: String,
    #[serde(default)]
    value: String,
    #[serde(default, rename = "Type")]
    kind: Option<i64>,
}

#[derive(Debug, Default, Deserialize)]
#[serde(rename_all = "PascalCase")]
struct ValidationContainer {
    #[serde(default)]
    errors: Vec<ApiError>,
}

#[derive(Debug, Default, Deserialize)]
#[serde(rename_all = "PascalCase")]
struct SkuEntry {
    #[serde(default)]
    id: String,
    #[serde(default)]
    language: String,
    #[serde(default)]
    localized_language: String,
    #[serde(default)]
    #[allow(dead_code)]
    friendly_file_names: Vec<String>,
}

#[derive(Debug, Default, Deserialize)]
#[serde(rename_all = "PascalCase")]
struct SkuResponse {
    #[serde(default)]
    skus: Vec<SkuEntry>,
    #[serde(default)]
    errors: Vec<ApiError>,
    #[serde(default)]
    validation_container: Option<ValidationContainer>,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(untagged)]
enum DownloadType {
    Code(i64),
    Label(String),
}

#[derive(Debug, Default, Deserialize)]
#[serde(rename_all = "PascalCase")]
struct DownloadOption {
    #[serde(default)]
    uri: String,
    #[serde(default)]
    download_type: Option<DownloadType>,
    #[serde(default)]
    #[allow(dead_code)]
    language: String,
    #[serde(default)]
    name: String,
}

#[derive(Debug, Default, Deserialize)]
#[serde(rename_all = "PascalCase")]
struct DownloadLinksResponse {
    #[serde(default)]
    product_download_options: Vec<DownloadOption>,
    #[serde(default)]
    download_expiration_datetime: Option<String>,
    #[serde(default)]
    errors: Vec<ApiError>,
    #[serde(default)]
    validation_container: Option<ValidationContainer>,
}

/// Fetches the current Windows 11 edition id, hash table and available languages from Microsoft.
pub fn fetch_release(arch: Arch) -> Result<Release> {
    block_on(fetch_release_async(arch)).map_err(IsoError::Engine)?
}

async fn fetch_release_async(arch: Arch) -> Result<Release> {
    let client = http_client()?;

    let page_html = client
        .get(arch.page_url())
        .send()
        .await
        .and_then(reqwest::Response::error_for_status)
        .map_err(|e| IsoError::Engine(EngineError::Network(e.to_string())))?
        .text()
        .await
        .map_err(|e| IsoError::Engine(EngineError::Network(e.to_string())))?;

    let product_edition_id = parse_edition_id(&page_html)?;
    let hashes = parse_sha256_table(&page_html);

    let session_id = new_session_id();
    let tags_url = format!("{TAGS_URL}?org_id={TAGS_ORG_ID}&session_id={session_id}");
    let _ = client
        .get(&tags_url)
        .send()
        .await
        .and_then(reqwest::Response::error_for_status)
        .map_err(|e| IsoError::Engine(EngineError::Network(e.to_string())))?
        .bytes()
        .await
        .map_err(|e| IsoError::Engine(EngineError::Network(e.to_string())))?;

    let sku_url = format!(
        "{SKU_API_URL}?profile={PROFILE_ID}&ProductEditionId={product_edition_id}\
         &SKU=undefined&friendlyFileName=undefined&Locale=en-US&sessionID={session_id}"
    );
    let response = client
        .get(&sku_url)
        .send()
        .await
        .map_err(|e| IsoError::Engine(EngineError::Network(e.to_string())))?;
    let status = response.status();
    let body = response.text().await.map_err(|e| IsoError::Engine(EngineError::Network(e.to_string())))?;

    let languages = match parse_skus(&body) {
        Ok(languages) if status.is_success() => languages,
        Err(err) => return Err(err),
        Ok(_) => return Err(IsoError::Engine(EngineError::Network(format!("HTTP {status} from SKU endpoint")))),
    };

    Ok(Release { product_edition_id, session_id, languages, hashes })
}

/// Picks the language that matches a Windows UI language tag ("pl-PL" -> "Polish"), falling back to "English" and then
/// "English International".
pub fn match_language<'a>(release: &'a Release, ui_tag: &str) -> Option<&'a Language> {
    if let Some(target_name) = map_ui_tag_to_name(ui_tag)
        && let Some(found) = find_language_by_name(&release.languages, target_name)
    {
        return Some(found);
    }
    find_language_by_name(&release.languages, "English")
        .or_else(|| find_language_by_name(&release.languages, "English International"))
}

/// Requests a temporary direct ISO download link for the chosen language and architecture.
pub fn fetch_link(release: &Release, language: &Language, arch: Arch) -> Result<DownloadLink> {
    block_on(fetch_link_async(release, language, arch)).map_err(IsoError::Engine)?
}

async fn fetch_link_async(release: &Release, language: &Language, arch: Arch) -> Result<DownloadLink> {
    let client = http_client()?;
    let url = format!(
        "{LINKS_API_URL}?profile={PROFILE_ID}&ProductEditionId=undefined&SKU={}\
         &friendlyFileName=undefined&Locale=en-US&sessionID={}",
        language.sku_id, release.session_id
    );
    let response = client
        .get(&url)
        .header(reqwest::header::REFERER, arch.page_url())
        .send()
        .await
        .map_err(|e| IsoError::Engine(EngineError::Network(e.to_string())))?;
    let status = response.status();
    let body = response.text().await.map_err(|e| IsoError::Engine(EngineError::Network(e.to_string())))?;

    match parse_download_link(&body, language, arch, &release.hashes) {
        Ok(link) if status.is_success() => Ok(link),
        Err(err) => Err(err),
        Ok(_) => Err(IsoError::Engine(EngineError::Network(format!("HTTP {status} from download links endpoint")))),
    }
}

/// Downloads an official Windows 11 ISO and checks its SHA-256 hash when present.
pub fn download_official(link: &DownloadLink, destination: &Path, context: &JobContext) -> Result<()> {
    block_on(download(&link.url, destination, link.sha256.as_deref(), &context.cancel, |received, total| {
        if let Some(total) = total
            && total > 0
        {
            context.progress(received as f32 / total as f32, format!("{} / {} MB", received >> 20, total >> 20));
        }
    }))
    .map_err(IsoError::Engine)?
    .map_err(IsoError::Engine)
}

/// Returns the current user's preferred Windows UI language tag, such as "pl-PL" or "en-US".
pub fn ui_language_tag() -> String {
    if let Some(tag) = preferred_ui_language_tag() {
        return tag;
    }
    if let Some(tag) = default_ui_language_tag() {
        return tag;
    }
    "en-US".to_owned()
}

fn preferred_ui_language_tag() -> Option<String> {
    const MUI_LANGUAGE_NAME: u32 = 0x8;
    type GetUserPreferredUILanguages = unsafe extern "system" fn(u32, *mut u32, *mut u16, *mut u32) -> i32;

    let kernel = DynLib::load("kernel32.dll").ok()?;
    // SAFETY: Signature matches GetUserPreferredUILanguages in winnls.h.
    let get_preferred = unsafe { kernel.symbol::<GetUserPreferredUILanguages>(c"GetUserPreferredUILanguages") }.ok()?;

    let mut count = 0u32;
    let mut len = 0u32;
    // SAFETY: Passing a null buffer queries the required UTF-16 length.
    let ok = unsafe { get_preferred(MUI_LANGUAGE_NAME, &mut count, std::ptr::null_mut(), &mut len) };
    if ok == 0 || len == 0 {
        return None;
    }

    let mut buffer = vec![0u16; len as usize];
    // SAFETY: `buffer` has at least `len` UTF-16 elements and `count`/`len` are valid out pointers.
    let ok = unsafe { get_preferred(MUI_LANGUAGE_NAME, &mut count, buffer.as_mut_ptr(), &mut len) };
    if ok == 0 {
        return None;
    }
    let tag = from_wide(&buffer);
    if tag.is_empty() { None } else { Some(tag) }
}

fn default_ui_language_tag() -> Option<String> {
    const LOCALE_NAME_MAX_LENGTH: usize = 85;
    type GetUserDefaultUILanguage = unsafe extern "system" fn() -> u16;
    type LcidToLocaleName = unsafe extern "system" fn(u32, *mut u16, i32, u32) -> i32;

    let kernel = DynLib::load("kernel32.dll").ok()?;
    // SAFETY: Signatures match GetUserDefaultUILanguage and LCIDToLocaleName in winnls.h.
    let (get_default, lcid_to_name) = unsafe {
        (
            kernel.symbol::<GetUserDefaultUILanguage>(c"GetUserDefaultUILanguage").ok()?,
            kernel.symbol::<LcidToLocaleName>(c"LCIDToLocaleName").ok()?,
        )
    };

    // SAFETY: Takes no arguments and returns the current user's LANGID.
    let lang_id = unsafe { get_default() };
    let mut buffer = [0u16; LOCALE_NAME_MAX_LENGTH];
    // SAFETY: `buffer` has `LOCALE_NAME_MAX_LENGTH` UTF-16 elements.
    let written = unsafe { lcid_to_name(u32::from(lang_id), buffer.as_mut_ptr(), buffer.len() as i32, 0) };
    if written <= 1 {
        return None;
    }
    let tag = from_wide(&buffer);
    if tag.is_empty() { None } else { Some(tag) }
}

fn new_session_id() -> String {
    let mut bytes = [0u8; 16];
    // SAFETY: `bytes` is a valid mutable slice and `BCRYPT_USE_SYSTEM_PREFERRED_RNG` needs no algorithm handle.
    let status = unsafe { BCryptGenRandom(None, &mut bytes, BCRYPT_USE_SYSTEM_PREFERRED_RNG) };
    if status.is_err() {
        bytes = fallback_random_bytes();
    }
    format_uuid_v4(bytes)
}

fn fallback_random_bytes() -> [u8; 16] {
    static COUNTER: AtomicU64 = AtomicU64::new(1);
    let seq = COUNTER.fetch_add(1, Ordering::Relaxed);
    let nanos = SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_nanos());
    let pid = std::process::id();

    let mut first = DefaultHasher::new();
    (nanos, pid, seq, 0xA5A5_5A5A_u32).hash(&mut first);
    let hi = first.finish().to_le_bytes();

    let mut second = DefaultHasher::new();
    (seq, nanos.rotate_left(17), pid, hi).hash(&mut second);
    let lo = second.finish().to_le_bytes();

    let mut out = [0u8; 16];
    out[..8].copy_from_slice(&hi);
    out[8..].copy_from_slice(&lo);
    out
}

fn format_uuid_v4(mut bytes: [u8; 16]) -> String {
    bytes[6] = (bytes[6] & 0x0f) | 0x40;
    bytes[8] = (bytes[8] & 0x3f) | 0x80;
    format!(
        "{:02x}{:02x}{:02x}{:02x}-{:02x}{:02x}-{:02x}{:02x}-{:02x}{:02x}-{:02x}{:02x}{:02x}{:02x}{:02x}{:02x}",
        bytes[0],
        bytes[1],
        bytes[2],
        bytes[3],
        bytes[4],
        bytes[5],
        bytes[6],
        bytes[7],
        bytes[8],
        bytes[9],
        bytes[10],
        bytes[11],
        bytes[12],
        bytes[13],
        bytes[14],
        bytes[15],
    )
}

/// Extracts the numeric product edition id from the `<select id="product-edition">` element.
fn parse_edition_id(html: &str) -> Result<String> {
    let lower = html.to_ascii_lowercase();
    let scope = find_edition_select_range(&lower).map_or(html, |(start, end)| &html[start..end]);
    let scope_lower = &scope.to_ascii_lowercase();

    let mut cursor = 0;
    while let Some(rel) = scope_lower[cursor..].find("<option") {
        let tag_start = cursor + rel;
        let Some(tag_end_rel) = scope_lower[tag_start..].find('>') else {
            break;
        };
        let tag_end = tag_start + tag_end_rel;
        if let Some(value) = extract_attr(&scope[tag_start..tag_end], &scope_lower[tag_start..tag_end], "value") {
            let trimmed = value.trim();
            if !trimmed.is_empty() && trimmed.bytes().all(|b| b.is_ascii_digit()) {
                return Ok(trimmed.to_owned());
            }
        }
        cursor = tag_end + 1;
    }

    Err(IsoError::Invalid("Windows 11 product edition id was not found on the Microsoft download page".to_owned()))
}

fn find_edition_select_range(lower: &str) -> Option<(usize, usize)> {
    let mut cursor = 0;
    let mut first_select = None;
    while let Some(rel) = lower[cursor..].find("<select") {
        let start = cursor + rel;
        let end_rel = lower[start..].find("</select>")?;
        let end = start + end_rel + "</select>".len();
        if first_select.is_none() {
            first_select = Some((start, end));
        }
        let open_end = lower[start..end].find('>').map_or(end, |i| start + i);
        let open_tag = &lower[start..open_end];
        if open_tag.contains("id=\"product-edition\"") || open_tag.contains("id='product-edition'") {
            return Some((start, end));
        }
        cursor = end;
    }
    first_select
}

fn extract_attr<'a>(tag: &'a str, tag_lower: &str, name: &str) -> Option<&'a str> {
    let mut cursor = 0;
    while let Some(rel) = tag_lower[cursor..].find(name) {
        let pos = cursor + rel;
        let after = pos + name.len();
        let before_ok = pos > 0 && tag_lower.as_bytes()[pos - 1].is_ascii_whitespace();
        if before_ok {
            let rest = &tag[after..];
            let trimmed = rest.trim_start();
            if let Some(after_eq) = trimmed.strip_prefix('=') {
                let value_part = after_eq.trim_start();
                if let Some(quote) = value_part.bytes().next().filter(|&b| b == b'"' || b == b'\'') {
                    let inner = &value_part[1..];
                    if let Some(close) = inner.find(quote as char) {
                        return Some(&inner[..close]);
                    }
                }
            }
        }
        cursor = after;
    }
    None
}

/// Extracts `(label, lowercase_sha256)` rows from the verification table on the Microsoft download page.
fn parse_sha256_table(html: &str) -> Vec<(String, String)> {
    let lower = html.to_ascii_lowercase();
    let mut hashes = Vec::new();
    let mut cursor = 0;

    while let Some(tr_rel) = lower[cursor..].find("<tr") {
        let tr_start = cursor + tr_rel;
        let Some(tr_end_rel) = lower[tr_start..].find("</tr>") else {
            break;
        };
        let tr_end = tr_start + tr_end_rel;
        let row = &html[tr_start..tr_end];
        let row_lower = &lower[tr_start..tr_end];

        if let Some((label, hash)) = parse_hash_row(row, row_lower) {
            hashes.push((label, hash));
        }
        cursor = tr_end + "</tr>".len();
    }

    hashes
}

fn parse_hash_row(row: &str, row_lower: &str) -> Option<(String, String)> {
    let (first, next) = next_td(row, row_lower, 0)?;
    let (second, _) = next_td(row, row_lower, next)?;

    let hash = strip_tags_and_normalize(second);
    if hash.len() != 64 || !hash.bytes().all(|b| b.is_ascii_hexdigit()) {
        return None;
    }
    let label = strip_tags_and_normalize(first);
    if label.is_empty() {
        return None;
    }
    Some((label, hash.to_ascii_lowercase()))
}

fn next_td<'a>(row: &'a str, row_lower: &str, from: usize) -> Option<(&'a str, usize)> {
    let mut cursor = from;
    while let Some(rel) = row_lower[cursor..].find("<td") {
        let start = cursor + rel;
        let after_td = row_lower.as_bytes().get(start + 3).copied();
        if matches!(after_td, Some(b'>') | Some(b' ') | Some(b'\t') | Some(b'\r') | Some(b'\n')) {
            let content_start = start + row_lower[start..].find('>')? + 1;
            let content_end = content_start + row_lower[content_start..].find("</td>")?;
            return Some((&row[content_start..content_end], content_end + "</td>".len()));
        }
        cursor = start + 3;
    }
    None
}

fn strip_tags_and_normalize(fragment: &str) -> String {
    let mut text = String::with_capacity(fragment.len());
    let mut inside_tag = false;
    for ch in fragment.chars() {
        match ch {
            '<' => inside_tag = true,
            '>' => inside_tag = false,
            _ if !inside_tag => text.push(ch),
            _ => {}
        }
    }
    let decoded = text.replace("&nbsp;", " ").replace("&amp;", "&");
    let mut normalized = String::with_capacity(decoded.len());
    for word in decoded.split_whitespace() {
        if !normalized.is_empty() {
            normalized.push(' ');
        }
        normalized.push_str(word);
    }
    normalized
}

fn parse_skus(json: &str) -> Result<Vec<Language>> {
    let response: SkuResponse =
        serde_json::from_str(json).map_err(|e| IsoError::Invalid(format!("invalid SKU JSON from Microsoft: {e}")))?;
    check_api_errors(&response.errors, response.validation_container.as_ref())?;

    let languages: Vec<Language> = response
        .skus
        .into_iter()
        .filter(|sku| !sku.id.is_empty() && !sku.language.is_empty())
        .map(|sku| {
            let localized = if sku.localized_language.is_empty() {
                sku.language.clone()
            } else {
                sku.localized_language
            };
            Language { sku_id: sku.id, name: sku.language, localized }
        })
        .collect();

    if languages.is_empty() {
        return Err(IsoError::Engine(EngineError::Network(
            "Microsoft returned no languages for this Windows 11 edition".to_owned(),
        )));
    }
    Ok(languages)
}

fn parse_download_link(
    json: &str,
    language: &Language,
    arch: Arch,
    hashes: &[(String, String)],
) -> Result<DownloadLink> {
    let response: DownloadLinksResponse = serde_json::from_str(json)
        .map_err(|e| IsoError::Invalid(format!("invalid download link JSON from Microsoft: {e}")))?;
    check_api_errors(&response.errors, response.validation_container.as_ref())?;

    let option = select_download_option(&response.product_download_options, arch).ok_or_else(|| {
        IsoError::Engine(EngineError::Network(
            "Microsoft returned no download link for this language".to_owned(),
        ))
    })?;

    let file_name = extract_file_name(&option.uri, &option.name, arch);
    let expires = response
        .download_expiration_datetime
        .map(|value| value.trim().to_owned())
        .filter(|value| !value.is_empty());
    let sha256 = lookup_hash(hashes, language, arch);

    Ok(DownloadLink { url: option.uri.clone(), file_name, expires, sha256 })
}

fn check_api_errors(errors: &[ApiError], validation: Option<&ValidationContainer>) -> Result<()> {
    let extra = validation.map_or(&[][..], |container| container.errors.as_slice());
    let mut all = errors.iter().chain(extra.iter()).peekable();
    if all.peek().is_none() {
        return Ok(());
    }

    let mut details = Vec::new();
    for error in all {
        if is_blocked_error(error) {
            return Err(IsoError::Engine(EngineError::Network(BLOCKED_ERROR_MESSAGE.to_owned())));
        }
        let detail = if !error.key.is_empty() && !error.value.is_empty() {
            format!("{}: {}", error.key, error.value)
        } else if !error.value.is_empty() {
            error.value.clone()
        } else if !error.key.is_empty() {
            error.key.clone()
        } else {
            "unknown Microsoft API error".to_owned()
        };
        details.push(detail);
    }

    Err(IsoError::Engine(EngineError::Network(format!(
        "Microsoft download API returned an error: {}",
        details.join("; ")
    ))))
}

fn is_blocked_error(error: &ApiError) -> bool {
    error.kind == Some(8)
        || error.key.to_ascii_lowercase().contains("sentinelreject")
        || error.key.contains("715-123130")
        || error.value.contains("715-123130")
}

fn select_download_option(options: &[DownloadOption], arch: Arch) -> Option<&DownloadOption> {
    let valid: Vec<&DownloadOption> = options.iter().filter(|opt| !opt.uri.trim().is_empty()).collect();
    if valid.is_empty() {
        return None;
    }
    valid
        .iter()
        .copied()
        .find(|opt| option_matches_arch(opt.download_type.as_ref(), arch))
        .or_else(|| valid.first().copied())
}

fn option_matches_arch(kind: Option<&DownloadType>, arch: Arch) -> bool {
    match (kind, arch) {
        (Some(DownloadType::Code(1)), Arch::X64) => true,
        (Some(DownloadType::Code(2 | 1 | 13)), Arch::Arm64) => true,
        (Some(DownloadType::Label(label)), Arch::X64) => {
            let lower = label.to_ascii_lowercase();
            (lower.contains("x64") || lower.contains("64-bit") || lower == "1") && !lower.contains("arm")
        }
        (Some(DownloadType::Label(label)), Arch::Arm64) => {
            let lower = label.to_ascii_lowercase();
            lower.contains("arm64") || lower.contains("64-bit") || lower == "2" || lower == "1"
        }
        _ => false,
    }
}

fn extract_file_name(uri: &str, option_name: &str, arch: Arch) -> String {
    let path_only = uri.split(['?', '#']).next().unwrap_or(uri);
    if let Some(segment) = path_only.rsplit('/').next().filter(|s| !s.is_empty())
        && segment.to_ascii_lowercase().ends_with(".iso")
    {
        return segment.to_owned();
    }
    if !option_name.trim().is_empty() {
        return option_name.trim().to_owned();
    }
    if let Some(segment) = path_only.rsplit('/').next().filter(|s| !s.is_empty()) {
        return segment.to_owned();
    }
    arch.fallback_file_name().to_owned()
}

fn map_ui_tag_to_name(ui_tag: &str) -> Option<&'static str> {
    let normalized = ui_tag.trim().replace('_', "-").to_ascii_lowercase();
    if normalized.is_empty() {
        return None;
    }

    if let Some((_, name)) = LANGUAGES.iter().find(|(tag, _)| tag.eq_ignore_ascii_case(&normalized)) {
        return Some(name);
    }

    // Regional and script variants that map to a specific Windows 11 ISO language.
    if normalized == "zh-hant"
        || normalized.starts_with("zh-hant-")
        || matches!(normalized.as_str(), "zh-hk" | "zh-mo")
    {
        return Some("Chinese Traditional");
    }
    if normalized == "zh-hans" || normalized.starts_with("zh-hans-") || normalized == "zh-sg" {
        return Some("Chinese Simplified");
    }
    if matches!(normalized.as_str(), "en-au" | "en-ca" | "en-ie" | "en-in" | "en-nz" | "en-za") {
        return Some("English International");
    }

    let primary = normalized.split('-').next().unwrap_or("");
    if matches!(primary, "nn" | "no") {
        return Some("Norwegian");
    }
    if primary == "sr" {
        return Some("Serbian Latin");
    }

    LANGUAGES
        .iter()
        .find(|(tag, _)| tag.split('-').next().is_some_and(|prefix| prefix.eq_ignore_ascii_case(primary)))
        .map(|(_, name)| *name)
}

fn canonical_language_name(name: &str) -> &str {
    let trimmed = name.trim();
    if trimmed.eq_ignore_ascii_case("English (United Kingdom)") {
        "English International"
    } else if trimmed.eq_ignore_ascii_case("English (United States)") {
        "English"
    } else if trimmed.eq_ignore_ascii_case("Chinese (Simplified)") {
        "Chinese Simplified"
    } else if trimmed.eq_ignore_ascii_case("Chinese (Traditional)") {
        "Chinese Traditional"
    } else {
        trimmed
    }
}

fn language_matches_name(language: &Language, target: &str) -> bool {
    let wanted = canonical_language_name(target);
    canonical_language_name(&language.name).eq_ignore_ascii_case(wanted)
        || canonical_language_name(&language.localized).eq_ignore_ascii_case(wanted)
}

fn find_language_by_name<'a>(languages: &'a [Language], target: &str) -> Option<&'a Language> {
    languages
        .iter()
        .find(|lang| lang.name.eq_ignore_ascii_case(target))
        .or_else(|| languages.iter().find(|lang| language_matches_name(lang, target)))
}

fn lookup_hash(hashes: &[(String, String)], language: &Language, arch: Arch) -> Option<String> {
    for (label, hash) in hashes {
        let Some(base_language) = strip_arch_suffix(label, arch) else {
            continue;
        };
        if language_matches_name(language, base_language) {
            return Some(hash.clone());
        }
    }
    None
}

fn strip_arch_suffix(label: &str, arch: Arch) -> Option<&str> {
    let trimmed = label.trim();
    let lower = trimmed.to_ascii_lowercase();

    for (suffix, allowed) in [
        ("32-bit", false),
        ("x86", false),
        ("arm64", arch == Arch::Arm64),
        ("x64", arch == Arch::X64),
        ("64-bit", true),
    ] {
        if lower.ends_with(suffix) {
            if !allowed {
                return None;
            }
            let prefix = &trimmed[..trimmed.len() - suffix.len()];
            if prefix.is_empty() || prefix.bytes().last().is_some_and(|b| b.is_ascii_whitespace()) {
                return Some(prefix.trim());
            }
        }
    }
    Some(trimmed)
}

#[cfg(test)]
mod tests {
    use super::*;

    const X64_HTML_FIXTURE: &str = r#"
<select id="product-edition" aria-label="Select Windows 11 ISOs for X64 " style="width: 100.0%;">
    <option value="null" selected="selected">Select Download</option>
    <option data-value="9999" value="3813">Windows 11 (multi-edition ISO for x64 devices)</option>
</select>
<select id="product-languages">
    <option value="null" selected="selected">Choose one</option>
</select>
<table>
    <tbody>
        <tr><th>Country Locale</th><th>Hash Code</th></tr>
        <tr><td>English International 64-bit</td><td>7E3F373BD3C2321B5D5125DFCF718DFBF1A0ABC50A267118669951890DF98A5D</td></tr>
        <tr><td>English 64-bit</td><td>BD4307DF32BC8AF33B39CCECB1174AEB345386630F89A2B86C7A4E36B55EA650</td></tr>
        <tr><td>Polish 64-bit</td><td>0EADDDD47A6D6D4524DF40CBD9B779C32DF222F7D2000DE2B82A000CA9C5470F</td></tr>
        <tr><td>Chinese Traditional 64-bit</td><td>E951AB4EAD95D45E00CDFF6C9C05836F9499D3FD2FDEEAE0E709549F12F9B5DC</td></tr>
        <tr><td>Not a hash</td><td>short</td></tr>
    </tbody>
</table>
"#;

    const ARM64_HTML_FIXTURE: &str = r#"
<select id='product-edition'>
    <option value='null'>Select Download</option>
    <option value='3816'>Windows 11 (multi-edition ISO for Arm64)</option>
</select>
<table>
    <tr><td>English  64-bit</td><td>8992F2D2CFD2FA647E579E9EB31FC21F34DA8333C29B6170FDE17D2ED6623E9C</td></tr>
    <tr><td>Polish  64-bit</td><td>6D9B301E9009FE9191A75DC537CE7D648649C3F991511105A89822BC19AED933</td></tr>
</table>
"#;

    const SKUS_JSON_FIXTURE: &str = r#"{
        "ValidationContainer": { "Errors": [] },
        "Skus": [
            {
                "Id": "27145",
                "Language": "Polish",
                "LocalizedLanguage": "Polish"
            },
            {
                "Id": "27160",
                "Language": "English",
                "LocalizedLanguage": "English (United States)"
            },
            {
                "Id": "27128",
                "Language": "English (United Kingdom)",
                "LocalizedLanguage": "English International"
            },
            {
                "Id": "27146",
                "Language": "Brazilian Portuguese",
                "LocalizedLanguage": "Brazilian Portuguese"
            },
            {
                "Id": "27158",
                "Language": "Chinese (Traditional)",
                "LocalizedLanguage": "Chinese Traditional"
            }
        ]
    }"#;

    const DOWNLOAD_LINK_JSON_FIXTURE: &str = r#"{
        "ProductDownloadOptions": [
            {
                "Uri": "https://software.download.prss.microsoft.com/dbazure/Win11_25H2_Polish_x64.iso?t=abc&P1=123",
                "DownloadType": 1,
                "Language": "Polish"
            }
        ],
        "DownloadExpirationDatetime": "2026-12-06T16:00:00Z",
        "Errors": []
    }"#;

    const SENTINEL_REJECT_JSON_FIXTURE: &str = r#"{
        "Errors": [
            {
                "Key": "ErrorSettings.SentinelReject",
                "Value": "Sentinel marked this request as rejected.",
                "Type": 8
            }
        ]
    }"#;

    const CODE_715_JSON_FIXTURE: &str = r#"{
        "ValidationContainer": {
            "Errors": [
                {
                    "Key": "715-123130",
                    "Value": "Blocked network"
                }
            ]
        }
    }"#;

    #[test]
    fn edition_id_is_extracted_from_html() {
        assert_eq!(parse_edition_id(X64_HTML_FIXTURE).unwrap(), "3813");
        assert_eq!(parse_edition_id(ARM64_HTML_FIXTURE).unwrap(), "3816");
        assert!(parse_edition_id("<select id=\"product-edition\"><option value=\"null\">None</option></select>").is_err());
    }

    #[test]
    fn sha256_table_is_extracted_and_normalized() {
        let x64_hashes = parse_sha256_table(X64_HTML_FIXTURE);
        assert_eq!(x64_hashes.len(), 4);
        assert_eq!(
            x64_hashes[2],
            (
                "Polish 64-bit".to_owned(),
                "0eadddd47a6d6d4524df40cbd9b779c32df222f7d2000de2b82a000ca9c5470f".to_owned(),
            )
        );

        let arm_hashes = parse_sha256_table(ARM64_HTML_FIXTURE);
        assert_eq!(arm_hashes.len(), 2);
        assert_eq!(arm_hashes[0].0, "English 64-bit");
        assert_eq!(arm_hashes[1].0, "Polish 64-bit");

        assert!(parse_sha256_table("<html><body>no table here</body></html>").is_empty());
    }

    #[test]
    fn sku_list_parses_languages() {
        let languages = parse_skus(SKUS_JSON_FIXTURE).unwrap();
        assert_eq!(languages.len(), 5);
        assert_eq!(languages[0], Language { sku_id: "27145".into(), name: "Polish".into(), localized: "Polish".into() });
        assert_eq!(
            languages[2],
            Language {
                sku_id: "27128".into(),
                name: "English (United Kingdom)".into(),
                localized: "English International".into(),
            }
        );
    }

    #[test]
    fn download_link_parses_url_filename_expiry_and_hash() {
        let hashes = parse_sha256_table(X64_HTML_FIXTURE);
        let polish = Language { sku_id: "27145".into(), name: "Polish".into(), localized: "Polish".into() };
        let link = parse_download_link(DOWNLOAD_LINK_JSON_FIXTURE, &polish, Arch::X64, &hashes).unwrap();
        assert_eq!(
            link.url,
            "https://software.download.prss.microsoft.com/dbazure/Win11_25H2_Polish_x64.iso?t=abc&P1=123"
        );
        assert_eq!(link.file_name, "Win11_25H2_Polish_x64.iso");
        assert_eq!(link.expires.as_deref(), Some("2026-12-06T16:00:00Z"));
        assert_eq!(link.sha256.as_deref(), Some("0eadddd47a6d6d4524df40cbd9b779c32df222f7d2000de2b82a000ca9c5470f"));

        let uk = Language {
            sku_id: "27128".into(),
            name: "English (United Kingdom)".into(),
            localized: "English International".into(),
        };
        assert_eq!(
            lookup_hash(&hashes, &uk, Arch::X64).as_deref(),
            Some("7e3f373bd3c2321b5d5125dfcf718dfbf1a0abc50a267118669951890df98a5d")
        );

        let zh_tw = Language {
            sku_id: "27158".into(),
            name: "Chinese (Traditional)".into(),
            localized: "Chinese Traditional".into(),
        };
        assert_eq!(
            lookup_hash(&hashes, &zh_tw, Arch::X64).as_deref(),
            Some("e951ab4ead95d45e00cdff6c9c05836f9499d3fd2fdeeae0e709549f12f9b5dc")
        );
    }

    #[test]
    fn blocked_network_responses_return_clear_error() {
        let polish = Language { sku_id: "27145".into(), name: "Polish".into(), localized: "Polish".into() };

        let err = parse_download_link(SENTINEL_REJECT_JSON_FIXTURE, &polish, Arch::X64, &[]).unwrap_err();
        let text = err.to_string();
        assert!(matches!(err, IsoError::Engine(EngineError::Network(_))));
        assert!(text.contains("Microsoft refused"), "{text}");
        assert!(text.contains("direct"), "{text}");

        let err_715 = parse_download_link(CODE_715_JSON_FIXTURE, &polish, Arch::X64, &[]).unwrap_err();
        assert!(matches!(err_715, IsoError::Engine(EngineError::Network(_))));
        assert!(err_715.to_string().contains("Microsoft refused"));
    }

    #[test]
    fn language_matching_handles_all_38_languages_and_fallbacks() {
        assert_eq!(LANGUAGES.len(), 38);

        let all_languages: Vec<Language> = LANGUAGES
            .iter()
            .enumerate()
            .map(|(index, (_, name))| Language {
                sku_id: index.to_string(),
                name: (*name).to_owned(),
                localized: (*name).to_owned(),
            })
            .collect();
        let full_release = Release {
            product_edition_id: "3813".into(),
            session_id: new_session_id(),
            languages: all_languages,
            hashes: Vec::new(),
        };

        for (tag, expected_name) in LANGUAGES {
            let matched = match_language(&full_release, tag).unwrap_or_else(|| panic!("no match for {tag}"));
            assert_eq!(matched.name, *expected_name, "wrong match for {tag}");
        }

        // Check live-style Microsoft SKU names where Language differs from LocalizedLanguage.
        let live_style = Release {
            product_edition_id: "3813".into(),
            session_id: new_session_id(),
            languages: parse_skus(SKUS_JSON_FIXTURE).unwrap(),
            hashes: Vec::new(),
        };
        assert_eq!(match_language(&live_style, "pl-PL").unwrap().name, "Polish");
        assert_eq!(match_language(&live_style, "pl_pl").unwrap().name, "Polish");
        assert_eq!(match_language(&live_style, "en-GB").unwrap().localized, "English International");
        assert_eq!(match_language(&live_style, "en-AU").unwrap().localized, "English International");
        assert_eq!(match_language(&live_style, "pt-BR").unwrap().name, "Brazilian Portuguese");
        assert_eq!(match_language(&live_style, "zh-TW").unwrap().localized, "Chinese Traditional");
        assert_eq!(match_language(&live_style, "zh-Hant-HK").unwrap().localized, "Chinese Traditional");
        assert_eq!(match_language(&live_style, "xx-YY").unwrap().name, "English");

        // Fallback to English International when English (US) is absent.
        let intl_only = Release {
            product_edition_id: "3813".into(),
            session_id: new_session_id(),
            languages: vec![Language {
                sku_id: "27128".into(),
                name: "English (United Kingdom)".into(),
                localized: "English International".into(),
            }],
            hashes: Vec::new(),
        };
        assert_eq!(match_language(&intl_only, "xx-YY").unwrap().sku_id, "27128");
    }

    #[test]
    fn session_id_matches_uuid_v4_format() {
        let first = new_session_id();
        let second = new_session_id();
        assert_ne!(first, second);

        for id in [&first, &second] {
            let bytes = id.as_bytes();
            assert_eq!(bytes.len(), 36, "{id}");
            for idx in [8, 13, 18, 23] {
                assert_eq!(bytes[idx], b'-', "hyphen at {idx} in {id}");
            }
            assert_eq!(bytes[14], b'4', "version nibble must be 4 in {id}");
            assert!(matches!(bytes[19], b'8' | b'9' | b'a' | b'b'), "variant nibble in {id}");
            for (idx, &ch) in bytes.iter().enumerate() {
                if !matches!(idx, 8 | 13 | 18 | 23) {
                    assert!(matches!(ch, b'0'..=b'9' | b'a'..=b'f'), "non-hex at {idx} in {id}");
                }
            }
        }
    }

    #[test]
    fn ui_language_tag_returns_a_locale_tag() {
        let tag = ui_language_tag();
        assert!(!tag.is_empty());
        assert!(tag.is_ascii(), "{tag}");
    }

    /// Reaches microsoft.com over the network; runs only when explicitly invoked with `--ignored`.
    #[test]
    #[ignore = "needs network access to microsoft.com"]
    fn live_microsoft_lists_languages_and_a_link() {
        let release = fetch_release(Arch::X64).expect("fetch_release failed");
        assert!(!release.product_edition_id.is_empty());
        assert!(!release.languages.is_empty());

        let polish = match_language(&release, "pl-PL").expect("Polish language missing");
        assert_eq!(polish.name, "Polish");

        let link = fetch_link(&release, polish, Arch::X64).expect("fetch_link failed");
        assert!(link.url.starts_with("https://"), "unexpected url: {}", link.url);
        let path_part = link.url.split(['?', '#']).next().unwrap_or("");
        assert!(path_part.to_ascii_lowercase().ends_with(".iso"), "url does not end with .iso: {}", link.url);
    }
}
