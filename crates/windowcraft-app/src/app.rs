// Made by Nordan
//! Application state and message handling.

mod extensions_page;
mod iso_page;
mod job_runner;
mod apps_page;
mod tweaks_page;
mod system_page;
mod time_machine_page;
mod inspector_page;
mod settings_page;

pub use extensions_page::ExtensionMessage;
pub use iso_page::IsoMessage;
pub use apps_page::AppsMessage;
pub use tweaks_page::TweaksMessage;
pub use system_page::SystemMessage;
pub use time_machine_page::TimeMachineMessage;
pub use inspector_page::InspectorPageMessage;
pub use settings_page::SettingsMessage;

use crate::actions::{self, detect_all, detect_options};
use crate::i18n::{self, Language, Msg, format_1, format_2, t};
use crate::platform::{self, Accessibility};
use crate::settings::{self, CheckInterval, Settings, UpdateMode};
use crate::theme::{INSPECTOR_WIDTH, NAV_ROW_HEIGHT, Palette};
use iced::futures::stream;
use iced::keyboard::{self, Key, Modifiers, key};
use iced::{Event, Point, Subscription, Task, event, mouse, widget, window};
use std::collections::{BTreeMap, BTreeSet};
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Instant;
use windowcraft_config::{
    Answers, Area, Catalog, CleanScope, Depth, Feature, Goal, NativeOp, PresetName, Profile, ResolvedProfile, SearchHit, SearchKind,
    StartPlan, Tweak, TweakKind,
};
use windowcraft_engine::app_update::{self, Release};
use windowcraft_engine::autoruns::{self, AutorunEntry};
use windowcraft_engine::cleaner::{self, CleanTarget, OrphanCandidate, ScanResult};
use windowcraft_engine::dns_bench::{self, BenchResult, Target};
use windowcraft_engine::error::Result as EngineResult;
use windowcraft_engine::fixes;
use windowcraft_engine::gaming::{self, InterruptPriority, PciDevice, TimerResolution};
use windowcraft_engine::jobs::{self, CancelToken, JobContext, JobEvent, JobFailure, LogRing};
use windowcraft_engine::extensions::{self, Installed, Listing};
use windowcraft_engine::packages::{self, PackageManager};
use windowcraft_engine::snapshot::{ChangeRecord, Session};
use windowcraft_engine::sysinfo::{self, SystemInfo};
use windowcraft_engine::{Detection, Drift, Engine, EngineError, InspectRow, RegPath, TweakAction};
use windowcraft_iso::usb::{DiskFacts, DiskIdentity};
use windowcraft_iso::groups::{self, Mode};
use windowcraft_iso::recipe::{self, Compression, Recipe};
use windowcraft_iso::{BuildRequest, ImageInfo, IsoError, ResumeChanges, ResumeInfo, builder, msdownload, pipeline, usb};
use windowcraft_physics::{Axis, DragGesture, MotionMode, Timeline, rubberband};

pub const NAV: usize = 0;
pub const DRAWER: usize = 1;
pub const DOCK: usize = 2;
pub const TAB: usize = 3;
pub const ACCORDION: usize = 4;
/// How open the sidebar is: 0 is the rail of icons, 1 the full width.
pub const RAIL: usize = 5;
pub const DNS_BARS: usize = 6;
const LOG_LINES_SHOWN: usize = 40;
pub(crate) const DNS_ROUNDS: u16 = 6;

/// Motion smaller than this, in logical pixels, is not drawn differently.
const VISIBLE_PIXEL: f64 = 0.25;
/// Bars in the DNS benchmark are about this wide at full length.
pub(crate) const DNS_BAR_PIXELS: f64 = 520.0;

/// Below this release speed the drawer settles by position instead.
const FLICK_THRESHOLD: f64 = 60.0;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Page {
    Applications,
    Tweaks,
    System,
    Updates,
    Iso,
    TimeMachine,
    Inspector,
    /// Optional tools, each installed on its own. Last in the sidebar.
    Extensions,
    /// Opened from the gear at the bottom of the sidebar, so not in `ALL`.
    Settings,
}

impl Page {
    pub const ALL: [Self; 8] = [
        Self::Applications,
        Self::Tweaks,
        Self::System,
        Self::Updates,
        Self::Iso,
        Self::TimeMachine,
        Self::Inspector,
        Self::Extensions,
    ];

    pub fn title_in(self, lang: Language) -> &'static str {
        match self {
            Self::Applications => t(lang, Msg::PageApplications),
            Self::Tweaks => t(lang, Msg::PageTweaks),
            Self::System => t(lang, Msg::PageSystem),
            Self::Updates => t(lang, Msg::PageUpdates),
            Self::Iso => t(lang, Msg::PageIso),
            Self::Extensions => t(lang, Msg::PageExtensions),
            Self::TimeMachine => t(lang, Msg::PageTimeMachine),
            Self::Inspector => t(lang, Msg::PageInspector),
            Self::Settings => t(lang, Msg::PageSettings),
        }
    }

    /// Position in the sidebar. Settings comes after every listed page.
    pub(crate) fn index(self) -> usize {
        Self::ALL.iter().position(|page| *page == self).unwrap_or(Self::ALL.len())
    }

    /// The tip this page shows on its first visit. Settings has none.
    pub fn area(self) -> Option<Area> {
        Some(match self {
            Self::Applications => Area::Applications,
            Self::Tweaks => Area::Tweaks,
            Self::System => Area::System,
            Self::Updates => Area::Updates,
            Self::Iso => Area::Iso,
            Self::TimeMachine => Area::TimeMachine,
            Self::Inspector => Area::Inspector,
            Self::Extensions => Area::Extensions,
            Self::Settings => return None,
        })
    }

    pub fn of_area(area: Area) -> Self {
        match area {
            Area::Applications => Self::Applications,
            Area::Tweaks => Self::Tweaks,
            Area::System => Self::System,
            Area::Updates => Self::Updates,
            Area::Iso => Self::Iso,
            Area::TimeMachine => Self::TimeMachine,
            Area::Inspector => Self::Inspector,
            Area::Extensions => Self::Extensions,
        }
    }
}

impl std::str::FromStr for Page {
    type Err = String;

    fn from_str(value: &str) -> Result<Self, Self::Err> {
        match value.to_ascii_lowercase().as_str() {
            "applications" | "apps" => Ok(Self::Applications),
            "tweaks" => Ok(Self::Tweaks),
            "system" => Ok(Self::System),
            "updates" => Ok(Self::Updates),
            "iso" => Ok(Self::Iso),
            "extensions" | "misc" => Ok(Self::Extensions),
            "timemachine" => Ok(Self::TimeMachine),
            "inspector" => Ok(Self::Inspector),
            "settings" => Ok(Self::Settings),
            other => Err(format!(
                "unknown module '{other}'; expected applications, tweaks, system, updates, iso, timemachine, inspector, extensions or settings"
            )),
        }
    }
}

/// Where the window opens, from `--open` and `--inspect`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StartView {
    pub page: Page,
    pub inspect: Option<String>,
    /// Selection loaded from `--config` or `--preset`, ready to review.
    pub profile: Option<ResolvedProfile>,
    /// Detected once at startup, see `i18n::detect_language`.
    pub language: Language,
    /// The window is transparent and shows Mica, which only tiny-skia can do.
    pub mica: bool,
    /// Started without `--open`, `--inspect`, `--config` or `--preset`, so
    /// the first-start questions and page tips may show. A deep link drives
    /// screenshots and tests, and nothing should cover what it opens.
    pub guided: bool,
}

impl Default for StartView {
    fn default() -> Self {
        Self { page: Page::Applications, inspect: None, profile: None, language: Language::En, mica: false, guided: false }
    }
}

/// Screens of the first-start questions: four questions and the summary.
pub const WIZARD_STEPS: usize = 5;
pub const SUMMARY_STEP: usize = WIZARD_STEPS - 1;

/// The open question screens.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Wizard {
    pub step: usize,
    pub answers: Answers,
}

/// What a press on a question screen means.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Onboard {
    Goal(Goal),
    KeepFiles(bool),
    BuildIso(bool),
    Depth(Depth),
    Back,
    Skip,
    Start,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum TweakTab {
    Essential,
    Advanced,
    Preferences,
    Appx,
}

impl TweakTab {
    pub const ALL: [Self; 4] = [Self::Essential, Self::Advanced, Self::Preferences, Self::Appx];

    pub fn title_in(self, lang: Language) -> &'static str {
        match self {
            Self::Essential => t(lang, Msg::TabEssential),
            Self::Advanced => t(lang, Msg::TabAdvanced),
            Self::Preferences => t(lang, Msg::TabPreferences),
            Self::Appx => t(lang, Msg::TabAppx),
        }
    }

    pub(crate) fn index(self) -> usize {
        Self::ALL.iter().position(|tab| *tab == self).unwrap_or(0)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum InspectorTab {
    Interrupts,
    Display,
    Autoruns,
    Cleaner,
    Dns,
}

impl InspectorTab {
    pub const ALL: [Self; 5] = [Self::Interrupts, Self::Display, Self::Autoruns, Self::Cleaner, Self::Dns];

    pub fn title_in(self, lang: Language) -> &'static str {
        match self {
            Self::Interrupts => t(lang, Msg::TabMsiMode),
            Self::Display => t(lang, Msg::TabDisplay),
            Self::Autoruns => t(lang, Msg::TabAutoruns),
            Self::Cleaner => t(lang, Msg::TabCleaner),
            Self::Dns => t(lang, Msg::TabDns),
        }
    }

    pub(crate) fn index(self) -> usize {
        Self::ALL.iter().position(|tab| *tab == self).unwrap_or(0)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Appearance {
    System,
    Dark,
    Light,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Inspected {
    Tweak(String),
    App(String),
    Feature(String),
    Appx(String),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ExitAction {
    Close,
    Relaunch,
    Update(PathBuf),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Confirm {
    DiscardQueue(ExitAction),
    DisableUpdates,
    RollbackSession(u64),
    EraseDisk { number: u32, disk: DiskIdentity },
    /// Discards a mounted image an earlier ISO build left behind.
    IsoRecover,
    IsoReview { disk: Option<(u32, DiskIdentity)>, groups: Vec<String> },
    IsoResume(ResumeChanges),
    IrreversibleTweak(String),
    ReviewTweaks(Vec<String>),
    RunAction(String),
    RemoveAppx(Vec<String>),
    RunFeature(String),
    QuitDuringJob,
}

/// An on/off option of the ISO build.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum IsoFlag {
    CompactInstall,
    Turbo,
    RemoveRedundant,
    OmitNetfx3,
    EnableNetfx3,
    ShrinkBoot,
    LocalAccount,
    DarkMode,
    PauseUpdates,
    InjectDrivers,
    BundleApps,
    KeepWork,
}

/// The removal groups a Custom build starts from.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum IsoStart {
    Nothing,
    Lite,
    Core,
}

#[derive(Debug, Clone)]
pub struct ChangeView {
    pub record: ChangeRecord,
    pub live: String,
}

/// Where the check for a newer WindowCraft stands.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum AppUpdate {
    NotChecked,
    Checking,
    Newest,
    Available(Release),
    /// The setup of this release is being downloaded.
    Downloading(Release),
    Failed(String),
}

#[derive(Debug, Clone)]
pub enum Message {
    // Window, input and navigation
    Frame(Instant),
    WindowOpened(window::Id),
    /// A second launch handed over its command line, see `remote`.
    Remote(crate::remote::Request),
    WindowHandle(u64),
    Navigate(Page),
    Keyboard(keyboard::Event),
    Query(String),
    SearchSelected(SearchKind, String),
    CycleAppearance,
    SystemThemeChanged,
    Relaunch,
    /// Folds the sidebar to its rail or opens it again.
    ToggleSidebar,
    /// Opens the sidebar if it is folded and puts the cursor in the search field.
    FocusSearch,
    CloseRequested,
    /// Opens a link or file in its default program.
    Launch(String),
    ExportReport,
    // Pages
    Apps(AppsMessage),
    Tweaks(TweaksMessage),
    System(SystemMessage),
    Iso(IsoMessage),
    Extension(ExtensionMessage),
    TimeMachine(TimeMachineMessage),
    InspectorPage(InspectorPageMessage),
    Settings(SettingsMessage),
    // Banners
    DismissNotice,
    RepairDrift,
    /// Closes the drift banner until the drift list changes.
    DismissDrift,
    // Drawer
    GripEnter,
    GripExit,
    GripPressed,
    Pointer(Point),
    PointerUp,
    PointerLost,
    Inspect(Inspected),
    /// Rows for the item they were read for; a late answer for another one is dropped.
    InspectResult(Inspected, Result<(Vec<InspectRow>, bool), String>),
    CloseInspector,
    // Jobs and dialogs
    Job(JobEvent),
    CancelJob,
    Ask(Confirm),
    Answer(bool),
    Notice(String),
    // Onboarding and page tips
    Onboarding(Onboard),
    /// "Next" on a tip: this page's tip is seen, and the next page with an
    /// unseen tip opens. On the last one the button reads "Done" and only closes.
    TipNext,
    /// "Don't show again" on a tip: no more tips.
    TipNever,
    /// A press outside the tip, Escape or a page change: closed, nothing saved.
    TipDismiss,
}

/// A selection that a job consumes when it succeeds.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Queue {
    Apps,
    Tweaks,
    Appx,
    Features,
}

/// What a job does, for the follow-up work when it ends. The label is only
/// for display and changes with the language.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum JobKind {
    #[default]
    Other,
    Dns,
    /// Builds, resumes or cleans up an ISO workspace.
    IsoBuild,
    /// Installs, updates or removes an extension; the installed list is read
    /// again when it ends.
    ExtensionChange,
    /// Runs an extension on the user's files. It stays out of windowcraft.log,
    /// because its steps and summary name those files.
    ExtensionRun,
}

pub struct ActiveJob {
    pub label: String,
    pub fraction: f32,
    pub step: String,
    pub cancel: CancelToken,
    pub log: LogRing,
    pub queue: Option<Queue>,
    /// Ids of the queue the job was started with. Items ticked while it runs
    /// are not in it and stay ticked.
    pub sent: Vec<String>,
    /// Ids the job finished, when it reports them one by one. Without it a
    /// successful job counts as having finished everything it was sent.
    pub done: Option<Arc<std::sync::Mutex<Vec<String>>>>,
    pub kind: JobKind,
}

pub struct IsoState {
    pub path: String,
    pub url: String,
    pub hash: String,
    pub ms_arch: msdownload::Arch,
    pub ms_release: Option<msdownload::Release>,
    /// The SKU id of the language picked for the Microsoft download.
    pub ms_language: Option<String>,
    /// The ISO is being read for its editions.
    pub opening: bool,
    image_request: u64,
    preferred_edition: String,
    update_request: u64,
    update_hashes: BTreeMap<String, String>,
    pub images: Vec<ImageInfo>,
    pub selected: Option<u32>,
    /// Mode, removal groups, options and updates of the next build.
    pub recipe: Recipe,
    /// The ISO size limit as typed, in MB. Empty means no limit.
    pub size_limit: String,
    pub output: String,
    pub keep_work: bool,
    /// What `work/build.json` says about an earlier build.
    pub resume: Option<ResumeInfo>,
    pub disks: Vec<DiskFacts>,
}

/// The list of extensions from the WindowCraftExtensions repository. It is
/// fetched only when the user asks for it.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub enum ExtensionList {
    #[default]
    NotFetched,
    Fetching,
    Fetched(Vec<Listing>),
    /// A sentence for the user.
    Failed(String),
}

pub struct App {
    pub catalog: Arc<Catalog>,
    pub engine: Arc<Engine>,
    pub info: SystemInfo,
    pub accessibility: Accessibility,
    /// Fixed at startup with the renderer, see `StartView::mica`.
    mica: bool,
    pub appearance: Appearance,
    pub language: Language,
    pub settings: Settings,
    /// A schedule change is running. The next one waits for it, see `save_schedule`.
    pub schedule_busy: bool,
    pub schedule_error: Option<String>,
    pub window: Option<u64>,
    pub page: Page,
    pub query: String,
    pub hits: Vec<SearchHit>,
    search_index: Option<windowcraft_config::SearchIndex>,
    pub notice: Option<String>,
    pub(crate) notice_warning: bool,
    pub app_update: AppUpdate,
    /// The banner about a newer release shows until it is dismissed.
    pub app_update_banner: bool,
    pub modifiers: Modifiers,
    pub timeline: Timeline,
    epoch: Instant,
    // Applications
    pub categories: BTreeSet<String>,
    pub selected_apps: BTreeSet<String>,
    pub manager: PackageManager,
    /// Installed version per catalog id, matched on the scan worker.
    pub installed: BTreeMap<String, String>,
    pub upgrades: BTreeMap<String, String>,
    pub checking_upgrades: bool,
    // Tweaks
    pub tab: TweakTab,
    pub selected_tweaks: BTreeSet<String>,
    pub detections: BTreeMap<String, Detection>,
    pub options: BTreeMap<String, String>,
    pub dns_choice: String,
    /// Parts of an imported profile that have no tick box: toggles and
    /// segmented options wait in the Tweaks queue, the update mode and the
    /// service rules are kept for export.
    pub imported: Profile,
    pub selected_appx: BTreeSet<String>,
    // System
    pub selected_features: BTreeSet<String>,
    pub fix_modes: BTreeMap<String, String>,
    pub update_mode: String,
    pub iso: IsoState,
    pub extensions: ExtensionList,
    /// Read when the Extensions page opens and after each install or removal.
    pub installed_extensions: Vec<Installed>,
    extension_scan: u64,
    extensions_scanning: bool,
    /// The value picked in the list of each installed extension, by id. It is
    /// kept until WindowCraft closes.
    pub extension_choices: BTreeMap<String, String>,
    /// The link typed into each link extension, by id, kept until
    /// WindowCraft closes and never written anywhere.
    pub extension_links: BTreeMap<String, String>,
    /// Where link extensions save; the Downloads folder until the user picks
    /// another.
    pub save_folder: Option<PathBuf>,
    // Time Machine
    pub sessions: Vec<Session>,
    pub drift: Vec<Drift>,
    pub open_session: Option<u64>,
    pub changes: Vec<ChangeView>,
    // Inspector page
    pub inspector_tab: InspectorTab,
    pub devices: Vec<PciDevice>,
    pub timer: Option<TimerResolution>,
    pub autoruns: Vec<AutorunEntry>,
    pub clean_results: Vec<(CleanTarget, ScanResult)>,
    pub clean_selected: BTreeSet<&'static str>,
    pub orphans: Vec<OrphanCandidate>,
    pub selected_orphans: BTreeSet<PathBuf>,
    pub bench: Vec<BenchResult>,
    pub bench_running: bool,
    pub display_toggles: Vec<Tweak>,
    // Drawer
    pub inspected: Option<Inspected>,
    pub inspect_rows: Vec<InspectRow>,
    pub can_undo: bool,
    pub inspect_error: Option<String>,
    grip_hover: bool,
    drag: DragGesture,
    /// Unknown until the listener reports a move. A press before that starts
    /// the drag on the next move, because a stale origin would make it jump.
    pointer: Option<Point>,
    drag_armed: bool,
    select_applied: bool,
    // Jobs
    pub job: Option<ActiveJob>,
    pub confirm: Option<Confirm>,
    /// Set once the user chose to quit during a job, which then gets to stop first.
    pub quit_pending: bool,
    pub needs_elevation: bool,
    pub last_log_label: String,
    pub last_log: Vec<String>,
    // Onboarding
    guided: bool,
    pub wizard: Option<Wizard>,
    pub tip: Option<Area>,
    /// What the cleaner ticks when its next scan arrives, set by "Start".
    clean_plan: Option<CleanScope>,
}

/// Turns a network failure into a sentence about GitHub. The reqwest text
/// names the status in brackets, for example "(504 Gateway Timeout)".
fn readable(lang: Language, error: EngineError) -> EngineError {
    match error {
        EngineError::Network(detail) => {
            let status = detail
                .split_once('(')
                .and_then(|(_, rest)| rest.split_once(')'))
                .map(|(status, _)| status.to_owned())
                .filter(|status| status.chars().next().is_some_and(|c| c.is_ascii_digit()))
                .unwrap_or(detail);
            EngineError::Message(format_1(t(lang, Msg::NoticeGithubUnavailable), &status))
        }
        other => other,
    }
}

/// Progress share and step line while an extension downloads.
fn install_step(lang: Language, stage: extensions::Stage) -> (f32, String) {
    let megabytes = |bytes: u64| format!("{:.1}", bytes as f64 / 1_048_576.0);
    match stage {
        extensions::Stage::Fetching(received, Some(total)) if total > 0 => (
            received as f32 / total as f32,
            format_2(t(lang, Msg::StepDownloadingExtension), &megabytes(received), &megabytes(total)),
        ),
        extensions::Stage::Fetching(received, _) => (0.0, format_1(t(lang, Msg::StepDownloadingExtensionNoTotal), &megabytes(received))),
        extensions::Stage::Retrying(attempt) => (0.0, format_1(t(lang, Msg::StepRetrying), &attempt.to_string())),
    }
}

/// The sentence shown in place of the extension list when fetching it failed.
fn extension_list_error(lang: Language, error: EngineError) -> String {
    match readable(lang, error) {
        // The list was written for a newer WindowCraft.
        EngineError::Unsupported(_) => t(lang, Msg::ExtNewerSchema).to_owned(),
        EngineError::Message(sentence) => sentence,
        other => format_1(t(lang, Msg::ExtFetchFailed), &other.to_string()),
    }
}

/// An extension whose files could have been changed gets a sentence the
/// user can act on.
fn extension_error(lang: Language, error: EngineError) -> EngineError {
    match error {
        EngineError::Invalid(kind) if kind == extensions::UNTRUSTED => EngineError::Message(t(lang, Msg::ExtUntrusted).to_owned()),
        other => other,
    }
}

/// Input box id for `Ctrl+K`.
pub fn search_id() -> widget::Id {
    widget::Id::new("global-search")
}

/// The scroll area of the page body. Every page shares it.
pub fn page_scroll_id() -> widget::Id {
    widget::Id::new("page-scroll")
}

/// Puts the page body back at the top, for a new page or tab.
pub(crate) fn scroll_page_to_top() -> Task<Message> {
    iced::advanced::widget::operate(crate::smooth::ScrollToTop(page_scroll_id()))
}

fn work_dir() -> PathBuf {
    windowcraft_engine::win::local_app_dir().join("iso")
}

pub(crate) fn localized_catalog(english: &Arc<Catalog>, language: Language) -> Result<Arc<Catalog>, String> {
    let Some(text) = windowcraft_config::localize::text_for(language.tag()) else {
        return Ok(Arc::clone(english));
    };
    let mut translated = (**english).clone();
    translated.apply(&text?);
    Ok(Arc::new(translated))
}

impl App {
    pub fn new(catalog: Arc<Catalog>, engine: Arc<Engine>, info: SystemInfo, start: StartView) -> (Self, Task<Message>) {
        Self::with_settings(catalog, engine, info, start, platform::accessibility(), settings::load())
    }

    pub(crate) fn with_settings(
        catalog: Arc<Catalog>, engine: Arc<Engine>, info: SystemInfo, start: StartView,
        accessibility: Accessibility, saved: Settings,
    ) -> (Self, Task<Message>) {
        let StartView { page, inspect, profile, language, mica, guided } = start;
        apply_motion_settings(accessibility);
        let mut timeline = Timeline::new([0.0, 0.0, 0.0, 0.0, 0.0, 0.0]);
        // Each channel rests once it moves less than about a quarter pixel.
        for (channel, precision) in [
            (NAV, VISIBLE_PIXEL / f64::from(NAV_ROW_HEIGHT)),
            (DRAWER, VISIBLE_PIXEL),
            (DOCK, VISIBLE_PIXEL / 90.0),
            (TAB, VISIBLE_PIXEL / 100.0),
            (ACCORDION, VISIBLE_PIXEL),
            (RAIL, VISIBLE_PIXEL / f64::from(crate::theme::SIDEBAR_WIDTH - crate::theme::RAIL_WIDTH)),
        ] {
            timeline.channels[channel].set_precision(precision);
        }
        timeline.mode = if accessibility.animations { MotionMode::Spring } else { MotionMode::Reduced };
        timeline.channels[NAV].snap(page.index() as f64);
        timeline.channels[RAIL].snap(if saved.sidebar_collapsed { 0.0 } else { 1.0 });
        let ms_arch = if info.architecture == "ARM64" { msdownload::Arch::Arm64 } else { msdownload::Arch::X64 };
        let resume = builder::resumable(&work_dir());
        let mut app = Self {
            catalog,
            engine,
            info,
            accessibility,
            mica,
            appearance: saved.appearance,
            language,
            settings: saved,
            schedule_busy: false,
            schedule_error: None,
            window: None,
            page: Page::Applications,
            query: String::new(),
            hits: Vec::new(),
            search_index: None,
            notice: None,
            notice_warning: false,
            app_update: AppUpdate::NotChecked,
            app_update_banner: false,
            modifiers: Modifiers::default(),
            timeline,
            epoch: Instant::now(),
            categories: BTreeSet::new(),
            selected_apps: BTreeSet::new(),
            manager: PackageManager::Winget,
            installed: BTreeMap::new(),
            upgrades: BTreeMap::new(),
            checking_upgrades: false,
            tab: TweakTab::Essential,
            selected_tweaks: BTreeSet::new(),
            detections: BTreeMap::new(),
            options: BTreeMap::new(),
            dns_choice: String::new(),
            imported: Profile::new(),
            selected_appx: BTreeSet::new(),
            selected_features: BTreeSet::new(),
            fix_modes: BTreeMap::new(),
            update_mode: "default".to_owned(),
            iso: IsoState {
                path: String::new(),
                url: String::new(),
                hash: String::new(),
                ms_arch,
                ms_release: None,
                ms_language: None,
                opening: false,
                image_request: 0,
                preferred_edition: String::new(),
                update_request: 0,
                update_hashes: BTreeMap::new(),
                images: Vec::new(),
                selected: None,
                recipe: Recipe {
                    compression: resume.as_ref().map(|plan| plan.compression).unwrap_or_default(),
                    ..Recipe::default()
                },
                size_limit: String::new(),
                output: resume.as_ref().map(|plan| plan.output.display().to_string()).unwrap_or_default(),
                keep_work: resume.as_ref().is_some_and(|plan| plan.keep_working_files),
                resume,
                disks: Vec::new(),
            },
            extensions: ExtensionList::NotFetched,
            installed_extensions: Vec::new(),
            extension_scan: 0,
            extensions_scanning: false,
            extension_choices: BTreeMap::new(),
            extension_links: BTreeMap::new(),
            save_folder: None,
            sessions: Vec::new(),
            drift: Vec::new(),
            open_session: None,
            changes: Vec::new(),
            inspector_tab: InspectorTab::Interrupts,
            devices: Vec::new(),
            timer: None,
            autoruns: Vec::new(),
            clean_results: Vec::new(),
            clean_selected: BTreeSet::new(),
            orphans: Vec::new(),
            selected_orphans: BTreeSet::new(),
            bench: Vec::new(),
            bench_running: false,
            display_toggles: gaming::display_toggles(),
            inspected: None,
            inspect_rows: Vec::new(),
            can_undo: false,
            inspect_error: None,
            grip_hover: false,
            drag: DragGesture::new(Axis::Horizontal),
            pointer: None,
            drag_armed: false,
            select_applied: false,
            job: None,
            confirm: None,
            quit_pending: false,
            needs_elevation: false,
            last_log_label: String::new(),
            last_log: Vec::new(),
            guided,
            wizard: None,
            tip: None,
            clean_plan: None,
        };
        if guided && app.settings.onboarding.wants_questions() {
            app.wizard = Some(Wizard { step: 0, answers: app.settings.onboarding.answers });
        }
        if let Some(profile) = profile {
            let _ = app.apply_loaded_profile(profile);
        }
        let navigation = app.navigate(page);
        let mut startup = vec![app.refresh_detection(), app.refresh_update_mode(), navigation];
        // Navigating directly to Time Machine already starts its refresh.
        if page != Page::TimeMachine {
            startup.push(app.refresh_time_machine());
        }
        if app.settings.update_mode != UpdateMode::Off {
            startup.push(app.check_app_update());
        }
        // Keeps the scheduled task in line with the choice, also for settings
        // saved by a version that had no update check.
        if app_update::is_installed_copy() {
            startup.push(app.sync_schedule());
        }
        if let Some(id) = inspect {
            if app.find_tweak(&id).is_some() {
                startup.push(app.open_inspector(Inspected::Tweak(id)));
            } else {
                app.show_warning(format_1(t(app.language, Msg::NoticeUnknownInspect), &id));
            }
        }
        let startup = Task::batch(startup);
        (app, startup)
    }

