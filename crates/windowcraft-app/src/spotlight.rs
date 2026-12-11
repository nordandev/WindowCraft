// Made by Nordan
//! Soft radial cursor glow drawn behind a child widget.
//!
//! Tracks the cursor relative to its own bounds and draws a clipped radial
//! glow centered on the pointer before painting the child. The glow fades in
//! over 180 ms on enter, fades out over 220 ms on leave, and follows cursor
//! movement without easing. Events pass through untouched.

use iced::advanced::layout::{self, Layout};
use iced::advanced::overlay;
use iced::advanced::renderer;
use iced::advanced::svg::{Handle, Renderer as _, Svg};
use iced::advanced::widget::{Operation, Tree, Widget, tree};
use iced::advanced::{Clipboard, Renderer as _, Shell};
use iced::mouse::{self, Cursor};
use iced::{
    Color, Element, Event, Length, Point, Rectangle, Renderer, Size, Theme, Vector, window,
};
use std::sync::LazyLock;
use std::time::{Duration, Instant};

const FADE_IN: Duration = Duration::from_millis(180);
const FADE_OUT: Duration = Duration::from_millis(220);

/// White radial falloff from opaque center to transparent edge.
/// Stops follow `(1 - r^2)^2` so the slope reaches zero at the rim with no hard edge.
static GLOW_SVG: LazyLock<Handle> = LazyLock::new(|| {
    Handle::from_memory(
        br##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 100 100"><defs><radialGradient id="g" cx="50%" cy="50%" r="50%"><stop offset="0%" stop-color="#fff" stop-opacity="1"/><stop offset="25%" stop-color="#fff" stop-opacity="0.88"/><stop offset="50%" stop-color="#fff" stop-opacity="0.56"/><stop offset="75%" stop-color="#fff" stop-opacity="0.19"/><stop offset="90%" stop-color="#fff" stop-opacity="0.04"/><stop offset="100%" stop-color="#fff" stop-opacity="0"/></radialGradient></defs><circle cx="50" cy="50" r="50" fill="url(#g)"/></svg>"##
            .as_slice(),
    )
});

pub struct Spotlight<'a, Message> {
    content: Element<'a, Message>,
    color: Color,
    radius: f32,
}

#[derive(Debug, Default)]
struct State {
    inside: bool,
    /// Cursor offset from the widget origin, kept while fading out.
    offset: Option<Vector>,
    fade_from: f32,
    fade_start: Option<Instant>,
}

impl State {
    fn target(&self) -> f32 {
        if self.inside { 1.0 } else { 0.0 }
    }

    fn duration(&self) -> Duration {
        if self.inside { FADE_IN } else { FADE_OUT }
    }

    /// Fade level from 0 to 1 at `now`.
    fn level(&self, now: Instant) -> f32 {
        let target = self.target();
        let Some(start) = self.fade_start else {
            return target;
        };
        let linear =
            now.saturating_duration_since(start).as_secs_f32() / self.duration().as_secs_f32();
        if linear >= 1.0 {
            return target;
        }
        self.fade_from + (target - self.fade_from) * ease_out_cubic(linear)
    }

    fn fading(&self, now: Instant) -> bool {
        self.fade_start
            .is_some_and(|start| now.saturating_duration_since(start) < self.duration())
    }

    fn set_inside(&mut self, inside: bool, now: Instant, motion: bool) {
        let current = self.level(now);
        self.inside = inside;
        if motion {
            self.fade_from = current;
            self.fade_start = Some(now);
        } else {
            self.fade_from = self.target();
            self.fade_start = None;
        }
    }
}

fn ease_out_cubic(t: f32) -> f32 {
    let inverse = 1.0 - t.clamp(0.0, 1.0);
    1.0 - inverse * inverse * inverse
}

pub fn spotlight<'a, Message: 'a>(
    content: impl Into<Element<'a, Message>>,
    color: Color,
    radius: f32,
) -> Spotlight<'a, Message> {
    Spotlight {
        content: content.into(),
        color,
        radius,
    }
}

