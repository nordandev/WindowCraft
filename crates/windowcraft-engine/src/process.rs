// Made by Nordan
//! Child processes, used only where Windows exposes no public API.
//!
//! Binaries are addressed by absolute path, windows stay hidden, and a guard
//! kills the child if the caller is cancelled or unwinds.

use crate::error::{EngineError, Result};
use crate::jobs::CancelToken;
use std::io::{BufRead, BufReader, Read};
use std::os::windows::process::CommandExt;
use std::path::Path;
use std::process::{Child, Command, Stdio};
use std::collections::VecDeque;
use std::sync::mpsc::{SyncSender, sync_channel};
use std::time::{Duration, Instant};

const CREATE_NO_WINDOW: u32 = 0x0800_0000;
const OUTPUT_LINES: usize = 256;

struct KillOnDrop(Child);

impl Drop for KillOnDrop {
    fn drop(&mut self) {
        // Reaping a child that already exited is harmless, so both results
        // can be ignored.
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Output {
    pub code: i32,
    pub text: String,
}

/// Decodes console output, which may be UTF-16 (`sfc`) or the OEM code page,
/// and text files such as driver INFs, which may be UTF-16 with a byte order
/// mark.
pub fn decode(bytes: &[u8]) -> String {
    if let Some(body) = bytes.strip_prefix(&[0xFF, 0xFE]) {
        let units: Vec<u16> = body.as_chunks::<2>().0.iter().map(|pair| u16::from_le_bytes(*pair)).collect();
        return String::from_utf16_lossy(&units);
    }
    let looks_utf16 = bytes.len() >= 2 && bytes.iter().skip(1).step_by(2).take(32).filter(|&&b| b == 0).count() > 8;
    if looks_utf16 {
        let units: Vec<u16> = bytes.as_chunks::<2>().0.iter().map(|pair| u16::from_le_bytes(*pair)).collect();
        String::from_utf16_lossy(&units)
    } else {
        let bytes = bytes.strip_prefix(&[0xef, 0xbb, 0xbf]).unwrap_or(bytes);
        if let Ok(text) = std::str::from_utf8(bytes) {
            return text.to_owned();
        }
        use windows::Win32::Globalization::{CP_OEMCP, MULTI_BYTE_TO_WIDE_CHAR_FLAGS, MultiByteToWideChar};
        let mut wide = vec![0; bytes.len()];
        // SAFETY: Both slices are valid for their full length throughout conversion.
        let count = unsafe { MultiByteToWideChar(CP_OEMCP, MULTI_BYTE_TO_WIDE_CHAR_FLAGS(0), bytes, Some(&mut wide)) };
        if count > 0 {
            String::from_utf16_lossy(&wide[..count as usize])
        } else {
            String::from_utf8_lossy(bytes).into_owned()
        }
    }
}

fn pump(stream: impl Read + Send + 'static, lines: SyncSender<String>) {
    std::thread::spawn(move || {
        let mut reader = BufReader::new(stream);
        let mut buffer = Vec::new();
        let mut wide = None;
        loop {
            buffer.clear();
            let Ok(size) = reader.read_until(b'\n', &mut buffer) else { break };
            if size == 0 {
                break;
            }
            let utf16 = *wide.get_or_insert_with(|| buffer.starts_with(&[0xff, 0xfe])
                || buffer.get(1) == Some(&0) || buffer.windows(2).any(|pair| pair == b"\r\0"));
            if utf16 {
                // read_until stops halfway through U+000A. A low byte of
                // another code unit must not split that unit or the next line.
                loop {
                    if !buffer.len().is_multiple_of(2) {
                        let mut high = [0];
                        if reader.read_exact(&mut high).is_err() { break; }
                        buffer.push(high[0]);
                    }
                    if buffer.ends_with(b"\n\0") || !matches!(reader.read_until(b'\n', &mut buffer), Ok(1..)) {
                        break;
                    }
                }
            }
            let text = if utf16 {
                let body = buffer.strip_prefix(&[0xff, 0xfe]).unwrap_or(&buffer);
                let units: Vec<_> = body.as_chunks::<2>().0.iter().map(|pair| u16::from_le_bytes(*pair)).collect();
                String::from_utf16_lossy(&units)
            } else {
                decode(&buffer)
            };
            let line = text.trim();
            if !line.is_empty() && lines.send(line.to_owned()).is_err() {
                break;
            }
        }
    });
}

/// Runs a program to completion, streaming output lines to `on_line`.
pub fn run(
    program: &Path,
    args: &[&str],
    cancel: &CancelToken,
    timeout: Duration,
    on_line: impl FnMut(&str),
) -> Result<Output> {
    run_with_env(program, args, &[], cancel, timeout, on_line)
}

/// Like `run`, with extra environment variables for the child.
pub fn run_with_env(
    program: &Path,
    args: &[&str],
    env: &[(&str, &str)],
    cancel: &CancelToken,
    timeout: Duration,
    on_line: impl FnMut(&str),
) -> Result<Output> {
    run_child(program, args, env, cancel, timeout, on_line, |_| {})
}

fn run_child(
    program: &Path,
    args: &[&str],
    env: &[(&str, &str)],
    cancel: &CancelToken,
    timeout: Duration,
    mut on_line: impl FnMut(&str),
    mut on_wait: impl FnMut(u32),
) -> Result<Output> {
    let name = program.file_name().map_or_else(|| program.display().to_string(), |n| n.to_string_lossy().into_owned());
    let child = Command::new(program)
        .args(args)
        .envs(env.iter().copied())
        .creation_flags(CREATE_NO_WINDOW)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|error| EngineError::io(name.clone(), error))?;
    let mut child = KillOnDrop(child);

    let (sender, receiver) = sync_channel(OUTPUT_LINES);
    if let Some(stdout) = child.0.stdout.take() {
        pump(stdout, sender.clone());
    }
    if let Some(stderr) = child.0.stderr.take() {
        pump(stderr, sender);
    }

    let started = Instant::now();
    let mut tail = VecDeque::with_capacity(OUTPUT_LINES);
    let mut record = |line: String| {
        on_line(&line);
        if tail.len() == OUTPUT_LINES {
            tail.pop_front();
        }
        tail.push_back(line);
    };
    loop {
        for line in receiver.try_iter().take(OUTPUT_LINES) {
            record(line);
        }
        if let Some(status) = child.0.try_wait().map_err(|error| EngineError::io(name.clone(), error))? {
            // Some installers leave a descendant holding an inherited pipe.
            while let Ok(line) = receiver.recv_timeout(Duration::from_millis(250)) {
                record(line);
                cancel.check()?;
                if started.elapsed() > timeout {
                    return Err(EngineError::Process { program: name, code: -1, detail: "output timed out".into() });
                }
            }
            return Ok(Output { code: status.code().unwrap_or(-1), text: tail.make_contiguous().join("\n") });
        }
        if cancel.is_cancelled() {
            return Err(EngineError::Cancelled);
        }
        if started.elapsed() > timeout {
            return Err(EngineError::Process {
                program: name,
                code: -1,
                detail: format!("timed out after {} seconds", timeout.as_secs()),
            });
        }
        on_wait(child.0.id());
        std::thread::sleep(Duration::from_millis(25));
    }
}

#[derive(Default)]
struct CleanupDialog {
    direct_ui: bool,
    link: bool,
    progress: bool,
    buttons: usize,
    button_id: i32,
}

impl CleanupDialog {
    fn observe(&mut self, class: &[u16], id: i32) {
        if class.iter().copied().eq("Button".encode_utf16()) {
            self.buttons += 1;
            self.button_id = id;
        } else if class.iter().copied().eq("SysLink".encode_utf16()) {
            self.link = true;
        } else if class.iter().copied().eq("DirectUIHWND".encode_utf16()) {
            self.direct_ui = true;
        } else if class.iter().copied().eq("msctls_progress32".encode_utf16()) {
            self.progress = true;
        }
    }