    pub fn palette(&self) -> Palette {
        let dark = match self.appearance {
            Appearance::System => !self.accessibility.light_theme,
            Appearance::Dark => true,
            Appearance::Light => false,
        };
        if self.accessibility.high_contrast {
            return Palette::HIGH_CONTRAST;
        }
        let palette = if dark { Palette::DARK } else { Palette::LIGHT };
        if self.translucent() { palette } else { palette.solid() }
    }

    /// Mica needs both the Windows setting and the software renderer.
    fn translucent(&self) -> bool {
        self.mica && self.accessibility.transparency
    }

    pub fn subscription(&self) -> Subscription<Message> {
        let mut subscriptions = vec![
            window::open_events().map(Message::WindowOpened),
            iced::system::theme_changes().map(|_| Message::SystemThemeChanged),
            Subscription::run(crate::remote::requests).map(Message::Remote),
        ];
        // No frame source exists unless something is moving, so an idle app
        // sleeps in the message loop at 0% CPU. While it runs, frames follow
        // the display refresh instead of the speed of the CPU.
        if self.timeline.needs_frame() {
            subscriptions.push(crate::vsync::animation_frames().map(Message::Frame));
        }
        if self.grip_hover || self.drag.is_active() || self.drag_armed {
            subscriptions.push(event::listen_with(pointer_event));
        }
        if !self.query.is_empty() && self.confirm.is_none() && self.wizard.is_none() && self.tip.is_none() {
            subscriptions.push(event::listen_with(search_escape));
        }
        Subscription::batch(subscriptions)
    }

    fn blocking<T: Send + 'static>(
        &self,
        work: impl FnOnce(Arc<Engine>) -> T + Send + 'static,
        done: impl Fn(T) -> Message + Send + 'static,
    ) -> Task<Message> {
        let engine = self.engine.clone();
        let lang = self.language;
        Task::future(async move {
            match tokio::task::spawn_blocking(move || work(engine)).await {
                Ok(value) => done(value),
                Err(error) => Message::Notice(format_1(t(lang, Msg::NoticeBackgroundTaskFailed), &error.to_string())),
            }
        })
    }

    fn refresh_detection(&self) -> Task<Message> {
        self.blocking(|engine| (detect_all(&engine), detect_options(&engine)), |(states, options)| {
            Message::Tweaks(TweaksMessage::Detected(states, options))
        })
    }

    fn refresh_time_machine(&self) -> Task<Message> {
        self.blocking(
            |engine| (engine.store.sessions().ok(), engine.detect_drift().ok()),
            |(sessions, drift)| Message::TimeMachine(TimeMachineMessage::Refreshed(sessions, drift)),
        )
    }

    /// Asks GitHub for a newer release. A second request while one runs is dropped.
    fn check_app_update(&mut self) -> Task<Message> {
        if matches!(self.app_update, AppUpdate::Checking | AppUpdate::Downloading(_)) {
            return Task::none();
        }
        self.app_update = AppUpdate::Checking;
        let lang = self.language;
        self.blocking(
            move |_| app_update::fetch_newer().map_err(|error| i18n::error_text(lang, &error)),
            |value| Message::Settings(SettingsMessage::AppUpdateChecked(value)),
        )
    }

    fn refresh_update_mode(&self) -> Task<Message> {
        self.blocking(
            |engine| engine.current_update_mode().unwrap_or("default").to_owned(),
            |value| Message::System(SystemMessage::UpdateModeLoaded(value)),
        )
    }

    fn refresh_all(&self) -> Task<Message> {
        Task::batch([self.refresh_detection(), self.refresh_time_machine(), self.refresh_update_mode()])
    }

    fn start_job(
        &mut self,
        label: &str,
        body: impl FnOnce(&JobContext) -> EngineResult<String> + Send + 'static,
    ) -> Task<Message> {
        self.start_queue_job(label, None, JobKind::Other, body)
    }

    fn selection(&self, queue: Queue) -> &BTreeSet<String> {
        match queue {
            Queue::Apps => &self.selected_apps,
            Queue::Tweaks => &self.selected_tweaks,
            Queue::Appx => &self.selected_appx,
            Queue::Features => &self.selected_features,
        }
    }

    fn selection_mut(&mut self, queue: Queue) -> &mut BTreeSet<String> {
        match queue {
            Queue::Apps => &mut self.selected_apps,
            Queue::Tweaks => &mut self.selected_tweaks,
            Queue::Appx => &mut self.selected_appx,
            Queue::Features => &mut self.selected_features,
        }
    }

    fn start_tracked_job(
        &mut self,
        label: &str,
        queue: Option<Queue>,
        body: impl FnOnce(&JobContext, &dyn Fn(&str)) -> EngineResult<String> + Send + 'static,
    ) -> Task<Message> {
        let done = Arc::new(std::sync::Mutex::new(Vec::new()));
        let completed = done.clone();
        let busy = self.job.is_some();
        let task = self.start_queue_job(label, queue, JobKind::Other, move |context| {
            body(context, &|id| {
                if let Ok(mut items) = completed.lock() {
                    items.push(id.to_owned());
                }
            })
        });
        if !busy && let Some(job) = &mut self.job {
            job.done = Some(done);
        }
        task
    }

    /// Starts a job. When it ends, only the items of `queue` it finished are
    /// unticked, so a quick toggle never wipes a selection the user is still
    /// building.
    fn start_queue_job(
        &mut self,
        label: &str,
        queue: Option<Queue>,
        kind: JobKind,
        body: impl FnOnce(&JobContext) -> EngineResult<String> + Send + 'static,
    ) -> Task<Message> {
        if self.job.is_some() {
            self.show_warning(t(self.language, Msg::NoticeAnotherOperationRunning).to_owned());
            return Task::none();
        }
        if self.notice_warning && label == self.last_log_label {
            self.dismiss_notice();
        }
        let handle = jobs::spawn(label, body);
        let sent = queue.map(|queue| self.selection(queue).iter().cloned().collect()).unwrap_or_default();
        self.job = Some(ActiveJob {
            label: label.to_owned(),
            fraction: 0.0,
            step: t(self.language, Msg::JobStarting).to_owned(),
            cancel: handle.cancel.clone(),
            log: handle.log.clone(),
            queue,
            sent,
            done: None,
            kind,
        });
        self.update_dock();
        if let Some(window) = self.window {
            platform::taskbar_progress(window, Some(0.0));
        }
        let log = handle.log.clone();
        let events = handle.into_events();
        let label = label.to_owned();
        Task::stream(stream::unfold((events, log, label), move |(mut events, log, label)| async move {
            let first = events.recv().await?;
            let event = latest_job_event(first, &mut events);
            if kind != JobKind::ExtensionRun && let JobEvent::Finished { outcome } = &event {
                let lines = log.clone();
                let name = label.clone();
                let summary = job_summary(i18n::current(), outcome);
                // Finish writing before the UI can exit or start the next job.
                let _ = tokio::task::spawn_blocking(move || {
                    let mut lines = lines.snapshot();
                    lines.push(summary);
                    actions::append_log(&windowcraft_engine::win::local_app_dir().join("windowcraft.log"), &name, &lines);
                }).await;
            }
            Some((Message::Job(event), (events, log, label)))
        }))
    }

    /// Starts a job that is not tied to a queue.
    fn start_job_of_kind(
        &mut self,
        label: &str,
        kind: JobKind,
        body: impl FnOnce(&JobContext) -> EngineResult<String> + Send + 'static,
    ) -> Task<Message> {
        self.start_queue_job(label, None, kind, body)
    }

    pub fn available_extension(&self, id: &str) -> Option<&Listing> {
        match &self.extensions {
            ExtensionList::Fetched(listings) => listings.iter().find(|listing| listing.id == id),
            _ => None,
        }
    }

    pub fn installed_extension(&self, id: &str) -> Option<&Installed> {
        self.installed_extensions.iter().find(|installed| installed.listing.id == id)
    }

    /// The value shown in the list of an installed extension: the one the
    /// user picked while it is still listed, else the first.
    pub fn extension_choice(&self, installed: &Installed) -> Option<String> {
        let choices = installed.listing.ui.as_ref()?.choices.as_ref()?;
        let picked = self.extension_choices.get(&installed.listing.id);
        let option = picked.and_then(|value| choices.options.iter().find(|option| &option.value == value)).or(choices.options.first())?;
        Some(option.value.clone())
    }

    pub fn extension_link(&self, id: &str) -> &str {
        self.extension_links.get(id).map_or("", String::as_str)
    }

    pub fn save_folder(&self) -> PathBuf {
        self.save_folder.clone().unwrap_or_else(windowcraft_engine::win::downloads_dir)
    }

    pub(crate) fn queue_len(&self, queue: Queue) -> usize {
        let count = self.selection(queue).len();
        if queue == Queue::Tweaks {
            count + self.imported.toggles.len() + self.imported.segmented.len()
        } else {
            count
        }
    }

    pub(crate) fn queues(&self) -> impl Iterator<Item = (Queue, usize)> + '_ {
        [Queue::Tweaks, Queue::Apps, Queue::Appx, Queue::Features]
            .into_iter()
            .map(|queue| (queue, self.queue_len(queue)))
            .filter(|(_, count)| *count != 0)
    }

    pub(crate) fn queued_count(&self) -> usize {
        self.queue_len(match self.page {
            Page::Applications => Queue::Apps,
            Page::Tweaks if self.tab == TweakTab::Appx => Queue::Appx,
            Page::Tweaks => Queue::Tweaks,
            Page::System => Queue::Features,
            _ => return 0,
        })
    }

    fn dismiss_notice(&mut self) {
        self.notice = None;
        self.notice_warning = false;
        self.needs_elevation = false;
    }

    fn show_notice(&mut self, text: String) {
        self.notice = Some(text);
        self.notice_warning = false;
        self.needs_elevation = false;
    }

    fn show_warning(&mut self, text: String) {
        self.show_notice(text);
        self.notice_warning = true;
    }

    fn show_engine_error(&mut self, error: &EngineError) {
        self.show_warning(i18n::error_text(self.language, error));
        self.needs_elevation = matches!(error, EngineError::NeedsElevation(_));
    }

    fn request_exit(&mut self, action: ExitAction) -> Task<Message> {
        if self.quit_pending {
            return Task::none();
        }
        let replacing_dialog = self.confirm.is_some();
        if self.job.is_some() {
            if action == ExitAction::Close {
                self.confirm = Some(Confirm::QuitDuringJob);
            } else {
                self.show_warning(t(self.language, Msg::NoticeAnotherOperationRunning).to_owned());
                return Task::none();
            }
        } else if self.queues().next().is_some() {
            self.confirm = Some(Confirm::DiscardQueue(action));
        } else {
            return self.finish_exit(action);
        }
        if replacing_dialog {
            return widget::operation::focus(crate::press::answer_id(false));
        }
        Task::none()
    }

    fn finish_exit(&mut self, action: ExitAction) -> Task<Message> {
        if self.job.is_some() {
            return self.request_exit(action);
        }
        match action {
            ExitAction::Close => return iced::exit(),
            ExitAction::Relaunch => match sysinfo::relaunch_elevated() {
                Ok(()) => return iced::exit(),
                Err(EngineError::NeedsElevation(_)) => self.show_warning(t(self.language, Msg::NoticeRelaunchFailed).to_owned()),
                Err(error) => self.show_engine_error(&error),
            },
            ExitAction::Update(setup) => match app_update::start_install(&setup) {
                Ok(()) => return iced::exit(),
                Err(error) => self.app_update = AppUpdate::Failed(i18n::error_text(self.language, &error)),
            },
        }
        Task::none()
    }

    pub fn dock_visible(&self) -> bool {
        self.job.is_some() || self.queued_count() > 0
    }

    fn update_dock(&mut self) {
        let target = if self.dock_visible() { 1.0 } else { 0.0 };
        let mode = self.timeline.mode;
        self.timeline.channels[DOCK].animate_to(target, mode);
    }

    /// The field must exist when Iced runs the focus operation on this frame.
    fn focus_search(&mut self) -> Task<Message> {
        self.tip = None;
        if self.settings.sidebar_collapsed {
            self.settings.sidebar_collapsed = false;
            self.save_settings();
        }
        self.timeline.channels[RAIL].snap(1.0);
        Task::batch([widget::operation::focus(search_id()), widget::operation::select_all(search_id())])
    }

    fn set_query(&mut self, query: String) -> Task<Message> {
        if !query.is_empty() {
            self.tip = None;
        }
        let changed = self.query.trim() != query.trim();
        self.query = query;
        if !changed {
            return Task::none();
        }
        self.refresh_hits();
        // The results and the page underneath share the same scroll area.
        scroll_page_to_top()
    }

    fn refresh_hits(&mut self) {
        if self.query.trim().is_empty() {
            self.hits.clear();
            return;
        }
        let index = self.search_index.get_or_insert_with(|| windowcraft_config::SearchIndex::new(&self.catalog));
        self.hits = index.search(&self.query, 60);
    }

    /// Width of the sidebar this frame, between the rail and the full width.
    pub fn sidebar_width(&self) -> f32 {
        let open = self.timeline.channels[RAIL].value().clamp(0.0, 1.05) as f32;
        crate::theme::RAIL_WIDTH + (crate::theme::SIDEBAR_WIDTH - crate::theme::RAIL_WIDTH) * open
    }

    fn animate(&mut self, channel: usize, target: f64) {
        let mode = self.timeline.mode;
        self.timeline.channels[channel].animate_to(target, mode);
    }

    fn navigate(&mut self, page: Page) -> Task<Message> {
        self.page = page;
        self.query.clear();
        self.hits.clear();
        // Settings is a button at the foot of the sidebar, so the highlight stays put.
        if page != Page::Settings {
            self.animate(NAV, page.index() as f64);
        }
        // Every page with a segmented control shares one tab indicator.
        match page {
            Page::Applications => self.animate(TAB, manager_index(self.manager)),
            Page::Tweaks => self.animate(TAB, self.tab.index() as f64),
            Page::Inspector => self.animate(TAB, self.inspector_tab.index() as f64),
            _ => {}
        }
        self.update_dock();
        // Opening a page closes the tip of the last one without saving it.
        self.tip = page.area().filter(|area| self.tip_allowed() && self.settings.onboarding.tip_due(*area));
        let load = match page {
            Page::TimeMachine => self.refresh_time_machine(),
            Page::Extensions => self.refresh_extensions(),
            Page::Inspector => self.load_inspector_tab(),
            _ => Task::none(),
        };
        // The pages share one scroll area, so without this a page could open
        // at an offset left over from another one.
        Task::batch([scroll_page_to_top(), load])
    }

    /// The next page after `from`, in sidebar order and around to the start,
    /// whose tip has not been seen.
    pub fn next_tip(&self, from: Area) -> Option<Area> {
        let count = Area::ALL.len();
        let start = Area::ALL.iter().position(|area| *area == from)?;
        (1..count)
            .map(|offset| Area::ALL[(start + offset) % count])
            .find(|area| *area != from && self.settings.onboarding.tip_due(*area))
    }

    fn tip_allowed(&self) -> bool {
        self.guided && self.wizard.is_none()
    }

    fn on_onboarding(&mut self, step: Onboard) -> Task<Message> {
        let Some(wizard) = &mut self.wizard else { return Task::none() };
        match step {
            Onboard::Goal(goal) => {
                wizard.answers.goal = Some(goal);
                wizard.step = 1;
            }
            Onboard::KeepFiles(keep) => {
                wizard.answers.keep_files = Some(keep);
                wizard.step = 2;
            }
            Onboard::BuildIso(build) => {
                wizard.answers.build_iso = Some(build);
                wizard.step = 3;
            }
            Onboard::Depth(depth) => {
                wizard.answers.depth = Some(depth);
                wizard.step = SUMMARY_STEP;
            }
            Onboard::Back => wizard.step = wizard.step.saturating_sub(1),
            Onboard::Skip => {
                let answers = wizard.answers;
                self.wizard = None;
                self.settings.onboarding.skip(answers);
                self.save_settings();
            }
            Onboard::Start => {
                let answers = wizard.answers;
                self.wizard = None;
                self.settings.onboarding.finish(answers);
                self.save_settings();
                return self.start_plan(answers.plan());
            }
        }
        Task::none()
    }

    /// A second launch, read with the same rules as a fresh start: `--config`
    /// or `--preset` loads a selection to review, `--open` picks the page and
    /// `--inspect` opens a known tweak. Open questions close, as they would
    /// never have opened over a deep link.
    fn on_remote(&mut self, request: &crate::remote::Request) -> Task<Message> {
        let arguments = std::iter::once("windowcraft".to_owned()).chain(request.args.iter().cloned());
        let Ok(mut cli) = <crate::cli::Cli as clap::Parser>::try_parse_from(arguments) else { return Task::none() };
        if cli.is_headless() {
            return Task::none();
        }
        if let Some(config) = &mut cli.config
            && config.is_relative()
        {
            *config = request.cwd.join(&*config);
        }
        let wants_selection = cli.config.is_some() || cli.preset.is_some();
        let mut page = cli.open.map(|page| page.0);
        if wants_selection {
            if self.job.is_some() {
                self.show_warning(t(self.language, Msg::NoticeAnotherOperationRunning).to_owned());
            } else {
                match crate::cli::load_selection(&cli, &self.catalog) {
                    Ok(Some(resolved)) => {
                        let _ = self.apply_loaded_profile(resolved);
                        page = page.or(Some(Page::Tweaks));
                    }
                    Ok(None) => {}
                    Err(error) => self.show_warning(format_1(t(self.language, Msg::NoticeImportFailed), &error)),
                }
            }
        }
        if page.is_some() || cli.inspect.is_some() {
            self.wizard = None;
            self.tip = None;
        }
        let mut tasks = Vec::new();
        if let Some(page) = page {
            tasks.push(self.navigate(page));
        }
        if let Some(id) = cli.inspect {
            if self.find_tweak(&id).is_some() {
                tasks.push(self.open_inspector(Inspected::Tweak(id)));
            } else {
                self.show_warning(format_1(t(self.language, Msg::NoticeUnknownInspect), &id));
            }
        }
        Task::batch(tasks)
    }

    fn skip_unavailable(&mut self) {
        let mut skipped = Vec::new();
        for (id, status) in &self.detections {
            if *status == Detection::Unavailable && (
                self.selected_tweaks.remove(id)
                || self.imported.toggles.remove(id).is_some()
                || self.imported.segmented.remove(id).is_some()
            ) {
                skipped.push(self.catalog.tweak(id).map_or(id.as_str(), |t| t.name.as_str()));
            }
        }
        if !skipped.is_empty() {
            self.imported.tweaks.retain(|id| self.selected_tweaks.contains(id));
            let message = format_1(t(self.language, Msg::NoticeUnavailable), &skipped.join(", "));
            let notice = match self.notice.take() {
                Some(previous) => format!("{previous}. {message}"),
                None => message,
            };
            self.show_warning(notice);
            self.update_dock();
        }
    }

    /// Ticks a tweak and unticks the others in its `exclusive` group.
    fn select_tweak(&mut self, id: String) {
        if self.catalog.tweak(&id).is_none_or(|t| t.kind != TweakKind::Check || t.is_retired()) {
            return;
        }
        for peer in self.catalog.exclusive_peers(&id) {
            self.selected_tweaks.remove(peer);
        }
        self.imported.tweaks.retain(|item| self.selected_tweaks.contains(item));
        if self.selected_tweaks.insert(id.clone()) {
            self.imported.tweaks.push(id);
        }
    }

    /// Ticks what the plan names and opens its first page. It adds to what
    /// is already ticked and runs nothing.
    fn start_plan(&mut self, plan: StartPlan) -> Task<Message> {
        for id in self.catalog.clone().preset(plan.preset) {
            self.select_tweak(id.clone());
        }
        self.skip_unavailable();
        if plan.appx_defaults {
            self.selected_appx.extend(self.catalog.presets.appx_default.iter().cloned());
        }
        self.clean_plan = Some(plan.clean);
        self.apply_clean_plan();
        if plan.first == Area::Inspector {
            self.inspector_tab = InspectorTab::Cleaner;
        } else {
            self.tab = TweakTab::Essential;
        }
        self.navigate(Page::of_area(plan.first))
    }

    /// Ticks the planned cleaner targets once a scan has found something.
    fn apply_clean_plan(&mut self) {
        if self.clean_results.is_empty() {
            return;
        }
        let Some(scope) = self.clean_plan.take() else { return };
        for (target, result) in &self.clean_results {
            if result.files > 0 && clean_scope_has(scope, target) {
                self.clean_selected.insert(target.id);
            }
        }
    }

    fn load_inspector_tab(&self) -> Task<Message> {
        match self.inspector_tab {
            InspectorTab::Interrupts | InspectorTab::Display => self.blocking(
                |engine| (gaming::pci_devices(&engine.scope).unwrap_or_default(), gaming::timer_resolution().ok()),
                |(devices, timer)| Message::InspectorPage(InspectorPageMessage::Devices(devices, timer)),
            ),
            InspectorTab::Autoruns => self.blocking(|_| autoruns::scan(), |value| Message::InspectorPage(InspectorPageMessage::Autoruns(value))),
            _ => Task::none(),
        }
    }

    fn close_inspector(&mut self) {
        self.inspected = None;
        self.animate(DRAWER, 0.0);
    }

    fn open_inspector(&mut self, inspected: Inspected) -> Task<Message> {
        self.animate(DRAWER, f64::from(INSPECTOR_WIDTH));
        self.inspected = Some(inspected.clone());
        self.inspect_rows.clear();
        self.can_undo = false;
        self.inspect_error = None;
        self.load_inspect_rows(inspected)
    }

    /// The changes of one Time Machine session with their live values.
    fn load_changes(&self, id: u64) -> Task<Message> {
        let lang = self.language;
        self.blocking(
            move |engine| {
                let records = engine.store.changes(id).unwrap_or_default();
                let views = records.into_iter().map(|record| live_view(&engine, record, lang)).collect();
                (id, views)
            },
            |(id, views)| Message::TimeMachine(TimeMachineMessage::Changes(id, views)),
        )
    }

    fn load_inspect_rows(&self, inspected: Inspected) -> Task<Message> {
        let Inspected::Tweak(id) = &inspected else {
            return Task::none();
        };
        let tweak = self.find_tweak(id).cloned();
        let option = self.options.get(id).cloned();
        self.blocking(
            move |engine| {
                let Some(tweak) = tweak else { return (inspected, Ok((Vec::new(), false))) };
                let action = match tweak.kind {
                    TweakKind::Toggle => TweakAction::Set(true),
                    TweakKind::Segmented => TweakAction::Select(option.unwrap_or_default()),
                    _ => TweakAction::Apply,
                };
                let result = engine.inspect(&tweak, &action)
                    .and_then(|rows| Ok((rows, engine.can_undo(&tweak)?)))
                    .map_err(|error| error.to_string());
                (inspected, result)
            },
            |(inspected, result)| Message::InspectResult(inspected, result),
        )
    }

    /// Looks a tweak up in the catalog and the built-in display toggles.
    pub fn find_tweak(&self, id: &str) -> Option<&Tweak> {
        self.catalog.tweak(id).or_else(|| self.display_toggles.iter().find(|tweak| tweak.id == id))
    }

    fn run_items(&mut self, label: &str, items: Vec<(Tweak, TweakAction)>) -> Task<Message> {
        self.run_items_for(label, None, items)
    }

    fn run_items_for(&mut self, label: &str, queue: Option<Queue>, items: Vec<(Tweak, TweakAction)>) -> Task<Message> {
        let engine = self.engine.clone();
        let session_label = label.to_owned();
        let lang = self.language;
        self.start_tracked_job(label, queue, move |context, done| {
            let total = items.len().max(1) as f32;
            let borrowed: Vec<(&Tweak, TweakAction)> = items.iter().map(|(tweak, action)| (tweak, action.clone())).collect();
            let report = engine.run(&session_label, &borrowed, &context.cancel, |index, name| {
                context.progress(index as f32 / total, name);
            })?;
            for id in &report.applied {
                done(id);
            }
            let mut cleanup = String::new();
            if report.applied.iter().any(|id| id == "delete-temp-files")
                && let Some(result) = engine.store.cleanup_result(report.session)?
            {
                cleanup = format!(". {}", actions::cleanup_summary(lang, &result));
                context.log(cleanup.trim_start_matches(". "));
            }
            if report.cancelled {
                Ok(format_2(t(lang, Msg::NoticeCancelledAfter), &report.applied.len().to_string(), &items.len().to_string()) + &cleanup)
            } else if report.failed.is_empty() {
                Ok(format_1(t(lang, Msg::NoticeItemsApplied), &report.applied.len().to_string()) + &cleanup)
            } else {
                let (name, reason) = &report.failed[0];
                let first = format!("{name}: {reason}");
                Err(batch_failure(lang, report.failed.len(), first))
            }
        })
    }

    fn selected_profile(&self) -> Profile {
        let mut profile = Profile::new();
        profile.tweaks = self.ordered_selection();
        profile.apps = self.selected_apps.iter().cloned().collect();
        profile.features = self.selected_features.iter().cloned().collect();
        profile.appx_remove = self.selected_appx.iter().cloned().collect();
        profile.segmented.clone_from(&self.imported.segmented);
        profile.toggles = self.imported.toggles.clone();
        profile.update_mode.clone_from(&self.imported.update_mode);
        profile.services.clone_from(&self.imported.services);
        profile.dns.clone_from(&self.imported.dns);
        profile
    }

    /// Takes over every section of a profile. Returns true when it holds an
    /// update mode or service rules, which the GUI keeps without applying.
    fn apply_loaded_profile(&mut self, resolved: ResolvedProfile) -> bool {
        let ResolvedProfile { mut profile, skipped: mut omitted } = resolved;
        omitted.extend(profile.omit_retired(&self.catalog));
        if !omitted.is_empty() {
            self.show_warning(format_1(t(self.language, Msg::NoticeRetired), &omitted.join(", ")));
        }
        self.selected_tweaks = profile.tweaks.iter().cloned().collect();
        self.selected_apps = profile.apps.into_iter().collect();
        self.selected_features = profile.features.into_iter().collect();
        self.selected_appx = profile.appx_remove.into_iter().collect();
        self.dns_choice = profile.dns.clone().unwrap_or_default();
        self.imported = Profile {
            tweaks: profile.tweaks,
            dns: profile.dns,
            toggles: profile.toggles,
            segmented: profile.segmented,
            update_mode: profile.update_mode,
            services: profile.services,
            ..Profile::new()
        };
        self.skip_unavailable();
        self.update_dock();
        self.imported.update_mode.is_some() || !self.imported.services.is_empty()
    }

    /// The recipe of the page with the size limit filled in. Paths and the
    /// edition stay empty, so a saved recipe works on another PC.
    pub(crate) fn current_recipe(&self) -> Recipe {
        let mut recipe = self.iso.recipe.clone();
        recipe.iso_size_limit_bytes =
            self.iso.size_limit.parse::<u64>().ok().filter(|mb| *mb > 0).map(|mb| mb * 1_000_000);
        recipe
    }

    /// Puts a loaded recipe on the page. A Custom recipe with a starting set
    /// becomes a plain list, so the page shows every group it removes.
    fn apply_recipe(&mut self, mut loaded: Recipe) {
        if loaded.mode == Mode::Custom {
            loaded.groups = recipe::selected_groups(&loaded).into_iter().map(str::to_owned).collect();
            loaded.base = None;
        }
        self.iso.size_limit = loaded.iso_size_limit_bytes.map(|bytes| (bytes / 1_000_000).to_string()).unwrap_or_default();
        if !loaded.source_iso.is_empty() {
            self.iso.set_source(std::mem::take(&mut loaded.source_iso));
        }
        if !loaded.output.is_empty() {
            self.iso.output = std::mem::take(&mut loaded.output);
        }
        self.iso.preferred_edition = std::mem::take(&mut loaded.edition);
        if !self.iso.preferred_edition.is_empty() {
            self.iso.choose_edition();
        }
        self.iso.update_hashes.clear();
        self.iso.recipe = loaded;
    }

    fn request_iso_build(&mut self, disk: Option<(u32, DiskIdentity)>) -> Task<Message> {
        if !self.iso.ready() || disk.is_none() && self.iso.output.trim().is_empty() {
            return Task::none();
        }
        let groups = recipe::review_groups(&self.current_recipe());
        if groups.is_empty() {
            self.iso_job(disk)
        } else {
            self.confirm = Some(Confirm::IsoReview { disk, groups });
            Task::none()
        }
    }

    fn resume_job(&mut self, changes: ResumeChanges) -> Task<Message> {
        let (work, catalog, lang) = (work_dir(), self.catalog.clone(), self.language);
        self.start_job_of_kind(t(lang, Msg::JobBuildingMedia), JobKind::IsoBuild, move |context| {
            let report = builder::resume(&work, changes, &catalog, context).map_err(|error| build_error(lang, error))?;
            Ok(built_notice(lang, &report))
        })
    }

    pub fn update(&mut self, message: Message) -> Task<Message> {
        match message {
            Message::Frame(now) => {
                let seconds = now.saturating_duration_since(self.epoch).as_secs_f64();
                self.timeline.tick(seconds);
            }
            Message::WindowOpened(id) => return window::raw_id::<Message>(id).map(Message::WindowHandle),
            Message::WindowHandle(handle) => {
                self.window = Some(handle);
                platform::apply_backdrop(handle, self.palette().dark, self.translucent());
                crate::remote::listen(handle);
            }
            Message::Remote(request) => return self.on_remote(&request),
            Message::Navigate(page) => return self.navigate(page),
            Message::Keyboard(event) => return self.on_keyboard(event),
            Message::Query(query) => return self.set_query(query),
            Message::SearchSelected(kind, id) => {
                let (page, inspected) = match kind {
                    SearchKind::App => (Page::Applications, Inspected::App(id)),
                    SearchKind::Fix => (Page::System, Inspected::Feature(id)),
                    SearchKind::Appx => {
                        self.tab = TweakTab::Appx;
                        (Page::Tweaks, Inspected::Appx(id))
                    }
                    SearchKind::Tweak | SearchKind::RegistryKey | SearchKind::Service => {
                        if let Some(tab) = self.catalog.tweak(&id).map(|tweak| tab_of(tweak.group)) {
                            self.tab = tab;
                        }
                        (Page::Tweaks, Inspected::Tweak(id))
                    }
                };
                let navigation = self.navigate(page);
                return Task::batch([navigation, self.open_inspector(inspected)]);
            }
            Message::CycleAppearance => {
                let next = match self.appearance {
                    Appearance::System => Appearance::Dark,
                    Appearance::Dark => Appearance::Light,
                    Appearance::Light => Appearance::System,
                };
                self.set_appearance(next);
            }
            Message::SystemThemeChanged => {
                self.accessibility = platform::accessibility();
                apply_motion_settings(self.accessibility);
                self.timeline.mode =
                    if self.accessibility.animations { MotionMode::Spring } else { MotionMode::Reduced };
                if let Some(handle) = self.window {
                    platform::apply_backdrop(handle, self.palette().dark, self.translucent());
                }
            }
            Message::ToggleSidebar => {
                self.settings.sidebar_collapsed = !self.settings.sidebar_collapsed;
                self.animate(RAIL, if self.settings.sidebar_collapsed { 0.0 } else { 1.0 });
                self.save_settings();
            }
            Message::FocusSearch => return self.focus_search(),
            Message::Relaunch => return self.request_exit(ExitAction::Relaunch),
            Message::DismissNotice => self.dismiss_notice(),
            Message::GripEnter => {
                self.grip_hover = true;
                self.pointer = None;
            }
            Message::GripExit => self.grip_hover = false,
            Message::GripPressed => match self.pointer {
                Some(position) => self.begin_drag(position),
                None => self.drag_armed = true,
            },
            Message::Pointer(position) => {
                self.pointer = Some(position);
                if self.drag_armed {
                    self.drag_armed = false;
                    self.begin_drag(position);
                }
                let time = self.seconds();
                if let Some(offset) = self.drag.pointer_move(f64::from(position.x), f64::from(position.y), time) {
                    let width = f64::from(INSPECTOR_WIDTH);
                    let open = if offset < 0.0 { width + rubberband(-offset, width, 0.55) } else { width - offset };
                    self.timeline.channels[DRAWER].track(open.max(0.0));
                }
            }
            Message::PointerUp => {
                self.drag_armed = false;
                let time = self.seconds();
                if let Some(release) = self.drag.pointer_up(time) {
                    self.settle_drawer(release.position, release.velocity);
                }
            }
            Message::PointerLost => {
                self.drag_armed = false;
                if let Some(release) = self.drag.cancel() {
                    self.settle_drawer(release.position, 0.0);
                }
            }
            Message::ExportReport => {
                let engine = self.engine.clone();
                let lang = self.language;
                return self.start_job(t(lang, Msg::JobExportingEnvironmentReport), move |_| {
                    let report = windowcraft_engine::report::build(&engine)?;
                    let path = windowcraft_engine::win::local_app_dir().join("environment-report.json");
                    let text = windowcraft_engine::report::to_json(&report)?;
                    std::fs::write(&path, text).map_err(|e| EngineError::io(path.display().to_string(), e))?;
                    Ok(format_1(t(lang, Msg::NoticeReportWrittenTo), &path.display().to_string()))
                });
            }
            Message::Launch(target) => {
                if let Err(error) = windowcraft_engine::shell::launch(&target, None) {
                    self.show_engine_error(&error);
                }
            }
            Message::Iso(message) => return self.update_iso(message),
            Message::Extension(message) => return self.update_extension(message),
            Message::DismissDrift => {
                self.settings.drift_dismissed = drift_fingerprint(&self.drift);
                self.save_settings();
            }
            Message::RepairDrift => {
                let engine = self.engine.clone();
                let lang = self.language;
                return self.start_job(t(lang, Msg::JobReApplyingDrift), move |_| {
                    Ok(format_1(t(lang, Msg::NoticeReAppliedTweaks), &engine.repair_drift()?.to_string()))
                });
            }
            Message::Inspect(inspected) => {
                if self.inspected.as_ref() == Some(&inspected) {
                    self.close_inspector();
                    return Task::none();
                }
                return self.open_inspector(inspected);
            }
            Message::InspectResult(inspected, result) => {
                if self.inspected.as_ref() == Some(&inspected) {
                    self.can_undo = false;
                    self.inspect_error = None;
                    self.inspect_rows.clear();
                    match result {
                        Ok((rows, can_undo)) => {
                            self.inspect_rows = rows;
                            self.can_undo = can_undo;
                        }
                        Err(error) => self.inspect_error = Some(error),
                    }
                }
            }
            Message::CloseInspector => self.close_inspector(),
            Message::Job(event) => return self.on_job_event(event),
            Message::CancelJob => {
                if let Some(job) = &self.job {
                    job.cancel.cancel();
                }
            }
            Message::Ask(confirm) => self.confirm = Some(confirm),
            Message::Answer(accepted) => {
                let confirm = self.confirm.take();
                if accepted && let Some(confirm) = confirm {
                    return self.on_confirmed(confirm);
                }
            }
            Message::Notice(text) => self.show_warning(text),
            Message::Onboarding(step) => return self.on_onboarding(step),
            Message::TipNext => {
                if let Some(area) = self.tip.take() {
                    self.settings.onboarding.tip_seen(area);
                    self.save_settings();
                    if let Some(next) = self.next_tip(area) {
                        return self.navigate(Page::of_area(next));
                    }
                }
            }
            Message::TipNever => {
                if self.tip.take().is_some() {
                    self.settings.onboarding.tips_never();
                    self.save_settings();
                }
            }
            Message::TipDismiss => self.tip = None,
            Message::CloseRequested => return self.request_exit(ExitAction::Close),
            Message::Apps(message) => return self.update_apps(message),
            Message::Tweaks(message) => return self.update_tweaks(message),
            Message::System(message) => return self.update_system(message),
            Message::TimeMachine(message) => return self.update_time_machine(message),
            Message::InspectorPage(message) => return self.update_inspector_page(message),
            Message::Settings(message) => return self.update_settings(message),
        }
        Task::none()
    }

    fn set_appearance(&mut self, appearance: Appearance) {
        self.appearance = appearance;
        self.settings.appearance = appearance;
        if let Some(handle) = self.window {
            platform::apply_backdrop(handle, self.palette().dark, self.translucent());
        }
        self.save_settings();
    }

    /// On a failed write the current window still keeps the choice.
    fn save_settings(&mut self) -> bool {
        match settings::save(&self.settings) {
            Ok(()) => true,
            Err(error) => {
                self.show_warning(format_1(t(self.language, Msg::NoticeFailedToSaveSettings), &error));
                false
            }
        }
    }

    /// Serialize scheduler changes so an older delete cannot follow a newer create.
    fn save_schedule(&mut self) -> Task<Message> {
        if !self.save_settings() {
            let saved = settings::load();
            self.settings.interval = saved.interval;
            self.settings.after_updates = saved.after_updates;
            return Task::none();
        }
        if self.schedule_busy {
            return Task::none();
        }
        self.schedule_busy = true;
        let chosen = self.settings.clone();
        let wanted = chosen.wants_schedule();
        let description = t(self.language, Msg::SettingsTaskDescription).to_owned();
        self.blocking(move |_| settings::apply_schedule(&chosen, &description), move |result| Message::Settings(SettingsMessage::ScheduleApplied(result, wanted)))
    }

    /// `save_schedule` for the start of the app: it writes no settings, and a
    /// Task Scheduler that refuses shows nothing, so a computer where tasks
    /// are locked does not get a warning at every start.
    fn sync_schedule(&mut self) -> Task<Message> {
        if self.schedule_busy {
            return Task::none();
        }
        self.schedule_busy = true;
        let chosen = self.settings.clone();
        let wanted = chosen.wants_schedule();
        let description = t(self.language, Msg::SettingsTaskDescription).to_owned();
        self.blocking(
            move |_| settings::apply_schedule(&chosen, &description),
            move |result| Message::Settings(SettingsMessage::ScheduleSynced(result, wanted)),
        )
    }

    fn seconds(&self) -> f64 {
        self.epoch.elapsed().as_secs_f64()
    }

    fn ordered_selection(&self) -> Vec<String> {
        let mut profile = Profile::new();
        let mut remaining = self.selected_tweaks.clone();
        profile.tweaks.extend(self.imported.tweaks.iter().filter(|id| remaining.remove(*id)).cloned());
        profile.tweaks.extend(remaining);
        profile.order_tweaks();
        profile.tweaks
    }

    fn warnings(&self) -> Vec<String> {
        let mut ids: Vec<_> = self.ordered_selection().into_iter()
            .filter(|id| self.catalog.tweak(id).is_some_and(Tweak::requires_confirmation))
            .collect();
        if self.imported.segmented.get("sudo-mode").is_some_and(|mode| mode != "Disabled") {
            ids.push("sudo-mode".into());
        }
        ids
    }

    fn apply_selected_tweaks(&mut self) -> Task<Message> {
        let items: Vec<(Tweak, TweakAction)> = self.ordered_selection()
            .iter()
            .filter_map(|id| self.catalog.tweak(id))
            .map(|tweak| (tweak.clone(), TweakAction::Apply))
            .chain(self.imported_items())
            .collect();
        self.run_items_for(t(self.language, Msg::JobApplyingTweaks), Some(Queue::Tweaks), items)
    }

    /// Toggles and segmented options of an imported profile, as tweak actions.
    fn imported_items(&self) -> Vec<(Tweak, TweakAction)> {
        let toggles = self.imported.toggles.iter().map(|(id, on)| (id, TweakAction::Set(*on)));
        let segmented = self.imported.segmented.iter().map(|(id, option)| (id, TweakAction::Select(option.clone())));
        toggles
            .chain(segmented)
            .filter_map(|(id, action)| self.catalog.tweak(id).map(|tweak| (tweak.clone(), action)))
            .collect()
    }

    fn begin_drag(&mut self, position: Point) {
        let origin = f64::from(INSPECTOR_WIDTH) - self.timeline.channels[DRAWER].value();
        self.drag.pointer_down(f64::from(position.x), f64::from(position.y), origin, self.seconds());
    }

    fn settle_drawer(&mut self, offset: f64, velocity: f64) {
        let width = f64::from(INSPECTOR_WIDTH);
        // Commit follows the sign of the flick. A pointer that stopped moving
        // has no opinion, so position decides.
        let close = if velocity.abs() > FLICK_THRESHOLD { velocity > 0.0 } else { offset > width / 2.0 };
        let target = if close { 0.0 } else { width };
        let position = self.timeline.channels[DRAWER].value();
        let mode = self.timeline.mode;
        self.timeline.channels[DRAWER].fling_to(position, -velocity, target, mode);
        if close {
            self.inspected = None;
        }
    }

    fn show_bench(&mut self, results: Vec<BenchResult>) {
        let slowest = results.iter().filter_map(|r| r.score_with_timeouts(DNS_ROUNDS)).fold(1.0, f64::max);
        self.timeline.channels.truncate(DNS_BARS);
        let mode = self.timeline.mode;
        for result in &results {
            let mut channel = windowcraft_physics::Channel::with_precision(0.0, VISIBLE_PIXEL / DNS_BAR_PIXELS);
            channel.animate_to(result.score_with_timeouts(DNS_ROUNDS).map_or(0.0, |score| score / slowest), mode);
            self.timeline.channels.push(channel);
        }
        self.bench = results;
    }

    fn on_keyboard(&mut self, event: keyboard::Event) -> Task<Message> {
        match event {
            keyboard::Event::ModifiersChanged(modifiers) => self.modifiers = modifiers,
            keyboard::Event::KeyPressed { key, .. } if self.confirm.is_some() => {
                match key.as_ref() {
                    Key::Named(key::Named::Escape) => self.confirm = None,
                    Key::Named(key::Named::Tab) => return iced::advanced::widget::operate(crate::press::cycle_answer()),
                    _ => {}
                }
            }
            keyboard::Event::KeyPressed { repeat: true, key, .. } if !matches!(key, Key::Named(key::Named::Tab)) => {}
            keyboard::Event::KeyPressed { key, modifiers, physical_key, .. }
                if modifiers.control() && self.wizard.is_none() && matches!(key.to_latin(physical_key), Some('k' | 'f')) =>
            {
                return self.focus_search();
            }
            keyboard::Event::KeyPressed { key, modifiers, .. } => match key.as_ref() {
                // On a question screen 1 to 4 pick the answer with that number, and
                // Enter on the summary starts. Nothing else listens while it is open.
                Key::Character(digit) if self.wizard.is_some() && self.confirm.is_none() => {
                    let step = self.wizard.map_or(0, |wizard| wizard.step);
                    if let Some(answer) = digit.parse::<usize>().ok().and_then(|number| wizard_answer(step, number)) {
                        return self.on_onboarding(answer);
                    }
                }
                Key::Named(key::Named::Enter)
                    if self.confirm.is_none() && self.wizard.is_some_and(|wizard| wizard.step == SUMMARY_STEP) =>
                {
                    return self.on_onboarding(Onboard::Start);
                }
                Key::Named(key::Named::Tab) => {
                    return if modifiers.shift() { widget::operation::focus_previous() } else { widget::operation::focus_next() };
                }
                Key::Named(key::Named::Escape) => {
                    if self.wizard.is_some() {
                        return self.on_onboarding(Onboard::Skip);
                    } else if self.tip.is_some() {
                        self.tip = None;
                    } else if !self.query.is_empty() {
                        return self.set_query(String::new());
                    } else {
                        self.close_inspector();
                    }
                }
                _ => {}
            },
            _ => {}
        }
        Task::none()
    }

    fn on_confirmed(&mut self, confirm: Confirm) -> Task<Message> {
        match confirm {
            Confirm::DisableUpdates => self.update_mode_job("disabled".to_owned()),
            Confirm::RollbackSession(id) => {
                let engine = self.engine.clone();
                let lang = self.language;
                self.start_job(t(lang, Msg::JobRollingBackSession), move |_| {
                    let kept = engine.irreversible_in_session(id)?;
                    engine.rollback_session(id)?;
                    Ok(if kept.is_empty() {
                        t(lang, Msg::NoticeSessionRolledBack).to_owned()
                    } else {
                        format_1(t(lang, Msg::NoticeSessionRolledBackKept), &kept.join(", "))
                    })
                })
            }
            Confirm::EraseDisk { number, disk } => self.request_iso_build(Some((number, disk))),
            Confirm::IsoReview { disk, .. } => self.iso_job(disk),
            Confirm::IsoResume(changes) => self.resume_job(changes),
            Confirm::IsoRecover => {
                let (work, lang) = (work_dir(), self.language);
                self.start_job_of_kind(t(lang, Msg::JobCleaningIsoWork), JobKind::IsoBuild, move |_| {
                    builder::recover(&work).map_err(iso_error)?;
                    Ok(t(lang, Msg::NoticeIsoRecovered).to_owned())
                })
            }
            Confirm::IrreversibleTweak(id) => self.on_confirmed(Confirm::ReviewTweaks(vec![id])),
            Confirm::ReviewTweaks(ids) => {
                if self.warnings() == ids {
                    self.apply_selected_tweaks()
                } else {
                    self.update_tweaks(TweaksMessage::Apply)
                }
            }
            Confirm::RunAction(id) => self.run_action(&id),
            Confirm::RemoveAppx(ids) => self.remove_appx(ids),
            Confirm::RunFeature(id) => self.run_feature(&id),
            Confirm::DiscardQueue(action) => self.finish_exit(action),
            Confirm::QuitDuringJob => {
                // Cancelling lets the job stop its child tools. The app exits
                // when the job reports back.
                let Some(job) = &self.job else { return self.request_exit(ExitAction::Close) };
                job.cancel.cancel();
                self.quit_pending = true;
                self.show_notice(format_1(t(self.language, Msg::NoticeStoppingBeforeClosing), &job.label));
                Task::none()
            }
        }
    }

}

