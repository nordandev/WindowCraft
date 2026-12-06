// Made by Nordan
//! The three-column workspace and its eight modules.

use crate::app::*;
use crate::i18n::{self, Language, Msg, format_1, format_2, format_3, t};
use crate::settings::{CheckInterval, UpdateMode};
use windowcraft_engine::extensions::{self, Installed, Listing};
use crate::icons::Icon;
use crate::press::press;
use crate::theme::*;
use crate::ui::*;
use iced::widget::{Column, Row, column, container, mouse_area, opaque, row, scrollable, space, stack, text_input};
use iced::{Alignment, Border, Color, Length, Padding, mouse};
use windowcraft_config::{Area, CleanScope, Depth, FeatureKind, Goal, SearchKind, Tweak, TweakGroup, TweakKind};
use windowcraft_engine::Detection;
use windowcraft_engine::autoruns::EntrySource;
use windowcraft_engine::gaming::InterruptPriority;
use windowcraft_engine::packages::PackageManager;
use windowcraft_engine::services::is_protected;
use windowcraft_engine::snapshot::{Change, SessionState, unix_now};
use windowcraft_iso::groups::{self, Mode};
use windowcraft_iso::msdownload;
use windowcraft_iso::recipe::{self, Compression};

mod onboarding_view;
mod page_apps;
mod page_tweaks;
mod page_system;
mod page_iso;
mod page_extensions;
mod page_time_machine;
mod page_inspector;
mod page_settings;
mod drawer;

use onboarding_view::*;
use page_apps::*;
use page_tweaks::*;
use page_system::*;
use page_iso::*;
use page_extensions::*;
use page_time_machine::*;
use page_inspector::*;
use page_settings::*;
use drawer::*;

/// Wider than the visible hairline, so the edge is easy to grab.
const DRAWER_GRIP: f32 = 14.0;
const LOG_LINES_SHOWN: usize = 40;
/// The running version, compared with what an extension asks for.
const APP_VERSION: &str = env!("CARGO_PKG_VERSION");

/// Sidebar icons, in the order of `Page::ALL`.
const PAGE_ICONS: [Icon; 8] = [
    Icon::Apps,
    Icon::Tweaks,
    Icon::Wrench,
    Icon::Refresh,
    Icon::Disc,
    Icon::Clock,
    Icon::Gauge,
    Icon::Layers,
];

pub fn view(app: &App) -> El<'_> {
    let p = app.palette();
    crate::press::set_ring_color(p.accent);
    let drawer_width = app.timeline.channels[DRAWER].value().max(0.0) as f32;

    // Only the center and drawer paint opaque surfaces. The sidebar stays
    // translucent so the window backdrop shows through it.
    let workspace = container(center(app, p))
        .width(Length::Fill)
        .height(Length::Fill)
        .style(move |_| container::background(p.base));
    let mut columns = Row::new().push(sidebar(app, p)).push(workspace);
    if drawer_width > 0.5 {
        columns = columns.push(
            container(inspector(app, p))
                .width(drawer_width)
                .height(Length::Fill)
                .clip(true)
                .style(move |_| container::background(p.surface)),
        );
    }

    // Layers come after the workspace, so the workspace keeps its place in
    // the tree and its scroll offset whether a tip or a dialog is up or not.
    let mut layers = stack![container(columns).width(Length::Fill).height(Length::Fill)];
    if let Some(area) = app.tip.filter(|_| app.wizard.is_none() && app.confirm.is_none()) {
        // Under the card: a press anywhere else closes the tip and still
        // reaches the page.
        layers = layers.push(crate::outside::outside(Message::TipDismiss));
        layers = layers.push(tip_card(app, p, area, drawer_width));
    }
    if let Some(wizard) = app.wizard {
        layers = layers.push(wizard_view(app, p, wizard));
    }
    if app.confirm.is_some() {
        layers = layers.push(confirm_dialog(app, p));
    }
    layers.into()
}

/// The width a tip card takes when there is room for it.
pub const TIP_WIDTH: f32 = 340.0;

