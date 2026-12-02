// Made by Nordan
//! The update check: asks GitHub for the newest WindowCraft release and
//! compares it with the running version. An install downloads the setup.exe
//! of that release into a folder only administrators can change, checks it
//! against the SHA256SUMS.txt of the release, and runs it with `/passive`.
//! The next start of WindowCraft deletes the downloaded file.

use crate::download::{block_on, download, fetch_text, fetch_text_accepting};
use crate::error::{EngineError, Result};
use crate::jobs::CancelToken;
use serde::Deserialize;
use std::path::{Path, PathBuf};

pub const RELEASES_PAGE: &str = "https://github.com/nordandev/WindowCraft/releases";
/// GitHub leaves drafts and pre-releases out of this answer.
const LATEST_API: &str = "https://api.github.com/repos/nordandev/WindowCraft/releases/latest";
/// The version of this build.
pub const CURRENT: &str = env!("CARGO_PKG_VERSION");

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Release {
    /// For example `1.7.0`, without the `v` of the tag.
    pub version: String,
    /// The release page on GitHub.
    pub url: String,
}

#[derive(Deserialize)]
struct RawRelease {
    tag_name: String,
    #[serde(default)]
    draft: bool,
    #[serde(default)]
    prerelease: bool,
}

/// The newest release when it is newer than this build, `None` when this
/// build is the newest.
pub fn fetch_newer() -> Result<Option<Release>> {
    let text = block_on(fetch_text_accepting(LATEST_API, Some("application/vnd.github+json")))??;
    newer_than(&text, CURRENT)
}

/// Reads the answer of the latest-release API and compares it with `current`.
pub fn newer_than(text: &str, current: &str) -> Result<Option<Release>> {
    let raw: RawRelease = serde_json::from_str(text.trim_start_matches('\u{feff}'))
        .map_err(|error| EngineError::Invalid(format!("release: {error}")))?;
    let Some(latest) = version(&raw.tag_name) else {
        return Err(EngineError::Invalid(format!("release tag {}", raw.tag_name)));
    };
    let Some(running) = version(current) else {
        return Err(EngineError::Invalid(format!("app version {current}")));
    };
    if raw.draft || raw.prerelease || latest <= running {
        return Ok(None);
    }
    let version = format!("{}.{}.{}", latest.0, latest.1, latest.2);
    // Built from the checked numbers, so the link always stays on this repository.
    let url = format!("{RELEASES_PAGE}/tag/v{version}");
    Ok(Some(Release { version, url }))
}

/// True when this program is the copy the installer put in Program Files.
/// Only that copy can update itself; a portable copy only hears about it.
pub fn is_installed_copy() -> bool {
    let Ok(exe) = std::env::current_exe() else { return false };
    let Some(program_files) = std::env::var_os("ProgramFiles") else { return false };
    let expected = PathBuf::from(program_files).join("WindowCraft").join("windowcraft.exe");
    exe.to_string_lossy().eq_ignore_ascii_case(&expected.to_string_lossy())
}

/// The setup for this computer, for example `WindowCraft-1.7.0-x64-setup.exe`.
pub fn setup_name(version: &str) -> String {
    format!("WindowCraft-{version}-{}-setup.exe", crate::extensions::ARCH)
}

fn updates_dir() -> PathBuf {
    crate::win::local_app_dir().join("updates")
}

/// Deletes the setup an earlier update downloaded. A link in its place is
/// removed, never followed.
pub fn clear_downloads() {
    let dir = updates_dir();
    let link = std::fs::symlink_metadata(&dir).is_ok_and(|meta| meta.file_type().is_symlink());
    let _ = if link { std::fs::remove_dir(&dir) } else { std::fs::remove_dir_all(&dir) };
}

/// Downloads the setup of `release` and checks its SHA-256 against the
/// SHA256SUMS.txt of the same release.
pub fn download_setup(release: &Release, cancel: &CancelToken) -> Result<PathBuf> {
    let name = setup_name(&release.version);
    let base = format!("{RELEASES_PAGE}/download/v{}", release.version);
    let sums = block_on(fetch_text(&format!("{base}/SHA256SUMS.txt")))??;
    let expected =
        sum_for(&sums, &name).ok_or_else(|| EngineError::Invalid(format!("{name} is not in SHA256SUMS.txt")))?;
    clear_downloads();
    let dir = updates_dir();
    std::fs::create_dir_all(&dir).map_err(|error| EngineError::io(dir.display().to_string(), error))?;
    // Elevated, the setup runs as administrator, so nobody else may swap it.
    if crate::sysinfo::is_elevated() {
        crate::security::apply_owner_and_dacl(&dir, crate::security::ADMIN_ONLY_SDDL)?;
    }
    let file = dir.join(&name);
    block_on(download(&format!("{base}/{name}"), &file, Some(&expected), cancel, |_, _| {}))??;
    Ok(file)
}

/// Starts the setup without questions and WindowCraft again after it. The
/// caller closes WindowCraft right away, so the setup can replace the exe.
pub fn start_install(setup: &Path) -> Result<()> {
    use std::os::windows::process::CommandExt;
    const CREATE_NO_WINDOW: u32 = 0x0800_0000;
    let exe = std::env::current_exe().map_err(|error| EngineError::io("current exe", error))?;
    let cmd = crate::win::expand_env(r"%SystemRoot%\System32\cmd.exe");
    // cmd /c drops the first and the last quote, so the whole line is quoted once more.
    let line = format!("\"\"{}\" /passive /norestart && start \"\" \"{}\"\"", setup.display(), exe.display());
    std::process::Command::new(cmd)
        .args(["/d", "/c"])
        .raw_arg(line)
        .creation_flags(CREATE_NO_WINDOW)
        .spawn()
        .map(drop)
        .map_err(|error| EngineError::io("cmd.exe", error))
}