/// Draws the spotlight glow clipped to `bounds`, centered at `bounds.position() + offset`.
pub(crate) fn draw_glow(
    renderer: &mut Renderer,
    bounds: Rectangle,
    offset: Vector,
    color: Color,
    radius: f32,
    fade: f32,
) {
    let fade = fade.clamp(0.0, 1.0);
    if fade <= 0.001 || radius <= 0.0 || color.a <= 0.0 {
        return;
    }
    let diameter = radius * 2.0;
    let glow_bounds = Rectangle::new(
        Point::new(bounds.x + offset.x - radius, bounds.y + offset.y - radius),
        Size::new(diameter, diameter),
    );
    // `Svg::color` applies RGB only and ignores `color.a`, so alpha goes through `opacity`.
    let rgb = Color { a: 1.0, ..color };
    let opacity = color.a * fade;
    renderer.with_layer(bounds, |renderer| {
        renderer.draw_svg(
            Svg::new(GLOW_SVG.clone()).color(rgb).opacity(opacity),
            glow_bounds,
            bounds,
        );
    });
}

impl<Message> Widget<Message, Theme, Renderer> for Spotlight<'_, Message> {
    fn tag(&self) -> tree::Tag {
        tree::Tag::of::<State>()
    }

    fn state(&self) -> tree::State {
        tree::State::new(State::default())
    }

    fn children(&self) -> Vec<Tree> {
        vec![Tree::new(&self.content)]
    }

    fn diff(&self, tree: &mut Tree) {
        tree.diff_children(std::slice::from_ref(&self.content));
    }

    fn size(&self) -> Size<Length> {
        self.content.as_widget().size()
    }

    fn size_hint(&self) -> Size<Length> {
        self.content.as_widget().size_hint()
    }

    fn layout(
        &mut self,
        tree: &mut Tree,
        renderer: &Renderer,
        limits: &layout::Limits,
    ) -> layout::Node {
        self.content
            .as_widget_mut()
            .layout(&mut tree.children[0], renderer, limits)
    }

    fn operate(
        &mut self,
        tree: &mut Tree,
        layout: Layout<'_>,
        renderer: &Renderer,
        operation: &mut dyn Operation,
    ) {
        self.content
            .as_widget_mut()
            .operate(&mut tree.children[0], layout, renderer, operation);
    }

    fn update(
        &mut self,
        tree: &mut Tree,
        event: &Event,
        layout: Layout<'_>,
        cursor: Cursor,
        renderer: &Renderer,
        clipboard: &mut dyn Clipboard,
        shell: &mut Shell<'_, Message>,
        viewport: &Rectangle,
    ) {
        let bounds = layout.bounds();
        let state = tree.state.downcast_mut::<State>();

        match event {
            Event::Window(window::Event::RedrawRequested(now)) => {
                if state.fading(*now) {
                    shell.request_redraw_at(crate::vsync::next_redraw(*now));
                } else {
                    state.fade_from = state.target();
                    state.fade_start = None;
                }
            }
            Event::Mouse(mouse::Event::CursorMoved { .. }) => {
                if let Some(position) = cursor.position_over(bounds) {
                    let offset = Vector::new(position.x - bounds.x, position.y - bounds.y);
                    let moved = state.offset != Some(offset);
                    state.offset = Some(offset);
                    if !state.inside {
                        state.set_inside(true, Instant::now(), crate::smooth::motion_enabled());
                    }
                    if moved || state.fade_start.is_some() {
                        shell.request_redraw();
                    }
                } else if state.inside {
                    state.set_inside(false, Instant::now(), crate::smooth::motion_enabled());
                    shell.request_redraw();
                }
            }
            Event::Mouse(mouse::Event::CursorLeft) if state.inside => {
                state.set_inside(false, Instant::now(), crate::smooth::motion_enabled());
                shell.request_redraw();
            }
            _ => {}
        }

        self.content.as_widget_mut().update(
            &mut tree.children[0],
            event,
            layout,
            cursor,
            renderer,
            clipboard,
            shell,
            viewport,
        );
    }

    fn draw(
        &self,
        tree: &Tree,
        renderer: &mut Renderer,
        theme: &Theme,
        style: &renderer::Style,
        layout: Layout<'_>,
        cursor: Cursor,
        viewport: &Rectangle,
    ) {
        let state = tree.state.downcast_ref::<State>();
        if let Some(offset) = state.offset {
            let fade = state.level(Instant::now());
            draw_glow(
                renderer,
                layout.bounds(),
                offset,
                self.color,
                self.radius,
                fade,
            );
        }
        self.content.as_widget().draw(
            &tree.children[0],
            renderer,
            theme,
            style,
            layout,
            cursor,
            viewport,
        );
    }

    fn mouse_interaction(
        &self,
        tree: &Tree,
        layout: Layout<'_>,
        cursor: Cursor,
        viewport: &Rectangle,
        renderer: &Renderer,
    ) -> mouse::Interaction {
        self.content.as_widget().mouse_interaction(
            &tree.children[0],
            layout,
            cursor,
            viewport,
            renderer,
        )
    }

    fn overlay<'b>(
        &'b mut self,
        tree: &'b mut Tree,
        layout: Layout<'b>,
        renderer: &Renderer,
        viewport: &Rectangle,
        translation: Vector,
    ) -> Option<overlay::Element<'b, Message, Theme, Renderer>> {
        self.content.as_widget_mut().overlay(
            &mut tree.children[0],
            layout,
            renderer,
            viewport,
            translation,
        )
    }
}