fn sidebar(app: &App, p: Palette) -> El<'_> {
    let elevation: El<'_> = if app.info.elevated {
        badge(p, t(app.language, Msg::Administrator), p.green)
    } else {
        press(badge(p, t(app.language, Msg::StandardUser), p.amber)).on_press(Message::Relaunch).into()
    };
    let header = column![
        strong("WindowCraft", p.ink),
        mono(format_1(t(app.language, Msg::BuildFormat), &app.info.full_build()), p.ink_tertiary),
        space().height(6),
        elevation,
    ]
    .spacing(1);

    let indicator_y = app.timeline.channels[NAV].value() as f32 * NAV_ROW_HEIGHT;
    let on_settings = app.page == Page::Settings;
    let highlight = container(
        container(space().width(Length::Fill).height(NAV_ROW_HEIGHT - 2.0)).style(move |_| container::Style {
            background: (!on_settings).then(|| p.selected.into()),
            border: Border { radius: CONTROL_RADIUS.into(), ..Border::default() },
            ..container::Style::default()
        }),
    )
    .padding(Padding { top: indicator_y + 1.0, ..Padding::ZERO });

    let mut items = Column::new();
    for (page, icon) in Page::ALL.into_iter().zip(PAGE_ICONS) {
        let active = app.page == page;
        let ink = if active { p.ink } else { p.ink_secondary };
        items = items.push(
            press(
                container(row![icon.view(16.0, ink), caption(page.title_in(app.language), ink)].spacing(10).align_y(Alignment::Center))
                    .width(Length::Fill)
                    .height(NAV_ROW_HEIGHT)
                    .padding([0.0, 10.0])
                    .center_y(NAV_ROW_HEIGHT),
            )
            .on_press(Message::Navigate(page)),
        );
    }

    let appearance_icon = if p.dark { Icon::Moon } else { Icon::Sun };
    container(column![
        container(header).padding(Padding { top: 18.0, right: 14.0, bottom: 16.0, left: 14.0 }),
        container(stack![items].push_under(highlight)).padding([0.0, 8.0]),
        space().height(Length::Fill),
        container(
            row![
                icon_button(p, appearance_icon, Message::CycleAppearance),
                selected_icon_button(p, Icon::Gear, on_settings, Message::Navigate(Page::Settings)),
                mono(concat!("v", env!("CARGO_PKG_VERSION")), p.ink_tertiary)
            ]
            .spacing(6)
            .align_y(Alignment::Center),
        )
        .padding(10),
    ])
    .width(SIDEBAR_WIDTH)
    .height(Length::Fill)
    .style(move |_| container::background(p.sidebar))
    .into()
}