    fn is_report(&self) -> bool {
        use windows::Win32::UI::WindowsAndMessaging::IDOK;
        self.link && !self.progress && self.buttons == 1
            && (self.button_id == IDOK.0 || (self.direct_ui && self.button_id == 0))
    }
}

/// /VERYLOWDISK can leave its final space report open indefinitely. Only
/// acknowledge the dialog with a link and a single OK button in our child.
pub(crate) fn disk_cleanup(drive: &str, cancel: &CancelToken, timeout: Duration) -> Result<()> {
    use windows::Win32::Foundation::{HWND, LPARAM, WPARAM};
    use windows::Win32::UI::Controls::TDM_CLICK_BUTTON;
    use windows::Win32::UI::WindowsAndMessaging::{
        EnumChildWindows, EnumWindows, GetClassNameW, GetDlgCtrlID, GetWindowThreadProcessId,
        IDOK, IsWindowVisible, PostMessageW, WM_COMMAND,
    };
    use windows::core::{BOOL, w};

    unsafe extern "system" fn check_control(control: HWND, data: LPARAM) -> BOOL {
        let mut class = [0u16; 32];
        // SAFETY: EnumChildWindows runs synchronously. Its caller lends the
        // dialog to this callback for the duration of the enumeration.
        unsafe {
            if IsWindowVisible(control).as_bool() {
                let len = GetClassNameW(control, &mut class);
                let dialog = &mut *(data.0 as *mut CleanupDialog);
                dialog.observe(&class[..len as usize], GetDlgCtrlID(control));
            }
        }
        BOOL::from(true)
    }

    unsafe extern "system" fn check_window(window: HWND, pid: LPARAM) -> BOOL {
        let mut owner = 0;
        let mut class = [0u16; 32];
        // SAFETY: EnumWindows supplied the handle. The output buffers and
        // dialog outlive enumeration. Neither posted message carries a pointer.
        unsafe {
            GetWindowThreadProcessId(window, Some(&mut owner));
            if owner != pid.0 as u32 || !IsWindowVisible(window).as_bool() {
                return BOOL::from(true);
            }
            let len = GetClassNameW(window, &mut class);
            if &class[..len as usize] != w!("#32770").as_wide() {
                return BOOL::from(true);
            }
            let mut dialog = CleanupDialog::default();
            let _ = EnumChildWindows(Some(window), Some(check_control), LPARAM(&raw mut dialog as isize));
            if dialog.is_report() {
                // TaskDialog nests the button under DirectUIHWND with control
                // ID zero. Address the dialog's logical OK button instead.
                let message = if dialog.direct_ui { TDM_CLICK_BUTTON.0 as u32 } else { WM_COMMAND };
                let _ = PostMessageW(Some(window), message, WPARAM(IDOK.0 as usize), LPARAM(0));
                return BOOL::from(false);
            }
        }
        BOOL::from(true)
    }

    let program = crate::win::system32("cleanmgr.exe");
    let mut last_check = Instant::now();
    let output = run_child(&program, &["/d", drive, "/VERYLOWDISK"], &[], cancel, timeout, |_| {}, |pid| {
        if last_check.elapsed() >= Duration::from_secs(1) {
            last_check = Instant::now();
            // SAFETY: The callback receives only the ID of the running child.
            let _ = unsafe { EnumWindows(Some(check_window), LPARAM(pid as isize)) };
        }
    })?;
    check_exit(&program, output).map(drop)
}

/// Runs a program and treats any non-zero exit as failure.
pub fn run_ok(program: &Path, args: &[&str], cancel: &CancelToken, timeout: Duration) -> Result<String> {
    let output = run(program, args, cancel, timeout, |_| {})?;
    check_exit(program, output)
}

fn check_exit(program: &Path, output: Output) -> Result<String> {
    if output.code != 0 {
        return Err(EngineError::Process {
            program: program.display().to_string(),
            code: output.code,
            detail: output.text.lines().last().unwrap_or_default().to_owned(),
        });
    }
    Ok(output.text)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::win::system32;

    #[test]
    fn cleanup_accepts_only_the_completion_report() {
        let mut dialog = CleanupDialog::default();
        dialog.observe(&"Button".encode_utf16().collect::<Vec<_>>(), 0);
        dialog.observe(&"SysLink".encode_utf16().collect::<Vec<_>>(), 0);
        assert!(!dialog.is_report());
        dialog.observe(&"DirectUIHWND".encode_utf16().collect::<Vec<_>>(), 0);
        assert!(dialog.is_report());
        dialog.observe(&"Button".encode_utf16().collect::<Vec<_>>(), 2);
        assert!(!dialog.is_report());

        let mut classic = CleanupDialog::default();
        classic.observe(&"Button".encode_utf16().collect::<Vec<_>>(), 1);
        assert!(!classic.is_report());
        classic.observe(&"SysLink".encode_utf16().collect::<Vec<_>>(), 0);
        assert!(classic.is_report());
        classic.observe(&"msctls_progress32".encode_utf16().collect::<Vec<_>>(), 1006);
        assert!(!classic.is_report());
    }

    #[test]
    fn captures_output_and_exit_code() {
        let cmd = system32("cmd.exe");
        let cancel = CancelToken::new();
        let output = run(&cmd, &["/c", "echo hello & exit 3"], &cancel, Duration::from_secs(10), |_| {}).unwrap();
        assert_eq!(output.code, 3);
        assert!(output.text.contains("hello"));
    }

    #[test]
    fn nonzero_exit_is_an_error_for_run_ok() {
        let cmd = system32("cmd.exe");
        let result = run_ok(&cmd, &["/c", "exit 1"], &CancelToken::new(), Duration::from_secs(10));
        assert!(matches!(result, Err(EngineError::Process { code: 1, .. })));
    }

    #[test]
    fn timeout_kills_the_child() {
        let ping = system32("ping.exe");
        let started = Instant::now();
        let result = run(&ping, &["-n", "30", "127.0.0.1"], &CancelToken::new(), Duration::from_millis(300), |_| {});
        assert!(matches!(result, Err(EngineError::Process { .. })));
        assert!(started.elapsed() < Duration::from_secs(5));
    }

    #[test]
    fn cancellation_kills_the_child_promptly() {
        let ping = system32("ping.exe");
        let cancel = CancelToken::new();
        let trigger = cancel.clone();
        std::thread::spawn(move || {
            std::thread::sleep(Duration::from_millis(100));
            trigger.cancel();
        });
        let started = Instant::now();
        let result = run(&ping, &["-n", "30", "127.0.0.1"], &cancel, Duration::from_secs(60), |_| {});
        assert!(matches!(result, Err(EngineError::Cancelled)));
        assert!(started.elapsed() < Duration::from_secs(5));
    }

    #[test]
    fn missing_program_is_reported() {
        let result = run(Path::new(r"C:\no\such.exe"), &[], &CancelToken::new(), Duration::from_secs(1), |_| {});
        assert!(result.unwrap_err().is_not_found());
    }

    #[test]
    fn utf16_lines_stay_aligned_and_no_lines_are_dropped() {
        let text = "Łódź\r\nĄĆĘ 2\nA\n".repeat(200);
        let bytes: Vec<_> = std::iter::once(0xfeff).chain(text.encode_utf16()).flat_map(u16::to_le_bytes).collect();
        let (sender, receiver) = sync_channel(2);
        pump(std::io::Cursor::new(bytes), sender);
        assert_eq!(receiver.into_iter().collect::<Vec<_>>(), text.lines().collect::<Vec<_>>());
    }

    #[test]
    fn utf16_output_is_decoded() {
        let bytes: Vec<u8> = "Verification complete".encode_utf16().flat_map(u16::to_le_bytes).collect();
        assert_eq!(decode(&bytes), "Verification complete");
        assert_eq!(decode(b"plain"), "plain");
    }
}