/// Keeps the engine error inside an ISO Studio error, so its kind still
/// decides the wording and the elevation offer.
fn iso_error(error: windowcraft_iso::IsoError) -> EngineError {
    use windowcraft_iso::IsoError;
    match error {
        IsoError::Engine(inner) => inner,
        IsoError::Io { target, source } => EngineError::Io { target, source },
        other => EngineError::Message(other.to_string()),
    }
}

/// The ids of a preset, owned, for the recipe on the page.
fn preset_ids(mode: Mode) -> Vec<String> {
    groups::preset(mode).into_iter().map(str::to_owned).collect()
}

/// Keeps group ids in catalog order, so a saved recipe does not depend on the
/// order of the clicks.
fn sort_by_catalog(ids: &mut [String]) {
    ids.sort_by_key(|id| groups::all().iter().position(|group| group.id == *id).unwrap_or(usize::MAX));
}

/// Microsoft blocks the download API for some networks with code 715-123130.
/// That case gets its own sentence, which points at the direct link box.
fn microsoft_error(lang: Language, error: &IsoError) -> String {
    let text = error.to_string();
    if text.contains("715-123130") {
        t(lang, Msg::NoticeMicrosoftBlocked).to_owned()
    } else {
        format_1(t(lang, Msg::NoticeMicrosoftFailed), &text)
    }
}

/// Words a failed build in the user's language: checks that stopped it before
/// it started, the size limit, and a recipe that does not fit the catalog.
fn build_error(lang: Language, error: IsoError) -> EngineError {
    match error {
        IsoError::Preflight(issues) => {
            let reasons: Vec<String> = issues.iter().map(|issue| i18n::preflight_issue(lang, issue)).collect();
            EngineError::Message(format_1(t(lang, Msg::NoticeIsoCannotStart), &reasons.join(" ")))
        }
        IsoError::SizeLimit { actual, limit, .. } => EngineError::Message(format_2(
            t(lang, Msg::NoticeIsoTooLarge),
            &(actual / 1_000_000).to_string(),
            &(limit / 1_000_000).to_string(),
        )),
        IsoError::Recipe(error) => EngineError::Message(format_1(t(lang, Msg::NoticeRecipeInvalid), &error.to_string())),
        other => iso_error(other),
    }
}

fn built_notice(lang: Language, report: &windowcraft_iso::BuildReport) -> String {
    if report.iso_sha256.is_empty() {
        t(lang, Msg::NoticeIsoMediaReady).to_owned()
    } else {
        format_2(t(lang, Msg::NoticeIsoBuilt), &report.iso_path.display().to_string(), &report.iso_sha256)
    }
}

fn batch_failure(lang: Language, count: usize, first: String) -> EngineError {
    EngineError::Message(if count > 1 {
        format_2(t(lang, Msg::NoticeFailures), &count.to_string(), &first)
    } else {
        first
    })
}

/// What a failed job says. A panic has no message worth showing.
fn failure_text(lang: Language, failure: &JobFailure) -> String {
    if failure.panicked { t(lang, Msg::ErrJobPanicked).to_owned() } else { failure.message.clone() }
}

// Coalesce just the updates waiting now, so a busy producer cannot keep
// the receiver here forever. Finished always ends the batch.
fn latest_job_event(mut event: JobEvent, pending: &mut tokio::sync::mpsc::Receiver<JobEvent>) -> JobEvent {
    for _ in 0..pending.len() {
        if matches!(event, JobEvent::Finished { .. }) {
            break;
        }
        let Ok(next) = pending.try_recv() else { break };
        event = next;
    }
    event
}

fn job_summary(lang: Language, outcome: &Result<String, JobFailure>) -> String {
    match outcome {
        Ok(summary) => summary.clone(),
        Err(error) => format_1(t(lang, Msg::NoticeFailedPrefix), &failure_text(lang, error)),
    }
}

/// TempOnly is the System group: temporary files, CBS and DISM logs and
/// minidumps. Caches adds every other group except ISO Studio's own work
/// files, which hold a build that can be resumed.
fn clean_scope_has(scope: CleanScope, target: &CleanTarget) -> bool {
    match scope {
        CleanScope::TempOnly => target.group == "System",
        CleanScope::Caches => target.id != cleaner::ISO_TARGET,
    }
}