fn center(app: &App, p: Palette) -> El<'_> {
    let search = text_input(t(app.language, Msg::SearchPlaceholder), &app.query)
        .id(search_id())
        .on_input(Message::Query)
        .size(13)
        .font(SANS)
        .padding([6.0, 10.0])
        .width(Length::Fill)
        .style(move |_, _| text_input::Style {
            background: p.elevated.into(),
            border: Border { color: p.border, width: 1.0, radius: CONTROL_RADIUS.into() },
            icon: p.ink_secondary,
            placeholder: p.ink_tertiary,
            value: p.ink,
            selection: Color { a: 0.35, ..p.accent },
        });

    let toolbar = container(
        column![
            // The field takes the room the heading leaves, up to 460 px, so
            // the longer placeholders fit in a wide window and it still
            // shrinks with the inspector open.
            row![
                heading(app.page.title_in(app.language), p.ink),
                container(container(search).max_width(460)).width(Length::Fill).align_x(Alignment::End),
                mono("Ctrl+K", p.ink_tertiary)
            ]
                .spacing(10)
                .align_y(Alignment::Center),
            page_toolbar(app, p),
        ]
        .spacing(10),
    )
    .padding(Padding { top: 16.0, right: 22.0, bottom: 8.0, left: 22.0 });

    let body: El<'_> = if !app.query.trim().is_empty() {
        search_results(app, p)
    } else {
        match app.page {
            Page::Applications => applications(app, p),
            Page::Tweaks if app.tab == TweakTab::Appx => appx_page(app, p),
            Page::Tweaks => tweaks(app, p),
            Page::System => system(app, p),
            Page::Updates => updates(app, p),
            Page::Iso => iso_studio(app, p),
            Page::Extensions => extensions_page(app, p),
            Page::TimeMachine => time_machine(app, p),
            Page::Inspector => inspector_page(app, p),
            Page::Settings => settings_page(app, p),
        }
    };

    // The drift banner and the notice always hold their own slot, empty or
    // not. Iced matches children by position, so a banner that came and went
    // in front of the body would hand the body a fresh state and throw the
    // page back to the top.
    let drift = i18n::drift_summary(app.language, &app.drift)
        .filter(|_| app.page != Page::TimeMachine)
        .filter(|_| app.settings.drift_dismissed != drift_fingerprint(&app.drift))
        .map(|summary| {
            banner(p, Icon::Alert, p.amber, summary, vec![(t(app.language, Msg::ReApply), Message::RepairDrift)], Some(Message::DismissDrift))
        });
    let notice = app.notice.as_ref().map(|notice| {
        let mut actions = Vec::new();
        if app.needs_elevation {
            actions.push((t(app.language, Msg::RestartAsAdministrator), Message::Relaunch));
        }
        if app.notice_failed.as_ref() == Some(notice) {
            banner(p, Icon::Alert, p.amber, notice.clone(), actions, Some(Message::DismissNotice))
        } else {
            banner(p, Icon::Check, p.ink_secondary, notice.clone(), actions, Some(Message::DismissNotice))
        }
    });
    let update = match &app.app_update {
        AppUpdate::Available(release) if app.app_update_banner => Some(banner(
            p,
            Icon::Refresh,
            p.accent,
            format_2(t(app.language, Msg::AppUpdateAvailable), &release.version, APP_VERSION),
            vec![update_action(app.language, release)],
            Some(Message::Settings(SettingsMessage::DismissAppUpdate)),
        )),
        AppUpdate::Downloading(release) => Some(banner(
            p,
            Icon::Refresh,
            p.accent,
            format_1(t(app.language, Msg::AppUpdateDownloading), &release.version),
            Vec::new(),
            None,
        )),
        _ => None,
    };
    let mut main =
        Column::new().push(toolbar).push(banner_slot(drift)).push(banner_slot(notice)).push(banner_slot(update));
    // A new page or tab rises into place by a few pixels. The key changes only
    // when the visible module does, so typing or toggling never replays it.
    let module = match app.page {
        Page::Tweaks => app.tab.index(),
        Page::Inspector => app.inspector_tab.index(),
        _ => 0,
    };
    let key = (app.page.index() as u64) << 8 | (module as u64) << 1 | u64::from(!app.query.trim().is_empty());
    main = main.push(crate::reveal::reveal(body, key));

    let mut layers = stack![main.width(Length::Fill).height(Length::Fill)];
    let dock_progress = app.timeline.channels[DOCK].value() as f32;
    if dock_progress > 0.01 {
        layers = layers.push(dock(app, p, dock_progress));
    }
    layers.width(Length::Fill).height(Length::Fill).into()
}

/// A banner, or nothing, in a container that stays in the tree either way.
/// Column::push drops children of zero fixed size, so an empty space alone
/// would not hold the slot.
fn banner_slot(content: Option<El<'_>>) -> El<'_> {
    match content {
        Some(content) => container(content).padding(Padding { right: 22.0, left: 22.0, bottom: 6.0, ..Padding::ZERO }).into(),
        None => container(space()).into(),
    }
}

/// A one-line message over the page. `close` adds an X at the end.
fn banner<'a>(
    p: Palette,
    icon: Icon,
    color: Color,
    content: String,
    actions: Vec<(&'a str, Message)>,
    close: Option<Message>,
) -> El<'a> {
    let mut line = row![icon.view(15.0, color), body(content, p.ink).width(Length::Fill)]
        .spacing(10)
        .align_y(Alignment::Center);
    for (label, message) in actions {
        line = line.push(button(p, label, None, Tone::Secondary, Some(message)));
    }
    if let Some(message) = close {
        line = line.push(icon_button(p, Icon::Close, message));
    }
    container(line)
        .padding([6.0, 12.0])
        .width(Length::Fill)
        .style(move |_| container::Style {
            background: Some(p.surface.into()),
            border: Border { color: p.border, width: 1.0, radius: GROUP_RADIUS.into() },
            ..container::Style::default()
        })
        .into()
}

