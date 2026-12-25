// Made by Nordan
//! Shared view building blocks: grouped inset lists, controls and text styles.

use crate::app::Message;
use crate::icons::Icon;
use crate::press::{corners, press};
use crate::smooth::smooth;
use crate::theme::*;
use iced::advanced::widget::{Operation, Tree, Widget};
use iced::advanced::{Layout, layout, renderer};
use iced::widget::text::{IntoFragment, LineHeight, Wrapping};
use iced::widget::{
    Column, Space, Text, column, container, pick_list, progress_bar, row, scrollable, space, stack, text, tooltip,
};
use iced::{Alignment, Background, Border, Color, Element, Length, Padding, Rectangle, Renderer, Shadow, Size, Theme, Vector, mouse};
use std::cell::RefCell;
use std::collections::HashMap;
use windowcraft_config::NativeOp;

pub type El<'a> = Element<'a, Message>;

pub(crate) fn text_hint<'a>(
    p: Palette,
    content: El<'a>,
    label: impl IntoFragment<'a>,
    position: tooltip::Position,
) -> El<'a> {
    tooltip(
        content,
        container(text(label).size(13).font(SANS).color(p.ink)).padding([5.0, 10.0]).style(move |_| container::Style {
            background: Some(p.elevated.into()),
            border: Border { color: p.border, width: 1.0, radius: CONTROL_RADIUS.into() },
            ..container::Style::default()
        }),
        position,
    )
    .gap(6)
    .into()
}

pub fn body<'a>(content: impl IntoFragment<'a>, color: Color) -> Text<'a> {
    text(content).size(13).color(color).font(SANS).line_height(LineHeight::Relative(1.45))
}

pub fn strong<'a>(content: impl IntoFragment<'a>, color: Color) -> Text<'a> {
    text(content).size(13).color(color).font(SANS_STRONG).line_height(LineHeight::Relative(1.45))
}

pub fn heading<'a>(content: impl IntoFragment<'a>, color: Color) -> Text<'a> {
    text(content).size(20).color(color).font(SANS_STRONG).line_height(LineHeight::Relative(1.15))
}

pub fn section<'a>(content: impl IntoFragment<'a>, color: Color) -> Text<'a> {
    text(content).size(13).color(color).font(SANS_STRONG).line_height(LineHeight::Relative(1.3))
}

pub fn caption<'a>(content: impl IntoFragment<'a>, color: Color) -> Text<'a> {
    text(content).size(12).color(color).font(SANS).line_height(LineHeight::Relative(1.35))
}

pub fn mono<'a>(content: impl IntoFragment<'a>, color: Color) -> Text<'a> {
    text(content).size(11).color(color).font(MONO).line_height(LineHeight::Relative(1.35))
}

pub fn hover_tint(p: Palette) -> Color {
    if p.dark { Color { a: 0.035, ..Color::WHITE } } else { Color { a: 0.03, ..Color::BLACK } }
}

pub fn press_tint(p: Palette) -> Color {
    p.selected
}

/// Card holding grouped rows with inset dividers.
pub fn group<'a>(p: Palette, rows: Vec<El<'a>>) -> El<'a> {
    let mut list = Column::new();
    let last = rows.len().saturating_sub(1);
    // The hover tint of the first and last rows follows the rounded border.
    let edge = GROUP_RADIUS - 1.0;
    for (index, item) in rows.into_iter().enumerate() {
        if index > 0 {
            list = list.push(
                container(container(space().width(Length::Fill).height(1)).style(move |_| container::background(p.hairline)))
                    .width(Length::Fill)
                    .padding([0.0, ROW_INSET]),
            );
        }
        let top = if index == 0 { edge } else { 0.0 };
        let bottom = if index == last { edge } else { 0.0 };
        let radius = iced::border::Radius { top_left: top, top_right: top, bottom_right: bottom, bottom_left: bottom };
        list = list.push(corners(item, radius));
    }
    // The rows sit inside the 1 px border, so a tinted row never covers the
    // edge, and its corners (GROUP_RADIUS - 1) run parallel to the border.
    let border_color = if p.hairline.a > 0.3 { p.border } else { p.hairline };
    container(list)
        .width(Length::Fill)
        .padding(1)
        .clip(true)
        .style(move |_| container::Style {
            background: Some(p.elevated.into()),
            border: Border { color: border_color, width: 1.0, radius: GROUP_RADIUS.into() },
            ..container::Style::default()
        })
        .into()
}

