// Made by Nordan
//! `dism.exe` wrappers for image servicing steps missing from `dismapi.dll`.

use crate::authenticode::{Trust, verify_file};
use crate::error::{EngineError, Result};
use crate::jobs::CancelToken;
use crate::process;
use crate::win::{pcwstr, system32, wide};
use std::ffi::c_void;
use std::path::{Path, PathBuf};
use std::time::Duration;
use windows::Win32::Foundation::GetLastError;
use windows::Win32::Storage::FileSystem::{
    GetFileVersionInfoSizeW, GetFileVersionInfoW, VS_FIXEDFILEINFO, VerQueryValueW,
};

const EXIT_OK: i32 = 0;
const EXIT_REBOOT_REQUIRED: i32 = 3010;
const ERROR_TAIL_LINES: usize = 20;
const CLEANUP_TIMEOUT: Duration = Duration::from_secs(60 * 60);
const EXPORT_TIMEOUT: Duration = Duration::from_secs(90 * 60);
const ADD_PACKAGE_TIMEOUT: Duration = Duration::from_secs(60 * 60);

/// Compression level passed to `dism.exe /Export-Image /Compress:...`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Compression {
    Recovery,
    Max,
    Fast,
    None,
}

impl Compression {
    fn as_arg(self) -> &'static str {
        match self {
            Self::Recovery => "recovery",
            Self::Max => "max",
            Self::Fast => "fast",
            Self::None => "none",
        }
    }
}

/// Reads the four-part file version from a PE binary's version resource.
pub fn dism_version(path: &Path) -> Result<(u16, u16, u16, u16)> {
    let wide_path = wide(path);
    let mut handle = 0u32;
    // SAFETY: `wide_path` is null-terminated and `handle` is a valid out pointer.
    let size = unsafe { GetFileVersionInfoSizeW(pcwstr(&wide_path), Some(&mut handle)) };
    if size == 0 {
        // SAFETY: Reads the thread's last Win32 error set by the failed call above.
        let code = unsafe { GetLastError() }.0;
        return Err(EngineError::win32("GetFileVersionInfoSizeW", path.display().to_string(), code));
    }

    let mut buffer = vec![0u8; size as usize];
    // SAFETY: `buffer` has `size` writable bytes and `wide_path` outlives the call.
    unsafe { GetFileVersionInfoW(pcwstr(&wide_path), Some(0), size, buffer.as_mut_ptr().cast()) }
        .map_err(|error| EngineError::windows("GetFileVersionInfoW", path.display().to_string(), &error))?;

    let root = wide("\\");
    let mut value_ptr: *mut c_void = core::ptr::null_mut();
    let mut value_len = 0u32;
    // SAFETY: `buffer` contains a valid version resource and out pointers are valid.
    let ok = unsafe { VerQueryValueW(buffer.as_ptr().cast(), pcwstr(&root), &mut value_ptr, &mut value_len) };
    if !ok.as_bool() || value_ptr.is_null() || (value_len as usize) < size_of::<VS_FIXEDFILEINFO>() {
        return Err(EngineError::Invalid(format!("{} has no VS_FIXEDFILEINFO version block", path.display())));
    }

    // SAFETY: `value_ptr` points inside `buffer` to at least `size_of::<VS_FIXEDFILEINFO>()` bytes.
    let info = unsafe { core::ptr::read_unaligned(value_ptr.cast::<VS_FIXEDFILEINFO>()) };
    let file_ver = split_version(info.dwFileVersionMS, info.dwFileVersionLS);
    let prod_ver = split_version(info.dwProductVersionMS, info.dwProductVersionLS);
    // Unmanifested processes receive a 6.2 version-lie in dwFileVersion for inbox
    // Windows 10/11 binaries while dwProductVersion keeps the real version.
    if file_ver.0 == 6 && file_ver.1 == 2 && prod_ver.0 >= 10 {
        return Ok(prod_ver);
    }
    Ok(file_ver)
}

