// Made by Nordan
//! The sidebar: the app tile and name, the search field, the modules in two
//! groups, and at the bottom Settings and the light or dark switch.
//!
//! It folds to a rail of icons and opens again on a spring (`RAIL`). The
//! rows keep their height at every width, so the highlight of the open page
//! moves on its own spring (`NAV`) the same way in both states. While the
//! sidebar opens, the labels resolve from scrambled characters to text.

use super::*;
use iced::widget::text::Wrapping;
use iced::widget::{Stack, column, text, tooltip};

/// Left edge of the icons, the same in the rail and the full sidebar. The
/// rail is 60 px wide, so a 16 px icon here sits in its middle.
const ICON_X: f32 = 22.0;
/// The nav list is inset this far from the sidebar edge.
const LIST_INSET: f32 = 8.0;
const GROUP_LABEL_HEIGHT: f32 = 30.0;
/// Space above every group label but the first.
const GROUP_GAP: f32 = 8.0;
const HEADER_HEIGHT: f32 = 64.0;
/// Gap between the floating panel and the window edge.
const PANEL_MARGIN: f32 = 8.0;
const PANEL_RADIUS: f32 = 14.0;
const SEARCH_HEIGHT: f32 = 44.0;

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

/// One line of the nav list.
#[derive(Debug, Clone, Copy, PartialEq)]
enum Line {
    Group(Msg, bool),
    Page(Page),
}

impl Line {
    fn height(self) -> f32 {
        match self {
            Self::Group(_, first) => GROUP_LABEL_HEIGHT + if first { 0.0 } else { GROUP_GAP },
            Self::Page(_) => NAV_ROW_HEIGHT,
        }
    }
}

/// The nav list from top to bottom. The tabs of a page stay on the page.
fn lines() -> Vec<Line> {
    let mut out = vec![Line::Group(Msg::SidebarModules, true)];
    out.extend([Page::Applications, Page::Tweaks, Page::System, Page::Updates, Page::Iso].map(Line::Page));
    out.push(Line::Group(Msg::SidebarTools, false));
    out.extend([Page::TimeMachine, Page::Inspector, Page::Extensions].map(Line::Page));
    out
}

/// Top of each page row, by `Page::index`.
fn page_tops(lines: &[Line]) -> Vec<f32> {
    let mut tops = vec![0.0; Page::ALL.len()];
    let mut y = 0.0;
    for line in lines {
        if let Line::Page(page) = line {
            tops[page.index()] = y;
        }
        y += line.height();
    }
    tops
}

/// The highlight follows the `NAV` spring, which moves through page indexes.
fn highlight_top(tops: &[f32], position: f64) -> f32 {
    let last = tops.len() - 1;
    let position = position.clamp(0.0, last as f64);
    let below = position.floor() as usize;
    let above = (below + 1).min(last);
    let share = (position - below as f64) as f32;
    tops[below] + (tops[above] - tops[below]) * share
}

/// `label` while the sidebar opens: characters past `progress` are scrambled.
/// At rest, and while it folds, the label is plain.
fn decode(label: &str, progress: f32, seed: usize) -> String {
    const NOISE: &[char] = &['#', '%', '&', '*', '+', '/', '<', '=', '>', '?', '@', '\\', '|', '~'];
    if progress >= 0.999 {
        return label.to_owned();
    }
    let count = label.chars().count().max(1);
    // Every frame of the spring shows a new pattern; letters settle left to right.
    let frame = (progress * 60.0) as usize;
    label
        .chars()
        .enumerate()
        .map(|(i, c)| {
            let settled = (i as f32 + 1.0) / count as f32 <= progress * 1.25 - 0.15;
            if settled || c == ' ' { c } else { NOISE[(i * 7 + seed * 13 + frame * 5) % NOISE.len()] }
        })
        .collect()
}

fn fade(color: Color, alpha: f32) -> Color {
    Color { a: color.a * alpha.clamp(0.0, 1.0), ..color }
}