pub fn group_titled<'a>(p: Palette, title: impl IntoFragment<'a>, rows: Vec<El<'a>>) -> El<'a> {
    column![
        container(section(title, p.ink_secondary)).padding(Padding { left: 4.0, bottom: 8.0, ..Padding::ZERO }),
        group(p, rows)
    ]
    .into()
}

/// A titled group with a badge after the title.
pub fn group_titled_badged<'a>(p: Palette, title: impl IntoFragment<'a>, tag: El<'a>, rows: Vec<El<'a>>) -> El<'a> {
    column![
        container(row![section(title, p.ink_secondary), tag].spacing(8).align_y(Alignment::Center))
            .padding(Padding { left: 4.0, bottom: 8.0, ..Padding::ZERO }),
        group(p, rows)
    ]
    .into()
}

// Neither line wraps. Keep the paragraph width stable while the drawer
// animates and let the enclosing container clip both lines to the row.
struct RowLabels<'a>(Column<'a, Message>);

impl Widget<Message, Theme, Renderer> for RowLabels<'_> {
    fn children(&self) -> Vec<Tree> {
        self.0.children()
    }

    fn diff(&self, tree: &mut Tree) {
        self.0.diff(tree);
    }

    fn size(&self) -> Size<Length> {
        self.0.size()
    }

    fn layout(&mut self, tree: &mut Tree, renderer: &Renderer, limits: &layout::Limits) -> layout::Node {
        let max = limits.max();
        let natural = layout::Limits::new(Size::ZERO, Size::new(f32::INFINITY, max.height));
        let node = self.0.layout(tree, renderer, &natural);
        if node.size().width <= max.width {
            return node;
        }
        let clipped = |size: Size| Size::new(size.width.min(max.width), size.height);
        let lines = node.children().iter().map(|line| {
            layout::Node::new(clipped(line.size())).move_to(line.bounds().position())
        });
        layout::Node::with_children(clipped(node.size()), lines.collect())
    }

    fn operate(&mut self, tree: &mut Tree, layout: Layout<'_>, renderer: &Renderer, operation: &mut dyn Operation) {
        self.0.operate(tree, layout, renderer, operation);
    }

    fn draw(
        &self, tree: &Tree, renderer: &mut Renderer, theme: &Theme, style: &renderer::Style,
        layout: Layout<'_>, cursor: mouse::Cursor, viewport: &Rectangle,
    ) {
        self.0.draw(tree, renderer, theme, style, layout, cursor, viewport);
    }
}

#[test]
fn unwrapped_labels_match_the_original_layout_while_resizing() {
    use iced::advanced::renderer::{Headless as _, Renderer as _};
    let mut renderer = crate::test_renderer();
    let lines = || column![
        body("A long application name for a narrow list", Color::WHITE).wrapping(Wrapping::None),
        mono("Vendor.Package", Color::WHITE).wrapping(Wrapping::None),
    ];
    let mut render = |labels: El<'_>| {
        let mut row: El<'_> = container(labels).width(Length::Fill).clip(true).into();
        let mut tree = Tree::new(&row);
        let viewport = Rectangle::with_size(Size::new(360.0, 48.0));
        let mut frames = Vec::new();
        for width in [340.0, 124.5, 37.0, 220.0] {
            let limits = layout::Limits::new(Size::ZERO, Size::new(width, 48.0));
            let node = row.as_widget_mut().layout(&mut tree, &renderer, &limits);
            renderer.reset(viewport);
            row.as_widget().draw(
                &tree, &mut renderer, &Theme::Dark, &renderer::Style::default(),
                Layout::new(&node), mouse::Cursor::Unavailable, &viewport,
            );
            frames.push((node.size(), renderer.screenshot(Size::new(540, 72), 1.5, Color::BLACK)));
        }
        frames
    };
    let original = render(lines().into());
    let resized = render(Element::new(RowLabels(lines())));
    assert!(original == resized, "the text, clipping or row height changed");
}

