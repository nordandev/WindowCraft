// Made by Nordan
//! Windows integration for the shell of the app: backdrop, accessibility
//! settings, taskbar progress, file dialogs and the console.

use std::path::PathBuf;
use std::sync::{Condvar, Mutex, MutexGuard, PoisonError};
use windows::UI::ViewManagement::UISettings;
use windows::Win32::Foundation::HWND;
use windows::Win32::Graphics::Dwm::{
    DWMSBT_MAINWINDOW, DWMWA_SYSTEMBACKDROP_TYPE, DWMWA_USE_IMMERSIVE_DARK_MODE, DwmExtendFrameIntoClientArea,
    DwmSetWindowAttribute,
};
use windows::Win32::UI::Controls::MARGINS;
use windows::Win32::System::Com::{
    CLSCTX_INPROC_SERVER, COINIT_APARTMENTTHREADED, CoCreateInstance, CoInitializeEx, CoTaskMemFree, CoUninitialize,
};
use windows::Win32::System::Console::{ATTACH_PARENT_PROCESS, AttachConsole};
use windows::Win32::UI::Accessibility::{HCF_HIGHCONTRASTON, HIGHCONTRASTW};
use windows::Win32::UI::Shell::Common::COMDLG_FILTERSPEC;
use windows::Win32::UI::Shell::{
    FileOpenDialog, FileSaveDialog, IFileOpenDialog, IFileSaveDialog, ITaskbarList3, SIGDN_FILESYSPATH, TBPF_INDETERMINATE,
    TBPF_NOPROGRESS, TBPF_NORMAL, TaskbarList,
};
use windows::Win32::UI::WindowsAndMessaging::{
    SPI_GETHIGHCONTRAST, SPI_GETWHEELSCROLLLINES, SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS, SystemParametersInfoW,
};
use windows::core::{BOOL, HSTRING, w};

/// Restricts runtime DLL lookups to System32. This binary is often started
/// elevated from a Downloads folder, where a planted DLL would otherwise load.
pub fn harden_dll_search() {
    use windows::Win32::System::LibraryLoader::{LOAD_LIBRARY_SEARCH_SYSTEM32, SetDefaultDllDirectories};
    // SAFETY: Takes a flag only. Failure leaves the default search order.
    unsafe {
        let _ = SetDefaultDllDirectories(LOAD_LIBRARY_SEARCH_SYSTEM32);
    }
}

/// Claims the single GUI instance, or hands this launch's arguments to the
/// running one, see `remote`. Two windows would otherwise fight over one
/// snapshot database.
pub fn claim_single_instance() -> Option<windowcraft_engine::win::HandleGuard> {
    use windows::Win32::Foundation::{ERROR_ALREADY_EXISTS, GetLastError};
    use windows::Win32::System::Threading::CreateMutexW;
    // SAFETY: The name is a static string. Ownership of the handle moves into
    // the guard, and GetLastError is read straight after the creating call.
    let mutex = unsafe { CreateMutexW(None, false, w!("Local\\WindowCraft.SingleInstance")) }.ok()?;
    // SAFETY: Reads this thread's last error.
    let existing = unsafe { GetLastError() } == ERROR_ALREADY_EXISTS;
    let guard = windowcraft_engine::win::HandleGuard(mutex);
    if !existing {
        return Some(guard);
    }
    // An older running version ignores the message and only comes forward.
    let _ = crate::remote::send(&crate::remote::Request::current());
    None
}