/// The answer with `number` (from 1) on question screen `step`, in the order
/// the screen lists them.
fn wizard_answer(step: usize, number: usize) -> Option<Onboard> {
    let index = number.checked_sub(1)?;
    match step {
        0 => Goal::ALL.get(index).copied().map(Onboard::Goal),
        1 => [true, false].get(index).copied().map(Onboard::KeepFiles),
        2 => [true, false].get(index).copied().map(Onboard::BuildIso),
        3 => Depth::ALL.get(index).copied().map(Onboard::Depth),
        _ => None,
    }
}

fn manager_index(manager: PackageManager) -> f64 {
    if manager == PackageManager::Winget { 0.0 } else { 1.0 }
}

/// Wheel easing follows the Windows animation switch and wheel setting.
fn apply_motion_settings(accessibility: Accessibility) {
    // These are process-wide switches. In unit tests every App would set them
    // from the machine's Windows settings while the scroll tests, which hold
    // their own lock, run in parallel; a CI runner with animations off then
    // broke them at random.
    if cfg!(test) {
        return;
    }
    crate::smooth::set_enabled(accessibility.animations);
    crate::smooth::set_lines_per_notch(accessibility.wheel_lines);
}

// A focused text input consumes Escape when it drops focus. Unhandled keys
// already reach the window, so forwarding those too would close the inspector.
fn search_escape(event: Event, status: event::Status, _window: window::Id) -> Option<Message> {
    match event {
        Event::Keyboard(keyboard::Event::KeyPressed { key: Key::Named(key::Named::Escape), repeat: false, .. })
            if status == event::Status::Captured => Some(Message::Query(String::new())),
        _ => None,
    }
}

fn pointer_event(event: Event, _status: event::Status, _window: window::Id) -> Option<Message> {
    match event {
        Event::Mouse(mouse::Event::CursorMoved { position }) => Some(Message::Pointer(position)),
        Event::Mouse(mouse::Event::ButtonReleased(mouse::Button::Left)) => Some(Message::PointerUp),
        Event::Mouse(mouse::Event::CursorLeft) | Event::Window(window::Event::Unfocused) => Some(Message::PointerLost),
        _ => None,
    }
}

/// A stable fingerprint of what drifted, so a closed banner stays closed
/// across restarts until the list changes. FNV-1a, because the standard
/// hasher may change between Rust releases.
pub fn drift_fingerprint(drift: &[Drift]) -> String {
    let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
    let mut feed = |text: &str| {
        for byte in text.bytes().chain([0]) {
            hash = (hash ^ u64::from(byte)).wrapping_mul(0x0100_0000_01b3);
        }
    };
    for item in drift {
        feed(&item.tweak_id);
        for (target, expected, live) in &item.entries {
            feed(target);
            feed(expected);
            feed(live);
        }
    }
    format!("{hash:016x}")
}

fn toggle<T: Ord>(set: &mut BTreeSet<T>, value: T) {
    if !set.remove(&value) {
        set.insert(value);
    }
}

fn tab_of(group: windowcraft_config::TweakGroup) -> TweakTab {
    use windowcraft_config::TweakGroup;
    match group {
        TweakGroup::Essential => TweakTab::Essential,
        TweakGroup::Advanced => TweakTab::Advanced,
        TweakGroup::Preferences | TweakGroup::Performance => TweakTab::Preferences,
    }
}

fn live_view(engine: &Engine, record: ChangeRecord, lang: Language) -> ChangeView {
    use windowcraft_engine::snapshot::Change;
    let live = match &record.change {
        Change::Registry { path, name, key, .. } => RegPath::parse(path)
            .ok()
            .and_then(|parsed| engine.scope.read(&parsed, name).ok())
            .flatten()
            .map(|value| value.display())
            .and_then(|text| match key {
                Some(key) => windowcraft_engine::registry::kv_get(&text, key).map(str::to_owned),
                None => Some(text),
            })
            .unwrap_or_else(|| t(lang, Msg::NotSet).to_owned()),
        Change::Service { name, .. } => engine
            .services
            .query(name)
            .ok()
            .flatten()
            .map_or_else(|| t(lang, Msg::Absent).to_owned(), |info| i18n::service_startup(lang, info.startup).to_owned()),
        Change::Task { .. } | Change::Native { .. } => String::new(),
    };
    ChangeView { record, live }
}

#[cfg(test)]
mod tests {
    use super::*;
    use windowcraft_engine::SnapshotStore;
    use windowcraft_engine::executor::RecordingRunner;
    use windowcraft_engine::services::MemoryServices;
    use windowcraft_engine::testing::Sandbox;

    #[test]
    fn inspector_tabs_fit_a_1024_pixel_window_in_every_language() {
        // 1024 px minus the 220 px sidebar and the 44 px page padding.
        const ROOM: f32 = 1024.0 - 220.0 - 44.0;
        for &lang in Language::ALL {
            let labels: Vec<&str> = InspectorTab::ALL.iter().map(|tab| tab.title_in(lang)).collect();
            let width = crate::ui::tab_width(&labels, 100.0);
            assert!(width * labels.len() as f32 <= ROOM, "{lang:?}: {labels:?} need {width} px each");
        }
    }

    struct Rig {
        app: App,
        _sandbox: Sandbox,
        _dir: tempfile::TempDir,
    }

    fn rig(name: &str) -> Rig {
        rig_with(name, StartView::default())
    }

    /// A plain start with no deep link, as from the Start menu.
    fn guided() -> StartView {
        StartView { guided: true, ..StartView::default() }
    }

    fn rig_with(name: &str, start: StartView) -> Rig {
        let sandbox = Sandbox::new(name);
        let dir = tempfile::tempdir().unwrap();
        // Each test thread reads and writes a settings file of its own.
        settings::use_test_file(Some(dir.path().join("settings.json")));
        let catalog = Arc::new(Catalog::load().unwrap());
        let engine = Arc::new(Engine {
            scope: sandbox.scope.clone(),
            services: Arc::new(MemoryServices::default()),
            native: Arc::new(RecordingRunner::default()),
            store: Arc::new(SnapshotStore::open(&dir.path().join("ui.redb")).unwrap()),
            catalog: catalog.clone(),
            ram_kb: 1 << 24,
            os_build: "1.1".to_owned(),
        });
        let info = SystemInfo {
            product: "Windows 11".to_owned(),
            display_version: "25H2".to_owned(),
            build: "26300".to_owned(),
            ubr: 1,
            architecture: "x64",
            ram_kb: 1 << 24,
            logical_processors: 8,
            elevated: false,
        };
        let (mut app, _) = App::new(catalog, engine, info, start);
        app.timeline.mode = MotionMode::Spring;
        Rig { app, _sandbox: sandbox, _dir: dir }
    }

    /// A second start of the app on the same settings file.
    fn restart(app: &App, start: StartView) -> App {
        App::new(app.catalog.clone(), app.engine.clone(), app.info.clone(), start).0
    }

    /// A guided start whose questions were already answered.
    fn toured(name: &str) -> Rig {
        let mut rig = rig_with(name, guided());
        send(&mut rig.app, Message::Onboarding(Onboard::Skip));
        assert!(rig.app.wizard.is_none());
        rig
    }

    /// Runs the animation clock until every spring rests.
    fn settle(app: &mut App) -> usize {
        let start = Instant::now();
        let mut frames = 0;
        while app.timeline.needs_frame() {
            frames += 1;
            assert!(frames < 600, "the animation loop never stopped");
            drop(app.update(Message::Frame(start + std::time::Duration::from_millis(frames as u64 * 16))));
        }
        frames
    }

    fn send(app: &mut App, message: Message) {
        drop(app.update(message));
    }

    /// The real view behind the same diff, layout, update and operate calls
    /// the runtime makes, without a window.
    mod headless {
        use super::super::*;
        use iced::advanced::widget::{Operation, Tree};
        use iced::advanced::{Layout, Shell, layout};
        use iced::mouse::Cursor;
        use iced::{Event, Point, Rectangle, Renderer, Size, Vector};

        pub(super) const BOUNDS: Size = Size::new(1000.0, 520.0);

        pub(super) use crate::test_renderer as renderer;

        /// Content height and offset of every scrollable, in tree order.
        struct Offsets(Vec<(f32, f32)>);

        impl Operation for Offsets {
            fn traverse(&mut self, operate: &mut dyn FnMut(&mut dyn Operation)) {
                operate(self);
            }

            fn scrollable(
                &mut self,
                _id: Option<&iced::advanced::widget::Id>,
                _bounds: Rectangle,
                content_bounds: Rectangle,
                translation: Vector,
                _state: &mut dyn iced::advanced::widget::operation::Scrollable,
            ) {
                self.0.push((content_bounds.height, translation.y));
            }
        }

        pub(super) fn tree(app: &App) -> Tree {
            Tree::new(crate::views::view(app).as_widget())
        }

        /// One runtime pass. Returns the offset of the tallest scrollable,
        /// which is the page body, and the messages the event produced.
        pub(super) fn pass(app: &App, tree: &mut Tree, renderer: &Renderer, event: Option<(Event, Point)>) -> (f32, Vec<Message>) {
            let mut root = crate::views::view(app);
            tree.diff(root.as_widget());
            let node = root.as_widget_mut().layout(tree, renderer, &layout::Limits::new(Size::ZERO, BOUNDS));
            let mut messages = Vec::new();
            if let Some((event, at)) = event {
                let mut shell = Shell::new(&mut messages);
                root.as_widget_mut().update(
                    tree,
                    &event,
                    Layout::new(&node),
                    Cursor::Available(at),
                    renderer,
                    &mut iced::advanced::clipboard::Null,
                    &mut shell,
                    &Rectangle::with_size(BOUNDS),
                );
            }
            let mut offsets = Offsets(Vec::new());
            root.as_widget_mut().operate(tree, Layout::new(&node), renderer, &mut offsets);
            let page = offsets.0.iter().copied().max_by(|a, b| a.0.total_cmp(&b.0)).map_or(0.0, |(_, offset)| offset);
            (page, messages)
        }
    }

    #[test]
    fn a_notice_that_comes_and_goes_keeps_the_page_where_it_was() {
        use iced::mouse::{self, ScrollDelta};
        let mut rig = rig("noticescroll");
        send(&mut rig.app, Message::Navigate(Page::Tweaks));
        settle(&mut rig.app);
        let renderer = headless::renderer();
        let mut tree = headless::tree(&rig.app);
        assert_eq!(headless::pass(&rig.app, &mut tree, &renderer, None).0, 0.0);

        let wheel = iced::Event::Mouse(mouse::Event::WheelScrolled { delta: ScrollDelta::Pixels { x: 0.0, y: -300.0 } });
        headless::pass(&rig.app, &mut tree, &renderer, Some((wheel, iced::Point::new(700.0, 400.0))));
        let scrolled = headless::pass(&rig.app, &mut tree, &renderer, None).0;
        assert!(scrolled > 250.0, "the wheel moved the page to {scrolled}");

        rig.app.show_notice("Done.".to_owned());
        assert_eq!(headless::pass(&rig.app, &mut tree, &renderer, None).0, scrolled, "a new notice");
        send(&mut rig.app, Message::DismissNotice);
        assert_eq!(headless::pass(&rig.app, &mut tree, &renderer, None).0, scrolled, "a dismissed notice");
    }

    #[test]
    fn idle_app_requests_no_frames() {
        let rig = rig("uiidle");
        assert!(!rig.app.timeline.needs_frame());
    }

    #[test]
    fn navigation_animates_then_stops_requesting_frames() {
        let mut rig = rig("uinav");
        send(&mut rig.app, Message::Navigate(Page::Updates));
        assert_eq!(rig.app.page, Page::Updates);
        assert!(rig.app.timeline.needs_frame());
        assert!(settle(&mut rig.app) > 3);
        assert_eq!(rig.app.timeline.channels[NAV].value(), Page::Updates.index() as f64);
        assert!(!rig.app.timeline.needs_frame());
    }

    #[test]
    fn interrupted_navigation_keeps_its_presentation_value() {
        let mut rig = rig("uiinterrupt");
        let start = Instant::now();
        send(&mut rig.app, Message::Navigate(Page::Inspector));
        send(&mut rig.app, Message::Frame(start));
        send(&mut rig.app, Message::Frame(start + std::time::Duration::from_millis(48)));
        let before = rig.app.timeline.channels[NAV].value();
        assert!(before > 0.0);
        send(&mut rig.app, Message::Navigate(Page::Applications));
        assert_eq!(rig.app.timeline.channels[NAV].value(), before, "must not jump to the logical target");
    }

    #[test]
    fn dock_follows_the_selection() {
        let mut rig = rig("uidock");
        assert!(!rig.app.dock_visible());
        send(&mut rig.app, Message::Apps(AppsMessage::Toggled("7zip".to_owned())));
        assert!(rig.app.dock_visible());
        settle(&mut rig.app);
        assert_eq!(rig.app.timeline.channels[DOCK].value(), 1.0);
        send(&mut rig.app, Message::Apps(AppsMessage::Clear));
        settle(&mut rig.app);
        assert_eq!(rig.app.timeline.channels[DOCK].value(), 0.0);
    }

    #[test]
    fn inspector_opens_and_dismisses_along_the_same_path() {
        let mut rig = rig("uidrawer");
        let inspected = Inspected::Tweak("activity".to_owned());
        send(&mut rig.app, Message::Inspect(inspected.clone()));
        settle(&mut rig.app);
        assert_eq!(rig.app.timeline.channels[DRAWER].value(), f64::from(INSPECTOR_WIDTH));

        send(&mut rig.app, Message::Inspect(inspected));
        assert!(rig.app.inspected.is_none(), "inspecting the same row again closes it");
        settle(&mut rig.app);
        assert_eq!(rig.app.timeline.channels[DRAWER].value(), 0.0);
    }

    fn open_drawer_and_grab(app: &mut App) {
        send(app, Message::Inspect(Inspected::Tweak("activity".to_owned())));
        settle(app);
        send(app, Message::Pointer(Point::new(900.0, 300.0)));
        send(app, Message::GripPressed);
    }

    #[test]
    fn drawer_tracks_the_pointer_one_to_one_after_the_threshold() {
        let mut rig = rig("uidrag");
        open_drawer_and_grab(&mut rig.app);
        send(&mut rig.app, Message::Pointer(Point::new(905.0, 300.0)));
        assert_eq!(rig.app.timeline.channels[DRAWER].value(), f64::from(INSPECTOR_WIDTH), "inside the 10px threshold");
        send(&mut rig.app, Message::Pointer(Point::new(960.0, 300.0)));
        assert_eq!(rig.app.timeline.channels[DRAWER].value(), f64::from(INSPECTOR_WIDTH) - 60.0);
    }

    #[test]
    fn dragging_past_the_open_position_rubberbands() {
        let mut rig = rig("uirubber");
        open_drawer_and_grab(&mut rig.app);
        send(&mut rig.app, Message::Pointer(Point::new(600.0, 300.0)));
        let value = rig.app.timeline.channels[DRAWER].value();
        let width = f64::from(INSPECTOR_WIDTH);
        assert!(value > width && value < width + 200.0, "{value}");
    }

    #[test]
    fn window_blur_mid_drag_settles_the_drawer() {
        let mut rig = rig("uiblur");
        open_drawer_and_grab(&mut rig.app);
        send(&mut rig.app, Message::Pointer(Point::new(960.0, 300.0)));
        send(&mut rig.app, Message::PointerLost);
        assert!(!rig.app.drag.is_active(), "the gesture must end");
        settle(&mut rig.app);
        assert_eq!(rig.app.timeline.channels[DRAWER].value(), f64::from(INSPECTOR_WIDTH));
        send(&mut rig.app, Message::Pointer(Point::new(100.0, 300.0)));
        assert_eq!(rig.app.timeline.channels[DRAWER].value(), f64::from(INSPECTOR_WIDTH), "no stuck drag");
    }

    #[test]
    fn slow_release_past_halfway_closes_the_drawer() {
        let mut rig = rig("uirelease");
        open_drawer_and_grab(&mut rig.app);
        send(&mut rig.app, Message::Pointer(Point::new(1200.0, 300.0)));
        std::thread::sleep(std::time::Duration::from_millis(80));
        send(&mut rig.app, Message::PointerUp);
        assert!(rig.app.inspected.is_none());
        settle(&mut rig.app);
        assert_eq!(rig.app.timeline.channels[DRAWER].value(), 0.0);
    }

    #[test]
    fn ctrl_click_builds_a_multi_selection() {
        let mut rig = rig("uichips");
        send(&mut rig.app, Message::Apps(AppsMessage::Category("Games".to_owned())));
        send(&mut rig.app, Message::Apps(AppsMessage::Category("Document".to_owned())));
        assert_eq!(rig.app.categories.len(), 1, "a plain click replaces");
        rig.app.modifiers = Modifiers::CTRL;
        send(&mut rig.app, Message::Apps(AppsMessage::Category("Games".to_owned())));
        assert_eq!(rig.app.categories.len(), 2);
    }

    #[test]
    fn search_selection_opens_the_owning_module_and_inspector() {
        let mut rig = rig("uisearch");
        send(&mut rig.app, Message::Query("AllowTelemetry".to_owned()));
        assert!(!rig.app.hits.is_empty());
        send(&mut rig.app, Message::SearchSelected(SearchKind::RegistryKey, "telemetry".to_owned()));
        assert_eq!(rig.app.page, Page::Tweaks);
        assert_eq!(rig.app.inspected, Some(Inspected::Tweak("telemetry".to_owned())));
        assert!(rig.app.query.is_empty());
    }

    #[test]
    fn appx_search_opens_the_package_tab_and_its_queue() {
        let mut rig = rig("uisearchappx");
        let app = &mut rig.app;
        send(app, Message::Query("FeedbackHub".into()));
        let id = app.hits.iter().find(|hit| hit.kind == SearchKind::Appx).unwrap().id.clone();
        app.selected_appx.insert(id.clone());
        send(app, Message::SearchSelected(SearchKind::Appx, id.clone()));
        assert_eq!((app.page, app.tab), (Page::Tweaks, TweakTab::Appx));
        assert_eq!(app.queued_count(), 1);
        assert_eq!(app.inspected, Some(Inspected::Appx(id)));
        assert!(app.query.is_empty() && app.hits.is_empty());
        settle(app);
        assert_eq!(app.timeline.channels[TAB].value(), TweakTab::Appx.index() as f64);
    }

    #[test]
    fn retired_and_non_checkbox_entries_cannot_enter_the_queue() {
        let mut rig = rig("uiexclusive");
        for id in ["ipv46", "activity", "teredo", "disable-ipv6", "show-ext"] {
            send(&mut rig.app, Message::Tweaks(TweaksMessage::Checked(id.to_owned())));
        }
        assert_eq!(rig.app.selected_profile().tweaks, ["ipv46", "activity", "teredo"]);
    }

    #[test]
    fn a_folder_reset_cannot_erase_another_queued_change() {
        let mut rig = rig("uifolders");
        for id in ["reset-folder-views", "disable-explorer-auto-discovery", "reset-folder-views"] {
            send(&mut rig.app, Message::Tweaks(TweaksMessage::Checked(id.to_owned())));
            assert_eq!(rig.app.selected_profile().tweaks, [id]);
        }
    }

    #[test]
    fn presets_and_clear_drive_the_queue() {
        let mut rig = rig("uipreset");
        send(&mut rig.app, Message::Navigate(Page::Tweaks));
        send(&mut rig.app, Message::Tweaks(TweaksMessage::Preset(PresetName::Standard)));
        assert_eq!(rig.app.selected_tweaks.len(), 14);
        send(&mut rig.app, Message::Tweaks(TweaksMessage::Clear));
        assert!(rig.app.selected_tweaks.is_empty());
    }

    #[test]
    fn dangerous_actions_wait_for_confirmation() {
        let mut rig = rig("uiconfirm");
        send(&mut rig.app, Message::System(SystemMessage::UpdateMode("disabled".to_owned())));
        assert_eq!(rig.app.confirm, Some(Confirm::DisableUpdates));
        assert!(rig.app.job.is_none(), "nothing runs before the answer");
        send(&mut rig.app, Message::Answer(false));
        assert!(rig.app.confirm.is_none());
        assert!(rig.app.job.is_none());

        send(&mut rig.app, Message::Tweaks(TweaksMessage::Checked("disable-bit-locker".to_owned())));
        send(&mut rig.app, Message::Tweaks(TweaksMessage::Apply));
        assert!(matches!(rig.app.confirm, Some(Confirm::IrreversibleTweak(_))));
    }

    #[test]
    fn a_second_job_is_refused_while_one_runs() {
        let mut rig = rig("uijob");
        drop(rig.app.start_job("First", |context| {
            while !context.cancel.is_cancelled() {
                std::thread::sleep(std::time::Duration::from_millis(5));
            }
            Ok(String::new())
        }));
        drop(rig.app.start_job("Second", |_| Ok(String::new())));
        assert_eq!(rig.app.job.as_ref().unwrap().label, "First");
        assert!(rig.app.notice.is_some());
        send(&mut rig.app, Message::CancelJob);
    }

    fn running_job() -> ActiveJob {
        ActiveJob {
            label: "Writing USB".to_owned(),
            fraction: 0.0,
            step: String::new(),
            cancel: CancelToken::new(),
            log: LogRing::new(8),
            queue: None,
            sent: Vec::new(),
            done: None,
            kind: JobKind::Other,
        }
    }

    #[test]
    fn closing_without_a_job_asks_nothing() {
        let mut rig = rig("uicloseidle");
        send(&mut rig.app, Message::CloseRequested);
        assert!(rig.app.confirm.is_none());
    }

    #[test]
    fn closing_from_any_page_keeps_pending_work_until_discarded() {
        let mut rig = rig("uiclosequeue");
        let app = &mut rig.app;
        let discard = Some(Confirm::DiscardQueue(ExitAction::Close));
        for queue in [Queue::Apps, Queue::Tweaks, Queue::Appx, Queue::Features] {
            app.selection_mut(queue).insert("pending".into());
            send(app, Message::Navigate(Page::Settings));
            assert_eq!(app.queued_count(), 0);
            send(app, Message::CloseRequested);
            assert_eq!(app.confirm, discard);
            send(app, Message::CloseRequested);
            assert_eq!(app.confirm, discard);
            key(app, Key::Named(key::Named::Escape));
            assert!(app.confirm.is_none());
            assert!(app.selection(queue).contains("pending"));
            send(app, Message::CloseRequested);
            send(app, Message::Answer(false));
            assert!(app.selection(queue).contains("pending"));
            app.selection_mut(queue).clear();
            send(app, Message::CloseRequested);
            assert!(app.confirm.is_none());
        }
    }

    #[test]
    fn close_and_cancel_reach_the_window_without_waiting_for_a_subscription() {
        let mut rig = rig("windowclose");
        let app = &mut rig.app;
        app.selected_apps.insert("7zip".into());
        send(app, Message::Navigate(Page::Tweaks));
        let renderer = headless::renderer();
        let mut tree = headless::tree(app);
        let mut pass = |app: &mut App, event| {
            let (_, messages) = headless::pass(app, &mut tree, &renderer, Some((event, Point::ORIGIN)));
            assert_eq!(messages.len(), 1, "{messages:?}");
            for message in messages {
                send(app, message);
            }
        };
        for cancel in [key::Named::Escape, key::Named::Enter, key::Named::Space] {
            pass(app, Event::Window(window::Event::CloseRequested));
            assert_eq!(app.confirm, Some(Confirm::DiscardQueue(ExitAction::Close)));
            pass(app, Event::Keyboard(key_press(Key::Named(cancel))));
            assert!(app.confirm.is_none());
            assert!(app.selected_apps.contains("7zip"));
        }
    }

    #[test]
    fn imported_preferences_and_other_queues_are_counted_once() {
        let mut rig = rig("uiimportclose");
        let app = &mut rig.app;
        app.imported.toggles.insert("num-lock".into(), false);
        app.imported.segmented.insert("taskbar-combine".into(), "Always".into());
        send(app, Message::CloseRequested);
        assert_eq!(app.confirm, Some(Confirm::DiscardQueue(ExitAction::Close)));
        send(app, Message::Answer(false));
        send(app, Message::Apps(AppsMessage::Toggled("7zip".into())));
        send(app, Message::Tweaks(TweaksMessage::Checked("activity".into())));
        assert_eq!(app.queues().collect::<Vec<_>>(), [(Queue::Tweaks, 3), (Queue::Apps, 1)]);
        send(app, Message::Relaunch);
        assert_eq!(app.confirm, Some(Confirm::DiscardQueue(ExitAction::Relaunch)));
        send(app, Message::Answer(false));
        send(app, Message::Tweaks(TweaksMessage::Clear));
        assert_eq!(app.queues().collect::<Vec<_>>(), [(Queue::Apps, 1)]);
        send(app, Message::Apps(AppsMessage::Clear));
        send(app, Message::CloseRequested);
        assert!(app.confirm.is_none());
    }

