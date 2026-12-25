// Made by Nordan
//! Animated 16 by 16 checkbox.
//!
//! When its checked state flips, the accent fill and check mark ease in or out
//! over 160 ms. Each flip starts from the current progress so a fast double
//! toggle never jumps. Under reduced motion the box switches at once. A left
//! press inside the box publishes the toggle message and captures the event.

use crate::theme::Palette;
use iced::advanced::layout::{self, Layout};
use iced::advanced::renderer::{self, Quad};
use iced::advanced::svg::{Handle, Renderer as _, Svg};
use iced::advanced::widget::{Tree, Widget, tree};
use iced::advanced::{Clipboard, Renderer as _, Shell};
use iced::mouse::{self, Cursor};
use iced::{
    Border, Color, Element, Event, Length, Point, Rectangle, Renderer, Size, Theme, window,
};
use std::sync::LazyLock;
use std::time::{Duration, Instant};

const SIZE: f32 = 16.0;
const RADIUS: f32 = 5.0;
const BORDER_WIDTH: f32 = 1.5;
const DURATION: Duration = Duration::from_millis(160);
const MIN_MARK_SCALE: f32 = 0.55;

static CHECK_SVG: LazyLock<Handle> = LazyLock::new(|| {
    Handle::from_memory(
        br##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 16 16"><path d="M4 8.4l2.7 2.7L12 5.8" fill="none" stroke="#fff" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"/></svg>"##
            .as_slice(),
    )
});

pub struct Check<Message> {
    palette: Palette,
    checked: bool,
    on_toggle: Message,
}

#[derive(Debug)]
struct State {
    checked: bool,
    from: f32,
    start: Option<Instant>,
    hovered: bool,
}

impl State {
    fn new(checked: bool) -> Self {
        Self {
            checked,
            from: if checked { 1.0 } else { 0.0 },
            start: None,
            hovered: false,
        }
    }

    fn target(&self) -> f32 {
        if self.checked { 1.0 } else { 0.0 }
    }

    /// Eased progress from 0 (unchecked) to 1 (checked) at `now`.
    fn progress(&self, now: Instant) -> f32 {
        let target = self.target();
        let Some(start) = self.start else {
            return target;
        };
        let linear = now.saturating_duration_since(start).as_secs_f32() / DURATION.as_secs_f32();
        if linear >= 1.0 {
            return target;
        }
        self.from + (target - self.from) * ease_out_cubic(linear)
    }

    fn animating(&self, now: Instant) -> bool {
        self.start
            .is_some_and(|start| now.saturating_duration_since(start) < DURATION)
    }

    fn set_checked(&mut self, checked: bool, now: Instant, motion: bool) {
        let current = self.progress(now);
        self.checked = checked;
        if motion {
            self.from = current;
            self.start = Some(now);
        } else {
            self.from = self.target();
            self.start = None;
        }
    }
}

fn ease_out_cubic(t: f32) -> f32 {
    let inverse = 1.0 - t.clamp(0.0, 1.0);
    1.0 - inverse * inverse * inverse
}

pub fn check<Message: Clone>(palette: Palette, checked: bool, on_toggle: Message) -> Check<Message> {
    Check { palette, checked, on_toggle }
}

/// Draws the checkbox at a given animation progress `k` in 0..=1.
pub(crate) fn draw_at(
    renderer: &mut Renderer,
    bounds: Rectangle,
    palette: Palette,
    k: f32,
    hovered: bool,
) {
    let k = k.clamp(0.0, 1.0);
    let snap = k == 0.0 || k == 1.0;

    if k < 1.0 {
        let edge = if hovered {
            palette.ink_secondary
        } else {
            palette.ink_tertiary
        };
        let color = Color {
            a: edge.a * (1.0 - k),
            ..edge
        };
        renderer.fill_quad(
            Quad {
                bounds,
                border: Border {
                    color,
                    width: BORDER_WIDTH,
                    radius: RADIUS.into(),
                },
                snap,
                ..Quad::default()
            },
            Color::TRANSPARENT,
        );
    }

    if k > 0.001 {
        let fill = Color {
            a: palette.accent.a * k,
            ..palette.accent
        };
        renderer.fill_quad(
            Quad {
                bounds,
                border: Border {
                    radius: RADIUS.into(),
                    ..Border::default()
                },
                snap,
                ..Quad::default()
            },
            fill,
        );

        let side = SIZE * (MIN_MARK_SCALE + (1.0 - MIN_MARK_SCALE) * k);
        let mark = Rectangle::new(
            Point::new(
                bounds.x + (bounds.width - side) / 2.0,
                bounds.y + (bounds.height - side) / 2.0,
            ),
            Size::new(side, side),
        );
        renderer.draw_svg(
            Svg::new(CHECK_SVG.clone())
                .color(palette.on_accent)
                .opacity(k),
            mark,
            bounds,
        );
    }
}