/// Connects a CLI invocation to the terminal that started it.
pub fn attach_parent_console() {
    // SAFETY: Takes no pointers. Failure just means there is no parent console.
    unsafe {
        let _ = AttachConsole(ATTACH_PARENT_PROCESS);
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Accessibility {
    pub animations: bool,
    pub transparency: bool,
    pub high_contrast: bool,
    pub light_theme: bool,
    /// Lines per mouse-wheel notch from the Windows mouse settings.
    pub wheel_lines: u32,
}

pub fn accessibility() -> Accessibility {
    let settings = UISettings::new().ok();
    let flag = |read: fn(&UISettings) -> windows::core::Result<bool>| {
        settings.as_ref().is_none_or(|settings| read(settings).unwrap_or(true))
    };

    let mut contrast = HIGHCONTRASTW { cbSize: size_of::<HIGHCONTRASTW>() as u32, ..Default::default() };
    // SAFETY: `contrast` has cbSize set and is valid for this request.
    let high_contrast = unsafe {
        SystemParametersInfoW(
            SPI_GETHIGHCONTRAST,
            contrast.cbSize,
            Some((&raw mut contrast).cast()),
            SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS(0),
        )
    }
    .is_ok()
        && contrast.dwFlags.contains(HCF_HIGHCONTRASTON);

    Accessibility {
        animations: flag(UISettings::AnimationsEnabled),
        transparency: flag(UISettings::AdvancedEffectsEnabled),
        high_contrast,
        light_theme: apps_use_light_theme(),
        wheel_lines: wheel_scroll_lines(),
    }
}

/// The primary monitor's work area (the screen without the taskbar) in
/// logical pixels, the unit window sizes are given in. The process is
/// per-monitor DPI aware, so the rectangle arrives in physical pixels.
pub fn work_area() -> Option<iced::Rectangle> {
    use windows::Win32::Foundation::RECT;
    use windows::Win32::Graphics::Gdi::{GetDC, GetDeviceCaps, LOGPIXELSX, ReleaseDC};
    use windows::Win32::UI::WindowsAndMessaging::SPI_GETWORKAREA;
    let mut area = RECT::default();
    // SAFETY: `area` is a valid RECT for this request.
    unsafe { SystemParametersInfoW(SPI_GETWORKAREA, 0, Some((&raw mut area).cast()), SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS(0)) }
        .ok()?;
    // SAFETY: The screen DC is released right after the one query.
    let dpi = unsafe {
        let screen = GetDC(None);
        let dpi = GetDeviceCaps(Some(screen), LOGPIXELSX);
        ReleaseDC(None, screen);
        dpi
    };
    let scale = if dpi > 0 { dpi as f32 / 96.0 } else { 1.0 };
    let logical = |value: i32| value as f32 / scale;
    let rect = iced::Rectangle {
        x: logical(area.left),
        y: logical(area.top),
        width: logical(area.right - area.left),
        height: logical(area.bottom - area.top),
    };
    (rect.width > 0.0 && rect.height > 0.0).then_some(rect)
}

/// Lines per wheel notch. "One screen at a time" reads as u32::MAX and is
/// capped by the caller; a failed query keeps the Windows default of 3.
fn wheel_scroll_lines() -> u32 {
    let mut lines: u32 = 3;
    // SAFETY: `lines` is a valid u32 for this request.
    let read = unsafe {
        SystemParametersInfoW(SPI_GETWHEELSCROLLLINES, 0, Some((&raw mut lines).cast()), SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS(0))
    };
    if read.is_ok() { lines } else { 3 }
}

fn apps_use_light_theme() -> bool {
    use windowcraft_engine::{RegPath, RegValue, RegistryScope};
    let Ok(path) = RegPath::parse(r"HKCU\Software\Microsoft\Windows\CurrentVersion\Themes\Personalize") else {
        return false;
    };
    matches!(RegistryScope::System.read(&path, "AppsUseLightTheme"), Ok(Some(RegValue::DWord(1))))
}

/// Whether a GPU that runs Direct3D 12 is present.
///
/// Without one, wgpu falls back to WARP, the software rasterizer of Direct3D,
/// which paints this interface more slowly than tiny-skia does, so the caller
/// picks tiny-skia instead. Virtual machines without 3D acceleration and the
/// Microsoft Basic Display Adapter end up there.
pub fn hardware_gpu() -> bool {
    use windows::Win32::Graphics::Direct3D::D3D_FEATURE_LEVEL_11_0;
    use windows::Win32::Graphics::Direct3D12::{D3D12CreateDevice, ID3D12Device};
    use windows::Win32::Graphics::Dxgi::{CreateDXGIFactory1, DXGI_ADAPTER_FLAG_SOFTWARE, IDXGIFactory1};
    /// PCI vendor id Microsoft uses for WARP and the Basic Render Driver.
    const MICROSOFT_VENDOR: u32 = 0x1414;

    // SAFETY: Creates a COM factory; the interface is released on drop.
    let Ok(factory) = (unsafe { CreateDXGIFactory1::<IDXGIFactory1>() }) else {
        return false;
    };
    for index in 0.. {
        // SAFETY: Enumeration ends at the first index without an adapter.
        let Ok(adapter) = (unsafe { factory.EnumAdapters1(index) }) else {
            break;
        };
        // SAFETY: `adapter` is a live interface.
        let Ok(description) = (unsafe { adapter.GetDesc1() }) else {
            continue;
        };
        let software = description.Flags & DXGI_ADAPTER_FLAG_SOFTWARE.0 as u32 != 0;
        if software || description.VendorId == MICROSOFT_VENDOR {
            continue;
        }
        // SAFETY: A null output pointer only asks whether a device could be
        // created on this adapter; nothing is created.
        let supported = unsafe {
            D3D12CreateDevice(&adapter, D3D_FEATURE_LEVEL_11_0, std::ptr::null_mut::<Option<ID3D12Device>>())
        };
        if supported.is_ok() {
            return true;
        }
    }
    false
}

/// Requests the Mica backdrop and dark title bar. Unsupported builds ignore it.
pub fn apply_backdrop(window: u64, dark: bool, mica: bool) {
    let hwnd = HWND(window as *mut core::ffi::c_void);
    let dark_flag = BOOL::from(dark);
    // SAFETY: `hwnd` is the live main window. Sizes match each attribute.
    unsafe {
        let _ = DwmSetWindowAttribute(
            hwnd,
            DWMWA_USE_IMMERSIVE_DARK_MODE,
            (&raw const dark_flag).cast(),
            size_of::<BOOL>() as u32,
        );
        if mica {
            // Extending the frame over the client area makes DWM honor the
            // alpha channel of whatever the renderer presents.
            let margins = MARGINS { cxLeftWidth: -1, cxRightWidth: -1, cyTopHeight: -1, cyBottomHeight: -1 };
            let _ = DwmExtendFrameIntoClientArea(hwnd, &margins);
            let backdrop = DWMSBT_MAINWINDOW;
            let _ = DwmSetWindowAttribute(
                hwnd,
                DWMWA_SYSTEMBACKDROP_TYPE,
                (&raw const backdrop).cast(),
                size_of_val(&backdrop) as u32,
            );
        }
    }
}

/// Hands job progress to one worker thread that updates the taskbar button.
///
/// Only the newest value waits, so a slow shell never builds up a backlog,
/// and an older value can never land after the `None` that ends a job.
struct TaskbarProgress {
    state: Mutex<TaskbarState>,
    changed: Condvar,
}

struct TaskbarState {
    /// Window and fraction to show next.
    next: Option<(u64, Option<f32>)>,
    /// A worker is running and looks at `next` once more before it ends.
    working: bool,
}

static TASKBAR: TaskbarProgress = TaskbarProgress::new();

impl TaskbarProgress {
    const fn new() -> Self {
        Self { state: Mutex::new(TaskbarState { next: None, working: false }), changed: Condvar::new() }
    }

    /// Held for a few assignments only, never during a shell call.
    fn lock(&self) -> MutexGuard<'_, TaskbarState> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Replaces the waiting value. Returns true when the caller has to start a worker.
    fn post(&self, window: u64, fraction: Option<f32>) -> bool {
        let mut state = self.lock();
        state.next = Some((window, fraction));
        self.changed.notify_one();
        !std::mem::replace(&mut state.working, true)
    }

    /// Shows values in order until a `None` with nothing newer behind it.
    fn run(&self, mut show: impl FnMut(u64, Option<f32>)) {
        let mut state = self.lock();
        loop {
            state = self.changed.wait_while(state, |state| state.next.is_none()).unwrap_or_else(PoisonError::into_inner);
            let Some((window, fraction)) = state.next.take() else { continue };
            drop(state);
            show(window, fraction);
            state = self.lock();
            if fraction.is_none() && state.next.is_none() {
                // Under the same lock as the check, so the next value starts a new worker.
                state.working = false;
                return;
            }
        }
    }
}

/// Mirrors job progress on the taskbar button without waiting for the shell.
/// The worker lives from the first value of a job to its `None`.
pub fn taskbar_progress(window: u64, fraction: Option<f32>) {
    if TASKBAR.post(window, fraction) {
        let worker = std::thread::Builder::new().name("taskbar".to_owned()).spawn(|| TASKBAR.run(show_progress));
        if worker.is_err() {
            // The next value tries again.
            TASKBAR.lock().working = false;
        }
    }
}

/// Enters COM for this one update. The worker then waits outside of an
/// apartment, which would have to pump messages for the whole job, and a
/// restarted Explorer gets a fresh `TaskbarList`.
fn show_progress(window: u64, fraction: Option<f32>) {
    let Some(_apartment) = Apartment::enter() else { return };
    let hwnd = HWND(window as *mut core::ffi::c_void);
    // SAFETY: `taskbar` stays on this thread and is released before the
    // apartment. `hwnd` is the main window; the calls fail harmlessly if it has gone.
    unsafe {
        let Ok(taskbar) = CoCreateInstance::<_, ITaskbarList3>(&TaskbarList, None, CLSCTX_INPROC_SERVER) else { return };
        let _ = taskbar.HrInit();
        match fraction {
            Some(value) if value > 0.0 => {
                let _ = taskbar.SetProgressState(hwnd, TBPF_NORMAL);
                let _ = taskbar.SetProgressValue(hwnd, (value * 1000.0) as u64, 1000);
            }
            Some(_) => {
                let _ = taskbar.SetProgressState(hwnd, TBPF_INDETERMINATE);
            }
            None => {
                let _ = taskbar.SetProgressState(hwnd, TBPF_NOPROGRESS);
            }
        }
    }
}

fn dialog_path(item: windows::Win32::UI::Shell::IShellItem) -> Option<PathBuf> {
    // SAFETY: `item` is live. The string is CoTaskMem-allocated and freed below.
    unsafe {
        let name = item.GetDisplayName(SIGDN_FILESYSPATH).ok()?;
        let text = name.to_string().ok();
        CoTaskMemFree(Some(name.0.cast()));
        text.map(PathBuf::from)
    }
}

/// COM on a worker thread, left again on drop.
struct Apartment;

impl Apartment {
    fn enter() -> Option<Self> {
        // SAFETY: Each successful initialization is balanced on this worker thread.
        unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED).ok().ok()? };
        Some(Self)
    }
}