/// The SHA-256 that a SHA256SUMS.txt lists for `name`, in lower case.
fn sum_for(sums: &str, name: &str) -> Option<String> {
    sums.lines().find_map(|line| {
        let mut parts = line.trim_end_matches('\r').split_whitespace();
        let hash = parts.next()?;
        let file = parts.next()?.trim_start_matches('*');
        let valid = hash.len() == 64 && hash.bytes().all(|b| b.is_ascii_hexdigit());
        (valid && file == name && parts.next().is_none()).then(|| hash.to_ascii_lowercase())
    })
}

/// `1.6.0` or `v1.6.0` as three numbers. A tag with a suffix, such as
/// `v1.0.2-rc1`, is a test build and gives `None`.
fn version(text: &str) -> Option<(u64, u64, u64)> {
    let text = text.strip_prefix('v').unwrap_or(text);
    let mut parts = text.split('.');
    let mut next = || -> Option<u64> {
        let part = parts.next()?;
        if part.is_empty() || part.len() > 9 || !part.bytes().all(|b| b.is_ascii_digit()) {
            return None;
        }
        part.parse().ok()
    };
    let parsed = (next()?, next()?, next()?);
    if parts.next().is_some() {
        return None;
    }
    Some(parsed)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn answer(tag: &str) -> String {
        format!(r#"{{"tag_name":"{tag}","draft":false,"prerelease":false,"name":"x","body":"y"}}"#)
    }

    #[test]
    fn a_newer_release_is_offered_with_its_page() {
        let release = newer_than(&answer("v1.7.0"), "1.6.0").unwrap().unwrap();
        assert_eq!(release.version, "1.7.0");
        assert_eq!(release.url, "https://github.com/nordandev/WindowCraft/releases/tag/v1.7.0");
        assert!(newer_than(&answer("v1.10.0"), "1.9.3").unwrap().is_some());
        assert!(newer_than(&answer("v2.0.0"), "1.99.99").unwrap().is_some());
    }

    #[test]
    fn the_same_or_an_older_release_is_not_offered() {
        assert_eq!(newer_than(&answer("v1.6.0"), "1.6.0").unwrap(), None);
        assert_eq!(newer_than(&answer("v1.5.2"), "1.6.0").unwrap(), None);
        assert_eq!(newer_than(&answer("1.6.0"), "1.6.0").unwrap(), None);
    }

    #[test]
    fn test_builds_and_drafts_are_not_offered() {
        let draft = r#"{"tag_name":"v9.0.0","draft":true,"prerelease":false}"#;
        let pre = r#"{"tag_name":"v9.0.0","draft":false,"prerelease":true}"#;
        assert_eq!(newer_than(draft, "1.6.0").unwrap(), None);
        assert_eq!(newer_than(pre, "1.6.0").unwrap(), None);
        assert!(newer_than(&answer("v9.0.0-rc1"), "1.6.0").is_err());
    }

    #[test]
    fn broken_answers_are_errors() {
        assert!(newer_than("", "1.6.0").is_err());
        assert!(newer_than("{}", "1.6.0").is_err());
        assert!(newer_than(&answer("latest"), "1.6.0").is_err());
        assert!(newer_than(&answer("v1.7"), "1.6.0").is_err());
        assert!(newer_than(&answer("v1.7.0.1"), "1.6.0").is_err());
        assert!(newer_than(&answer("v1.7.0/../../x"), "1.6.0").is_err());
    }

    #[test]
    fn the_sum_is_read_for_the_named_file_only() {
        let a = "A".repeat(64);
        let b = "b".repeat(64);
        let sums = format!("{a}  WindowCraft-1.7.0-x64-setup.exe\r\n{b} *WindowCraft-1.7.0-arm64-setup.exe\r\n");
        assert_eq!(sum_for(&sums, "WindowCraft-1.7.0-x64-setup.exe"), Some("a".repeat(64)));
        assert_eq!(sum_for(&sums, "WindowCraft-1.7.0-arm64-setup.exe"), Some(b));
        assert_eq!(sum_for(&sums, "WindowCraft-1.7.0-x64.msi"), None);
        assert_eq!(sum_for("abc  WindowCraft-1.7.0-x64-setup.exe", "WindowCraft-1.7.0-x64-setup.exe"), None);
        assert!(setup_name("1.7.0").starts_with("WindowCraft-1.7.0-"));
        assert!(setup_name("1.7.0").ends_with("-setup.exe"));
    }

    /// Reads the real latest release and its SHA256SUMS.txt from GitHub.
    /// Writes nothing. `cargo test -p windowcraft-engine live_release -- --ignored`.
    #[test]
    #[ignore = "needs the network"]
    fn live_release_is_read_and_lists_the_setup() {
        let text = block_on(fetch_text_accepting(LATEST_API, Some("application/vnd.github+json"))).unwrap().unwrap();
        let release = newer_than(&text, "0.0.1").unwrap().expect("any release is newer than 0.0.1");
        assert_eq!(newer_than(&text, &release.version).unwrap(), None);
        let base = format!("{RELEASES_PAGE}/download/v{}", release.version);
        let sums = block_on(fetch_text(&format!("{base}/SHA256SUMS.txt"))).unwrap().unwrap();
        let sum = sum_for(&sums, &setup_name(&release.version)).expect("the setup is listed");
        println!("{} {} {sum}", release.version, release.url);
    }

    #[test]
    fn this_build_has_a_plain_version() {
        assert!(version(CURRENT).is_some());
    }
}