impl<'a, Message: 'a> From<Spotlight<'a, Message>> for Element<'a, Message> {
    fn from(value: Spotlight<'a, Message>) -> Self {
        Element::new(value)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::theme::Palette;

    fn renderer() -> Renderer {
        use iced::advanced::renderer::Headless as _;
        use std::task::{Context, Poll, Waker};
        let future = Renderer::new(iced::Font::DEFAULT, iced::Pixels(16.0), Some("tiny-skia"));
        let mut future = std::pin::pin!(future);
        match future
            .as_mut()
            .poll(&mut Context::from_waker(Waker::noop()))
        {
            Poll::Ready(Some(renderer)) => renderer,
            _ => panic!("tiny-skia must be available without waiting"),
        }
    }

    #[test]
    fn fade_eases_in_over_180ms_and_out_over_220ms_from_current_level() {
        let start = Instant::now();
        let mut state = State::default();
        assert_eq!(state.level(start), 0.0);
        assert!(!state.fading(start));

        state.set_inside(true, start, true);
        let half_in = start + FADE_IN / 2;
        let mid = state.level(half_in);
        assert!((mid - 0.875).abs() < 1e-4);
        assert!(state.fading(half_in));
        assert_eq!(state.level(start + FADE_IN), 1.0);
        assert!(!state.fading(start + FADE_IN));

        // Leaving mid-fade starts from the current level and lasts 220 ms.
        state.set_inside(false, half_in, true);
        assert!((state.level(half_in) - mid).abs() < 1e-4);
        assert!(state.fading(half_in + FADE_IN));
        assert_eq!(state.level(half_in + FADE_OUT), 0.0);
        assert!(!state.fading(half_in + FADE_OUT));
    }

    #[test]
    fn reduced_motion_jumps_fade_straight_to_end() {
        let now = Instant::now();
        let mut state = State::default();

        state.set_inside(true, now, false);
        assert_eq!(state.level(now), 1.0);
        assert!(!state.fading(now));

        state.set_inside(false, now, false);
        assert_eq!(state.level(now), 0.0);
        assert!(!state.fading(now));
    }

    #[test]
    fn wrapper_passes_events_to_child_and_never_captures() {
        let renderer = renderer();
        let viewport = Rectangle::with_size(Size::new(200.0, 200.0));
        let limits = layout::Limits::new(Size::ZERO, viewport.size());

        let child = crate::check::check(Palette::DARK.solid(), false, "clicked");
        let glow_color = Color {
            a: 0.10,
            ..Palette::DARK.solid().accent
        };
        let mut element: Element<'_, &'static str> = spotlight(child, glow_color, 160.0).into();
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
            let redraw = shell.redraw_request();
            (messages, captured, redraw)
        };

        // Moving outside does not ask for a redraw and does not capture.
        let outside_move = Event::Mouse(mouse::Event::CursorMoved {
            position: Point::new(80.0, 80.0),
        });
        let (messages, captured, redraw) = send(
            &mut element,
            &mut tree,
            &outside_move,
            Cursor::Available(Point::new(80.0, 80.0)),
        );
        assert!(messages.is_empty());
        assert!(!captured);
        assert_eq!(redraw, window::RedrawRequest::Wait);

        // Moving inside updates the offset and asks for a redraw without capturing.
        let inside_move = Event::Mouse(mouse::Event::CursorMoved {
            position: Point::new(6.0, 10.0),
        });
        let (messages, captured, redraw) = send(
            &mut element,
            &mut tree,
            &inside_move,
            Cursor::Available(Point::new(6.0, 10.0)),
        );
        assert!(messages.is_empty());
        assert!(!captured);
        assert_eq!(redraw, window::RedrawRequest::NextFrame);
        assert_eq!(
            tree.state.downcast_ref::<State>().offset,
            Some(Vector::new(6.0, 10.0))
        );

        // A click reaches the wrapped child and publishes its message.
        let click = Event::Mouse(mouse::Event::ButtonPressed(mouse::Button::Left));
        let (messages, captured, _) = send(
            &mut element,
            &mut tree,
            &click,
            Cursor::Available(Point::new(6.0, 10.0)),
        );
        assert_eq!(messages, ["clicked"]);
        assert!(captured);
    }