impl Drop for Apartment {
    fn drop(&mut self) {
        // SAFETY: The guard stays on the thread that initialized COM.
        unsafe { CoUninitialize() };
    }
}

enum OpenMode<'a> {
    File(&'a str, &'a str),
    Multiple(&'a str, &'a str),
    Folder,
}

fn open_paths(title: &str, mode: OpenMode<'_>) -> Option<Vec<PathBuf>> {
    use windows::Win32::UI::Shell::{
        FOS_ALLOWMULTISELECT, FOS_DONTADDTORECENT, FOS_FILEMUSTEXIST, FOS_FORCEFILESYSTEM, FOS_PICKFOLDERS,
    };
    let _apartment = Apartment::enter()?;
    // SAFETY: All COM objects stay on this thread. The filter strings live through Show.
    unsafe {
        let dialog: IFileOpenDialog = CoCreateInstance(&FileOpenDialog, None, CLSCTX_INPROC_SERVER).ok()?;
        let (name, spec);
        if let OpenMode::File(label, pattern) | OpenMode::Multiple(label, pattern) = mode {
            name = HSTRING::from(label);
            spec = HSTRING::from(pattern);
            let filter = [COMDLG_FILTERSPEC {
                pszName: windows::core::PCWSTR(name.as_ptr()),
                pszSpec: windows::core::PCWSTR(spec.as_ptr()),
            }];
            dialog.SetFileTypes(&filter).ok()?;
        }
        let multiple = matches!(mode, OpenMode::Multiple(..));
        if multiple || matches!(mode, OpenMode::Folder) {
            let options = dialog.GetOptions().ok()? | FOS_DONTADDTORECENT | FOS_FORCEFILESYSTEM;
            let specific = if multiple { FOS_ALLOWMULTISELECT | FOS_FILEMUSTEXIST } else { FOS_PICKFOLDERS };
            dialog.SetOptions(options | specific).ok()?;
        }
        dialog.SetTitle(&HSTRING::from(title)).ok()?;
        dialog.Show(None).ok()?;
        if !multiple {
            return Some(vec![dialog_path(dialog.GetResult().ok()?)?]);
        }
        let items = dialog.GetResults().ok()?;
        let count = items.GetCount().ok()?;
        Some((0..count).filter_map(|index| items.GetItemAt(index).ok().and_then(dialog_path)).collect())
    }
}