/// Standard row: optional leading control, title, monospace detail, trailing.
pub fn list_row<'a>(
    p: Palette,
    leading: Option<El<'a>>,
    title: impl IntoFragment<'a>,
    detail: impl IntoFragment<'a>,
    trailing: El<'a>,
    on_press: Option<Message>,
) -> El<'a> {
    let lines = column![body(title, p.ink).wrapping(Wrapping::None), mono(detail, p.ink_tertiary).wrapping(Wrapping::None)];
    let label = container(Element::new(RowLabels(lines))).width(Length::Fill).clip(true);
    let mut content = row![].spacing(12).align_y(Alignment::Center);
    if let Some(leading) = leading {
        content = content.push(leading);
    }
    content = content.push(label).push(trailing);
    press(container(content).width(Length::Fill).height(ROW_HEIGHT).padding([0.0, ROW_INSET]).center_y(ROW_HEIGHT))
        .colors(hover_tint(p), press_tint(p))
        .radius(0.0)
        .on_press_maybe(on_press)
        .into()
}

/// The animated checkbox, see `crate::check`.
pub fn check<'a>(p: Palette, checked: bool, on_toggle: Message) -> El<'a> {
    crate::check::check(p, checked, on_toggle).into()
}

/// The animated switch, see `crate::toggle`.
pub fn switch<'a>(p: Palette, on: bool, message: impl Fn(bool) -> Message + 'a) -> El<'a> {
    crate::toggle::toggle(p, on, message).into()
}

pub fn dot<'a>(color: Color) -> El<'a> {
    container(Space::new().width(6).height(6))
        .style(move |_| container::Style {
            background: Some(color.into()),
            border: Border { radius: 3.0.into(), ..Border::default() },
            ..container::Style::default()
        })
        .into()
}

/// Height of a badge, with its label centered both ways.
const BADGE_HEIGHT: f32 = 20.0;

/// The bordered monospace badge that says whether WindowCraft runs as administrator.
pub fn role_badge<'a>(p: Palette, label: &'a str, color: Color) -> El<'a> {
    container(mono(label, color).line_height(LineHeight::Absolute(BADGE_HEIGHT.into())))
        .height(BADGE_HEIGHT)
        .center_y(BADGE_HEIGHT)
        .padding([0.0, 6.0])
        .style(move |_| container::Style {
            border: Border { color: Color { a: 0.35, ..color }, width: 1.0, radius: 4.0.into() },
            background: Some(p.elevated.into()),
            ..container::Style::default()
        })
        .into()
}

/// A pill tinted with its color. In high contrast the tint gives way to an outline.
pub fn badge<'a>(p: Palette, label: &'a str, color: Color) -> El<'a> {
    let tint = if p.hairline.a > 0.3 { Color::TRANSPARENT } else { Color { a: if p.dark { 0.16 } else { 0.12 }, ..color } };
    let edge = if p.hairline.a > 0.3 { color } else { Color::TRANSPARENT };
    container(text(label).size(12).color(color).font(SANS_STRONG).line_height(LineHeight::Absolute(BADGE_HEIGHT.into())))
        .height(BADGE_HEIGHT)
        .center_y(BADGE_HEIGHT)
        .padding([0.0, 8.0])
        .style(move |_| container::Style {
            border: Border { color: edge, width: 1.0, radius: (BADGE_HEIGHT / 2.0).into() },
            background: Some(tint.into()),
            ..container::Style::default()
        })
        .into()
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Tone {
    Primary,
    Secondary,
    /// Marks the active choice even though it has no action.
    Active,
    Destructive,
    /// No fill and no edge until hovered: actions that support the main ones.
    Quiet,
}

/// Height, text, icon and side padding of a button.
#[derive(Debug, Clone, Copy)]
struct ButtonSize {
    height: f32,
    text: f32,
    icon: f32,
    padding: f32,
    gap: f32,
}

/// Text size of tabs and regular buttons.
const LABEL_SIZE: f32 = 13.0;
const BUTTON_REGULAR: ButtonSize = ButtonSize { height: CONTROL_HEIGHT, text: LABEL_SIZE, icon: 15.0, padding: 14.0, gap: 7.0 };
const BUTTON_SMALL: ButtonSize = ButtonSize { height: 28.0, text: 12.0, icon: 13.0, padding: 11.0, gap: 6.0 };