impl<Message: Clone> Widget<Message, Theme, Renderer> for Check<Message> {
    fn tag(&self) -> tree::Tag {
        tree::Tag::of::<State>()
    }

    fn state(&self) -> tree::State {
        tree::State::new(State::new(self.checked))
    }

    fn diff(&self, tree: &mut Tree) {
        let state = tree.state.downcast_mut::<State>();
        if state.checked != self.checked {
            state.set_checked(
                self.checked,
                Instant::now(),
                crate::smooth::motion_enabled(),
            );
        }
    }

    fn size(&self) -> Size<Length> {
        Size::new(Length::Fixed(SIZE), Length::Fixed(SIZE))
    }

    fn layout(
        &mut self,
        _tree: &mut Tree,
        _renderer: &Renderer,
        limits: &layout::Limits,
    ) -> layout::Node {
        layout::Node::new(limits.resolve(
            Length::Fixed(SIZE),
            Length::Fixed(SIZE),
            Size::new(SIZE, SIZE),
        ))
    }

    fn update(
        &mut self,
        tree: &mut Tree,
        event: &Event,
        layout: Layout<'_>,
        cursor: Cursor,
        _renderer: &Renderer,
        _clipboard: &mut dyn Clipboard,
        shell: &mut Shell<'_, Message>,
        _viewport: &Rectangle,
    ) {
        let state = tree.state.downcast_mut::<State>();

        if let Event::Window(window::Event::RedrawRequested(now)) = event {
            if state.animating(*now) {
                shell.request_redraw_at(crate::vsync::next_redraw(*now));
            } else {
                state.from = state.target();
                state.start = None;
            }
        }

        let over = cursor.is_over(layout.bounds());
        if over != state.hovered {
            state.hovered = over;
            // The fill of a checked box covers the edge that shows the hover.
            if !state.checked || state.start.is_some() {
                shell.request_redraw();
            }
        }

        if let Event::Mouse(mouse::Event::ButtonPressed(mouse::Button::Left)) = event
            && over
            && !shell.is_event_captured()
        {
            shell.publish(self.on_toggle.clone());
            shell.capture_event();
        }
    }

    fn draw(
        &self,
        tree: &Tree,
        renderer: &mut Renderer,
        _theme: &Theme,
        _style: &renderer::Style,
        layout: Layout<'_>,
        _cursor: Cursor,
        _viewport: &Rectangle,
    ) {
        let state = tree.state.downcast_ref::<State>();
        draw_at(
            renderer,
            layout.bounds(),
            self.palette,
            state.progress(Instant::now()),
            state.hovered,
        );
    }

    fn mouse_interaction(
        &self,
        _tree: &Tree,
        layout: Layout<'_>,
        cursor: Cursor,
        _viewport: &Rectangle,
        _renderer: &Renderer,
    ) -> mouse::Interaction {
        if cursor.is_over(layout.bounds()) {
            mouse::Interaction::Pointer
        } else {
            mouse::Interaction::None
        }
    }
}