fn split_version(ms: u32, ls: u32) -> (u16, u16, u16, u16) {
    ((ms >> 16) as u16, (ms & 0xFFFF) as u16, (ls >> 16) as u16, (ls & 0xFFFF) as u16)
}

fn adk_dism_path() -> PathBuf {
    let base = std::env::var_os("ProgramFiles(x86)")
        .map_or_else(|| PathBuf::from(r"C:\Program Files (x86)"), PathBuf::from);
    #[cfg(target_arch = "aarch64")]
    let arch = "arm64";
    #[cfg(not(target_arch = "aarch64"))]
    let arch = "amd64";
    base.join(r"Windows Kits\10\Assessment and Deployment Kit\Deployment Tools")
        .join(arch)
        .join(r"DISM\dism.exe")
}

type Version = (u16, u16, u16, u16);

fn pick_newest(candidates: &[(PathBuf, Version)]) -> Option<PathBuf> {
    candidates.iter().max_by_key(|(_, version)| *version).map(|(path, _)| path.clone())
}

fn check_microsoft_trust(path: &Path, trust: &Trust) -> Result<()> {
    let microsoft = trust.publisher.as_deref().is_some_and(|publisher| publisher.contains("Microsoft"));
    if trust.trusted && microsoft {
        return Ok(());
    }
    Err(EngineError::Invalid(format!(
        "{} failed Microsoft Authenticode check (trusted={}, publisher={})",
        path.display(),
        trust.trusted,
        trust.publisher.as_deref().unwrap_or("none"),
    )))
}

/// Returns the newest `dism.exe` between System32 and the Windows ADK.
/// Refuses any binary that does not pass Microsoft Authenticode verification.
pub fn dism_exe() -> Result<PathBuf> {
    let paths = [system32("Dism.exe"), adk_dism_path()];
    let mut found = Vec::new();
    for path in paths {
        if path.is_file()
            && let Ok(version) = dism_version(&path)
        {
            found.push((path, version));
        }
    }
    let chosen = pick_newest(&found)
        .ok_or_else(|| EngineError::NotFound("no readable Dism.exe found in System32 or Windows ADK".to_owned()))?;
    let trust = verify_file(&chosen);
    check_microsoft_trust(&chosen, &trust)?;
    Ok(chosen)
}

/// Builds the argument list for `/Cleanup-Image /StartComponentCleanup`.
pub fn cleanup_arguments(mount: &Path, reset_base: bool, scratch: &Path) -> Vec<String> {
    let mut args = vec![
        "/English".to_owned(),
        format!("/Image:{}", mount.display()),
        "/Cleanup-Image".to_owned(),
        "/StartComponentCleanup".to_owned(),
    ];
    if reset_base {
        args.push("/ResetBase".to_owned());
    }
    args.push(format!("/ScratchDir:{}", scratch.display()));
    args
}

/// Builds the argument list for `/Export-Image`.
pub fn export_arguments(
    source: &Path,
    index: u32,
    destination: &Path,
    compression: Compression,
    bootable: bool,
    scratch: &Path,
) -> Vec<String> {
    let mut args = vec![
        "/English".to_owned(),
        "/Export-Image".to_owned(),
        format!("/SourceImageFile:{}", source.display()),
        format!("/SourceIndex:{index}"),
        format!("/DestinationImageFile:{}", destination.display()),
        format!("/Compress:{}", compression.as_arg()),
        "/CheckIntegrity".to_owned(),
        format!("/ScratchDir:{}", scratch.display()),
    ];
    // Marks the exported image as the one WinPE boots. A one-image boot.wim needs it.
    if bootable {
        args.push("/Bootable".to_owned());
    }
    args
}

fn add_package_arguments(mount: &Path, package: &Path, scratch: &Path) -> Vec<String> {
    vec![
        "/English".to_owned(),
        format!("/Image:{}", mount.display()),
        "/Add-Package".to_owned(),
        format!("/PackagePath:{}", package.display()),
        format!("/ScratchDir:{}", scratch.display()),
    ]
}