pub fn button<'a>(p: Palette, label: &'a str, icon: Option<Icon>, tone: Tone, on_press: Option<Message>) -> El<'a> {
    button_sized(p, label, icon, tone, on_press, BUTTON_REGULAR, Length::Shrink)
}

/// Shared width for regular text buttons, including room for rounding.
pub fn button_width(labels: &[&str]) -> f32 {
    let widest = labels.iter().map(|label| label_width(label)).fold(0.0, f32::max);
    (widest + 2.0 * BUTTON_REGULAR.padding + 2.0).ceil()
}

pub fn fixed_button<'a>(p: Palette, label: &'a str, tone: Tone, on_press: Option<Message>, width: f32) -> El<'a> {
    button_sized(p, label, None, tone, on_press, BUTTON_REGULAR, Length::Fixed(width))
}

/// Smaller button for rows that already carry a lot, such as the extension list.
pub fn small_button<'a>(p: Palette, label: &'a str, icon: Option<Icon>, tone: Tone, on_press: Option<Message>) -> El<'a> {
    button_sized(p, label, icon, tone, on_press, BUTTON_SMALL, Length::Shrink)
}

fn tinted_button(p: Palette, color: Color) -> (Background, Color, Color) {
    if p.hairline.a > 0.3 {
        return (Color::TRANSPARENT.into(), color, color);
    }
    let ink = mix(color, p.ink, 0.20);
    (Color { a: 0.10, ..color }.into(), ink, Color { a: 0.30, ..color })
}

#[test]
fn tinted_button_labels_keep_their_contrast_on_cards_and_dialogs() {
    for palette in [Palette::DARK, Palette::LIGHT, Palette::HIGH_CONTRAST] {
        for color in [palette.red, palette.green] {
            let (Background::Color(fill), ink, _) = tinted_button(palette, color) else { panic!() };
            for base in [palette.surface, palette.elevated, palette.selected] {
                let background = mix(base, fill, fill.a);
                assert!(ink.relative_contrast(background) >= 4.5, "{ink:?} on {background:?}");
            }
        }
    }
}

#[test]
fn a_remembered_label_width_matches_a_fresh_measurement() {
    for label in ["OK", "Einstellungen", "Налаштування", "OK"] {
        assert_eq!(label_width(label), measure_label(label), "{label}");
        assert_eq!(label_width(label), measure_label(label), "{label} from the table");
    }
    assert!(label_width("Einstellungen") > label_width("OK"));
    assert_eq!(tab_width(&["OK"], 104.0), 104.0, "a short label keeps the minimum");
}

fn button_sized<'a>(p: Palette, label: &'a str, icon: Option<Icon>, tone: Tone, on_press: Option<Message>, size: ButtonSize, width: Length) -> El<'a> {
    let (fill, ink, border): (Background, Color, Color) = if on_press.is_none() && tone != Tone::Active {
        // A disabled button fades as a whole, so it does not read as a
        // secondary button that happens to have grey text.
        if tone == Tone::Quiet {
            (Color::TRANSPARENT.into(), p.ink_tertiary, Color::TRANSPARENT)
        } else {
            (Color { a: 0.5, ..p.elevated }.into(), p.ink_tertiary, p.hairline)
        }
    } else {
        match tone {
            Tone::Primary => {
                // Radians::PI points straight down in iced: stop 0 is top, stop 1 is bottom.
                let gradient = iced::gradient::Linear::new(iced::Radians::PI)
                    .add_stop(0.0, mix(p.accent_fill, Color::WHITE, 0.10))
                    .add_stop(1.0, p.accent_fill);
                (gradient.into(), p.on_accent, mix(p.accent_fill, Color::BLACK, 0.12))
            }
            Tone::Secondary => (p.elevated.into(), p.ink, p.border),
            Tone::Active => tinted_button(p, p.green),
            Tone::Destructive => tinted_button(p, p.red),
            Tone::Quiet => (Color::TRANSPARENT.into(), p.ink_secondary, Color::TRANSPARENT),
        }
    };
    let weight = if tone == Tone::Primary { SANS_STRONG } else { SANS };
    let mut content = row![].spacing(size.gap).align_y(Alignment::Center);
    if let Some(icon) = icon {
        content = content.push(icon.view(size.icon, ink));
    }
    content = content.push(text(label).size(size.text).color(ink).font(weight));
    let mut button = container(content).center_x(width).center_y(size.height).padding([0.0, size.padding]);
    if tone != Tone::Quiet {
        button = button.style(move |_| container::Style {
            background: Some(fill),
            border: Border { color: border, width: 1.0, radius: CONTROL_RADIUS.into() },
            ..container::Style::default()
        });
    }
    press(button)
        .colors(hover_tint(p), press_tint(p))
        .radius(CONTROL_RADIUS)
        .answer(match &on_press { Some(Message::Answer(accepted)) => Some(*accepted), _ => None })
        .on_press_maybe(on_press)
        .into()
}