impl<'a, Message: Clone + 'a> From<Check<Message>> for Element<'a, Message> {
    fn from(value: Check<Message>) -> Self {
        Element::new(value)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    use crate::test_renderer as renderer;

    #[test]
    fn easing_starts_at_zero_and_ends_at_one() {
        assert_eq!(ease_out_cubic(0.0), 0.0);
        assert_eq!(ease_out_cubic(1.0), 1.0);
        assert!((ease_out_cubic(0.5) - 0.875).abs() < 1e-6);
    }

    #[test]
    fn progress_eases_both_ways_and_reverses_from_current_value() {
        let start = Instant::now();
        let mut state = State::new(false);
        assert_eq!(state.progress(start), 0.0);
        assert!(!state.animating(start));

        state.set_checked(true, start, true);
        let mid_time = start + DURATION / 2;
        let mid = state.progress(mid_time);
        assert!((mid - 0.875).abs() < 1e-4);
        assert!(state.animating(mid_time));
        assert_eq!(state.progress(start + DURATION), 1.0);
        assert!(!state.animating(start + DURATION));

        // Flipping back mid-flight starts from the value already reached.
        state.set_checked(false, mid_time, true);
        assert!((state.progress(mid_time) - mid).abs() < 1e-4);
        assert!(state.progress(mid_time + DURATION / 2) < mid);
        assert_eq!(state.progress(mid_time + DURATION), 0.0);
    }

    #[test]
    fn reduced_motion_jumps_straight_to_end_state() {
        let now = Instant::now();
        let mut state = State::new(false);
        state.set_checked(true, now, false);
        assert_eq!(state.progress(now), 1.0);
        assert!(!state.animating(now));

        state.set_checked(false, now, false);
        assert_eq!(state.progress(now), 0.0);
        assert!(!state.animating(now));
    }

    #[test]
    fn left_press_inside_publishes_and_captures_and_outside_does_nothing() {
        let renderer = renderer();
        let viewport = Rectangle::with_size(Size::new(100.0, 100.0));
        let limits = layout::Limits::new(Size::ZERO, viewport.size());

        let mut element: Element<'_, &'static str> =
            check(Palette::DARK.solid(), false, "toggled").into();
        let mut tree = Tree::new(element.as_widget());
        let node = element
            .as_widget_mut()
            .layout(&mut tree, &renderer, &limits);
        assert_eq!(node.size(), Size::new(16.0, 16.0));

        let send = |element: &mut Element<'_, &'static str>,
                    tree: &mut Tree,
                    event: &Event,
                    cursor: Cursor| {
            let mut messages = Vec::new();
            let mut shell = Shell::new(&mut messages);
            element.as_widget_mut().update(
                tree,
                event,
                Layout::new(&node),
                cursor,
                &renderer,
                &mut iced::advanced::clipboard::Null,
                &mut shell,
                &viewport,
            );
            let captured = shell.is_event_captured();
            (messages, captured)
        };

        let press = Event::Mouse(mouse::Event::ButtonPressed(mouse::Button::Left));
        let (messages, captured) = send(
            &mut element,
            &mut tree,
            &press,
            Cursor::Available(Point::new(40.0, 40.0)),
        );
        assert!(messages.is_empty());
        assert!(!captured);

        let (messages, captured) = send(
            &mut element,
            &mut tree,
            &press,
            Cursor::Available(Point::new(8.0, 8.0)),
        );
        assert_eq!(messages, ["toggled"]);
        assert!(captured);
    }

    #[test]
    fn hover_redraws_a_box_only_while_its_edge_shows() {
        let renderer = renderer();
        let viewport = Rectangle::with_size(Size::new(100.0, 100.0));
        let limits = layout::Limits::new(Size::ZERO, viewport.size());
        let position = Point::new(8.0, 8.0);
        for (checked, expected) in [(false, window::RedrawRequest::NextFrame), (true, window::RedrawRequest::Wait)] {
            let mut element: Element<'_, &'static str> = check(Palette::DARK.solid(), checked, "toggled").into();
            let mut tree = Tree::new(element.as_widget());
            let node = element.as_widget_mut().layout(&mut tree, &renderer, &limits);
            let mut messages = Vec::new();
            let mut shell = Shell::new(&mut messages);
            element.as_widget_mut().update(
                &mut tree,
                &Event::Mouse(mouse::Event::CursorMoved { position }),
                Layout::new(&node),
                Cursor::Available(position),
                &renderer,
                &mut iced::advanced::clipboard::Null,
                &mut shell,
                &viewport,
            );
            assert_eq!(shell.redraw_request(), expected, "checked: {checked}");
            assert!(tree.state.downcast_ref::<State>().hovered);
        }
    }

    #[test]
    #[ignore = "writes PNG files into target/widget-preview"]
    fn render_check_previews() {
        use iced::advanced::renderer::Headless as _;

        let out =
            std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target/widget-preview");
        std::fs::create_dir_all(&out).unwrap();

        let scale = 3.0_f32;
        let canvas = Size::new(40.0, 40.0);
        let physical = Size::new(
            (canvas.width * scale) as u32,
            (canvas.height * scale) as u32,
        );
        let bounds = Rectangle::new(Point::new(12.0, 12.0), Size::new(SIZE, SIZE));

        let variants = [
            ("dark", Palette::DARK.solid()),
            ("light", Palette::LIGHT.solid()),
        ];
        let states = [
            ("unchecked", 0.0_f32, false),
            ("mid", 0.5_f32, false),
            ("checked", 1.0_f32, false),
            ("hovered", 0.0_f32, true),
        ];

        for (theme_name, palette) in variants {
            for (state_name, k, hovered) in states {
                let mut renderer = renderer();
                draw_at(&mut renderer, bounds, palette, k, hovered);
                let pixels = renderer.screenshot(physical, scale, palette.surface);
                let path = out.join(format!("check-{theme_name}-{state_name}.png"));
                image::save_buffer(
                    path,
                    &pixels,
                    physical.width,
                    physical.height,
                    image::ColorType::Rgba8,
                )
                .unwrap();
            }
        }
    }
}