fn page_toolbar(app: &App, p: Palette) -> El<'_> {
    match app.page {
        Page::Applications => {
            let mut chips = Row::new().spacing(6);
            for category in app.catalog.app_categories() {
                let active = app.categories.contains(category);
                chips = chips.push(chip(p, category.to_owned(), active, Message::Apps(AppsMessage::Category(category.to_owned()))));
            }
            let manager = tabs(
                p,
                vec!["WinGet", "Chocolatey"],
                app.timeline.channels[TAB].value(),
                84.0,
                |index| Message::Apps(AppsMessage::Manager(if index == 0 { PackageManager::Winget } else { PackageManager::Chocolatey })),
            );
            column![
                row![
                    manager,
                    button(
                        p,
                        if app.checking_upgrades { t(app.language, Msg::CheckingVersions) } else { t(app.language, Msg::ShowInstalled) },
                        Some(Icon::Eye),
                        Tone::Secondary,
                        (!app.checking_upgrades).then_some(Message::Apps(AppsMessage::ShowInstalled)),
                    ),
                    button(p, t(app.language, Msg::UpgradeAll), Some(Icon::Refresh), Tone::Secondary, app.job.is_none().then_some(Message::Apps(AppsMessage::UpgradeAll))),
                    button(p, t(app.language, Msg::ClearSelection), None, Tone::Secondary, Some(Message::Apps(AppsMessage::Clear))),
                ]
                .spacing(8)
                .align_y(Alignment::Center)
                // A narrow window with the inspector open moves buttons to a
                // second line instead of breaking their labels.
                .wrap()
                .vertical_spacing(8),
                // Every category stays reachable: the chips wrap instead of
                // running off the right edge.
                chips.wrap().vertical_spacing(6),
            ]
            .spacing(8)
            .into()
        }
        Page::Tweaks => {
            // Sized from the labels, as in the Inspector, so a long translation fits.
            let labels: Vec<&str> = TweakTab::ALL.iter().map(|tab| tab.title_in(app.language)).collect();
            let width = tab_width(&labels, 104.0);
            let bar = tabs(p, labels, app.timeline.channels[TAB].value(), width, |index| Message::Tweaks(TweaksMessage::Tab(TweakTab::ALL[index])));
            // The tabs get their own line and the actions a line under them,
            // so no single button is left to wrap onto a line of its own.
            let mut controls = row![].spacing(8).align_y(Alignment::Center);
            if app.tab != TweakTab::Appx {
                controls = controls
                    .push(button(p, t(app.language, Msg::PresetMinimal), None, Tone::Secondary, Some(Message::Tweaks(TweaksMessage::Preset(windowcraft_config::PresetName::Minimal)))))
                    .push(button(p, t(app.language, Msg::PresetStandard), None, Tone::Secondary, Some(Message::Tweaks(TweaksMessage::Preset(windowcraft_config::PresetName::Standard)))))
                    .push(button(p, t(app.language, Msg::PresetAdvanced), None, Tone::Secondary, Some(Message::Tweaks(TweaksMessage::Preset(windowcraft_config::PresetName::Advanced)))))
                    .push(button(p, t(app.language, Msg::DetectApplied), None, Tone::Secondary, Some(Message::Tweaks(TweaksMessage::DetectApplied))))
                    .push(button(p, t(app.language, Msg::Clear), None, Tone::Secondary, Some(Message::Tweaks(TweaksMessage::Clear))));
            } else {
                controls = controls.push(button(p, t(app.language, Msg::DefaultRemovals), None, Tone::Secondary, Some(Message::Tweaks(TweaksMessage::AppxDefaults))));
            }
            // Wraps instead of clipping when the inspector narrows this column.
            let controls = controls
                .push(button(p, t(app.language, Msg::Import), None, Tone::Secondary, Some(Message::Tweaks(TweaksMessage::ImportProfile))))
                .push(button(p, t(app.language, Msg::Export), None, Tone::Secondary, Some(Message::Tweaks(TweaksMessage::ExportProfile))))
                .wrap()
                .vertical_spacing(8);
            column![bar, controls].spacing(10).into()
        }
        Page::Inspector => {
            let labels: Vec<&str> = InspectorTab::ALL.iter().map(|tab| tab.title_in(app.language)).collect();
            let width = tab_width(&labels, 100.0);
            tabs(p, labels, app.timeline.channels[TAB].value(), width, |index| Message::InspectorPage(InspectorPageMessage::Tab(InspectorTab::ALL[index])))
        }
        _ => space().height(0).into(),
    }
}