/// Buttons joined into one control, for a set of alternatives such as presets.
pub fn button_group<'a>(p: Palette, items: Vec<(&'a str, Message)>) -> El<'a> {
    let mut joined = row![].height(CONTROL_HEIGHT).align_y(Alignment::Center);
    let last = items.len().saturating_sub(1);
    for (index, (label, message)) in items.into_iter().enumerate() {
        joined = joined.push(
            press(container(text(label).size(13).color(p.ink).font(SANS)).height(CONTROL_HEIGHT).center_y(CONTROL_HEIGHT).padding([0.0, 14.0]))
                .colors(hover_tint(p), press_tint(p))
                .radius(CONTROL_RADIUS - 1.0)
                .on_press(message),
        );
        if index < last {
            joined = joined.push(container(Space::new().width(1).height(16)).style(move |_| container::background(p.border)));
        }
    }
    container(joined)
        .style(move |_| container::Style {
            background: Some(p.elevated.into()),
            border: Border { color: p.border, width: 1.0, radius: CONTROL_RADIUS.into() },
            ..container::Style::default()
        })
        .into()
}

pub fn icon_button<'a>(p: Palette, icon: Icon, on_press: Message) -> El<'a> {
    press(container(icon.view(16.0, p.ink_secondary)).padding(8))
        .colors(hover_tint(p), press_tint(p))
        .on_press(on_press)
        .into()
}

pub fn chip<'a>(p: Palette, label: String, active: bool, on_press: Message) -> El<'a> {
    chip_sized(p, label, active, on_press, CONTROL_HEIGHT, 14.0)
}

/// Height of the compact chips that filter a list.
pub const FILTER_HEIGHT: f32 = 26.0;

/// A compact chip for filters over a list, so a row of them takes little room.
pub fn filter_chip<'a>(p: Palette, label: String, active: bool, on_press: Message) -> El<'a> {
    chip_sized(p, label, active, on_press, FILTER_HEIGHT, 10.0)
}

fn chip_sized<'a>(p: Palette, label: String, active: bool, on_press: Message, height: f32, padding: f32) -> El<'a> {
    let (fill, ink, edge) = if active {
        (Color { a: if p.dark { 0.16 } else { 0.10 }, ..p.accent }, p.accent, Color { a: 0.45, ..p.accent })
    } else {
        (p.elevated, p.ink_secondary, p.hairline)
    };
    press(container(text(label).size(13).color(ink).font(SANS).wrapping(Wrapping::None)).height(height).center_y(height).padding([0.0, padding]).style(move |_| {
        container::Style {
            background: Some(fill.into()),
            border: Border { color: edge, width: 1.0, radius: (height / 2.0).into() },
            ..container::Style::default()
        }
    }))
    .colors(hover_tint(p), press_tint(p))
    .radius(height / 2.0)
    .on_press(on_press)
    .into()
}

/// Width of each tab in a segmented control, wide enough for the longest
/// label on one line. The labels are shaped with the real font, so a long
/// German or Ukrainian label gets the room it needs.
pub fn tab_width(labels: &[&str], minimum: f32) -> f32 {
    labels.iter().map(|label| label_width(label) + TAB_PADDING).fold(minimum, f32::max).ceil()
}

/// Space on both sides of a tab label together.
const TAB_PADDING: f32 = 24.0;

/// Width of a control label on one line. Views ask on every rebuild and
/// shaping is slow, so each text is measured once. Only fixed interface
/// texts come through here, so the table stays small.
fn label_width(label: &str) -> f32 {
    thread_local! {
        static WIDTHS: RefCell<HashMap<String, f32>> = RefCell::default();
    }
    WIDTHS.with_borrow_mut(|widths| {
        if let Some(width) = widths.get(label) {
            return *width;
        }
        let width = measure_label(label);
        widths.insert(label.to_owned(), width);
        width
    })
}