/// A count on the right of a row when open, a dot on the icon in the rail.
fn page_badge(app: &App, page: Page) -> Option<(String, Color)> {
    let p = app.palette();
    match page {
        Page::Applications if !app.upgrades.is_empty() => Some((app.upgrades.len().to_string(), p.accent)),
        Page::TimeMachine if !app.drift.is_empty() => Some((app.drift.len().to_string(), p.amber)),
        _ => None,
    }
}

pub(super) fn sidebar(app: &App, p: Palette) -> El<'_> {
    let lang = app.language;
    let open = app.timeline.channels[RAIL].value().clamp(0.0, 1.0) as f32;
    let opening = app.timeline.channels[RAIL].velocity() > 0.0 && !app.settings.sidebar_collapsed;
    let width = app.sidebar_width();
    // Labels fade in over the second half of the way.
    let label_alpha = ((open - 0.35) / 0.65).clamp(0.0, 1.0);
    let wide = open > 0.6;
    let rail = open < 0.02;
    let label = |text: &str, seed: usize| if opening { decode(text, open, seed) } else { text.to_owned() };

    // ---------- header ----------
    // Scaled down beforehand: resvg shrinks an embedded picture without smoothing.
    let tile = iced::widget::svg(iced::widget::svg::Handle::from_memory(include_bytes!("../../assets/sidebar-mark.svg").as_slice()))
        .width(32)
        .height(32);
    let header: El<'_> = if wide {
        let name = text("WindowCraft").size(18).font(SANS_STRONG).color(fade(p.ink, label_alpha)).wrapping(Wrapping::None);
        row![
            tile,
            container(name).width(Length::Fill).clip(true),
            hint(p, rail, t(lang, Msg::SidebarCollapse), icon_button(p, Icon::PanelClose, Message::ToggleSidebar)),
        ]
        .spacing(10)
        .align_y(Alignment::Center)
        .into()
    } else {
        // The rail keeps the tile; the button that opens it sits under the tile.
        tile.into()
    };
    let header = container(header).height(HEADER_HEIGHT).center_y(HEADER_HEIGHT).padding(Padding { left: 14.0, right: 8.0, ..Padding::ZERO });

    // ---------- search ----------
    let search: El<'_> = if wide {
        let field = text_input(&label(t(lang, Msg::SidebarSearch), 0), &app.query)
            .id(search_id())
            .on_input(Message::Query)
            .size(13)
            .font(SANS)
            .padding(Padding { top: 6.0, right: 4.0, bottom: 6.0, left: 0.0 })
            .width(Length::Fill)
            .style(move |_, _| text_input::Style {
                background: Color::TRANSPARENT.into(),
                border: Border::default(),
                icon: p.ink_secondary,
                placeholder: fade(p.ink_tertiary, label_alpha),
                value: p.ink,
                selection: Color { a: 0.35, ..p.accent },
            });
        container(
            row![
                Icon::Search.view(16.0, p.ink_tertiary),
                field,
                container(mono("Ctrl K", fade(p.ink_tertiary, label_alpha)).wrapping(Wrapping::None))
                    .padding([1.0, 5.0])
                    .style(move |_| container::Style {
                        border: Border { color: fade(p.border, label_alpha), width: 1.0, radius: 4.0.into() },
                        ..container::Style::default()
                    }),
            ]
            .spacing(8)
            .align_y(Alignment::Center),
        )
        .height(CONTROL_HEIGHT)
        .padding(Padding { left: ICON_X - LIST_INSET - 1.0, right: 6.0, ..Padding::ZERO })
        .center_y(CONTROL_HEIGHT)
        .style(move |_| container::Style {
            background: Some(fade(p.elevated, label_alpha).into()),
            border: Border { color: fade(p.border, label_alpha), width: 1.0, radius: CONTROL_RADIUS.into() },
            ..container::Style::default()
        })
        .into()
    } else {
        column![
            hint(p, rail, t(lang, Msg::SidebarExpand), rail_button(p, Icon::PanelOpen, Message::ToggleSidebar)),
            hint(p, rail, t(lang, Msg::SidebarSearch), rail_button(p, Icon::Search, Message::FocusSearch)),
        ]
        .spacing(4)
        .into()
    };
    let search = container(search).height(if wide { SEARCH_HEIGHT } else { SEARCH_HEIGHT * 2.0 }).padding([0.0, LIST_INSET]);

    // ---------- nav list ----------
    let lines = lines();
    let tops = page_tops(&lines);
    let top = highlight_top(&tops, app.timeline.channels[NAV].value());
    let on_settings = app.page == Page::Settings;
    let highlight = container(
        row![
            container(space().width(3).height(16)).style(move |_| container::Style {
                background: Some(p.accent.into()),
                border: Border { radius: 2.0.into(), ..Border::default() },
                ..container::Style::default()
            }),
            container(space().width(Length::Fill).height(NAV_ROW_HEIGHT - 2.0)).style(move |_| container::Style {
                background: Some(p.selected.into()),
                border: Border { radius: CONTROL_RADIUS.into(), ..Border::default() },
                ..container::Style::default()
            }),
        ]
        .spacing(LIST_INSET - 3.0)
        .align_y(Alignment::Center),
    )
    .padding(Padding { top: top + 1.0, right: LIST_INSET, ..Padding::ZERO });

    let mut items = Column::new();
    for (seed, line) in lines.iter().enumerate() {
        let row: El<'_> = match *line {
            Line::Group(msg, first) => {
                // In the rail a short line stands in for the group name.
                let divider = container(space().width(16).height(1)).style(move |_| container::background(fade(p.border, 1.0 - label_alpha)));
                let name = text(label(t(lang, msg), seed)).size(13).font(SANS).color(fade(p.ink_tertiary, label_alpha)).wrapping(Wrapping::None);
                let content = Stack::new()
                    .push(container(divider).height(Length::Fill).center_y(Length::Fill).padding(Padding { left: ICON_X, ..Padding::ZERO }))
                    .push(container(name).height(Length::Fill).center_y(Length::Fill).padding(Padding { left: ICON_X - 2.0, ..Padding::ZERO }));
                container(content)
                    .height(line.height())
                    .width(Length::Fill)
                    .padding(Padding { top: if first { 0.0 } else { GROUP_GAP }, ..Padding::ZERO })
                    .clip(true)
                    .into()
            }
            Line::Page(page) => page_row(app, p, page, label(page.title_in(lang), seed), label_alpha, wide, rail),
        };
        items = items.push(row);
    }
    let list = container(if on_settings { stack![items] } else { stack![items].push_under(highlight) }).padding(Padding { right: LIST_INSET, ..Padding::ZERO });

    // ---------- footer ----------
    // Light or dark only; following Windows stays a choice on the Settings page.
    let to_light = Message::Settings(SettingsMessage::Appearance(Appearance::Light));
    let to_dark = Message::Settings(SettingsMessage::Appearance(Appearance::Dark));
    let settings_label = t(lang, Msg::PageSettings);
    let footer: El<'_> = if wide {
        let settings = press(
            container(
                row![
                    container(Icon::Gear.view(16.0, if on_settings { p.ink } else { p.ink_secondary })).width(20).height(20).center(20),
                    text(label(settings_label, 99))
                        .size(13)
                        .font(SANS)
                        .color(fade(if on_settings { p.ink } else { p.ink_secondary }, label_alpha))
                        .wrapping(Wrapping::None),
                ]
                .spacing(10)
                .align_y(Alignment::Center),
            )
            .width(Length::Fill)
            .height(NAV_ROW_HEIGHT)
            .padding(Padding { left: ICON_X - LIST_INSET - 2.0, ..Padding::ZERO })
            .center_y(NAV_ROW_HEIGHT)
            .clip(true)
            .style(move |_| container::Style {
                background: on_settings.then(|| p.selected.into()),
                border: Border { radius: CONTROL_RADIUS.into(), ..Border::default() },
                ..container::Style::default()
            }),
        )
        .colors(hover_tint(p), press_tint(p))
        .on_press(Message::Navigate(Page::Settings));
        let side = |icon: Icon, active: bool, message: Message| -> El<'_> {
            press(
                container(icon.view(16.0, if active { p.ink } else { p.ink_secondary }))
                    .width(32)
                    .height(28)
                    .center_x(32)
                    .center_y(28)
                    .style(move |_| container::Style {
                        // The chosen side sits lighter than the track in both themes.
                        background: active.then(|| if p.dark { Color { a: 0.12, ..Color::WHITE } } else { p.surface }.into()),
                        border: Border { radius: 5.0.into(), ..Border::default() },
                        ..container::Style::default()
                    }),
            )
            .colors(hover_tint(p), press_tint(p))
            .on_press(message)
            .into()
        };
        let switch = container(row![side(Icon::Sun, !p.dark, to_light), side(Icon::Moon, p.dark, to_dark)].spacing(2))
            .padding(2)
            .style(move |_| container::Style {
                background: Some(fade(p.selected, label_alpha).into()),
                border: Border { radius: 7.0.into(), ..Border::default() },
                ..container::Style::default()
            });
        row![container(settings).width(Length::Fill), switch].spacing(8).align_y(Alignment::Center).into()
    } else {
        let flip = if p.dark { to_light } else { to_dark };
        let theme_label = t(lang, if p.dark { Msg::ThemeLight } else { Msg::ThemeDark });
        column![
            hint(p, rail, theme_label, rail_button(p, if p.dark { Icon::Sun } else { Icon::Moon }, flip)),
            hint(p, rail, settings_label, rail_button(p, Icon::Gear, Message::Navigate(Page::Settings))),
        ]
        .spacing(4)
        .into()
    };
    let footer = container(footer).padding(Padding { top: 8.0, right: LIST_INSET, bottom: 10.0, left: LIST_INSET });

    // A floating panel: inset from the window edge, rounded, with a soft
    // shadow, on its own surface. Under Mica the fill stays translucent.
    let fill = if p.sidebar.a < 1.0 { p.sidebar } else { p.surface };
    let panel = container(column![header, search, list, space().height(Length::Fill), footer])
        .width(Length::Fill)
        .height(Length::Fill)
        .clip(true)
        .style(move |_| container::Style {
            background: Some(fill.into()),
            border: Border { color: p.border, width: 1.0, radius: PANEL_RADIUS.into() },
            shadow: iced::Shadow {
                color: Color { a: if p.dark { 0.45 } else { 0.08 }, ..Color::BLACK },
                offset: iced::Vector::new(0.0, 4.0),
                blur_radius: 18.0,
            },
            ..container::Style::default()
        });
    container(panel)
        .width(width)
        .height(Length::Fill)
        .padding(PANEL_MARGIN)
        .into()
}