    #[test]
    fn applying_a_single_imported_choice_removes_only_that_choice_from_the_exit_warning() {
        let mut rig = rig("uisinglechoice");
        let app = &mut rig.app;
        app.imported.toggles.insert("game-mode".into(), false);
        app.selected_tweaks.insert("location".into());
        send(app, Message::Tweaks(TweaksMessage::Toggle("game-mode".into(), true)));
        let job = app.job.as_ref().unwrap();
        assert_eq!(job.queue, Some(Queue::Tweaks));
        let done = job.done.clone().unwrap();
        let limit = Instant::now() + std::time::Duration::from_secs(8);
        while done.lock().unwrap().is_empty() && Instant::now() < limit {
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
        send(app, Message::Job(JobEvent::Finished { outcome: Ok("Done".into()) }));
        assert!(app.imported.toggles.is_empty());
        assert_eq!(app.queue_len(Queue::Tweaks), 1);
        assert!(app.selected_tweaks.contains("location"));
    }

    #[test]
    fn finishing_a_job_while_closing_keeps_only_failed_apps_in_the_warning() {
        let mut rig = rig("uiclosepartial");
        let app = &mut rig.app;
        app.selected_apps.extend(["7zip".into(), "firefox".into()]);
        app.job = Some(ActiveJob {
            queue: Some(Queue::Apps),
            done: Some(Arc::new(std::sync::Mutex::new(vec!["7zip".into()]))),
            ..running_job()
        });
        send(app, Message::CloseRequested);
        assert_eq!(app.confirm, Some(Confirm::QuitDuringJob));
        let failure = JobFailure::from_error(&EngineError::Invalid("failed".into()));
        send(app, Message::Job(JobEvent::Finished { outcome: Err(failure) }));
        assert_eq!(app.confirm, Some(Confirm::DiscardQueue(ExitAction::Close)));
        send(app, Message::Answer(false));
        assert_eq!(app.selected_apps, BTreeSet::from(["firefox".to_owned()]));
    }

    #[test]
    fn closing_during_a_job_asks_and_cancel_keeps_it_running() {
        let mut rig = rig("uiclosekeep");
        rig.app.job = Some(running_job());
        send(&mut rig.app, Message::CloseRequested);
        assert_eq!(rig.app.confirm, Some(Confirm::QuitDuringJob));

        send(&mut rig.app, Message::Answer(false));
        assert!(rig.app.confirm.is_none());
        assert!(!rig.app.quit_pending);
        assert!(!rig.app.job.as_ref().unwrap().cancel.is_cancelled());
    }

    #[test]
    fn quitting_anyway_cancels_the_job_before_the_app_exits() {
        let mut rig = rig("uiclosequit");
        rig.app.job = Some(running_job());
        send(&mut rig.app, Message::CloseRequested);
        send(&mut rig.app, Message::Answer(true));
        assert!(rig.app.quit_pending);
        assert!(rig.app.job.as_ref().unwrap().cancel.is_cancelled());
        assert!(rig.app.job.is_some(), "the job reports back before the app exits");
    }

    #[test]
    fn job_completion_clears_state_and_hides_the_dock() {
        let mut rig = rig("uidone");
        send(&mut rig.app, Message::Navigate(Page::Applications));
        send(&mut rig.app, Message::Apps(AppsMessage::Toggled("7zip".to_owned())));
        rig.app.job = Some(ActiveJob {
            label: "Installing".to_owned(),
            fraction: 0.0,
            step: String::new(),
            cancel: CancelToken::new(),
            log: LogRing::new(8),
            queue: Some(Queue::Apps),
            sent: vec!["7zip".to_owned()],
            done: None,
            kind: JobKind::Other,
        });
        send(&mut rig.app, Message::Job(JobEvent::Progress { fraction: 0.5, step: "Step".to_owned() }));
        assert_eq!(rig.app.job.as_ref().unwrap().fraction, 0.5);

        send(&mut rig.app, Message::Job(JobEvent::Finished { outcome: Ok("Done".to_owned()) }));
        assert!(rig.app.job.is_none());
        assert!(rig.app.selected_apps.is_empty());
        assert_eq!(rig.app.notice.as_deref(), Some("Done"));
        settle(&mut rig.app);
        assert!(!rig.app.dock_visible());
    }

    #[test]
    fn a_job_only_consumes_its_own_queue() {
        let mut rig = rig("uiqueue");
        send(&mut rig.app, Message::Navigate(Page::Tweaks));
        send(&mut rig.app, Message::Tweaks(TweaksMessage::Checked("activity".to_owned())));
        rig.app.job = Some(ActiveJob {
            label: "Dark Theme".to_owned(),
            fraction: 0.0,
            step: String::new(),
            cancel: CancelToken::new(),
            log: LogRing::new(8),
            queue: None,
            sent: Vec::new(),
            done: None,
            kind: JobKind::Other,
        });
        send(&mut rig.app, Message::Job(JobEvent::Finished { outcome: Ok("Done".to_owned()) }));
        assert_eq!(rig.app.selected_tweaks.len(), 1, "a toggle must not wipe the queue");
    }

    #[test]
    fn a_failed_job_keeps_the_queue_and_offers_elevation() {
        let mut rig = rig("uifailed");
        send(&mut rig.app, Message::Apps(AppsMessage::Toggled("7zip".to_owned())));
        rig.app.job = Some(ActiveJob {
            label: "Installing".to_owned(),
            fraction: 0.0,
            step: "Step one".to_owned(),
            cancel: CancelToken::new(),
            log: LogRing::new(8),
            queue: Some(Queue::Apps),
            sent: vec!["7zip".to_owned()],
            done: None,
            kind: JobKind::Other,
        });
        let error = JobFailure::from_error(&EngineError::NeedsElevation("RegSetValueExW".to_owned()));
        send(&mut rig.app, Message::Job(JobEvent::Finished { outcome: Err(error) }));
        assert_eq!(rig.app.selected_apps.len(), 1);
        assert!(rig.app.needs_elevation && rig.app.notice_warning);
        assert_eq!(rig.app.last_log_label, "Installing");
        assert!(rig.app.last_log.last().unwrap().starts_with("Failed:"));
        send(&mut rig.app, Message::DismissNotice);
        assert!(!rig.app.needs_elevation && !rig.app.notice_warning);

        // Elevation comes from the error variant, not from its English text.
        rig.app.job = Some(ActiveJob { queue: None, sent: Vec::new(), ..job("Installing") });
        let other = JobFailure::from_error(&EngineError::Invalid("administrator rights".to_owned()));
        send(&mut rig.app, Message::Job(JobEvent::Finished { outcome: Err(other) }));
        assert!(!rig.app.needs_elevation);
        assert!(rig.app.notice_warning);

        rig.app.show_engine_error(&EngineError::NeedsElevation("X".into()));
        assert!(rig.app.needs_elevation);
        rig.app.show_notice("Done".into());
        assert!(!rig.app.notice_warning && !rig.app.needs_elevation);
    }

    #[test]
    fn package_errors_keep_the_code_and_do_not_label_a_failed_download_an_invalid_value() {
        let missing = EngineError::Process {
            program: "winget".into(),
            code: 0x8A15_000F_u32.cast_signed(),
            detail: "Data required by the source is missing".into(),
        };
        for &lang in Language::ALL {
            let text = i18n::error_text(lang, &missing);
            assert_eq!(text, t(lang, Msg::ErrWingetSourceData));
            assert!(text.contains("0x8A15000F"));
            let first = format!("7-Zip: {text}");
            let single = batch_failure(lang, 1, first.clone());
            assert_eq!(i18n::error_text(lang, &single), first);
            let multiple = batch_failure(lang, 2, first.clone());
            assert_eq!(i18n::error_text(lang, &multiple), format_2(t(lang, Msg::NoticeFailures), "2", &first));
        }
    }

    fn job(label: &str) -> ActiveJob {
        ActiveJob {
            label: label.to_owned(),
            fraction: 0.0,
            step: String::new(),
            cancel: CancelToken::new(),
            log: LogRing::new(8),
            queue: Some(Queue::Tweaks),
            sent: vec!["activity".to_owned(), "teredo".to_owned()],
            done: None,
            kind: JobKind::Other,
        }
    }

    fn remote(cwd: &std::path::Path, args: &[&str]) -> Message {
        Message::Remote(crate::remote::Request { cwd: cwd.to_path_buf(), args: args.iter().map(|arg| (*arg).to_owned()).collect() })
    }

    #[test]
    fn a_second_launch_opens_its_page_and_closes_the_questions() {
        let mut rig = rig_with("uiremotepage", guided());
        assert!(rig.app.wizard.is_some());
        let cwd = rig._dir.path().to_path_buf();
        send(&mut rig.app, remote(&cwd, &["--open", "iso"]));
        assert_eq!(rig.app.page, Page::Iso);
        assert_eq!(rig.app.wizard, None);
        assert!(rig.app.settings.onboarding.wants_questions(), "closing them is not an answer");

        send(&mut rig.app, remote(&cwd, &["--inspect", "no-such-tweak"]));
        assert_eq!(rig.app.inspected, None);
        assert!(rig.app.notice.as_deref().is_some_and(|notice| notice.contains("no-such-tweak")));

        // Headless flags and garbage change nothing.
        send(&mut rig.app, remote(&cwd, &["--check-drift"]));
        send(&mut rig.app, remote(&cwd, &["--no-such-flag"]));
        assert_eq!(rig.app.page, Page::Iso);
    }

    #[test]
    fn a_second_launch_with_a_relative_config_loads_it_unless_a_job_runs() {
        let mut rig = rig("uiremoteconfig");
        let cwd = rig._dir.path().to_path_buf();
        std::fs::write(cwd.join("mine.json"), "\u{FEFF}{\"version\":1,\"tweaks\":[\"activity\"]}").unwrap();

        rig.app.job = Some(job("Busy"));
        send(&mut rig.app, remote(&cwd, &["--config", "mine.json"]));
        assert!(rig.app.selected_tweaks.is_empty(), "a running job keeps its queue");
        rig.app.job = None;

        send(&mut rig.app, remote(&cwd, &["--config", "mine.json"]));
        assert_eq!(rig.app.selected_tweaks.iter().map(String::as_str).collect::<Vec<_>>(), ["activity"]);
        assert_eq!(rig.app.page, Page::Tweaks);
    }

    #[test]
    fn late_inspector_rows_for_another_tweak_are_dropped() {
        let mut rig = rig("uiinspectrace");
        drop(rig.app.update(Message::Inspect(Inspected::Tweak("activity".to_owned()))));
        drop(rig.app.update(Message::Inspect(Inspected::Tweak("telemetry".to_owned()))));
        let row = InspectRow {
            target: "A".to_owned(),
            kind: "DWord".to_owned(),
            current: String::new(),
            desired: String::new(),
            undo: String::new(),
            matches: false,
        };
        send(&mut rig.app, Message::InspectResult(Inspected::Tweak("activity".to_owned()), Ok((vec![row.clone()], false))));
        assert!(rig.app.inspect_rows.is_empty(), "rows of the first tweak must not show under the second");
        send(&mut rig.app, Message::InspectResult(Inspected::Tweak("telemetry".to_owned()), Ok((vec![row], false))));
        assert_eq!(rig.app.inspect_rows.len(), 1);
    }

    #[test]
    fn a_schedule_change_waits_for_the_one_running_and_then_catches_up() {
        let mut rig = rig("uischedule");
        rig.app.schedule_busy = true;
        send(&mut rig.app, Message::Settings(SettingsMessage::Interval(CheckInterval::Daily)));
        assert!(rig.app.schedule_busy, "the second change waits");
        // The running change removed the task; the choice now wants one.
        send(&mut rig.app, Message::Settings(SettingsMessage::ScheduleApplied(Ok(()), false)));
        assert!(rig.app.schedule_busy, "a new change starts to match the choice");
        send(&mut rig.app, Message::Settings(SettingsMessage::ScheduleApplied(Ok(()), true)));
        assert!(!rig.app.schedule_busy);
    }

    #[test]
    fn tips_come_back_after_a_deep_link_start_that_never_showed_the_questions() {
        let mut rig = rig("uitipsdeep");
        assert!(rig.app.settings.onboarding.wants_questions());
        send(&mut rig.app, Message::Settings(SettingsMessage::ShowTipsAgain));
        assert!(rig.app.settings.onboarding.tip_due(Area::Tweaks));
    }

    #[test]
    fn inspect_with_an_unknown_id_says_so_and_opens_nothing() {
        let rig = rig_with("uiinspectbogus", StartView { inspect: Some("no-such-tweak".to_owned()), ..StartView::default() });
        assert_eq!(rig.app.inspected, None);
        assert!(rig.app.notice.as_deref().is_some_and(|notice| notice.contains("no-such-tweak")));
    }

    #[test]
    fn winutil_warnings_survive_startup_and_file_import_in_every_language() {
        let text = r#"{"WPFTweaks":["WPFTweaksActivity","UnknownTweak"],"Install":[{"winget":"Unknown.Package"}]}"#;
        let catalog = Catalog::load().unwrap();
        let resolved = windowcraft_config::import_any(text, &catalog).unwrap();
        for &language in Language::ALL {
            let start = StartView { page: Page::Tweaks, language, profile: Some(resolved.clone()), ..StartView::default() };
            let mut rig = rig_with("ui-winutil", start);
            let warning = format_1(t(language, Msg::NoticeRetired), "UnknownTweak, Unknown.Package");
            assert_eq!(rig.app.notice.as_deref(), Some(warning.as_str()));
            let file = rig._dir.path().join("winutil.json");
            std::fs::write(&file, text).unwrap();
            send(&mut rig.app, Message::Tweaks(TweaksMessage::ProfilePicked(Some(file))));
            assert!(rig.app.notice.as_ref().unwrap().ends_with(&warning));
            assert!(rig.app.selected_tweaks.contains("activity"));
            assert!(rig.app.job.is_none());
        }
    }

    #[test]
    fn an_imported_profile_comes_back_whole_on_export() {
        let mut rig = rig("uiprofile");
        let text = r#"{
            "version": 1,
            "tweaks": ["activity"],
            "toggles": {"taskbar-alignment": false},
            "segmented": {"multiplane-overlay": "Fully Disabled"},
            "features": ["dotnet"],
            "apps": ["7zip"],
            "appx_remove": ["microsoft-get-help"],
            "dns": "Cloudflare",
            "update_mode": "security",
            "services": [{"name": "DiagTrack", "startup": "Disabled", "original": "Automatic"}]
        }"#;
        let resolved = windowcraft_config::import_any(text, &rig.app.catalog).unwrap();
        let profile = resolved.profile.clone();
        assert!(rig.app.apply_loaded_profile(resolved), "the update mode and services are only kept");
        assert_eq!(rig.app.selected_profile(), profile);

        // Toggles and options wait in the Tweaks queue next to the ticked tweak.
        send(&mut rig.app, Message::Navigate(Page::Tweaks));
        assert_eq!(rig.app.queued_count(), 3);
        let actions: Vec<(String, TweakAction)> =
            rig.app.imported_items().into_iter().map(|(tweak, action)| (tweak.id, action)).collect();
        assert_eq!(
            actions,
            [
                ("taskbar-alignment".to_owned(), TweakAction::Set(false)),
                ("multiplane-overlay".to_owned(), TweakAction::Select("Fully Disabled".to_owned())),
            ]
        );
    }

    #[test]
    fn a_failed_drift_check_keeps_the_list_and_the_date() {
        let mut rig = rig("uidriftfail");
        let drift = Drift { tweak_id: "activity".to_owned(), tweak_name: "Activity".to_owned(), entries: Vec::new(), after_update: false };
        rig.app.drift = vec![drift.clone()];
        rig.app.settings.last_check = 42;
        send(&mut rig.app, Message::Settings(SettingsMessage::DriftChecked(Err("store busy".to_owned()), "26300.1".to_owned())));
        assert_eq!(rig.app.drift, vec![drift.clone()]);
        assert_eq!(rig.app.settings.last_check, 42);
        assert!(rig.app.notice.as_deref().is_some_and(|notice| notice.contains("store busy")));

        send(&mut rig.app, Message::TimeMachine(TimeMachineMessage::Refreshed(None, None)));
        assert_eq!(rig.app.drift, vec![drift]);

        send(&mut rig.app, Message::Settings(SettingsMessage::DriftChecked(Ok(Vec::new()), String::new())));
        assert!(rig.app.drift.is_empty());
        assert_ne!(rig.app.settings.last_check, 42);
    }

    #[test]
    fn drift_fingerprint_is_stable_and_changes_with_tweaks_or_entries() {
        let entry = |target: &str, expected: &str, live: &str| (target.to_owned(), expected.to_owned(), live.to_owned());
        let drift = |id: &str, entries: Vec<(String, String, String)>| Drift {
            tweak_id: id.to_owned(),
            tweak_name: id.to_owned(),
            entries,
            after_update: false,
        };

        let empty = drift_fingerprint(&[]);
        assert_eq!(empty.len(), 16);
        assert_eq!(empty, drift_fingerprint(&[]));

        let base = vec![drift("telemetry", vec![entry("HKLM\\AllowTelemetry", "0", "3")])];
        let same = vec![drift("telemetry", vec![entry("HKLM\\AllowTelemetry", "0", "3")])];
        assert_eq!(drift_fingerprint(&base), drift_fingerprint(&same));
        assert_ne!(drift_fingerprint(&base), empty);

        let other_tweak = vec![drift("activity", vec![entry("HKLM\\AllowTelemetry", "0", "3")])];
        let extra_tweak = vec![
            drift("telemetry", vec![entry("HKLM\\AllowTelemetry", "0", "3")]),
            drift("activity", Vec::new()),
        ];
        let other_entry = vec![drift("telemetry", vec![entry("HKLM\\AllowTelemetry", "0", "1")])];
        assert_ne!(drift_fingerprint(&base), drift_fingerprint(&other_tweak));
        assert_ne!(drift_fingerprint(&base), drift_fingerprint(&extra_tweak));
        assert_ne!(drift_fingerprint(&base), drift_fingerprint(&other_entry));
    }

    #[test]
    fn drift_banner_hides_when_dismissed_and_returns_when_drift_changes() {
        let mut rig = rig("uidriftbanner");
        let first = Drift {
            tweak_id: "telemetry".to_owned(),
            tweak_name: "Telemetry".to_owned(),
            entries: vec![("HKLM\\AllowTelemetry".to_owned(), "0".to_owned(), "3".to_owned())],
            after_update: false,
        };
        rig.app.drift = vec![first.clone()];

        let summary = i18n::drift_summary(Language::En, &rig.app.drift).unwrap();
        let found = texts(&rig.app, headless::BOUNDS);
        assert!(found.iter().any(|(text, _)| *text == summary), "drift banner should show before dismiss");
        assert!(found.iter().any(|(text, _)| text == t(Language::En, Msg::ReApply)));

        // Time Machine uses the same banner. Click the X beside Re-apply.
        send(&mut rig.app, Message::Navigate(Page::TimeMachine));
        settle(&mut rig.app);
        let found = texts(&rig.app, headless::BOUNDS);
        assert_eq!(found.iter().filter(|(text, _)| *text == summary).count(), 1);
        assert!(found.iter().any(|(text, _)| text == "1"), "sidebar count");
        let repair = find(&found, t(Language::En, Msg::ReApply));
        let close = iced::Point::new(repair.x + repair.width + 40.0, repair.center().y);
        let renderer = headless::renderer();
        let mut tree = headless::tree(&rig.app);
        let press = iced::Event::Mouse(iced::mouse::Event::ButtonPressed(iced::mouse::Button::Left));
        let release = iced::Event::Mouse(iced::mouse::Event::ButtonReleased(iced::mouse::Button::Left));
        headless::pass(&rig.app, &mut tree, &renderer, Some((press, close)));
        let (_, messages) = headless::pass(&rig.app, &mut tree, &renderer, Some((release, close)));
        assert!(matches!(messages.as_slice(), [Message::DismissDrift]), "{messages:?}");
        for message in messages {
            send(&mut rig.app, message);
        }
        assert_eq!(rig.app.drift, vec![first.clone()]);
        assert_eq!(rig.app.settings.drift_dismissed, drift_fingerprint(&rig.app.drift));
        assert_eq!(settings::load().drift_dismissed, drift_fingerprint(&rig.app.drift));
        let found = texts(&rig.app, headless::BOUNDS);
        assert!(!found.iter().any(|(text, _)| *text == summary), "drift banner should hide after dismiss");
        assert!(!found.iter().any(|(text, _)| text == "1"), "sidebar count should hide too");
        assert!(found.iter().any(|(text, _)| text == t(Language::En, Msg::ConfigurationDrift)));
        assert!(found.iter().any(|(text, _)| text == t(Language::En, Msg::ReApply)));

        rig.app = restart(&rig.app, StartView::default());
        rig.app.drift = vec![first.clone()];
        let found = texts(&rig.app, headless::BOUNDS);
        assert!(!found.iter().any(|(text, _)| *text == summary), "dismissal should survive restart");
        assert!(!found.iter().any(|(text, _)| text == t(Language::En, Msg::ReApply)));

        // A changed drift set brings the banner back.
        let second = Drift {
            tweak_id: "activity".to_owned(),
            tweak_name: "Activity".to_owned(),
            entries: vec![("HKLM\\PublishUserActivities".to_owned(), "0".to_owned(), "1".to_owned())],
            after_update: false,
        };
        rig.app.drift = vec![first, second];
        let updated_summary = i18n::drift_summary(Language::En, &rig.app.drift).unwrap();
        let found = texts(&rig.app, headless::BOUNDS);
        assert!(found.iter().any(|(text, _)| *text == updated_summary), "drift banner should return when drift changes");
        assert!(found.iter().any(|(text, _)| text == t(Language::En, Msg::ReApply)));
    }

    #[test]
    fn a_cancelled_batch_unticks_only_what_it_applied() {
        let mut rig = rig("uicancelled");
        for id in ["activity", "teredo"] {
            send(&mut rig.app, Message::Tweaks(TweaksMessage::Checked(id.to_owned())));
        }
        let done = Arc::new(std::sync::Mutex::new(vec!["activity".to_owned()]));
        rig.app.job = Some(ActiveJob { done: Some(done), ..job("Applying") });
        rig.app.job.as_ref().unwrap().cancel.cancel();
        let summary = format_2(t(Language::En, Msg::NoticeCancelledAfter), "1", "2");
        send(&mut rig.app, Message::Job(JobEvent::Finished { outcome: Ok(summary.clone()) }));
        assert_eq!(rig.app.selected_tweaks.iter().map(String::as_str).collect::<Vec<_>>(), ["teredo"]);
        assert_eq!(rig.app.notice.as_deref(), Some(summary.as_str()));
        assert!(rig.app.notice_warning);
    }