fn measure_label(content: &str) -> f32 {
    use iced::advanced::graphics::text::Paragraph;
    use iced::advanced::text::{self as core_text, Paragraph as _};
    Paragraph::with_text(core_text::Text {
        content,
        bounds: iced::Size::INFINITE,
        size: LABEL_SIZE.into(),
        line_height: LineHeight::default(),
        font: SANS,
        align_x: core_text::Alignment::Default,
        align_y: iced::alignment::Vertical::Top,
        shaping: core_text::Shaping::Advanced,
        wrapping: Wrapping::None,
    })
    .min_width()
}

/// Segmented control whose highlight slides on a spring.
pub fn tabs<'a>(p: Palette, labels: Vec<&'a str>, position: f64, width: f32, select: impl Fn(usize) -> Message) -> El<'a> {
    let total = width * labels.len() as f32;
    let pill = container(
        container(Space::new().width(width - 4.0).height(CONTROL_HEIGHT - 4.0)).style(move |_| container::Style {
            background: Some(p.selected.into()),
            // Inset 2 px inside the frame, so 2 px less rounding keeps the curves parallel.
            border: Border { color: p.border, width: 1.0, radius: (CONTROL_RADIUS - 2.0).into() },
            shadow: shadow(if p.dark { 0.35 } else { 0.08 }, 1.0, 3.0),
            ..container::Style::default()
        }),
    )
    .padding(Padding { left: position as f32 * width + 2.0, top: 2.0, ..Padding::ZERO });

    let mut buttons = row![];
    for (index, label) in labels.into_iter().enumerate() {
        buttons = buttons.push(
            press(
                container(text(label).size(13).color(p.ink).font(SANS))
                    .width(width)
                    .height(CONTROL_HEIGHT)
                    .center_x(width)
                    .center_y(CONTROL_HEIGHT),
            )
            .on_press(select(index)),
        );
    }
    container(stack![buttons].push_under(pill).clip(true))
        .width(total)
        .height(CONTROL_HEIGHT)
        .style(move |_| container::Style {
            background: Some(p.elevated.into()),
            border: Border { color: p.hairline, width: 1.0, radius: CONTROL_RADIUS.into() },
            ..container::Style::default()
        })
        .into()
}

pub fn select<'a, T>(
    p: Palette,
    options: Vec<T>,
    selected: Option<T>,
    on_selected: impl Fn(T) -> Message + 'a,
) -> El<'a>
where
    T: ToString + PartialEq + Clone + 'a,
{
    pick_list(options, selected, on_selected)
        .text_size(13)
        .font(SANS)
        .padding([7.0, 10.0])
        .style(move |_, _| pick_list::Style {
            text_color: p.ink,
            placeholder_color: p.ink_tertiary,
            handle_color: p.ink_secondary,
            background: p.elevated.into(),
            border: Border { color: p.border, width: 1.0, radius: CONTROL_RADIUS.into() },
        })
        .menu_style(move |_| iced::overlay::menu::Style {
            background: p.elevated.into(),
            border: Border { color: p.border, width: 1.0, radius: CONTROL_RADIUS.into() },
            text_color: p.ink,
            selected_text_color: p.ink,
            selected_background: p.selected.into(),
            shadow: floating_shadow(),
        })
        .into()
}

/// Empty room under a scrolled page. The fade and the rows are square, so
/// they stop above the stage's rounded bottom corners (radius 14, less the
/// 1 px border) instead of painting past them.
const SCROLL_FOOT: f32 = 13.0;
/// Bands in the fade over scroll edges.
const FADE_BANDS: usize = 9;
const FADE_BAND_HEIGHT: f32 = 2.0;

/// Soft fade over scroll edges, replacing hard header borders. It is drawn
/// as solid bands of falling opacity: tiny-skia paints a gradient through its
/// slow high-precision pipeline, and this runs on every scrolled frame.
fn fade<'a>(surface: Color, top: bool) -> El<'a> {
    let mut bands = Column::new().width(Length::Fill);
    for index in 0..FADE_BANDS {
        let step = if top { index } else { FADE_BANDS - 1 - index };
        let alpha = 1.0 - (step as f32 + 0.5) / FADE_BANDS as f32;
        let color = Color { a: alpha * surface.a, ..surface };
        bands = bands.push(
            container(space()).width(Length::Fill).height(FADE_BAND_HEIGHT).style(move |_| container::background(color)),
        );
    }
    bands.into()
}