fn dock<'a>(app: &'a App, p: Palette, progress_value: f32) -> El<'a> {
    let content: El<'a> = if let Some(job) = &app.job {
        column![
            row![
                strong(job.label.as_str(), p.ink).width(Length::Fill),
                mono(format!("{:>3.0}%", job.fraction * 100.0), p.ink_secondary),
                button(p, t(app.language, Msg::Cancel), Some(Icon::Stop), Tone::Secondary, Some(Message::CancelJob)),
            ]
            .spacing(10)
            .align_y(Alignment::Center),
            progress(p, job.fraction),
            mono(job.step.as_str(), p.ink_tertiary),
        ]
        .spacing(5)
        .into()
    } else {
        let (count, noun, actions): (usize, &str, Vec<El<'a>>) = match app.page {
            Page::Applications => {
                let count = app.selected_apps.len();
                let noun = app.language.plural(
                    count,
                    t(app.language, Msg::AppsSelectedOne),
                    t(app.language, Msg::AppsSelectedFew),
                    t(app.language, Msg::AppsSelectedMany),
                );
                (
                    count,
                    noun,
                    vec![
                        button(p, t(app.language, Msg::Uninstall), Some(Icon::Trash), Tone::Destructive, Some(Message::Apps(AppsMessage::Uninstall))),
                        button(p, t(app.language, Msg::InstallUpgrade), Some(Icon::Download), Tone::Primary, Some(Message::Apps(AppsMessage::Install))),
                    ],
                )
            }
            Page::Tweaks if app.tab == TweakTab::Appx => {
                let count = app.selected_appx.len();
                let noun = app.language.plural(
                    count,
                    t(app.language, Msg::PackagesSelectedOne),
                    t(app.language, Msg::PackagesSelectedFew),
                    t(app.language, Msg::PackagesSelectedMany),
                );
                (
                    count,
                    noun,
                    vec![
                        button(p, t(app.language, Msg::Install), Some(Icon::Download), Tone::Secondary, Some(Message::Tweaks(TweaksMessage::InstallAppx))),
                        button(p, t(app.language, Msg::Remove), Some(Icon::Trash), Tone::Destructive, Some(Message::Tweaks(TweaksMessage::RemoveAppx))),
                    ],
                )
            }
            Page::System => {
                let count = app.selected_features.len();
                let noun = app.language.plural(
                    count,
                    t(app.language, Msg::FeaturesSelectedOne),
                    t(app.language, Msg::FeaturesSelectedFew),
                    t(app.language, Msg::FeaturesSelectedMany),
                );
                (
                    count,
                    noun,
                    vec![button(p, t(app.language, Msg::InstallFeatures), Some(Icon::Download), Tone::Primary, Some(Message::System(SystemMessage::InstallFeatures)))],
                )
            }
            _ => {
                let count = app.selected_tweaks.len();
                let noun = app.language.plural(
                    count,
                    t(app.language, Msg::TweaksQueuedOne),
                    t(app.language, Msg::TweaksQueuedFew),
                    t(app.language, Msg::TweaksQueuedMany),
                );
                (
                    count,
                    noun,
                    vec![button(p, t(app.language, Msg::RunTweaks), Some(Icon::Play), Tone::Primary, Some(Message::Tweaks(TweaksMessage::Apply)))],
                )
            }
        };
        let mut bar = row![
            mono(count.to_string(), p.ink),
            caption(noun, p.ink_secondary).width(Length::Fill)
        ]
        .spacing(8)
        .align_y(Alignment::Center);
        for action in actions {
            bar = bar.push(action);
        }
        bar.into()
    };

    let lift = (1.0 - progress_value) * 90.0;
    container(
        container(opaque(content))
            .width(560)
            .padding([10.0, 14.0])
            .style(move |_| container::Style {
                background: Some(p.elevated.into()),
                border: Border { color: p.specular, width: 1.0, radius: GROUP_RADIUS.into() },
                shadow: floating_shadow(),
                ..container::Style::default()
            }),
    )
    .width(Length::Fill)
    .height(Length::Fill)
    .align_x(Alignment::Center)
    .align_y(Alignment::End)
    .padding(Padding { bottom: 16.0 - lift, ..Padding::ZERO })
    .into()
}