fn last_non_empty_lines(text: &str, max_lines: usize) -> String {
    let non_empty: Vec<&str> = text.lines().map(str::trim).filter(|line| !line.is_empty()).collect();
    let start = non_empty.len().saturating_sub(max_lines);
    non_empty[start..].join("\n")
}

fn run_dism(args: &[String], cancel: &CancelToken, timeout: Duration) -> Result<()> {
    let exe = dism_exe()?;
    let refs: Vec<&str> = args.iter().map(String::as_str).collect();
    let output = process::run(&exe, &refs, cancel, timeout, |_| {})?;
    if matches!(output.code, EXIT_OK | EXIT_REBOOT_REQUIRED) {
        return Ok(());
    }
    Err(EngineError::Process {
        program: exe.display().to_string(),
        code: output.code,
        detail: last_non_empty_lines(&output.text, ERROR_TAIL_LINES),
    })
}

/// Cleans the WinSxS component store inside a mounted image.
pub fn cleanup_components(mount: &Path, reset_base: bool, scratch: &Path, cancel: &CancelToken) -> Result<()> {
    let args = cleanup_arguments(mount, reset_base, scratch);
    run_dism(&args, cancel, CLEANUP_TIMEOUT)
}

/// Exports one index from a WIM or ESD into a new image file.
/// `Compression::Recovery` requires a destination path ending in `.esd`.
pub fn export_image(
    source: &Path,
    index: u32,
    destination: &Path,
    compression: Compression,
    bootable: bool,
    scratch: &Path,
    cancel: &CancelToken,
) -> Result<()> {
    if compression == Compression::Recovery {
        let is_esd = destination.extension().and_then(|ext| ext.to_str()).is_some_and(|ext| ext.eq_ignore_ascii_case("esd"));
        if !is_esd {
            return Err(EngineError::Invalid(format!(
                "recovery compression requires a .esd destination, got {}",
                destination.display()
            )));
        }
    }
    let args = export_arguments(source, index, destination, compression, bootable, scratch);
    run_dism(&args, cancel, EXPORT_TIMEOUT)
}

/// Adds a `.cab` or `.msu` package through `dism.exe` (fallback for `.msu` files).
pub fn add_package_exe(mount: &Path, package: &Path, scratch: &Path, cancel: &CancelToken) -> Result<()> {
    let args = add_package_arguments(mount, package, scratch);
    run_dism(&args, cancel, ADD_PACKAGE_TIMEOUT)
}

fn is_language_tag(name: &str) -> bool {
    let parts: Vec<&str> = name.split('-').collect();
    match parts.as_slice() {
        [lang, region] => {
            (2..=3).contains(&lang.len())
                && lang.bytes().all(|b| b.is_ascii_alphabetic())
                && (2..=4).contains(&region.len())
                && region.bytes().all(|b| b.is_ascii_alphanumeric())
        }
        [lang, script, region] => {
            (2..=3).contains(&lang.len())
                && lang.bytes().all(|b| b.is_ascii_alphabetic())
                && script.len() == 4
                && script.bytes().all(|b| b.is_ascii_alphabetic())
                && (2..=4).contains(&region.len())
                && region.bytes().all(|b| b.is_ascii_alphanumeric())
        }
        _ => false,
    }
}

fn mui_file_count(dir: &Path) -> usize {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return 0;
    };
    entries
        .flatten()
        .filter(|entry| {
            entry.file_type().is_ok_and(|ft| ft.is_file())
                && entry.path().extension().and_then(|ext| ext.to_str()).is_some_and(|ext| ext.eq_ignore_ascii_case("mui"))
        })
        .count()
}