    #[test]
    fn glow_keeps_gradient_alpha_and_clips_to_bounds() {
        use iced::advanced::renderer::{Headless as _, Quad};

        let mut renderer = renderer();
        let size = Size::new(340, 200);
        let bg = Color::from_rgb8(0x0B, 0x0C, 0x0E);
        let card_bg = Color::from_rgb8(0x18, 0x1B, 0x20);
        let glow_color = Color {
            a: 0.10,
            ..Color::from_rgb8(0x0A, 0x84, 0xFF)
        };
        let card = Rectangle::new(Point::new(20.0, 20.0), Size::new(300.0, 160.0));
        let offset = Vector::new(80.0, 80.0);

        renderer.fill_quad(
            Quad {
                bounds: card,
                ..Quad::default()
            },
            card_bg,
        );
        draw_glow(&mut renderer, card, offset, glow_color, 120.0, 1.0);
        let pixels = renderer.screenshot(size, 1.0, bg);

        let pixel = |x: u32, y: u32| -> [u8; 4] {
            let i = ((y * size.width + x) * 4) as usize;
            [pixels[i], pixels[i + 1], pixels[i + 2], pixels[i + 3]]
        };

        // At the glow center (100, 100), blue rises by about 10% over #181B20 (0x20 = 32).
        let center = pixel(100, 100);
        assert!(
            center[2] > 42 && center[2] < 75,
            "center pixel was {center:?}"
        );

        // Past the 120 px radius inside the card (290, 100), the glow has faded to the card color.
        let far = pixel(290, 100);
        assert_eq!(
            [far[0], far[1], far[2]],
            [0x18, 0x1B, 0x20],
            "far pixel was {far:?}"
        );

        // Outside the card on the left (10, 100) within radius 120, clipping keeps the outer background.
        let outside = pixel(10, 100);
        assert_eq!(
            [outside[0], outside[1], outside[2]],
            [0x0B, 0x0C, 0x0E],
            "outside pixel was {outside:?}"
        );
    }

    #[test]
    #[ignore = "writes PNG files into target/widget-preview"]
    fn render_spotlight_previews() {
        use iced::advanced::renderer::{Headless as _, Quad};

        let out =
            std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target/widget-preview");
        std::fs::create_dir_all(&out).unwrap();

        let scale = 3.0_f32;
        let canvas = Size::new(340.0, 200.0);
        let physical = Size::new(
            (canvas.width * scale) as u32,
            (canvas.height * scale) as u32,
        );
        let card = Rectangle::new(Point::new(20.0, 20.0), Size::new(300.0, 160.0));
        let cursor_offset = Vector::new(110.0, 65.0);

        let dark = Palette::DARK.solid();
        let light = Palette::LIGHT.solid();
        let cases = [
            (
                "dark",
                dark.base,
                Color::from_rgb8(0x18, 0x1B, 0x20),
                Color {
                    a: 0.10,
                    ..Color::from_rgb8(0x0A, 0x84, 0xFF)
                },
            ),
            (
                "light",
                light.base,
                light.surface,
                Color {
                    a: 0.10,
                    ..light.accent
                },
            ),
        ];

        for (name, bg, card_bg, glow_color) in cases {
            let mut renderer = renderer();
            renderer.fill_quad(
                Quad {
                    bounds: card,
                    ..Quad::default()
                },
                card_bg,
            );
            draw_glow(&mut renderer, card, cursor_offset, glow_color, 160.0, 1.0);
            let pixels = renderer.screenshot(physical, scale, bg);
            let path = out.join(format!("spotlight-{name}.png"));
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