    #[test]
    fn a_profile_picked_while_a_job_runs_is_refused() {
        let mut rig = rig("uiimportbusy");
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("profile.json");
        std::fs::write(&path, r#"{"version":1,"toggles":{"show-ext":false}}"#).unwrap();
        rig.app.imported.toggles.insert("show-ext".to_owned(), true);
        rig.app.job = Some(job("Applying"));
        send(&mut rig.app, Message::Tweaks(TweaksMessage::ProfilePicked(Some(path.clone()))));
        assert_eq!(rig.app.imported.toggles.get("show-ext"), Some(&true));
        assert_eq!(rig.app.notice.as_deref(), Some(t(Language::En, Msg::NoticeAnotherOperationRunning)));

        send(&mut rig.app, Message::Job(JobEvent::Finished { outcome: Ok("Done".to_owned()) }));
        send(&mut rig.app, Message::Tweaks(TweaksMessage::ProfilePicked(Some(path))));
        assert_eq!(rig.app.imported.toggles.get("show-ext"), Some(&false));
    }

    #[test]
    fn appx_install_leaves_a_package_without_a_store_id_ticked() {
        let mut rig = rig("uiappxinstall");
        let listed = rig.app.catalog.appx.iter().find(|package| package.store_id.is_some()).unwrap().id.clone();
        let unlisted = "microsoft-xbox-speech-to-text-overlay".to_owned();
        assert!(rig.app.catalog.appx_package(&unlisted).is_some_and(|package| package.store_id.is_none()));
        rig.app.selected_appx.extend([listed.clone(), unlisted.clone()]);
        send(&mut rig.app, Message::Tweaks(TweaksMessage::InstallAppx));
        let done = rig.app.job.as_ref().and_then(|job| job.done.clone()).expect("the install reports what it installed");
        let deadline = Instant::now() + std::time::Duration::from_secs(10);
        while done.lock().unwrap().is_empty() && Instant::now() < deadline {
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
        std::thread::sleep(std::time::Duration::from_millis(50));
        assert_eq!(*done.lock().unwrap(), vec![listed]);
        send(&mut rig.app, Message::Job(JobEvent::Finished { outcome: Ok("Done".to_owned()) }));
        assert_eq!(rig.app.selected_appx.iter().collect::<Vec<_>>(), [&unlisted]);
    }

    #[test]
    fn a_tweak_ticked_while_a_job_runs_stays_ticked() {
        let mut rig = rig("uiticked");
        for id in ["activity", "teredo"] {
            send(&mut rig.app, Message::Tweaks(TweaksMessage::Checked(id.to_owned())));
        }
        rig.app.job = Some(job("Applying"));
        send(&mut rig.app, Message::Tweaks(TweaksMessage::Checked("location".to_owned())));
        send(&mut rig.app, Message::Job(JobEvent::Finished { outcome: Ok("Done".to_owned()) }));
        assert_eq!(rig.app.selected_tweaks.iter().map(String::as_str).collect::<Vec<_>>(), ["location"]);
    }

    #[test]
    fn iso_text_exports_leave_images_and_existing_inputs_intact() {
        let mut rig = rig("uiisoexport");
        let app = &mut rig.app;
        let dir = rig._dir.path();
        let source = dir.join("source.iso");
        let report = dir.join("report.json");
        std::fs::write(&source, b"source").unwrap();
        std::fs::write(&report, b"report").unwrap();
        app.iso.path = source.display().to_string();
        app.iso.output = dir.join("custom.iso").display().to_string();
        app.iso.selected = Some(1);
        for path in [&source, &report] {
            send(app, Message::Iso(IsoMessage::RecipeSaveTo(Some(path.to_owned()))));
            assert!(app.notice_warning);
            assert!(app.notice.as_deref().unwrap().contains(".json"));
        }
        let alias = dir.join("components.txt");
        std::fs::hard_link(&source, &alias).unwrap();
        send(app, Message::Iso(IsoMessage::InventoryTo(Some(alias))));
        assert!(app.job.is_none());
        assert!(app.notice_warning);
        assert!(app.notice.as_deref().unwrap().contains(".txt"));
        assert_eq!(std::fs::read(source).unwrap(), b"source");
        assert_eq!(std::fs::read(report).unwrap(), b"report");
        let settings = dir.join("recipe.json");
        send(app, Message::Iso(IsoMessage::RecipeSaveTo(Some(settings.clone()))));
        assert!(!app.notice_warning);
        assert!(recipe::load(&std::fs::read_to_string(settings).unwrap()).is_ok());
    }

    #[test]
    fn opening_an_iso_marks_the_page_busy_until_the_editions_arrive() {
        let mut rig = rig("uiisoopen");
        send(&mut rig.app, Message::Iso(IsoMessage::Open));
        assert!(rig.app.iso.opening);
        let request = rig.app.iso.image_request;
        send(&mut rig.app, Message::Iso(IsoMessage::Images(request, Err("no image".to_owned()))));
        assert!(!rig.app.iso.opening);
    }

    #[test]
    fn only_the_last_iso_read_can_select_an_edition() {
        let mut rig = rig("uiisostale");
        let app = &mut rig.app;
        let image = |index, name: &str| ImageInfo {
            index,
            name: name.into(),
            edition: name.into(),
            build: "26300".into(),
            architecture: "x64".into(),
        };
        send(app, Message::Iso(IsoMessage::Path("A.iso".into())));
        send(app, Message::Iso(IsoMessage::Open));
        let a = app.iso.image_request;
        send(app, Message::Iso(IsoMessage::Picked(Some("B.iso".into()))));
        send(app, Message::Iso(IsoMessage::Open));
        let b = app.iso.image_request;
        send(app, Message::Iso(IsoMessage::Images(b, Ok(vec![image(3, "Professional")]))));
        send(app, Message::Iso(IsoMessage::Images(a, Ok(vec![image(1, "Core")]))));
        assert_eq!(app.iso.selected, Some(3));
        assert!(app.iso.ready());
        send(app, Message::Iso(IsoMessage::Open));
        assert!(!app.iso.ready());
        assert!(app.iso.images.is_empty());
        let again = app.iso.image_request;
        send(app, Message::Iso(IsoMessage::Images(again, Err("bad ISO".into()))));
        send(app, Message::Iso(IsoMessage::Edition(3)));
        assert_eq!(app.iso.selected, None);
        send(app, Message::Iso(IsoMessage::Path("C.iso".into())));
        send(app, Message::Iso(IsoMessage::Images(b, Ok(vec![image(3, "Professional")]))));
        assert!(!app.iso.ready());
        assert!(app.iso.selected.is_none());
    }

    #[test]
    fn resuming_without_a_limit_uses_the_visible_preferences() {
        let mut rig = rig("uiisoresume");
        let app = &mut rig.app;
        app.iso.resume = Some(ResumeInfo {
            status: windowcraft_iso::BuildStatus::SizeLimitExceeded,
            stage_reached: windowcraft_iso::BuildStage::Media,
            mode: Mode::Custom,
            edition: "Professional".into(),
            output: "old.iso".into(),
            compression: Compression::Recovery,
            keep_working_files: false,
            review_groups: vec!["no-device-encryption".into()],
            has_mounted_image: false,
            oversized_bytes: Some(20),
            size_limit_bytes: Some(10),
            can_resume: true,
            needs_recovery: false,
        });
        send(app, Message::Iso(IsoMessage::Output("new.iso".into())));
        send(app, Message::Iso(IsoMessage::Compression(Compression::Fast)));
        send(app, Message::Iso(IsoMessage::Flag(IsoFlag::KeepWork, true)));
        send(app, Message::Iso(IsoMessage::RemoveSizeLimit));
        let Some(Confirm::IsoResume(changes)) = &app.confirm else { panic!("missing confirmation") };
        assert_eq!(changes.output, Some(PathBuf::from("new.iso")));
        assert_eq!(changes.compression, Some(Compression::Fast));
        assert_eq!(changes.keep_working_files, Some(true));
        assert!(changes.remove_size_limit);
        send(app, Message::Answer(false));
        assert!(app.job.is_none());
    }

    #[test]
    fn changing_a_lite_group_switches_to_custom_with_the_lite_list() {
        let mut rig = rig("uiisogroup");
        let lite = groups::preset(Mode::Lite).len();
        send(&mut rig.app, Message::Iso(IsoMessage::Group("copilot".to_owned(), false)));
        assert_eq!(rig.app.iso.recipe.mode, Mode::Custom);
        assert_eq!(rig.app.iso.recipe.groups.len(), lite - 1);
        send(&mut rig.app, Message::Iso(IsoMessage::Group("copilot".to_owned(), true)));
        assert_eq!(rig.app.iso.recipe.groups, preset_ids(Mode::Lite), "catalog order comes back");
    }

    #[test]
    fn a_saved_recipe_loads_back_with_its_size_limit() {
        let mut rig = rig("uiisorecipe");
        send(&mut rig.app, Message::Iso(IsoMessage::Mode(Mode::Core)));
        send(&mut rig.app, Message::Iso(IsoMessage::SizeLimit("700x".to_owned())));
        let text = recipe::save(&rig.app.current_recipe());
        assert!(text.contains("700000000"));
        send(&mut rig.app, Message::Iso(IsoMessage::Mode(Mode::Lite)));
        send(&mut rig.app, Message::Iso(IsoMessage::SizeLimit(String::new())));
        rig.app.apply_recipe(recipe::load(&text).unwrap());
        assert_eq!((rig.app.iso.recipe.mode, rig.app.iso.size_limit.as_str()), (Mode::Core, "700"));
    }

    #[test]
    fn changing_page_clears_the_search() {
        let mut rig = rig("uisearchclear");
        send(&mut rig.app, Message::Query("telemetry".to_owned()));
        send(&mut rig.app, Message::Navigate(Page::Updates));
        assert!(rig.app.query.is_empty());
        assert!(rig.app.hits.is_empty());
    }

    #[test]
    fn search_shortcuts_open_the_field_immediately_and_leave_tips_unread() {
        let mut rig = toured("uisearchkeys");
        let app = &mut rig.app;
        for (letter, code) in [("л", key::Code::KeyK), ("а", key::Code::KeyF)] {
            send(app, Message::Navigate(Page::System));
            assert_eq!(app.tip, Some(Area::System));
            send(app, Message::ToggleSidebar);
            settle(app);
            let mut shortcut = key_press(Key::Character(letter.into()));
            if let keyboard::Event::KeyPressed { modifiers, physical_key, .. } = &mut shortcut {
                *modifiers = Modifiers::CTRL;
                *physical_key = key::Physical::Code(code);
            }
            assert!(app.update(Message::Keyboard(shortcut)).units() > 0);
            assert!(!app.settings.sidebar_collapsed);
            assert_eq!(app.timeline.channels[RAIL].value(), 1.0);
            assert!(app.tip.is_none());
            assert!(settings::load().onboarding.tip_due(Area::System));
        }
    }

    #[test]
    fn search_resets_the_scroll_only_when_the_visible_query_changes() {
        let mut rig = rig("uisearchscroll");
        let app = &mut rig.app;
        assert_eq!(app.set_query(" ".into()).units(), 0);
        assert!(app.set_query("microsoft".into()).units() > 0);
        assert_eq!(app.set_query("microsoft ".into()).units(), 0);
        assert!(app.set_query("".into()).units() > 0);
        assert!(app.hits.is_empty());
        send(app, Message::Query("telemetry".into()));
        assert!(app.on_keyboard(key_press(Key::Named(key::Named::Escape))).units() > 0);
        assert!(app.hits.is_empty());
    }

    #[test]
    fn escape_captured_by_the_search_field_clears_the_results_once() {
        let mut rig = rig("uisearchfocused");
        let app = &mut rig.app;
        send(app, Message::Inspect(Inspected::Tweak("activity".to_owned())));
        send(app, Message::Query("telemetry".to_owned()));
        assert!(!app.hits.is_empty());
        let window = window::Id::unique();
        let escape = Event::Keyboard(key_press(Key::Named(key::Named::Escape)));
        let renderer = headless::renderer();
        let mut tree = headless::tree(app);
        let click = Event::Mouse(mouse::Event::ButtonPressed(mouse::Button::Left));
        headless::pass(app, &mut tree, &renderer, Some((click, Point::new(84.0, 88.0))));
        let (_, messages) = headless::pass(app, &mut tree, &renderer, Some((escape.clone(), Point::ORIGIN)));
        assert!(messages.is_empty(), "the field consumed Escape before it reached the window");
        assert!(search_escape(escape.clone(), event::Status::Ignored, window).is_none());
        let enter = Event::Keyboard(key_press(Key::Named(key::Named::Enter)));
        assert!(search_escape(enter, event::Status::Captured, window).is_none());
        assert!(app.update(search_escape(escape, event::Status::Captured, window).unwrap()).units() > 0);
        assert!(app.query.is_empty() && app.hits.is_empty());
        assert!(app.inspected.is_some());
        let next = Event::Keyboard(key_press(Key::Named(key::Named::Escape)));
        let (_, messages) = headless::pass(app, &mut tree, &renderer, Some((next, Point::ORIGIN)));
        assert!(matches!(messages.as_slice(), [Message::Keyboard(_)]));
    }

    #[test]
    fn escape_clears_the_search_before_closing_anything() {
        let mut rig = rig("uiescape");
        send(&mut rig.app, Message::Inspect(Inspected::Tweak("activity".to_owned())));
        send(&mut rig.app, Message::Query("telemetry".to_owned()));
        let escape = keyboard::Event::KeyPressed {
            key: Key::Named(key::Named::Escape),
            modified_key: Key::Named(key::Named::Escape),
            physical_key: keyboard::key::Physical::Unidentified(keyboard::key::NativeCode::Unidentified),
            location: keyboard::Location::Standard,
            modifiers: Modifiers::default(),
            text: None,
            repeat: false,
        };
        send(&mut rig.app, Message::Keyboard(escape.clone()));
        assert!(rig.app.query.is_empty());
        assert!(rig.app.inspected.is_some());
        send(&mut rig.app, Message::Keyboard(escape));
        assert!(rig.app.inspected.is_none());
    }

    #[test]
    fn the_tab_indicator_follows_the_visible_page() {
        let mut rig = rig("uitabs");
        send(&mut rig.app, Message::Navigate(Page::Tweaks));
        send(&mut rig.app, Message::Tweaks(TweaksMessage::Tab(TweakTab::Appx)));
        settle(&mut rig.app);
        assert_eq!(rig.app.timeline.channels[TAB].value(), 3.0);
        send(&mut rig.app, Message::Navigate(Page::Inspector));
        settle(&mut rig.app);
        assert_eq!(rig.app.timeline.channels[TAB].value(), 0.0, "this page has its own selected tab");
    }

    #[test]
    fn detect_applied_uses_fresh_results() {
        let mut rig = rig("uidetect");
        send(&mut rig.app, Message::Tweaks(TweaksMessage::DetectApplied));
        assert!(rig.app.selected_tweaks.is_empty(), "stale data must not drive the selection");
        let states = BTreeMap::from([("activity".to_owned(), Detection::Applied)]);
        send(&mut rig.app, Message::Tweaks(TweaksMessage::Detected(states.clone(), BTreeMap::new())));
        assert!(rig.app.selected_tweaks.contains("activity"));

        rig.app.selected_tweaks.clear();
        send(&mut rig.app, Message::Tweaks(TweaksMessage::Detected(states, BTreeMap::new())));
        assert!(rig.app.selected_tweaks.is_empty(), "a routine refresh must not select anything");
    }

    #[test]
    fn a_press_before_any_pointer_report_cannot_make_the_drawer_jump() {
        let mut rig = rig("uiarmed");
        send(&mut rig.app, Message::Inspect(Inspected::Tweak("activity".to_owned())));
        settle(&mut rig.app);
        send(&mut rig.app, Message::GripEnter);
        send(&mut rig.app, Message::GripPressed);
        send(&mut rig.app, Message::Pointer(Point::new(900.0, 300.0)));
        assert_eq!(rig.app.timeline.channels[DRAWER].value(), f64::from(INSPECTOR_WIDTH));
        send(&mut rig.app, Message::Pointer(Point::new(960.0, 300.0)));
        assert_eq!(rig.app.timeline.channels[DRAWER].value(), f64::from(INSPECTOR_WIDTH) - 60.0);
    }

    #[test]
    fn a_profile_from_the_command_line_opens_as_a_reviewable_selection() {
        let rig = rig("uiprofile");
        let mut profile = Profile::new();
        profile.tweaks.push("activity".to_owned());
        let start = StartView { page: Page::Tweaks, profile: Some(ResolvedProfile { profile, skipped: Vec::new() }), ..StartView::default() };
        let (app, _) = App::new(rig.app.catalog.clone(), rig.app.engine.clone(), rig.app.info, start);
        assert_eq!(app.page, Page::Tweaks);
        assert!(app.selected_tweaks.contains("activity"));
        assert!(app.job.is_none(), "loading must not run anything");
    }

    #[test]
    fn every_page_builds_its_view() {
        let mut rig = rig("uiviews");
        for page in Page::ALL {
            send(&mut rig.app, Message::Navigate(page));
            drop(crate::views::view(&rig.app));
        }
        for tab in TweakTab::ALL {
            send(&mut rig.app, Message::Navigate(Page::Tweaks));
            send(&mut rig.app, Message::Tweaks(TweaksMessage::Tab(tab)));
            drop(crate::views::view(&rig.app));
        }
        send(&mut rig.app, Message::Navigate(Page::Inspector));
        for tab in InspectorTab::ALL {
            send(&mut rig.app, Message::InspectorPage(InspectorPageMessage::Tab(tab)));
            drop(crate::views::view(&rig.app));
        }
        send(&mut rig.app, Message::Query("telemetry".to_owned()));
        drop(crate::views::view(&rig.app));
    }

    #[test]
    fn the_extension_list_shows_each_state_and_ignores_a_second_click_while_fetching() {
        let mut rig = rig("extlist");
        send(&mut rig.app, Message::Navigate(Page::Extensions));
        assert_eq!(rig.app.extensions, ExtensionList::NotFetched);
        drop(crate::views::view(&rig.app));

        send(&mut rig.app, Message::Extension(ExtensionMessage::Fetch));
        assert_eq!(rig.app.extensions, ExtensionList::Fetching);
        assert!(rig.app.update(Message::Extension(ExtensionMessage::Fetch)).units() == 0, "a second fetch must not start");
        drop(crate::views::view(&rig.app));

        let listings = extensions::parse_index(
            r#"{"schema": 1, "extensions": [
                {"id": "hello", "version": "1.0.0", "name": {"en": "Hello", "pl": "Cześć"}, "summary": {"en": "Says hello."},
                 "author": "Nordan", "license": "MIT", "min_app": "99.0.0"}
            ]}"#,
        )
        .unwrap();
        send(&mut rig.app, Message::Extension(ExtensionMessage::Fetched(Ok(listings))));
        assert!(matches!(&rig.app.extensions, ExtensionList::Fetched(list) if list.len() == 1));
        drop(crate::views::view(&rig.app));

        send(&mut rig.app, Message::Extension(ExtensionMessage::Fetched(Ok(Vec::new()))));
        drop(crate::views::view(&rig.app));

        send(&mut rig.app, Message::Extension(ExtensionMessage::Fetched(Err("GitHub is down".to_owned()))));
        assert_eq!(rig.app.extensions, ExtensionList::Failed("GitHub is down".to_owned()));
        drop(crate::views::view(&rig.app));
    }

/// The metadata stripper as the list has it, a newer version of it, and two
    /// sample entries: one with no build for this computer and one that asks
    /// for a newer WindowCraft.
    fn sample_listings() -> (Listing, Listing, Vec<Listing>) {
        let manifest = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/data/metadata-stripper.json");
        let stripper: serde_json::Value = serde_json::from_str(&std::fs::read_to_string(manifest).unwrap()).unwrap();
        let downloads = |version: &str| {
            let url = |arch: &str| format!("https://github.com/nordandev/WindowCraftExtensions/releases/download/metadata-stripper-v{version}/metadata-stripper-{arch}.exe");
            serde_json::json!({ "x64": { "url": url("x64"), "sha256": "0".repeat(64) }, "arm64": { "url": url("arm64"), "sha256": "0".repeat(64) } })
        };
        let mut newer = stripper.clone();
        newer["version"] = serde_json::json!("1.1.0");
        newer["downloads"] = downloads("1.1.0");
        let others = serde_json::json!([
            {"id": "hello-world", "version": "0.1.0", "name": {"en": "Hello world", "pl": "Witaj świecie"},
             "summary": {"en": "Sample entry without a build for this computer.", "pl": "Przykładowy wpis bez wersji na ten komputer."},
             "author": "Nordan", "license": "MIT", "min_app": "1.5.0"},
            {"id": "future-tool", "version": "0.2.0", "name": {"en": "Future tool"},
             "summary": {"en": "Sample entry that asks for a newer WindowCraft."},
             "author": "Nordan", "license": "Apache-2.0", "min_app": "9.0.0"}
        ]);
        let parse = |entries: serde_json::Value| extensions::parse_index(&serde_json::json!({ "schema": 1, "extensions": entries }).to_string()).unwrap();
        let stripper_listing = parse(serde_json::json!([stripper])).remove(0);
        let newer_listing = parse(serde_json::json!([newer])).remove(0);
        (stripper_listing, newer_listing, parse(others))
    }

    /// The file converter's manifest, a copy of the one in WindowCraftExtensions.
    fn listing_with_choices() -> Listing {
        let manifest = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/data/file-converter.json");
        let entry: serde_json::Value = serde_json::from_str(&std::fs::read_to_string(manifest).unwrap()).unwrap();
        let mut listings = extensions::parse_index(&serde_json::json!({ "schema": 1, "extensions": [entry] }).to_string()).unwrap();
        assert_eq!(listings.len(), 1, "the converter manifest breaks a rule of extensions.rs");
        listings.remove(0)
    }

    fn finish_extension_scan(app: &mut App, installed: Vec<Installed>) {
        let scan = app.extension_scan;
        send(app, Message::Extension(ExtensionMessage::Scanned(scan, installed)));
    }

    #[test]
    fn an_extension_list_keeps_the_picked_value() {
        let mut rig = rig("extchoices");
        send(&mut rig.app, Message::Navigate(Page::Extensions));
        let converter = Installed { listing: listing_with_choices(), exe: PathBuf::from("file-converter.exe") };
        finish_extension_scan(&mut rig.app, vec![converter.clone()]);
        assert_eq!(rig.app.extension_choice(&converter).as_deref(), Some("png"));
        drop(crate::views::view(&rig.app));
        let ui = converter.listing.ui.as_ref().unwrap();
        assert_eq!(ui.patterns_for(Some("html")), "*.md;*.markdown");
        send(&mut rig.app, Message::Extension(ExtensionMessage::Choice("file-converter".to_owned(), "mp3".to_owned())));
        assert_eq!(rig.app.extension_choice(&converter).as_deref(), Some("mp3"));
        drop(crate::views::view(&rig.app));
        // A value the list no longer has falls back to the first.
        send(&mut rig.app, Message::Extension(ExtensionMessage::Choice("file-converter".to_owned(), "gone".to_owned())));
        assert_eq!(rig.app.extension_choice(&converter).as_deref(), Some("png"));
        let (stripper, _, _) = sample_listings();
        assert_eq!(rig.app.extension_choice(&Installed { listing: stripper, exe: PathBuf::from("metadata-stripper.exe") }), None);
        assert_eq!(rig.app.update(Message::Extension(ExtensionMessage::FilesPicked("file-converter".to_owned(), Some("png".to_owned()), Vec::new()))).units(), 0);
        assert!(rig.app.job.is_none());
    }

    /// The YouTube downloader's manifest, a copy of the one in WindowCraftExtensions.
    fn listing_with_link() -> Listing {
        let manifest = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/data/youtube-downloader.json");
        let entry: serde_json::Value = serde_json::from_str(&std::fs::read_to_string(manifest).unwrap()).unwrap();
        let mut listings = extensions::parse_index(&serde_json::json!({ "schema": 1, "extensions": [entry] }).to_string()).unwrap();
        assert_eq!(listings.len(), 1, "the downloader manifest breaks a rule of extensions.rs");
        listings.remove(0)
    }

    #[test]
    fn a_link_extension_starts_only_with_a_link_it_takes() {
        let mut rig = rig("extlink");
        send(&mut rig.app, Message::Navigate(Page::Extensions));
        let downloader = Installed { listing: listing_with_link(), exe: PathBuf::from("youtube-downloader.exe") };
        finish_extension_scan(&mut rig.app, vec![downloader.clone()]);
        assert_eq!(rig.app.extension_choice(&downloader).as_deref(), Some("mp4"));
        assert_eq!(rig.app.save_folder(), windowcraft_engine::win::downloads_dir());
        drop(crate::views::view(&rig.app));
        let id = "youtube-downloader".to_owned();
        // No link, or a link to another site, starts nothing.
        assert_eq!(rig.app.update(Message::Extension(ExtensionMessage::Run(id.clone()))).units(), 0);
        send(&mut rig.app, Message::Extension(ExtensionMessage::Link(id.clone(), "https://example.com/watch?v=a".to_owned())));
        drop(crate::views::view(&rig.app));
        assert_eq!(rig.app.update(Message::Extension(ExtensionMessage::Run(id.clone()))).units(), 0);
        assert!(rig.app.job.is_none());
        send(&mut rig.app, Message::Extension(ExtensionMessage::Link(id.clone(), "https://youtu.be/jNQXAC9IVRw".to_owned())));
        assert_eq!(rig.app.extension_link(&id), "https://youtu.be/jNQXAC9IVRw");
        send(&mut rig.app, Message::Extension(ExtensionMessage::Choice(id, "mp3".to_owned())));
        assert_eq!(rig.app.extension_choice(&downloader).as_deref(), Some("mp3"));
        drop(crate::views::view(&rig.app));
        // A cancelled folder picker keeps the folder.
        let folder = PathBuf::from(r"D:\Videos");
        send(&mut rig.app, Message::Extension(ExtensionMessage::FolderPicked(Some(folder.clone()))));
        send(&mut rig.app, Message::Extension(ExtensionMessage::FolderPicked(None)));
        assert_eq!(rig.app.save_folder(), folder);
        drop(crate::views::view(&rig.app));
    }

    #[test]
    fn queued_progress_collapses_without_losing_completion() {
        let (sender, mut events) = tokio::sync::mpsc::channel(4);
        let progress = |fraction| JobEvent::Progress { fraction, step: String::new() };
        sender.try_send(progress(0.25)).unwrap();
        sender.try_send(progress(0.5)).unwrap();
        assert!(matches!(latest_job_event(progress(0.0), &mut events), JobEvent::Progress { fraction: 0.5, .. }));
        sender.try_send(progress(1.0)).unwrap();
        sender.try_send(JobEvent::Finished { outcome: Ok("done".into()) }).unwrap();
        let event = latest_job_event(progress(0.75), &mut events);
        assert!(matches!(event, JobEvent::Finished { outcome: Ok(text) } if text == "done"));
        assert!(events.is_empty());
    }

    #[test]
    fn only_opening_extensions_starts_a_scan_at_launch() {
        let rig = rig("extension-start");
        assert_eq!(rig.app.extension_scan, 0);
        let app = restart(&rig.app, StartView { page: Page::Extensions, ..StartView::default() });
        assert_eq!(app.extension_scan, 1);
        assert!(!app.extension_actions_enabled());
    }

    #[test]
    fn a_stale_scan_cannot_enable_extension_actions() {
        let mut rig = rig("extension-pending");
        let app = &mut rig.app;
        send(app, Message::Navigate(Page::Extensions));
        let item = Installed { listing: listing_with_choices(), exe: "file-converter.exe".into() };
        finish_extension_scan(app, vec![item.clone()]);
        let previous = app.extension_scan;
        drop(app.refresh_extensions());
        send(app, Message::Extension(ExtensionMessage::Scanned(previous, Vec::new())));
        assert!(app.installed_extension("file-converter").is_some());
        assert!(!app.extension_actions_enabled());
        // The file picker is lazy. Count the task without opening it.
        let run = || Message::Extension(ExtensionMessage::Run("file-converter".into()));
        assert_eq!(app.update(run()).units(), 0);
        finish_extension_scan(app, vec![item]);
        assert!(app.extension_actions_enabled());
        assert_eq!(app.update(run()).units(), 1);
    }

    #[test]
    fn an_older_extension_scan_cannot_replace_the_latest_list() {
        let mut rig = rig("extension-scan");
        let app = &mut rig.app;
        send(app, Message::Navigate(Page::Extensions));
        let old = app.extension_scan;
        drop(app.refresh_extensions());
        let current = app.extension_scan;
        let item = Installed { listing: listing_with_link(), exe: "youtube-downloader.exe".into() };
        send(app, Message::Extension(ExtensionMessage::Scanned(current, vec![item])));
        send(app, Message::Extension(ExtensionMessage::Scanned(old, Vec::new())));
        assert!(app.installed_extension("youtube-downloader").is_some());
    }

    #[test]
    fn installed_extensions_show_their_row_and_offer_an_update() {
        let (stripper, newer, others) = sample_listings();
        let mut rig = rig("extinstalled");
        send(&mut rig.app, Message::Navigate(Page::Extensions));
        finish_extension_scan(&mut rig.app, vec![Installed { listing: stripper, exe: PathBuf::from("metadata-stripper.exe") }]);
        rig.app.extensions = ExtensionList::Fetched([vec![newer.clone()], others].concat());
        assert_eq!(rig.app.available_extension("metadata-stripper"), Some(&newer));
        assert!(rig.app.installed_extension("metadata-stripper").is_some());
        drop(crate::views::view(&rig.app));
        // An unknown id does nothing, so a stale button cannot start a job.
        assert_eq!(rig.app.update(Message::Extension(ExtensionMessage::Install("missing".to_owned()))).units(), 0);
        assert_eq!(rig.app.update(Message::Extension(ExtensionMessage::Uninstall("missing".to_owned()))).units(), 0);
        assert_eq!(rig.app.update(Message::Extension(ExtensionMessage::Run("missing".to_owned()))).units(), 0);
        assert_eq!(rig.app.update(Message::Extension(ExtensionMessage::FilesPicked("metadata-stripper".to_owned(), None, Vec::new()))).units(), 0);
        assert!(rig.app.job.is_none());
    }

    #[test]
    fn extension_list_errors_become_sentences() {
        let lang = Language::En;
        assert_eq!(extension_list_error(lang, EngineError::Unsupported("schema 2".to_owned())), t(lang, Msg::ExtNewerSchema));
        let network = extension_list_error(lang, EngineError::Network("HTTP status server error (504 Gateway Timeout)".to_owned()));
        assert_eq!(network, format_1(t(lang, Msg::NoticeGithubUnavailable), "504 Gateway Timeout"));
        let broken = extension_list_error(lang, EngineError::Invalid("extension list: expected value".to_owned()));
        assert!(broken.starts_with("Could not get the extension list: "), "{broken}");
    }