/// Lists language tag folders under `<mount>\Windows\System32` that hold at
/// least one `.mui` file, the one with the most `.mui` files first. Windows
/// images carry small folders such as `af-ZA` with a few files for other
/// languages, so the first entry is the installed UI language. Needs no
/// registry hive.
pub fn mui_languages(mount: &Path) -> Vec<String> {
    let system32_dir = mount.join(r"Windows\System32");
    let Ok(entries) = std::fs::read_dir(&system32_dir) else {
        return Vec::new();
    };
    let mut languages = Vec::new();
    for entry in entries.flatten() {
        if !entry.file_type().is_ok_and(|ft| ft.is_dir()) {
            continue;
        }
        let Some(name) = entry.file_name().to_str().map(str::to_owned) else {
            continue;
        };
        if is_language_tag(&name) {
            let count = mui_file_count(&entry.path());
            if count > 0 {
                languages.push((count, name));
            }
        }
    }
    languages.sort_by(|a, b| b.0.cmp(&a.0).then_with(|| a.1.cmp(&b.1)));
    languages.into_iter().map(|(_, name)| name).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cleanup_arguments_include_reset_base_only_when_requested() {
        let mount = Path::new(r"C:\work\mount");
        let scratch = Path::new(r"C:\work\scratch");

        assert_eq!(
            cleanup_arguments(mount, false, scratch),
            [
                "/English",
                r"/Image:C:\work\mount",
                "/Cleanup-Image",
                "/StartComponentCleanup",
                r"/ScratchDir:C:\work\scratch",
            ]
        );
        assert_eq!(
            cleanup_arguments(mount, true, scratch),
            [
                "/English",
                r"/Image:C:\work\mount",
                "/Cleanup-Image",
                "/StartComponentCleanup",
                "/ResetBase",
                r"/ScratchDir:C:\work\scratch",
            ]
        );
    }

    #[test]
    fn export_arguments_format_every_compression_mode() {
        let src = Path::new(r"C:\work\install.wim");
        let dst = Path::new(r"C:\work\out.esd");
        let scratch = Path::new(r"C:\work\scratch");

        for (mode, expected) in [
            (Compression::Recovery, "/Compress:recovery"),
            (Compression::Max, "/Compress:max"),
            (Compression::Fast, "/Compress:fast"),
            (Compression::None, "/Compress:none"),
        ] {
            let args = export_arguments(src, 3, dst, mode, false, scratch);
            assert_eq!(
                args,
                [
                    "/English",
                    "/Export-Image",
                    r"/SourceImageFile:C:\work\install.wim",
                    "/SourceIndex:3",
                    r"/DestinationImageFile:C:\work\out.esd",
                    expected,
                    "/CheckIntegrity",
                    r"/ScratchDir:C:\work\scratch",
                ]
            );
        }
    }

    #[test]
    fn bootable_export_adds_the_flag_last() {
        let args = export_arguments(Path::new("a.wim"), 2, Path::new("b.wim"), Compression::Max, true, Path::new("s"));
        assert_eq!(args.last().map(String::as_str), Some("/Bootable"));
    }

    #[test]
    fn add_package_arguments_include_english_image_package_and_scratch() {
        let args = add_package_arguments(
            Path::new(r"C:\work\mount"),
            Path::new(r"C:\work\kb.msu"),
            Path::new(r"C:\work\scratch"),
        );
        assert_eq!(
            args,
            [
                "/English",
                r"/Image:C:\work\mount",
                "/Add-Package",
                r"/PackagePath:C:\work\kb.msu",
                r"/ScratchDir:C:\work\scratch",
            ]
        );
    }

    #[test]
    fn recovery_compression_rejects_non_esd_destination() {
        let err = export_image(
            Path::new(r"C:\src.wim"),
            1,
            Path::new(r"C:\dst.wim"),
            Compression::Recovery,
            false,
            Path::new(r"C:\scratch"),
            &CancelToken::new(),
        )
        .unwrap_err();
        assert!(matches!(err, EngineError::Invalid(msg) if msg.contains(".esd")));
    }

    #[test]
    fn version_comparison_picks_newest_binary() {
        let sys = PathBuf::from(r"C:\Windows\System32\Dism.exe");
        let adk = PathBuf::from(r"C:\Program Files (x86)\Windows Kits\10\DISM\dism.exe");

        assert_eq!(pick_newest(&[]), None);
        assert_eq!(pick_newest(&[(sys.clone(), (10, 0, 22621, 1)), (adk.clone(), (10, 0, 26100, 1))]), Some(adk.clone()));
        assert_eq!(pick_newest(&[(sys.clone(), (10, 0, 26100, 200)), (adk.clone(), (10, 0, 26100, 1))]), Some(sys));
    }

    #[test]
    fn trust_check_requires_trusted_microsoft_signature() {
        let path = Path::new(r"C:\fake\dism.exe");
        let valid = Trust { trusted: true, publisher: Some("Microsoft Windows".to_owned()) };
        assert!(check_microsoft_trust(path, &valid).is_ok());

        let wrong_pub = Trust { trusted: true, publisher: Some("Contoso".to_owned()) };
        assert!(check_microsoft_trust(path, &wrong_pub).is_err());

        let untrusted = Trust { trusted: false, publisher: Some("Microsoft Corporation".to_owned()) };
        assert!(check_microsoft_trust(path, &untrusted).is_err());

        let missing_pub = Trust { trusted: true, publisher: None };
        assert!(check_microsoft_trust(path, &missing_pub).is_err());
    }

    #[test]
    fn system_dism_has_readable_version_and_passes_verification() {
        let sys_dism = system32("Dism.exe");
        let (major, _, build, _) = dism_version(&sys_dism).unwrap();
        assert!(major >= 10, "expected Windows 10/11 DISM major version, got {major}");
        assert!(build > 0, "expected non-zero DISM build number");

        let chosen = dism_exe().unwrap();
        assert!(chosen.is_file());
    }

    #[test]
    fn last_non_empty_lines_caps_at_limit() {
        let input = (1..=30).map(|i| format!("line {i}\n\n")).collect::<String>();
        let tail = last_non_empty_lines(&input, 20);
        let lines: Vec<&str> = tail.lines().collect();
        assert_eq!(lines.len(), 20);
        assert_eq!(lines.first(), Some(&"line 11"));
        assert_eq!(lines.last(), Some(&"line 30"));
    }

    #[test]
    fn mui_languages_scans_language_folders_with_mui_files_only() {
        let root = tempfile::tempdir().unwrap();
        let sys32 = root.path().join(r"Windows\System32");
        std::fs::create_dir_all(sys32.join("en-US")).unwrap();
        std::fs::create_dir_all(sys32.join("pl-PL")).unwrap();
        std::fs::create_dir_all(sys32.join("sr-Latn-RS")).unwrap();
        std::fs::create_dir_all(sys32.join("de-DE")).unwrap();
        std::fs::create_dir_all(sys32.join("drivers")).unwrap();
        std::fs::create_dir_all(sys32.join("config")).unwrap();

        std::fs::write(sys32.join(r"en-US\kernel32.dll.mui"), b"").unwrap();
        std::fs::write(sys32.join(r"pl-PL\shell32.dll.MUI"), b"").unwrap();
        std::fs::write(sys32.join(r"pl-PL\kernel32.dll.mui"), b"").unwrap();
        // af-ZA sorts first by name but has fewer files than pl-PL.
        std::fs::create_dir_all(sys32.join("af-ZA")).unwrap();
        std::fs::write(sys32.join(r"af-ZA\setup.exe.mui"), b"").unwrap();
        std::fs::write(sys32.join(r"sr-Latn-RS\ntdll.dll.mui"), b"").unwrap();
        // de-DE has no .mui file, so it must be ignored.
        std::fs::write(sys32.join(r"de-DE\readme.txt"), b"").unwrap();
        // drivers is not a language tag, even if it has a .mui file.
        std::fs::write(sys32.join(r"drivers\fake.mui"), b"").unwrap();
        // Regular file shaped like a language tag must be ignored.
        std::fs::write(sys32.join("fr-FR"), b"").unwrap();

        assert_eq!(mui_languages(root.path()), ["pl-PL", "af-ZA", "en-US", "sr-Latn-RS"]);
        assert!(mui_languages(Path::new(r"C:\WindowCraft\no\such\mount")).is_empty());
    }
}