/// One page row: the icon, the label, and a count when there is one.
fn page_row<'a>(app: &'a App, p: Palette, page: Page, label: String, label_alpha: f32, wide: bool, rail: bool) -> El<'a> {
    let active = app.page == page;
    let ink = if active { p.ink } else { p.ink_secondary };
    let icon = PAGE_ICONS[page.index()].view(16.0, ink);
    let badge = page_badge(app, page);
    // In the rail a dot on the icon stands in for the count.
    let icon: El<'_> = match (&badge, wide) {
        (Some((_, color)), false) => {
            let color = *color;
            let dot = container(space().width(6).height(6)).style(move |_| container::Style {
                background: Some(color.into()),
                border: Border { radius: 3.0.into(), ..Border::default() },
                ..container::Style::default()
            });
            Stack::new()
                .push(container(icon).width(20).height(20).center(20))
                .push(container(dot).width(20).height(20).align_x(Alignment::End).align_y(Alignment::Start))
                .into()
        }
        _ => container(icon).width(20).height(20).center(20).into(),
    };
    let mut line = row![
        icon,
        text(label).size(13).font(SANS).color(fade(ink, label_alpha)).wrapping(Wrapping::None).width(Length::Fill),
    ]
    .spacing(10)
    .align_y(Alignment::Center);
    if let (Some((count, color)), true) = (badge, wide) {
        line = line.push(
            container(text(count).size(12).font(SANS_STRONG).color(fade(color, label_alpha)))
                .padding([0.0, 7.0])
                .height(20)
                .center_y(20)
                .style(move |_| container::Style {
                    background: Some(fade(Color { a: 0.16, ..color }, label_alpha).into()),
                    border: Border { radius: 10.0.into(), ..Border::default() },
                    ..container::Style::default()
                }),
        );
    }
    let row = press(
        container(line)
            .width(Length::Fill)
            .height(NAV_ROW_HEIGHT)
            .padding(Padding { left: ICON_X - LIST_INSET - 2.0, right: 8.0, ..Padding::ZERO })
            .center_y(NAV_ROW_HEIGHT)
            .clip(true),
    )
    .colors(hover_tint(p), press_tint(p))
    .on_press(Message::Navigate(page));
    let row = container(row).padding(Padding { left: LIST_INSET, ..Padding::ZERO });
    hint(p, rail, page.title_in(app.language), row.into())
}