    #[test]
    fn the_questions_open_on_a_plain_first_start_and_never_over_a_deep_link() {
        let rig = rig_with("onbfirst", guided());
        assert_eq!(rig.app.wizard, Some(Wizard { step: 0, answers: Answers::default() }));
        assert_eq!(rig.app.tip, None, "no tip under the questions");

        let linked = rig_with("onblinked", StartView::default());
        assert_eq!(linked.app.wizard, None);
        assert_eq!(linked.app.tip, None);
    }

    #[test]
    fn every_screen_can_be_skipped_and_a_skip_is_kept_after_a_restart() {
        let steps = [
            Message::Onboarding(Onboard::Goal(Goal::Privacy)),
            Message::Onboarding(Onboard::KeepFiles(true)),
            Message::Onboarding(Onboard::BuildIso(false)),
            Message::Onboarding(Onboard::Depth(Depth::Careful)),
        ];
        for screen in 0..WIZARD_STEPS {
            let mut rig = rig_with("onbskip", guided());
            for message in steps.iter().take(screen).cloned() {
                send(&mut rig.app, message);
            }
            assert_eq!(rig.app.wizard.map(|wizard| wizard.step), Some(screen));
            send(&mut rig.app, Message::Onboarding(Onboard::Skip));
            assert_eq!(rig.app.wizard, None, "screen {screen}");
            assert!(rig.app.selected_tweaks.is_empty(), "a skip ticks nothing");
            assert_eq!(settings::load().onboarding.status, windowcraft_config::onboarding::Status::Skipped);
            assert_eq!(restart(&rig.app, guided()).wizard, None, "screen {screen}: not shown a second time");
        }
    }

    #[test]
    fn escape_skips_the_questions_and_closes_a_tip_without_saving() {
        let mut rig = rig_with("onbescape", guided());
        let escape = keyboard::Event::KeyPressed {
            key: Key::Named(key::Named::Escape),
            modified_key: Key::Named(key::Named::Escape),
            physical_key: keyboard::key::Physical::Unidentified(keyboard::key::NativeCode::Unidentified),
            location: keyboard::Location::Standard,
            modifiers: Modifiers::default(),
            text: None,
            repeat: false,
        };
        send(&mut rig.app, Message::Keyboard(escape.clone()));
        assert_eq!(rig.app.wizard, None);
        assert!(!settings::load().onboarding.wants_questions());

        send(&mut rig.app, Message::Navigate(Page::System));
        assert_eq!(rig.app.tip, Some(Area::System));
        send(&mut rig.app, Message::Keyboard(escape));
        assert_eq!(rig.app.tip, None);
        assert!(settings::load().onboarding.tip_due(Area::System), "Escape saves nothing");
    }

    #[test]
    fn answers_move_forward_back_keeps_them_and_start_only_ticks_the_plan() {
        let mut rig = rig_with("onbstart", guided());
        send(&mut rig.app, Message::Onboarding(Onboard::Goal(Goal::Gaming)));
        send(&mut rig.app, Message::Onboarding(Onboard::KeepFiles(false)));
        send(&mut rig.app, Message::Onboarding(Onboard::BuildIso(true)));
        send(&mut rig.app, Message::Onboarding(Onboard::Back));
        send(&mut rig.app, Message::Onboarding(Onboard::Back));
        let wizard = rig.app.wizard.unwrap();
        assert_eq!(wizard.step, 1);
        assert_eq!(wizard.answers.build_iso, Some(true), "Back keeps later answers");
        send(&mut rig.app, Message::Onboarding(Onboard::KeepFiles(false)));
        send(&mut rig.app, Message::Onboarding(Onboard::BuildIso(true)));
        send(&mut rig.app, Message::Onboarding(Onboard::Depth(Depth::Everything)));
        assert_eq!(rig.app.wizard.unwrap().step, SUMMARY_STEP);
        drop(crate::views::view(&rig.app));

        send(&mut rig.app, Message::Onboarding(Onboard::Start));
        assert_eq!(rig.app.wizard, None);
        assert_eq!(rig.app.selected_tweaks.len(), rig.app.catalog.preset(PresetName::Advanced).len());
        assert_eq!(rig.app.selected_appx.len(), rig.app.catalog.presets.appx_default.len());
        assert_eq!(rig.app.page, Page::Tweaks);
        assert!(rig.app.job.is_none() && rig.app.confirm.is_none(), "Start runs nothing");
        assert_eq!(rig.app.tip, Some(Area::Tweaks), "the first page shows its tip");

        let saved = settings::load().onboarding;
        assert_eq!(saved.status, windowcraft_config::onboarding::Status::Finished);
        assert_eq!(saved.answers.goal, Some(Goal::Gaming));
        assert_eq!(restart(&rig.app, guided()).wizard, None);
    }

    fn scan() -> Vec<(CleanTarget, ScanResult)> {

        cleaner::targets().into_iter().map(|target| (target, ScanResult { bytes: 4096, files: 2 })).collect()
    }

    #[test]
    fn the_cleaner_ticks_only_what_the_answer_about_files_allows() {
        let mut rig = rig_with("onbtidy", guided());
        send(&mut rig.app, Message::Onboarding(Onboard::Goal(Goal::Tidy)));
        send(&mut rig.app, Message::Onboarding(Onboard::KeepFiles(true)));
        send(&mut rig.app, Message::Onboarding(Onboard::BuildIso(false)));
        send(&mut rig.app, Message::Onboarding(Onboard::Depth(Depth::Careful)));
        send(&mut rig.app, Message::Onboarding(Onboard::Start));
        assert_eq!(rig.app.page, Page::Inspector);
        assert_eq!(rig.app.inspector_tab, InspectorTab::Cleaner);
        assert!(rig.app.clean_selected.is_empty(), "nothing before a scan");
        let results = scan();
        send(&mut rig.app, Message::InspectorPage(InspectorPageMessage::CleanResults(results, Vec::new())));
        let expected: BTreeSet<&str> =
            ["temp-user", "temp-system", "cbs-logs", "minidump", "delivery-optimization"].into_iter().collect();
        assert_eq!(rig.app.clean_selected, expected);
        assert!(rig.app.selected_orphans.is_empty());

        // The plan applies to the first scan only; later scans keep the user's ticks.
        send(&mut rig.app, Message::InspectorPage(InspectorPageMessage::CleanToggled("temp-user")));
        let results = scan();
        send(&mut rig.app, Message::InspectorPage(InspectorPageMessage::CleanResults(results, Vec::new())));
        assert!(!rig.app.clean_selected.contains("temp-user"));

        let mut new = rig_with("onbnew", guided());
        for message in [Onboard::Goal(Goal::Tidy), Onboard::KeepFiles(false), Onboard::BuildIso(false), Onboard::Depth(Depth::Careful), Onboard::Start] {
            send(&mut new.app, Message::Onboarding(message));
        }
        let results = scan();
        send(&mut new.app, Message::InspectorPage(InspectorPageMessage::CleanResults(results, Vec::new())));
        assert!(new.app.clean_selected.contains("npm") && new.app.clean_selected.contains("shader-d3d"));
        assert!(!new.app.clean_selected.contains(cleaner::ISO_TARGET), "ISO Studio work files stay");
    }

    #[test]
    fn each_tip_shows_once_a_press_outside_saves_nothing_and_never_turns_all_off() {
        let mut rig = toured("tiponce");
        send(&mut rig.app, Message::Navigate(Page::Updates));
        assert_eq!(rig.app.tip, Some(Area::Updates));
        send(&mut rig.app, Message::TipNext);
        assert_eq!(rig.app.page, Page::Iso, "Next opens the next page");
        assert_eq!(rig.app.tip, Some(Area::Iso));
        send(&mut rig.app, Message::TipDismiss);
        send(&mut rig.app, Message::Navigate(Page::Updates));
        assert_eq!(rig.app.tip, None, "seen with Next");
        send(&mut rig.app, Message::Navigate(Page::Iso));
        assert_eq!(rig.app.tip, Some(Area::Iso), "a dismissed tip comes back");
        send(&mut rig.app, Message::Navigate(Page::Settings));
        assert_eq!(rig.app.tip, None, "a page change closes it, Settings has none");

        let saved = settings::load().onboarding;
        assert!(saved.tips_seen.contains(&Area::Updates) && !saved.tips_seen.contains(&Area::Iso));

        send(&mut rig.app, Message::Navigate(Page::System));
        send(&mut rig.app, Message::TipNever);
        for page in Page::ALL {
            send(&mut rig.app, Message::Navigate(page));
            assert_eq!(rig.app.tip, None, "{page:?}");
        }
        assert!(settings::load().onboarding.tips_off);
        let again = restart(&rig.app, guided());
        assert_eq!((again.wizard, again.tip), (None, None));
    }

    #[test]
    fn next_walks_through_every_page_in_sidebar_order_and_skips_seen_tips() {
        let mut rig = toured("tiptour");
        send(&mut rig.app, Message::Navigate(Page::Tweaks));
        send(&mut rig.app, Message::Navigate(Page::Iso));
        assert_eq!(rig.app.tip, Some(Area::Iso));
        send(&mut rig.app, Message::TipNext);
        // Tweaks was only opened, not closed with Next, so its tip is still due.
        let order = [Page::TimeMachine, Page::Inspector, Page::Extensions, Page::Applications, Page::Tweaks, Page::System, Page::Updates];
        for (index, page) in order.into_iter().enumerate() {
            assert_eq!(rig.app.page, page, "step {index}");
            assert_eq!(rig.app.tip, page.area());
            let last = index + 1 == order.len();
            assert_eq!(rig.app.next_tip(page.area().unwrap()).is_none(), last);
            let label = texts(&rig.app, headless::BOUNDS);
            let expected = if last { Msg::TipDone } else { Msg::TipNext };
            assert!(label.iter().any(|(text, _)| text == t(Language::En, expected)), "step {index}: {expected:?}");
            send(&mut rig.app, Message::TipNext);
        }
        assert_eq!(rig.app.page, Page::Updates, "Done stays on the page");
        assert_eq!(rig.app.tip, None);
        assert!(Area::ALL.iter().all(|area| !settings::load().onboarding.tip_due(*area)));

        // A tip seen earlier is skipped.
        let mut rig = toured("tipskip");
        send(&mut rig.app, Message::Navigate(Page::System));
        send(&mut rig.app, Message::TipNext);
        assert_eq!(rig.app.page, Page::Updates);
        send(&mut rig.app, Message::TipNext);
        assert_eq!(rig.app.page, Page::Iso);
        send(&mut rig.app, Message::Navigate(Page::Tweaks));
        send(&mut rig.app, Message::TipNext);
        assert_eq!(rig.app.page, Page::Iso, "System and Updates were seen, ISO was only opened");
    }

    #[test]
    fn settings_bring_the_questions_and_the_tips_back() {
        let mut rig = toured("tipreset");
        send(&mut rig.app, Message::Navigate(Page::Tweaks));
        send(&mut rig.app, Message::TipNever);
        send(&mut rig.app, Message::Navigate(Page::Settings));
        send(&mut rig.app, Message::Settings(SettingsMessage::ShowTipsAgain));
        assert!(rig.app.notice.is_some());
        assert!(settings::load().onboarding.tip_due(Area::Tweaks));
        send(&mut rig.app, Message::Navigate(Page::Tweaks));
        assert_eq!(rig.app.tip, Some(Area::Tweaks));

        send(&mut rig.app, Message::Navigate(Page::Settings));
        send(&mut rig.app, Message::Settings(SettingsMessage::ShowOnboardingAgain));
        assert_eq!(rig.app.wizard.map(|wizard| wizard.step), Some(0));
        send(&mut rig.app, Message::Navigate(Page::Applications));
        assert_eq!(rig.app.tip, None, "no tip while the questions are open");
        assert!(settings::load().onboarding.wants_questions(), "reopened until answered");
    }

    #[test]
    fn a_settings_file_that_cannot_be_written_still_lets_the_questions_close() {
        let mut rig = rig_with("onbreadonly", guided());
        let blocked = rig._dir.path().join("blocked");
        std::fs::write(&blocked, "").unwrap();
        settings::use_test_file(Some(blocked.join("settings.json")));
        send(&mut rig.app, Message::Onboarding(Onboard::Goal(Goal::Privacy)));
        send(&mut rig.app, Message::Onboarding(Onboard::Skip));
        assert_eq!(rig.app.wizard, None);
        assert!(rig.app.notice.as_deref().is_some_and(|notice| notice.starts_with("Failed to save settings")));
        send(&mut rig.app, Message::DismissNotice);

        send(&mut rig.app, Message::Navigate(Page::Updates));
        send(&mut rig.app, Message::TipNext);
        assert!(rig.app.notice.is_some(), "the failed save is reported");
        send(&mut rig.app, Message::Navigate(Page::Updates));
        assert_eq!(rig.app.tip, None, "the choice holds until the app closes");
    }

    /// Every text in the view and where it was laid out, at `size`.
    fn texts(app: &App, size: iced::Size) -> Vec<(String, iced::Rectangle)> {
        texts_with_tree(app, size, &mut iced::advanced::widget::Tree::empty())
    }

    fn texts_with_tree(app: &App, size: iced::Size, tree: &mut iced::advanced::widget::Tree) -> Vec<(String, iced::Rectangle)> {
        use iced::advanced::widget::Operation;
        use iced::advanced::{Layout, layout};
        struct Texts(Vec<(String, iced::Rectangle)>);
        impl Operation for Texts {
            fn traverse(&mut self, operate: &mut dyn FnMut(&mut dyn Operation)) {
                operate(self);
            }
            fn text(&mut self, _id: Option<&iced::advanced::widget::Id>, bounds: iced::Rectangle, text: &str) {
                self.0.push((text.to_owned(), bounds));
            }
        }
        let renderer = headless::renderer();
        let mut root = crate::views::view(app);
        tree.diff(root.as_widget());
        let node = root.as_widget_mut().layout(tree, &renderer, &layout::Limits::new(iced::Size::ZERO, size));
        let mut found = Texts(Vec::new());
        root.as_widget_mut().operate(tree, Layout::new(&node), &renderer, &mut found);
        found.0
    }

    #[test]
    fn cached_applications_follow_filter_manager_versions_and_window_width() {
        let mut rig = rig("list-cache");
        let app = &mut rig.app;
        app.appearance = Appearance::Dark;
        let mut tree = iced::advanced::widget::Tree::empty();
        let size = iced::Size::new(1280.0, 800.0);
        let original = texts_with_tree(app, size, &mut tree);
        assert!(original.iter().any(|(s, _)| s == "7zip.7zip"));
        assert!(original.iter().any(|(s, _)| s == "Firefox"));
        assert_eq!(original, texts_with_tree(app, size, &mut tree));
        send(app, Message::Query("firefox".into()));
        let results = texts_with_tree(app, size, &mut tree);
        assert!(results.iter().any(|(s, _)| s == "Firefox"));
        assert!(!results.iter().any(|(s, _)| s == "7zip.7zip"));
        send(app, Message::Query(String::new()));
        assert_eq!(original, texts_with_tree(app, size, &mut tree));
        send(app, Message::Apps(AppsMessage::Category("Utilities".into())));
        send(app, Message::Apps(AppsMessage::Manager(PackageManager::Chocolatey)));
        app.installed.insert("7zip".into(), "24.0".into());
        app.upgrades.insert("7zip.7zip".into(), "25.0".into());
        let changed = texts_with_tree(app, size, &mut tree);
        assert!(changed.iter().any(|(s, _)| s == "7zip"));
        assert!(changed.iter().any(|(s, _)| s == "24.0 -> 25.0"));
        assert!(!changed.iter().any(|(s, _)| s == "Firefox"));
        send(app, Message::Apps(AppsMessage::Toggled("7zip".into())));
        settle(app);
        assert_eq!(texts_with_tree(app, size, &mut tree), texts(app, size));
        app.appearance = Appearance::Light;
        let cached = frame_pixels(app, size, &mut tree, false);
        let fresh = frame_pixels(app, size, &mut iced::advanced::widget::Tree::empty(), false);
        assert!(cached == fresh, "cached rows kept the previous colors or selection");
        let narrow = iced::Size::new(980.0, 600.0);
        assert_eq!(texts_with_tree(app, narrow, &mut tree), texts(app, narrow));
    }

    /// The last text equal to `label`, which is the one on the top layer.
    fn find(texts: &[(String, iced::Rectangle)], label: &str) -> iced::Rectangle {
        texts.iter().rev().find(|(text, _)| text == label).map(|(_, bounds)| *bounds).unwrap_or_else(|| panic!("no '{label}'"))
    }

    /// Laid out whole inside the window. A squeezed row gets a height of 0,
    /// so the height has to be a full line.
    fn inside(bounds: iced::Rectangle, size: iced::Size) -> bool {
        bounds.height >= 14.0
            && bounds.x >= 0.0
            && bounds.y >= 0.0
            && bounds.x + bounds.width <= size.width + 0.5
            && bounds.y + bounds.height <= size.height + 0.5
    }

    #[test]
    fn cleaner_rows_fill_the_file_count_in_every_language() {
        let mut rig = rig("cleanrows");
        send(&mut rig.app, Message::Navigate(Page::Inspector));
        send(&mut rig.app, Message::InspectorPage(InspectorPageMessage::Tab(InspectorTab::Cleaner)));
        let target = cleaner::targets().into_iter().next().unwrap();
        for (files, noun) in [(1, Msg::FilesCountOne), (2, Msg::FilesCountFew), (5, Msg::FilesCountMany)] {
            rig.app.clean_results = vec![(target.clone(), ScanResult { bytes: 4096, files })];
            for &language in Language::ALL {
                rig.app.language = language;
                let group = i18n::clean_target(language, &target).1;
                let expected = format_2(t(language, noun), group, &files.to_string());
                let found = texts(&rig.app, headless::BOUNDS);
                assert!(found.iter().any(|(text, _)| *text == expected), "{language:?} {files}: no '{expected}'");
                let row = found.iter().find(|(text, _)| text.starts_with(group) && text.contains(&files.to_string()));
                let row = row.unwrap_or_else(|| panic!("{language:?}: no cleaner row"));
                assert!(!row.0.contains('{'), "{language:?}: {}", row.0);
            }
        }
    }

    #[test]
    fn tweak_tabs_fit_with_the_appx_inspector_open_in_every_language() {
        let mut rig = rig("appxtabs");
        let app = &mut rig.app;
        send(app, Message::SearchSelected(SearchKind::Appx, "microsoft-windows-feedback-hub".into()));
        settle(app);
        for &language in Language::ALL {
            app.language = language;
            for width in [980.0, 1024.0, 1280.0] {
                let size = iced::Size::new(width, 600.0);
                let found = texts(app, size);
                for tab in TweakTab::ALL {
                    let label = tab.title_in(language);
                    let bounds = find(&found, label);
                    assert!(inside(bounds, size) && bounds.height < 26.0, "{language:?} {width} {label}: {bounds:?}");
                    assert!(bounds.x + bounds.width <= width - INSPECTOR_WIDTH, "{language:?} {label} overlaps the inspector");
                }
            }
        }
    }

    #[test]
    fn applications_toolbar_and_categories_fit_1024_with_the_inspector_open() {
        let size = iced::Size::new(1024.0, 700.0);
        for &language in Language::ALL {
            let mut rig = rig("apptoolbar");
            rig.app.language = language;
            rig.app.catalog = Arc::new(Catalog::load_in(language.tag()).unwrap());
            send(&mut rig.app, Message::Navigate(Page::Applications));
            drop(rig.app.update(Message::Inspect(Inspected::App("7zip".to_owned()))));
            settle(&mut rig.app);
            let found = texts(&rig.app, size);
            for msg in [Msg::ShowInstalled, Msg::UpgradeAll, Msg::ClearSelection] {
                let label = t(language, msg);
                let bounds = find(&found, label);
                assert!(inside(bounds, size) && bounds.height < 28.0, "{language:?} '{label}': {bounds:?}");
            }
            // Category names come from the translated catalog. The first match
            // is the chip; the list repeats the name as a group title.
            for category in rig.app.catalog.app_categories() {
                let chip = found.iter().find(|(text, _)| *text == category).map(|(_, bounds)| *bounds).unwrap();
                assert!(inside(chip, size), "{language:?}: category '{category}' is cut off: {chip:?}");
            }
        }
    }

    #[test]
    fn switching_the_language_translates_the_catalog_and_resets_category_filters() {
        let mut rig = rig("langcatalog");
        let english = rig.app.catalog.tweak("telemetry").unwrap().name.clone();
        send(&mut rig.app, Message::Query("telemetry".into()));
        assert_eq!(rig.app.hits[0].title, english);
        let category = rig.app.catalog.app_categories()[0].to_owned();
        send(&mut rig.app, Message::Apps(AppsMessage::Category(category)));
        assert_eq!(rig.app.categories.len(), 1);
        send(&mut rig.app, Message::Settings(SettingsMessage::Language(Language::Pl)));
        assert_eq!(rig.app.catalog.tweak("telemetry").unwrap().name, "Ogranicz telemetrię Windows");
        assert!(rig.app.categories.is_empty(), "an English category name would filter out everything");
        assert_eq!(rig.app.hits[0].title, rig.app.catalog.tweak("telemetry").unwrap().name);
        send(&mut rig.app, Message::Settings(SettingsMessage::Language(Language::En)));
        assert_eq!(rig.app.hits[0].title, english);
        assert_eq!(rig.app.catalog.tweak("telemetry").unwrap().name, english);
    }

    /// 878x425 is what a 1366x768 screen at 150 % leaves, see `window_layout`.
    const SIZES: [iced::Size; 3] = [iced::Size::new(878.0, 425.0), iced::Size::new(980.0, 600.0), iced::Size::new(1280.0, 800.0)];

    #[test]
    fn exit_buttons_fit_on_one_line_in_every_language_with_all_queues_visible() {
        let mut rig = rig("exitbuttons");
        let app = &mut rig.app;
        for queue in [Queue::Tweaks, Queue::Apps, Queue::Appx, Queue::Features] {
            app.selection_mut(queue).insert("pending".into());
        }
        let size = SIZES[0];
        for &lang in Language::ALL {
            app.language = lang;
            for (action, label) in [
                (ExitAction::Close, Msg::ConfirmDiscardAction),
                (ExitAction::Relaunch, Msg::RestartAsAdministrator),
                (ExitAction::Update("setup.exe".into()), Msg::AppUpdateInstall),
            ] {
                let _ = app.request_exit(action);
                let found = texts(app, size);
                let stay = find(&found, t(lang, Msg::ConfirmStay));
                let leave = find(&found, t(lang, label));
                for bounds in [stay, leave] {
                    assert!(inside(bounds, size) && bounds.height <= 21.0, "{lang:?} {label:?}: {bounds:?}");
                }
                assert!(stay.x + stay.width < leave.x && (stay.y - leave.y).abs() < 1.0, "{lang:?} {label:?}");
                send(app, Message::Answer(false));
                assert_eq!(app.queues().count(), 4);
            }
        }
    }

    #[test]
    fn every_question_screen_keeps_its_buttons_in_a_small_window_in_every_language() {
        for &lang in Language::ALL {
            let mut rig = rig_with("onbsmall", guided());
            rig.app.language = lang;
            let answers = [
                Onboard::Goal(Goal::CleanInstall),
                Onboard::KeepFiles(false),
                Onboard::BuildIso(true),
                Onboard::Depth(Depth::Everything),
            ];
            for step in 0..WIZARD_STEPS {
                for size in SIZES {
                    let texts = texts(&rig.app, size);
                    let mut labels = vec![t(lang, Msg::OnbSkip)];
                    if step > 0 {
                        labels.push(t(lang, Msg::OnbBack));
                    }
                    if step == SUMMARY_STEP {
                        labels.push(t(lang, Msg::OnbStart));
                    }
                    for label in labels {
                        let bounds = find(&texts, label);
                        assert!(inside(bounds, size), "{lang:?} step {step} at {size:?}: '{label}' at {bounds:?}");
                    }
                }
                if let Some(answer) = answers.get(step) {
                    send(&mut rig.app, Message::Onboarding(*answer));
                }
            }
        }
    }

    #[test]
    fn every_tip_fits_beside_an_open_drawer_in_a_small_window_in_every_language() {
        for &lang in Language::ALL {
            let mut rig = toured("tipsmall");
            rig.app.language = lang;
            for page in Page::ALL {
                send(&mut rig.app, Message::Navigate(page));
                send(&mut rig.app, Message::Inspect(Inspected::Tweak("telemetry".to_owned())));
                settle(&mut rig.app);
                assert_eq!(rig.app.tip, page.area());
                let drawer = crate::theme::INSPECTOR_WIDTH;
                for size in SIZES {
                    let texts = texts(&rig.app, size);
                    for label in [t(lang, Msg::TipNext), t(lang, Msg::TipNever)] {
                        let bounds = find(&texts, label);
                        assert!(inside(bounds, size), "{lang:?} {page:?} at {size:?}: '{label}' at {bounds:?}");
                        assert!(bounds.x + bounds.width <= size.width - drawer, "{lang:?} {page:?}: '{label}' under the drawer");
                        assert!(bounds.x >= crate::theme::SIDEBAR_WIDTH, "{lang:?} {page:?}: '{label}' over the sidebar");
                    }
                }
                send(&mut rig.app, Message::TipDismiss);
                send(&mut rig.app, Message::CloseInspector);
                settle(&mut rig.app);
            }
        }
    }

    #[test]
    fn a_press_outside_the_tip_closes_it_and_still_reaches_the_page() {
        use iced::mouse;
        let mut rig = toured("tipoutside");
        send(&mut rig.app, Message::Navigate(Page::Applications));
        settle(&mut rig.app);
        assert_eq!(rig.app.tip, Some(Area::Applications));
        let renderer = headless::renderer();
        let mut tree = headless::tree(&rig.app);
        let found = texts(&rig.app, headless::BOUNDS);
        let press = iced::Event::Mouse(mouse::Event::ButtonPressed(mouse::Button::Left));
        let release = iced::Event::Mouse(mouse::Event::ButtonReleased(mouse::Button::Left));

        // On the tip's own text: nothing happens.
        let body = find(&found, crate::i18n::t(Language::En, Msg::TipApplications)).center();
        let (_, messages) = headless::pass(&rig.app, &mut tree, &renderer, Some((press.clone(), body)));
        assert!(messages.is_empty(), "{messages:?}");

        // On the sidebar row of another page: the tip closes and the row still works.
        let row = texts(&rig.app, headless::BOUNDS)
            .into_iter()
            .find(|(text, _)| text == Page::Updates.title_in(Language::En))
            .map(|(_, bounds)| bounds.center())
            .unwrap();
        let (_, messages) = headless::pass(&rig.app, &mut tree, &renderer, Some((press, row)));
        assert!(matches!(messages.as_slice(), [Message::TipDismiss]), "{messages:?}");
        for message in messages {
            send(&mut rig.app, message);
        }
        assert_eq!(rig.app.tip, None);
        let (_, messages) = headless::pass(&rig.app, &mut tree, &renderer, Some((release, row)));
        assert!(matches!(messages.as_slice(), [Message::Navigate(Page::Updates)]), "{messages:?}");
        assert!(settings::load().onboarding.tip_due(Area::Applications), "closing from outside saves nothing");
    }