pub async fn pick_open_file(title: &'static str, label: &'static str, pattern: &'static str) -> Option<PathBuf> {
    tokio::task::spawn_blocking(move || open_paths(title, OpenMode::File(label, pattern))?.pop()).await.ok().flatten()
}

pub async fn pick_open_files(title: String, label: String, pattern: String) -> Vec<PathBuf> {
    tokio::task::spawn_blocking(move || open_paths(&title, OpenMode::Multiple(&label, &pattern)))
        .await.ok().flatten().unwrap_or_default()
}

pub async fn pick_folder(title: &'static str) -> Option<PathBuf> {
    tokio::task::spawn_blocking(move || open_paths(title, OpenMode::Folder)?.pop()).await.ok().flatten()
}

/// Shows the system save dialog on a dedicated STA thread.
pub async fn pick_save_file(title: &'static str, default_name: &'static str) -> Option<PathBuf> {
    let task = tokio::task::spawn_blocking(move || {
        let _apartment = Apartment::enter()?;
        // SAFETY: The dialog lives in this apartment and its arguments outlive each call.
        unsafe {
            let dialog: IFileSaveDialog = CoCreateInstance(&FileSaveDialog, None, CLSCTX_INPROC_SERVER).ok()?;
            dialog.SetFileName(&HSTRING::from(default_name)).ok()?;
            dialog.SetTitle(&HSTRING::from(title)).ok()?;
            if let Some(ext) = std::path::Path::new(default_name).extension() {
                dialog.SetDefaultExtension(&HSTRING::from(ext)).ok()?;
            }
            dialog.Show(None).ok()?;
            dialog_path(dialog.GetResult().ok()?)
        }
    });
    task.await.ok().flatten()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn accessibility_settings_are_readable() {
        let _ = accessibility();
    }

    #[test]
    fn single_instance_mutex_blocks_second_caller_until_dropped() {
        // A running WindowCraft already owns the mutex.
        let Some(first) = claim_single_instance() else { return };
        assert!(claim_single_instance().is_none());
        drop(first);
        assert!(claim_single_instance().is_some());
    }

    #[test]
    fn backdrop_and_taskbar_progress_tolerate_null_window_handle() {
        apply_backdrop(0, true, true);
        apply_backdrop(0, false, false);
        // Direct calls, because the worker may skip values.
        show_progress(0, Some(0.5));
        show_progress(0, Some(0.0));
        show_progress(0, None);
    }

    #[test]
    fn the_taskbar_worker_skips_to_the_newest_value_and_ends_with_the_job() {
        let taskbar = TaskbarProgress::new();
        assert!(taskbar.post(1, Some(0.0)), "the first value needs a worker");
        assert!(!taskbar.post(1, Some(0.4)), "later values use the same one");
        let mut shown = Vec::new();
        taskbar.run(|window, fraction| {
            shown.push((window, fraction));
            // What the job reports while the shell is busy with this value.
            if fraction == Some(0.4) {
                assert!(!taskbar.post(1, Some(0.5)));
                assert!(!taskbar.post(1, Some(0.9)));
            } else if fraction == Some(0.9) {
                assert!(!taskbar.post(1, None));
            }
        });
        assert_eq!(shown, [(1, Some(0.4)), (1, Some(0.9)), (1, None)]);
        assert!(taskbar.post(1, Some(0.0)), "the next job starts a new worker");
    }

    #[test]
    fn a_job_that_starts_while_the_last_one_clears_keeps_the_worker() {
        let taskbar = TaskbarProgress::new();
        taskbar.post(1, None);
        let mut shown = Vec::new();
        taskbar.run(|_, fraction| {
            shown.push(fraction);
            if shown.len() < 3 {
                assert!(!taskbar.post(1, if shown.len() == 1 { Some(0.2) } else { None }));
            }
        });
        assert_eq!(shown, [None, Some(0.2), None]);
    }

    #[test]
    fn a_waiting_taskbar_worker_never_goes_back_and_always_clears() {
        let taskbar = TaskbarProgress::new();
        let shown = std::thread::scope(|scope| {
            let worker = scope.spawn(|| {
                let mut shown = Vec::new();
                taskbar.run(|_, fraction| shown.push(fraction));
                shown
            });
            for step in 1..=1000_u16 {
                taskbar.post(1, Some(f32::from(step) / 1000.0));
            }
            taskbar.post(1, None);
            worker.join().unwrap()
        });
        assert_eq!(shown.last(), Some(&None));
        assert!(shown.iter().flatten().is_sorted());
        assert!(!taskbar.lock().working);
    }
}