/// The thin scrollbar every scrolling list uses.
pub fn scroll_style(p: Palette) -> impl Fn(&iced::Theme, scrollable::Status) -> scrollable::Style {
    move |_, status| {
        let active = !matches!(status, scrollable::Status::Active { .. });
        let thumb = Color { a: if active { 0.4 } else { 0.2 }, ..p.ink_tertiary };
        let rail = scrollable::Rail {
            background: None,
            border: Border::default(),
            scroller: scrollable::Scroller {
                background: thumb.into(),
                border: Border { radius: 3.0.into(), ..Border::default() },
            },
        };
        scrollable::Style {
            container: container::Style::default(),
            vertical_rail: rail,
            horizontal_rail: rail,
            gap: None,
            auto_scroll: scrollable::AutoScroll {
                background: p.elevated.into(),
                border: Border::default(),
                shadow: Shadow::default(),
                icon: p.ink,
            },
        }
    }
}

pub fn scroll_area<'a>(p: Palette, content: impl Into<El<'a>>) -> El<'a> {
    let body = scrollable(
        container(content).padding(Padding { top: 8.0, right: 22.0, bottom: 96.0 - SCROLL_FOOT, left: 22.0 }).width(Length::Fill),
    )
    .id(crate::app::page_scroll_id())
    .width(Length::Fill)
    .height(Length::Fill)
    .style(scroll_style(p));
    let scrolled = stack![
        smooth(body).id(crate::app::page_scroll_id()),
        column![fade(p.surface, true), space().height(Length::Fill), fade(p.surface, false)].width(Length::Fill).height(Length::Fill)
    ];
    column![scrolled.clip(true).height(Length::Fill), space().height(SCROLL_FOOT)].into()
}

pub fn floating_shadow() -> Shadow {
    shadow(0.45, 8.0, 24.0)
}

pub(crate) fn shadow(alpha: f32, y: f32, blur_radius: f32) -> Shadow {
    // Tiny-skia repaints the entire shadow even for a small hover change.
    // Repeated partial redraws darken the rest of the dialog.
    if !crate::gpu_renderer() {
        return Shadow::default();
    }
    Shadow { color: Color { a: alpha, ..Color::BLACK }, offset: Vector::new(0.0, y), blur_radius }
}

pub fn progress<'a>(p: Palette, fraction: f32) -> El<'a> {
    progress_bar(0.0..=1.0, fraction)
        .girth(3)
        .style(move |_| progress_bar::Style {
            background: p.selected.into(),
            bar: p.accent.into(),
            border: Border { radius: 2.0.into(), ..Border::default() },
        })
        .into()
}

pub fn describe_ops(ops: &[NativeOp]) -> Vec<String> {
    ops.iter().map(NativeOp::describe).collect()
}

/// A centered empty state: an icon in a soft circle, one sentence, and an optional action.
pub fn empty_state<'a>(p: Palette, icon: Icon, sentence: impl IntoFragment<'a>, action: Option<El<'a>>) -> El<'a> {
    let badge = container(icon.view(20.0, p.ink_tertiary))
        .width(48)
        .height(48)
        .center_x(48)
        .center_y(48)
        .style(move |_| container::Style {
            background: Some(p.elevated.into()),
            border: Border { color: p.hairline, width: 1.0, radius: 24.0.into() },
            ..container::Style::default()
        });
    let message = container(
        text(sentence)
            .size(14)
            .color(p.ink_secondary)
            .font(SANS)
            .line_height(LineHeight::Relative(1.45))
            .align_x(Alignment::Center)
            .wrapping(Wrapping::Word),
    )
    .max_width(420);
    let mut stack = column![badge, space().height(14), message].align_x(Alignment::Center);
    if let Some(action) = action {
        stack = stack.push(space().height(16)).push(action);
    }
    container(stack)
        .width(Length::Fill)
        .center_x(Length::Fill)
        .padding(Padding { top: 56.0, right: 0.0, bottom: 40.0, left: 0.0 })
        .into()
}