    #[test]
    fn the_tip_and_the_questions_never_show_with_a_dialog() {
        let mut rig = toured("tipdialog");
        send(&mut rig.app, Message::Navigate(Page::Updates));
        assert!(rig.app.tip.is_some());
        rig.app.confirm = Some(Confirm::DisableUpdates);
        let found = texts(&rig.app, headless::BOUNDS);
        assert!(!found.iter().any(|(text, _)| text == t(Language::En, Msg::TipNext)), "the dialog hides the tip");
        rig.app.confirm = None;

        send(&mut rig.app, Message::Settings(SettingsMessage::ShowOnboardingAgain));
        let found = texts(&rig.app, headless::BOUNDS);
        assert!(!found.iter().any(|(text, _)| text == t(Language::En, Msg::TipNext)));
        assert!(found.iter().any(|(text, _)| text == t(Language::En, Msg::OnbSkip)));
    }

    #[test]
    fn the_settings_buttons_work_in_a_window_a_deep_link_opened() {
        let mut rig = rig_with("onblinkedsettings", StartView::default());
        send(&mut rig.app, Message::Navigate(Page::Settings));
        send(&mut rig.app, Message::Settings(SettingsMessage::ShowOnboardingAgain));
        assert_eq!(rig.app.wizard.map(|wizard| wizard.step), Some(0));
        send(&mut rig.app, Message::Onboarding(Onboard::Skip));
        send(&mut rig.app, Message::Navigate(Page::System));
        assert_eq!(rig.app.tip, Some(Area::System), "tips follow once the user asked for the introduction");
    }

    fn key_press(key: Key) -> keyboard::Event {
        keyboard::Event::KeyPressed {
            modified_key: key.clone(),
            key,
            physical_key: keyboard::key::Physical::Unidentified(keyboard::key::NativeCode::Unidentified),
            location: keyboard::Location::Standard,
            modifiers: Modifiers::default(),
            text: None,
            repeat: false,
        }
    }

    fn key(app: &mut App, key: Key) {
        send(app, Message::Keyboard(key_press(key)));
    }

    #[test]
    fn number_keys_pick_answers_and_enter_starts_on_the_summary() {
        let mut rig = rig_with("onbkeys", guided());
        key(&mut rig.app, Key::Named(key::Named::Enter));
        assert_eq!(rig.app.wizard.unwrap().step, 0, "Enter does nothing before the summary");
        key(&mut rig.app, Key::Character("9".into()));
        key(&mut rig.app, Key::Character("0".into()));
        key(&mut rig.app, Key::Character("x".into()));
        assert_eq!(rig.app.wizard.unwrap().step, 0, "keys without an answer do nothing");
        for digit in ["3", "2", "1", "2"] {
            key(&mut rig.app, Key::Character(digit.into()));
        }
        let wizard = rig.app.wizard.unwrap();
        assert_eq!(wizard.step, SUMMARY_STEP);
        assert_eq!(
            wizard.answers,
            Answers { goal: Some(Goal::Gaming), keep_files: Some(false), build_iso: Some(true), depth: Some(Depth::Standard) }
        );
        key(&mut rig.app, Key::Character("1".into()));
        assert_eq!(rig.app.wizard.unwrap().step, SUMMARY_STEP, "numbers do nothing on the summary");
        key(&mut rig.app, Key::Named(key::Named::Enter));
        assert_eq!(rig.app.wizard, None);
        assert_eq!(rig.app.page, Page::Tweaks);
        assert_eq!(settings::load().onboarding.status, windowcraft_config::onboarding::Status::Finished);

        // Without the questions the same keys change nothing.
        let selected = rig.app.selected_tweaks.len();
        key(&mut rig.app, Key::Character("2".into()));
        key(&mut rig.app, Key::Named(key::Named::Enter));
        assert_eq!((rig.app.page, rig.app.selected_tweaks.len()), (Page::Tweaks, selected));
    }

    /// Draws the view the way the window would with tiny-skia and saves it as a PNG.
    fn render(app: &App, size: iced::Size, path: &std::path::Path) {
        render_with_focus(app, size, path, false);
    }

    fn render_with_focus(app: &App, size: iced::Size, path: &std::path::Path, focus_switch: bool) {
        let pixels = frame_pixels(app, size, &mut iced::advanced::widget::Tree::empty(), focus_switch);
        image::save_buffer(path, &pixels, size.width as u32, size.height as u32, image::ColorType::Rgba8).unwrap();
    }

    fn frame_pixels(app: &App, size: iced::Size, tree: &mut iced::advanced::widget::Tree, focus_switch: bool) -> Vec<u8> {
        use iced::advanced::renderer::{Headless as _, Style};
        use iced::advanced::widget::{Id, Operation, operation::Focusable};
        use iced::advanced::{Layout, layout};
        struct FirstSwitch(bool);
        impl Operation for FirstSwitch {
            fn traverse(&mut self, operate: &mut dyn FnMut(&mut dyn Operation)) {
                operate(self);
            }

            fn focusable(&mut self, _: Option<&Id>, bounds: iced::Rectangle, state: &mut dyn Focusable) {
                if !self.0 && bounds.size() == iced::Size::new(36.0, 20.0) {
                    state.focus();
                    self.0 = true;
                }
            }
        }
        let mut renderer = headless::renderer();
        let mut root = crate::views::view(app);
        tree.diff(root.as_widget());
        let node = root.as_widget_mut().layout(tree, &renderer, &layout::Limits::new(iced::Size::ZERO, size));
        if focus_switch {
            let mut first = FirstSwitch(false);
            root.as_widget_mut().operate(tree, Layout::new(&node), &renderer, &mut first);
            assert!(first.0, "missing switch");
        }
        // Past the page entrance, so the body is drawn where it rests.
        std::thread::sleep(std::time::Duration::from_millis(260));
        let palette = app.palette();
        let theme = if palette.dark { iced::Theme::Dark } else { iced::Theme::Light };
        root.as_widget().draw(
            tree,
            &mut renderer,
            &theme,
            &Style { text_color: palette.ink },
            Layout::new(&node),
            iced::mouse::Cursor::Unavailable,
            &iced::Rectangle::with_size(size),
        );
        let (width, height) = (size.width as u32, size.height as u32);
        renderer.screenshot(iced::Size::new(width, height), 1.0, palette.base)
    }

    #[test]
    #[ignore = "writes PNG files to WC_PREVIEW_DIR"]
    fn render_safety_screens() {
        let out = std::env::var_os("WC_PREVIEW_DIR").map(std::path::PathBuf::from)
            .unwrap_or_else(|| std::env::temp_dir().join("WindowCraft-preview"));
        std::fs::create_dir_all(&out).unwrap();
        let size = iced::Size::new(1280.0, 800.0);
        let mut rig = toured("safetyimages");
        let app = &mut rig.app;
        app.language = Language::Pl;
        app.catalog = Arc::new(Catalog::load_in("pl").unwrap());
        app.appearance = Appearance::Dark;
        send(app, Message::Navigate(Page::Tweaks));
        send(app, Message::TipDismiss);
        for (id, status) in [
            ("activity", Detection::Applied),
            ("hiber", Detection::NotApplied),
            ("telemetry", Detection::Partial { matched: 4, total: 14 }),
            ("location", Detection::Unavailable),
            ("services", Detection::Unknown),
        ] {
            app.detections.insert(id.into(), status);
        }
        settle(app);
        render(app, size, &out.join("status.png"));
        for id in ["delete-temp-files", "disable-bit-locker", "disable-vbs"] {
            send(app, Message::Tweaks(TweaksMessage::Checked(id.into())));
        }
        send(app, Message::Tweaks(TweaksMessage::Apply));
        assert!(matches!(app.confirm, Some(Confirm::ReviewTweaks(ref ids)) if ids.len() == 3));
        assert!(app.job.is_none());
        settle(app);
        render(app, size, &out.join("review.png"));
        send(app, Message::Answer(false));
        assert!(app.job.is_none());
        send(app, Message::Tweaks(TweaksMessage::Tab(TweakTab::Preferences)));
        settle(app);
        render_with_focus(app, size, &out.join("keyboard.png"), true);
        app.appearance = Appearance::Light;
        render_with_focus(app, size, &out.join("keyboard-light.png"), true);
    }

    /// Writes review images of every page into target/pages-preview. Not part
    /// of the normal run: `cargo test -p windowcraft-app render_pages -- --ignored`.
    #[test]
    #[ignore = "writes PNG files into target/pages-preview"]
    fn render_pages() {
        let out = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target/pages-preview");
        std::fs::create_dir_all(&out).unwrap();
        let size = iced::Size::new(1280.0, 800.0);
        let names = ["applications", "tweaks", "system", "updates", "iso", "time-machine", "inspector", "extensions"];
        for (appearance, suffix) in [(Appearance::Dark, "dark"), (Appearance::Light, "light")] {
            let mut rig = toured("pages");
            rig.app.language = Language::Pl;
            rig.app.appearance = appearance;
            rig.app.upgrades.insert("Mozilla.Firefox".into(), "140.0".into());
            for (page, name) in Page::ALL.iter().zip(names).chain([(&Page::Settings, "settings")]) {
                send(&mut rig.app, Message::Navigate(*page));
                send(&mut rig.app, Message::TipDismiss);
                settle(&mut rig.app);
                render(&rig.app, size, &out.join(format!("{name}-{suffix}.png")));
            }
            send(&mut rig.app, Message::Navigate(Page::Tweaks));
            send(&mut rig.app, Message::Inspect(Inspected::Tweak("telemetry".to_owned())));
            settle(&mut rig.app);
            render(&rig.app, size, &out.join(format!("drawer-{suffix}.png")));
        }
    }

    /// Writes review images of the sidebar into target/sidebar-preview. Not part
    /// of the normal run: `cargo test -p windowcraft-app render_sidebar -- --ignored`.
    #[test]
    #[ignore = "writes PNG files into target/sidebar-preview"]
    fn render_sidebar() {
        let out = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target/sidebar-preview");
        std::fs::create_dir_all(&out).unwrap();
        let size = iced::Size::new(1280.0, 800.0);
        for (appearance, suffix) in [(Appearance::Dark, "dark"), (Appearance::Light, "light")] {
            let mut rig = toured("sidebar");
            rig.app.language = Language::Pl;
            rig.app.appearance = appearance;
            rig.app.upgrades.insert("Mozilla.Firefox".into(), "140.0".into());
            rig.app.upgrades.insert("7zip.7zip".into(), "25.01".into());
            rig.app.upgrades.insert("Git.Git".into(), "2.52.0".into());
            for (page, name) in [(Page::Applications, "apps"), (Page::Tweaks, "tweaks"), (Page::Settings, "settings")] {
                send(&mut rig.app, Message::Navigate(page));
                send(&mut rig.app, Message::TipDismiss);
                settle(&mut rig.app);
                render(&rig.app, size, &out.join(format!("{name}-{suffix}.png")));
            }
            send(&mut rig.app, Message::Navigate(Page::Tweaks));
            send(&mut rig.app, Message::ToggleSidebar);
            settle(&mut rig.app);
            render(&rig.app, size, &out.join(format!("rail-{suffix}.png")));
            // Half way open, with the labels still resolving.
            send(&mut rig.app, Message::ToggleSidebar);
            let start = Instant::now();
            for frame in 1..=6 {
                drop(rig.app.update(Message::Frame(start + std::time::Duration::from_millis(frame * 16))));
            }
            render(&rig.app, size, &out.join(format!("opening-{suffix}.png")));
            settle(&mut rig.app);
        }
    }

    /// Writes the review images in docs/screenshots/onboarding. Not part of
    /// the normal run: `cargo test -p windowcraft-app render_guide_screens -- --ignored`.
    #[test]
    #[ignore = "writes PNG files into docs/screenshots/onboarding"]
    fn render_guide_screens() {
        let out = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../docs/screenshots/onboarding");
        std::fs::create_dir_all(&out).unwrap();
        let large = iced::Size::new(1280.0, 800.0);
        let small = iced::Size::new(878.0, 425.0);
        let answers = [Onboard::Goal(Goal::Gaming), Onboard::KeepFiles(false), Onboard::BuildIso(true), Onboard::Depth(Depth::Standard)];
        let names = ["1-goal", "2-files", "3-iso", "4-depth", "5-summary"];
        for (lang, suffix) in [(Language::En, "en"), (Language::Pl, "pl")] {
            let mut rig = rig_with("render", guided());
            rig.app.language = lang;
            rig.app.appearance = Appearance::Dark;
            for (step, name) in names.iter().enumerate() {
                render(&rig.app, large, &out.join(format!("wizard-{name}-{suffix}.png")));
                if let Some(answer) = answers.get(step) {
                    send(&mut rig.app, Message::Onboarding(*answer));
                }
            }
            render(&rig.app, small, &out.join(format!("wizard-5-summary-878x425-{suffix}.png")));
            send(&mut rig.app, Message::Onboarding(Onboard::Start));
            settle(&mut rig.app);
            render(&rig.app, large, &out.join(format!("after-start-tweaks-tip-{suffix}.png")));
            send(&mut rig.app, Message::TipDismiss);
            for (page, name) in Page::ALL.iter().zip(["applications", "tweaks", "system", "updates", "iso", "time-machine", "inspector", "extensions"]) {
                send(&mut rig.app, Message::Navigate(*page));
                settle(&mut rig.app);
                assert!(rig.app.tip.is_some());
                render(&rig.app, large, &out.join(format!("tip-{name}-{suffix}.png")));
                send(&mut rig.app, Message::TipDismiss);
            }
            send(&mut rig.app, Message::Navigate(Page::Settings));
            settle(&mut rig.app);
            render(&rig.app, large, &out.join(format!("settings-guide-{suffix}.png")));
        }
    }

    #[test]
    fn a_found_update_shows_a_banner_until_dismissed_or_turned_off() {
        let mut rig = rig("app-update");
        let release = Release { version: "9.0.0".to_owned(), url: format!("{}/tag/v9.0.0", app_update::RELEASES_PAGE) };
        send(&mut rig.app, Message::Settings(SettingsMessage::AppUpdateChecked(Ok(Some(release.clone())))));
        assert_eq!(rig.app.app_update, AppUpdate::Available(release.clone()));
        assert!(rig.app.app_update_banner);
        // The test copy is not the installed one, so Install mode only shows the banner.
        assert!(rig.app.settings.update_attempted.is_empty());
        send(&mut rig.app, Message::Settings(SettingsMessage::DismissAppUpdate));
        assert!(!rig.app.app_update_banner);

        send(&mut rig.app, Message::Settings(SettingsMessage::AppUpdateChecked(Ok(Some(release)))));
        send(&mut rig.app, Message::Settings(SettingsMessage::UpdateMode(UpdateMode::Off)));
        assert!(!rig.app.app_update_banner);
        assert_eq!(settings::load().update_mode, UpdateMode::Off);

        send(&mut rig.app, Message::Settings(SettingsMessage::AppUpdateChecked(Ok(None))));
        assert_eq!(rig.app.app_update, AppUpdate::Newest);
        send(&mut rig.app, Message::Settings(SettingsMessage::AppUpdateChecked(Err("offline".to_owned()))));
        assert_eq!(rig.app.app_update, AppUpdate::Failed("offline".to_owned()));
        assert_eq!(rig.app.notice, None, "a failed check shows only in Settings");

        // A schedule write at startup that fails leaves no notice.
        rig.app.schedule_busy = true;
        send(&mut rig.app, Message::Settings(SettingsMessage::ScheduleApplied(Err::<(), String>("denied".to_owned()).or(Ok(())), false)));
        assert_eq!(rig.app.notice, None);
    }

    /// Writes the Settings page with a found update and a tip card to
    /// target/screens/settings, Polish, light and dark, 1280x800.
    /// `cargo test -p windowcraft-app render_settings_screens -- --ignored`.
    #[test]
    #[ignore = "writes PNG files into target/screens"]
    fn render_settings_screens() {
        let out = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target/screens/settings");
        std::fs::create_dir_all(&out).unwrap();
        let size = iced::Size::new(1280.0, 800.0);
        for (appearance, name) in [(Appearance::Light, "light"), (Appearance::Dark, "dark")] {
            let mut rig = toured("render-settings");
            rig.app.language = Language::Pl;
            rig.app.appearance = appearance;
            send(&mut rig.app, Message::Navigate(Page::Settings));
            let release = Release { version: "1.7.0".to_owned(), url: format!("{}/tag/v1.7.0", app_update::RELEASES_PAGE) };
            send(&mut rig.app, Message::Settings(SettingsMessage::AppUpdateChecked(Ok(Some(release)))));
            settle(&mut rig.app);
            rig.app.tip = None;
            render(&rig.app, size, &out.join(format!("settings-{name}.png")));
            send(&mut rig.app, Message::Settings(SettingsMessage::ShowTipsAgain));
            send(&mut rig.app, Message::Navigate(Page::Updates));
            settle(&mut rig.app);
            render(&rig.app, size, &out.join(format!("tip-{name}.png")));
        }
    }

    /// Writes the Extensions page in each list state to target/screens/extensions,
    /// English and Polish, dark, 1280x800, with sample entries.
    /// `cargo test -p windowcraft-app render_extension_list_screens -- --ignored`.
    #[test]
    #[ignore = "writes PNG files into target/screens"]
    fn render_extension_list_screens() {
        let out = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target/screens/extensions");
        std::fs::create_dir_all(&out).unwrap();
        let size = iced::Size::new(1280.0, 800.0);
        let (stripper, newer, others) = sample_listings();
        let installed = Installed { listing: stripper.clone(), exe: PathBuf::from("metadata-stripper.exe") };
        let converter = Installed { listing: listing_with_choices(), exe: PathBuf::from("file-converter.exe") };
        let mut available = vec![stripper];
        available.extend(others.iter().cloned());
        let mut updated = vec![newer];
        updated.extend(others.iter().cloned());
        for (lang, suffix) in [(Language::En, "en"), (Language::Pl, "pl")] {
            let mut rig = toured("render-extensions");
            rig.app.language = lang;
            rig.app.appearance = Appearance::Dark;
            send(&mut rig.app, Message::Navigate(Page::Extensions));
            let failed = extension_list_error(lang, EngineError::Network("(504 Gateway Timeout)".to_owned()));
            for (state, mine, name) in [
                (ExtensionList::NotFetched, Vec::new(), "1-start"),
                (ExtensionList::Fetching, Vec::new(), "2-fetching"),
                (ExtensionList::Fetched(Vec::new()), Vec::new(), "3-empty"),
                (ExtensionList::Fetched(available.clone()), Vec::new(), "4-list"),
                (ExtensionList::Fetched(available.clone()), vec![installed.clone()], "5-installed"),
                (ExtensionList::Fetched(updated.clone()), vec![installed.clone()], "6-update"),
                (ExtensionList::Failed(failed), vec![installed.clone()], "7-failed"),
                (ExtensionList::NotFetched, vec![converter.clone(), installed.clone()], "8-choices"),
            ] {
                rig.app.extensions = state;
                finish_extension_scan(&mut rig.app, mine);
                settle(&mut rig.app);
                rig.app.tip = None;
                render(&rig.app, size, &out.join(format!("{name}-{suffix}.png")));
            }
            rig.app.extensions = ExtensionList::NotFetched;
            finish_extension_scan(&mut rig.app, vec![Installed { listing: listing_with_link(), exe: PathBuf::from("youtube-downloader.exe") }]);
            // A made-up folder, so no path of this computer appears.
            rig.app.save_folder = Some(PathBuf::from(r"C:\Users\User\Downloads"));
            for (link, name) in [("", "9-link-empty"), ("https://example.com/watch?v=a", "10-link-refused"), ("https://youtu.be/jNQXAC9IVRw", "11-link")] {
                send(&mut rig.app, Message::Extension(ExtensionMessage::Link("youtube-downloader".to_owned(), link.to_owned())));
                settle(&mut rig.app);
                rig.app.tip = None;
                render(&rig.app, size, &out.join(format!("{name}-{suffix}.png")));
            }
        }
    }

    /// Writes the whole ISO page, English and Polish, into target/iso-shots, so
    /// the layout can be checked without scrolling.
    /// `cargo test -p windowcraft-app render_iso_screens -- --ignored`.
    #[test]
    #[ignore = "writes PNG files into target/iso-shots"]
    fn render_iso_screens() {
        let out = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target/iso-shots");
        std::fs::create_dir_all(&out).unwrap();
        for (lang, suffix) in [(Language::En, "en"), (Language::Pl, "pl")] {
            let mut rig = toured("render-iso");
            rig.app.language = lang;
            rig.app.appearance = Appearance::Dark;
            send(&mut rig.app, Message::Navigate(Page::Iso));
            let image = ImageInfo {
                index: 6,
                name: "Windows 11 Pro".to_owned(),
                edition: "Professional".to_owned(),
                architecture: "x64".to_owned(),
                build: "26300".to_owned(),
            };
            rig.app.iso.opening = true;
            send(&mut rig.app, Message::Iso(IsoMessage::Images(0, Ok(vec![image]))));
            send(&mut rig.app, Message::Iso(IsoMessage::Group("terminal".to_owned(), true)));
            send(&mut rig.app, Message::Iso(IsoMessage::Group("defender".to_owned(), true)));
            send(&mut rig.app, Message::Iso(IsoMessage::DisableOnly("defender".to_owned(), true)));
            settle(&mut rig.app);
            rig.app.tip = None;
            render(&rig.app, iced::Size::new(1280.0, 5200.0), &out.join(format!("iso-{suffix}.png")));
        }
    }

    /// Writes the README screenshots in docs/screenshots: English, dark, 1280x800,
    /// on the test sandbox, so no data of this computer appears.
    /// `cargo test -p windowcraft-app render_readme_screens -- --ignored`.
    #[test]
    #[ignore = "writes PNG files into docs/screenshots"]
    fn render_readme_screens() {
        let out = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../docs/screenshots");
        std::fs::create_dir_all(&out).unwrap();
        let size = iced::Size::new(1280.0, 800.0);
        let mut rig = toured("render-readme");
        rig.app.language = Language::En;
        rig.app.appearance = Appearance::Dark;
        let shot = |app: &mut App, name: &str| {
            settle(app);
            app.tip = None;
            render(app, size, &out.join(format!("{name}.png")));
        };

        send(&mut rig.app, Message::Navigate(Page::Tweaks));
        let telemetry = Inspected::Tweak("telemetry".to_owned());
        send(&mut rig.app, Message::Inspect(telemetry.clone()));
        let tweak = rig.app.find_tweak("telemetry").unwrap();
        let rows = rig.app.engine.inspect(tweak, &TweakAction::Apply).unwrap();
        send(&mut rig.app, Message::InspectResult(telemetry.clone(), Ok((rows, false))));
        shot(&mut rig.app, "tweaks");
        send(&mut rig.app, Message::Inspect(telemetry));

        let app = &mut rig.app;
        send(app, Message::Navigate(Page::Applications));
        send(app, Message::Apps(AppsMessage::Category("Utilities".into())));
        for id in ["7zip", "autohotkey", "bitwarden"] {
            assert!(app.catalog.app(id).is_some());
            send(app, Message::Apps(AppsMessage::Toggled(id.into())));
        }
        shot(app, "applications");
        send(app, Message::Tweaks(TweaksMessage::Checked("location".into())));
        send(app, Message::CloseRequested);
        assert_eq!(app.confirm, Some(Confirm::DiscardQueue(ExitAction::Close)));
        shot(app, "pending");
        send(app, Message::Answer(false));
        send(app, Message::Apps(AppsMessage::Clear));
        send(app, Message::Tweaks(TweaksMessage::Checked("location".into())));

        for (page, name) in [
            (Page::System, "system"),
            (Page::Extensions, "extensions"),
            (Page::Settings, "settings"),
            (Page::Iso, "iso"),
        ] {
            send(&mut rig.app, Message::Navigate(page));
            if page == Page::Iso {
                rig.app.iso.path = r"C:\Users\Public\Downloads\Win11_26H2_English_x64.iso".to_owned();
                let image = |index: u32, name: &str, edition: &str| ImageInfo {
                    index,
                    name: name.to_owned(),
                    edition: edition.to_owned(),
                    architecture: "x64".to_owned(),
                    build: "26300".to_owned(),
                };
                let images = vec![image(1, "Windows 11 Home", "Core"), image(5, "Windows 11 Pro", "Professional")];
                rig.app.iso.opening = true;
                send(&mut rig.app, Message::Iso(IsoMessage::Images(0, Ok(images))));
                assert_eq!(rig.app.iso.selected, Some(5));
            }
            if page == Page::Extensions {
                let (stripper, _, _) = sample_listings();
                let listings = vec![stripper.clone(), listing_with_choices(), listing_with_link()];
                assert!(listings.iter().all(|entry| entry.download_here().is_some()));
                rig.app.extensions = ExtensionList::Fetched(listings);
                finish_extension_scan(&mut rig.app, vec![Installed { listing: stripper, exe: PathBuf::from("metadata-stripper.exe") }]);
            }
            shot(&mut rig.app, name);
        }

        let mut first = rig_with("render-readme-first", guided());
        first.app.language = Language::En;
        first.app.appearance = Appearance::Dark;
        for answer in [Onboard::Goal(Goal::Gaming), Onboard::KeepFiles(true), Onboard::BuildIso(false), Onboard::Depth(Depth::Standard)] {
            send(&mut first.app, Message::Onboarding(answer));
        }
        settle(&mut first.app);
        render(&first.app, size, &out.join("first-start.png"));
    }
}