fn search_results(app: &App, p: Palette) -> El<'_> {
    let rows: Vec<El<'_>> = app
        .hits
        .iter()
        .map(|hit| {
            // The catalog gives English context; tweaks and fixes get the
            // tab or page name in the chosen language instead.
            let detail = match hit.kind {
                SearchKind::Tweak => app
                    .catalog
                    .tweak(&hit.id)
                    .map_or(hit.detail.as_str(), |tweak| i18n::tweak_group(app.language, tweak.group)),
                SearchKind::Fix => Page::System.title_in(app.language),
                _ => hit.detail.as_str(),
            };
            list_row(
                p,
                None,
                hit.title.as_str(),
                detail,
                badge(p, i18n::search_kind(app.language, hit.kind), p.ink_secondary),
                Some(Message::SearchSelected(hit.kind, hit.id.clone())),
            )
        })
        .collect();
    let content: El<'_> = if rows.is_empty() {
        body(t(app.language, Msg::NoMatches), p.ink_secondary).into()
    } else {
        group(p, rows)
    };
    scroll_area(p, content)
}

/// A choice in a pick list, shown by its label and sent as its value.
#[derive(Debug, Clone)]
struct Pick<T> {
    value: T,
    label: String,
}

impl<T: PartialEq> PartialEq for Pick<T> {
    fn eq(&self, other: &Self) -> bool {
        self.value == other.value
    }
}

impl<T> std::fmt::Display for Pick<T> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.label)
    }
}

fn input<'a>(p: Palette, placeholder: &'a str, value: &'a str, on_input: fn(String) -> Message) -> El<'a> {
    text_input(placeholder, value)
        .on_input(on_input)
        .size(12)
        .font(MONO)
        .padding([8.0, 10.0])
        .style(move |_, _| text_input::Style {
            background: p.elevated.into(),
            border: Border { color: p.border, width: 1.0, radius: CONTROL_RADIUS.into() },
            icon: p.ink_secondary,
            placeholder: p.ink_tertiary,
            value: p.ink,
            selection: Color { a: 0.35, ..p.accent },
        })
        .into()
}

/// A full-width caption row inside a group.
fn note_row<'a>(text: &'a str, color: Color) -> El<'a> {
    container(caption(text, color)).width(Length::Fill).padding([10.0, ROW_INSET]).into()
}

/// Icon button that keeps a filled background while its page is open.
fn selected_icon_button<'a>(p: Palette, icon: Icon, selected: bool, on_press: Message) -> El<'a> {
    let ink = if selected { p.ink } else { p.ink_secondary };
    press(container(icon.view(15.0, ink)).padding(5).style(move |_| container::Style {
        background: selected.then(|| p.selected.into()),
        border: Border { radius: CONTROL_RADIUS.into(), ..Border::default() },
        ..container::Style::default()
    }))
    .colors(Color { a: 0.06, ..p.ink }, p.selected)
    .on_press(on_press)
    .into()
}

/// Settings row: a title with a wrapped explanation and a control on the right.
fn setting_row<'a>(p: Palette, title: &'a str, detail: &'a str, control: El<'a>) -> El<'a> {
    let mut label = column![body(title, p.ink)].spacing(1).width(Length::Fill);
    if !detail.is_empty() {
        label = label.push(caption(detail, p.ink_tertiary));
    }
    container(row![label, control].spacing(16).align_y(Alignment::Center))
        .width(Length::Fill)
        .padding([10.0, ROW_INSET])
        .into()
}

/// A catalog option in a pick list: shown by its label in the chosen
/// language, compared and sent by its English value.
#[derive(Debug, Clone)]
struct Choice {
    value: String,
    label: String,
}

impl PartialEq for Choice {
    fn eq(&self, other: &Self) -> bool {
        self.value == other.value
    }
}

impl std::fmt::Display for Choice {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.label)
    }
}

fn choices(options: &[windowcraft_config::ChoiceOption]) -> Vec<Choice> {
    options.iter().map(|option| Choice { value: option.value().to_owned(), label: option.label.clone() }).collect()
}

fn chosen(options: &[Choice], value: Option<&str>) -> Option<Choice> {
    value.and_then(|value| options.iter().find(|choice| choice.value == value).cloned())
}