/// A square button for the rail, centred on the icon column.
fn rail_button<'a>(p: Palette, icon: Icon, on_press: Message) -> El<'a> {
    let button = press(container(icon.view(16.0, p.ink_secondary)).width(44).height(CONTROL_HEIGHT).center(44))
        .colors(hover_tint(p), press_tint(p))
        .on_press(on_press);
    container(button).width(Length::Fill).into()
}

/// The name of a control in a tooltip on its right, only in the rail where no label shows.
fn hint<'a>(p: Palette, rail: bool, label: &'a str, content: El<'a>) -> El<'a> {
    if !rail || label.is_empty() {
        return content;
    }
    tooltip(
        content,
        container(text(label).size(13).font(SANS).color(p.ink)).padding([5.0, 10.0]).style(move |_| container::Style {
            background: Some(p.elevated.into()),
            border: Border { color: p.border, width: 1.0, radius: CONTROL_RADIUS.into() },
            ..container::Style::default()
        }),
        tooltip::Position::Right,
    )
    .gap(6)
    .into()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn decoding_ends_in_the_label_and_keeps_spaces() {
        assert_eq!(decode("Time Machine", 1.0, 3), "Time Machine");
        let half = decode("Time Machine", 0.5, 3);
        assert_eq!(half.chars().count(), "Time Machine".chars().count());
        assert_eq!(half.chars().nth(4), Some(' '));
        assert!(half.starts_with('T'), "letters settle from the left");
        assert_ne!(half, "Time Machine");
    }

    #[test]
    fn the_highlight_moves_between_row_tops() {
        let tops = [0.0, 34.0, 100.0];
        assert_eq!(highlight_top(&tops, 0.0), 0.0);
        assert_eq!(highlight_top(&tops, 1.5), 67.0);
        assert_eq!(highlight_top(&tops, 9.0), 100.0, "past the end it stays on the last row");
    }

    #[test]
    fn every_page_has_a_row_and_an_icon() {
        let lines = [
            Line::Group(Msg::SidebarModules, true),
            Line::Page(Page::Applications),
            Line::Page(Page::Tweaks),
            Line::Page(Page::System),
        ];
        let tops = page_tops(&lines);
        assert_eq!(tops[Page::Applications.index()], GROUP_LABEL_HEIGHT);
        assert_eq!(tops[Page::System.index()], GROUP_LABEL_HEIGHT + 2.0 * NAV_ROW_HEIGHT);
        assert_eq!(PAGE_ICONS.len(), Page::ALL.len(), "one icon per listed page");
    }
}