const SUPPORT_EMAIL: &str = "support@windowcraft.dev";
const WEBSITE_URL: &str = "https://windowcraft.dev";

/// The installed copy installs the new release itself; a portable copy opens
/// the release page.
fn update_action(lang: Language, release: &windowcraft_engine::app_update::Release) -> (&'static str, Message) {
    if windowcraft_engine::app_update::is_installed_copy() {
        (t(lang, Msg::AppUpdateInstall), Message::Settings(SettingsMessage::InstallAppUpdate))
    } else {
        (t(lang, Msg::AppUpdateDownload), Message::Launch(release.url.clone()))
    }
}

fn confirm_dialog(app: &App, p: Palette) -> El<'_> {
    let (title, detail, action): (String, String, &str) = match &app.confirm {
        Some(Confirm::DisableUpdates) => (
            t(app.language, Msg::ConfirmDisableUpdatesTitle).to_owned(),
            t(app.language, Msg::ConfirmDisableUpdatesDetail).to_owned(),
            t(app.language, Msg::ConfirmDisableUpdatesAction),
        ),
        Some(Confirm::RollbackSession(id)) => (
            format_1(t(app.language, Msg::ConfirmRollbackSessionTitle), &id.to_string()),
            t(app.language, Msg::ConfirmRollbackSessionDetail).to_owned(),
            t(app.language, Msg::ConfirmRollbackSessionAction),
        ),
        Some(Confirm::EraseDisk { number, disk }) => (
            format_1(t(app.language, Msg::ConfirmEraseDiskTitle), &number.to_string()),
            format_1(t(app.language, Msg::ConfirmEraseDiskDetail), &disk.model),
            t(app.language, Msg::ConfirmEraseDiskAction),
        ),
        Some(Confirm::IsoRecover) => (
            t(app.language, Msg::ConfirmIsoRecoverTitle).to_owned(),
            t(app.language, Msg::ConfirmIsoRecoverDetail).to_owned(),
            t(app.language, Msg::ConfirmIsoRecoverAction),
        ),
        Some(Confirm::IsoBreaksServicing(_)) => (
            t(app.language, Msg::ConfirmIsoBreaksTitle).to_owned(),
            t(app.language, Msg::ConfirmIsoBreaksDetail).to_owned(),
            t(app.language, Msg::ConfirmIsoBreaksAction),
        ),
        Some(Confirm::IrreversibleTweak(id)) => (
            t(app.language, Msg::ConfirmIrreversibleTweakTitle).to_owned(),
            format_1(
                t(app.language, Msg::ConfirmIrreversibleTweakDetail),
                app.catalog.tweak(id).map_or(id.as_str(), |tweak| tweak.name.as_str()),
            ),
            t(app.language, Msg::ConfirmIrreversibleTweakAction),
        ),
        Some(Confirm::QuitDuringJob) => (
            t(app.language, Msg::ConfirmQuitDuringJobTitle).to_owned(),
            format_1(
                t(app.language, Msg::ConfirmQuitDuringJobDetail),
                app.job.as_ref().map_or(t(app.language, Msg::UnnamedJob), |job| job.label.as_str()),
            ),
            t(app.language, Msg::ConfirmQuitDuringJobAction),
        ),
        None => (String::new(), String::new(), ""),
    };
    let dialog = container(
        column![
            strong(title, p.ink),
            caption(detail, p.ink_secondary),
            row![
                space().width(Length::Fill),
                button(p, t(app.language, Msg::Cancel), None, Tone::Secondary, Some(Message::Answer(false))),
                button(p, action, None, Tone::Destructive, Some(Message::Answer(true))),
            ]
            .spacing(8),
        ]
        .spacing(10),
    )
    .width(420)
    .padding(18)
    .style(move |_| container::Style {
        background: Some(p.elevated.into()),
        border: Border { color: p.specular, width: 1.0, radius: GROUP_RADIUS.into() },
        shadow: floating_shadow(),
        ..container::Style::default()
    });
    opaque(
        container(dialog)
            .width(Length::Fill)
            .height(Length::Fill)
            .center_x(Length::Fill)
            .center_y(Length::Fill)
            .style(|_| container::background(Color { a: 0.5, ..Color::BLACK })),
    )
}
