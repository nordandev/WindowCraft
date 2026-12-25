// Made by Nordan
//! Animated 36 by 20 switch.
//!
//! When toggled, the knob slides between the two ends over 200 ms with an
//! ease-out quart curve and the track color crossfades with it. Holding the
//! pointer down on the switch stretches the knob toward the middle over 120 ms;
//! releasing inside publishes the next state, while dragging out cancels.

use crate::theme::{Palette, mix};
use iced::advanced::layout::{self, Layout};
use iced::advanced::renderer::{self, Quad};
use iced::advanced::widget::{Tree, Widget, tree};
use iced::advanced::widget::operation::Focusable;
use iced::advanced::{Clipboard, Renderer as _, Shell};
use iced::keyboard::{self, key};
use iced::mouse::{self, Cursor};
use iced::{
    Border, Color, Element, Event, Length, Point, Rectangle, Renderer, Size, Theme,
    window,
};
use std::time::{Duration, Instant};

const WIDTH: f32 = 36.0;
const HEIGHT: f32 = 20.0;
const TRACK_RADIUS: f32 = 10.0;
const TRACK_BORDER: f32 = 1.0;
const KNOB_DIAMETER: f32 = 16.0;
const KNOB_STRETCHED: f32 = 20.0;
const KNOB_INSET: f32 = 2.0;
const SLIDE_DURATION: Duration = Duration::from_millis(200);
const STRETCH_DURATION: Duration = Duration::from_millis(120);

pub struct Toggle<'a, Message> {
    palette: Palette,
    on: bool,
    on_toggle: Box<dyn Fn(bool) -> Message + 'a>,
}

#[derive(Debug)]
struct State {
    focused: bool,
    on: bool,
    slide_from: f32,
    slide_start: Option<Instant>,
    /// True from a left press inside the switch until the button goes up.
    down: bool,
    /// True while `down` and the pointer stays inside the switch bounds.
    pressed: bool,
    stretch_from: f32,
    stretch_start: Option<Instant>,
}

impl Focusable for State {
    fn is_focused(&self) -> bool { self.focused }
    fn focus(&mut self) { self.focused = true; }
    fn unfocus(&mut self) { self.focused = false; }
}

impl State {
    fn new(on: bool) -> Self {
        Self {
            focused: false,
            on,
            slide_from: if on { 1.0 } else { 0.0 },
            slide_start: None,
            down: false,
            pressed: false,
            stretch_from: 0.0,
            stretch_start: None,
        }
    }

    fn slide_target(&self) -> f32 {
        if self.on { 1.0 } else { 0.0 }
    }

    fn stretch_target(&self) -> f32 {
        if self.pressed { 1.0 } else { 0.0 }
    }

    /// Eased slide progress from 0 (off) to 1 (on) at `now`.
    fn slide(&self, now: Instant) -> f32 {
        let target = self.slide_target();
        let Some(start) = self.slide_start else {
            return target;
        };
        let linear =
            now.saturating_duration_since(start).as_secs_f32() / SLIDE_DURATION.as_secs_f32();
        if linear >= 1.0 {
            return target;
        }
        self.slide_from + (target - self.slide_from) * ease_out_quart(linear)
    }

    /// Eased knob stretch from 0 (circle) to 1 (20 px wide) at `now`.
    fn stretch(&self, now: Instant) -> f32 {
        let target = self.stretch_target();
        let Some(start) = self.stretch_start else {
            return target;
        };
        let linear =
            now.saturating_duration_since(start).as_secs_f32() / STRETCH_DURATION.as_secs_f32();
        if linear >= 1.0 {
            return target;
        }
        self.stretch_from + (target - self.stretch_from) * ease_out_quart(linear)
    }

    fn sliding(&self, now: Instant) -> bool {
        self.slide_start
            .is_some_and(|start| now.saturating_duration_since(start) < SLIDE_DURATION)
    }

    fn stretching(&self, now: Instant) -> bool {
        self.stretch_start
            .is_some_and(|start| now.saturating_duration_since(start) < STRETCH_DURATION)
    }

    fn set_on(&mut self, on: bool, now: Instant, motion: bool) {
        let current = self.slide(now);
        self.on = on;
        if motion {
            self.slide_from = current;
            self.slide_start = Some(now);
        } else {
            self.slide_from = self.slide_target();
            self.slide_start = None;
        }
    }

    fn set_pressed(&mut self, pressed: bool, now: Instant, motion: bool) {
        let current = self.stretch(now);
        self.pressed = pressed;
        if motion {
            self.stretch_from = current;
            self.stretch_start = Some(now);
        } else {
            self.stretch_from = self.stretch_target();
            self.stretch_start = None;
        }
    }
}

fn ease_out_quart(t: f32) -> f32 {
    let inverse = 1.0 - t.clamp(0.0, 1.0);
    1.0 - inverse * inverse * inverse * inverse
}

pub fn toggle<'a, Message: Clone + 'a>(
    palette: Palette,
    on: bool,
    on_toggle: impl Fn(bool) -> Message + 'a,
) -> Toggle<'a, Message> {
    Toggle {
        palette,
        on,
        on_toggle: Box::new(on_toggle),
    }
}

/// Draws the switch at slide progress `k` in 0..=1 and knob stretch `stretch` in 0..=1.
pub(crate) fn draw_at(
    renderer: &mut Renderer,
    bounds: Rectangle,
    palette: Palette,
    k: f32,
    stretch: f32,
) {
    let k = k.clamp(0.0, 1.0);
    let stretch = stretch.clamp(0.0, 1.0);
    let moving = (k > 0.0 && k < 1.0) || (stretch > 0.0 && stretch < 1.0);

    let track_color = mix(palette.selected, palette.accent, k);
    let border = if k < 1.0 {
        Border {
            color: Color {
                a: palette.border.a * (1.0 - k),
                ..palette.border
            },
            width: TRACK_BORDER,
            radius: TRACK_RADIUS.into(),
        }
    } else {
        Border {
            radius: TRACK_RADIUS.into(),
            ..Border::default()
        }
    };

    renderer.fill_quad(
        Quad {
            bounds,
            border,
            snap: !moving,
            ..Quad::default()
        },
        track_color,
    );

    // The knob keeps its outer 2 px inset at both ends, so stretching grows toward the middle.
    let knob_width = KNOB_DIAMETER + (KNOB_STRETCHED - KNOB_DIAMETER) * stretch;
    let travel = (bounds.width - 2.0 * KNOB_INSET - knob_width).max(0.0);
    let knob_x = bounds.x + KNOB_INSET + travel * k;
    let knob_y = bounds.y + (bounds.height - KNOB_DIAMETER) / 2.0;
    let knob = Rectangle::new(
        Point::new(knob_x, knob_y),
        Size::new(knob_width, KNOB_DIAMETER),
    );

    renderer.fill_quad(
        Quad {
            bounds: knob,
            border: Border {
                radius: (KNOB_DIAMETER / 2.0).into(),
                ..Border::default()
            },
            shadow: crate::ui::shadow(0.25, 1.0, 2.0),
            snap: !moving,
        },
        Color::WHITE,
    );
}

impl<Message: Clone> Widget<Message, Theme, Renderer> for Toggle<'_, Message> {
    fn tag(&self) -> tree::Tag {
        tree::Tag::of::<State>()
    }

    fn state(&self) -> tree::State {
        tree::State::new(State::new(self.on))
    }

    fn diff(&self, tree: &mut Tree) {
        let state = tree.state.downcast_mut::<State>();
        if state.on != self.on {
            state.set_on(self.on, Instant::now(), crate::smooth::motion_enabled());
        }
    }

    fn size(&self) -> Size<Length> {
        Size::new(Length::Fixed(WIDTH), Length::Fixed(HEIGHT))
    }

    fn layout(
        &mut self,
        _tree: &mut Tree,
        _renderer: &Renderer,
        limits: &layout::Limits,
    ) -> layout::Node {
        layout::Node::new(limits.resolve(
            Length::Fixed(WIDTH),
            Length::Fixed(HEIGHT),
            Size::new(WIDTH, HEIGHT),
        ))
    }

    fn operate(
        &mut self,
        tree: &mut Tree,
        layout: Layout<'_>,
        _renderer: &Renderer,
        operation: &mut dyn iced::advanced::widget::Operation,
    ) {
        operation.focusable(None, layout.bounds(), tree.state.downcast_mut::<State>());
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
        let motion = crate::smooth::motion_enabled();
        let over = cursor.is_over(layout.bounds().expand(2.0));
        if matches!(event, Event::Mouse(mouse::Event::ButtonPressed(_))) && state.focused {
            state.unfocus();
            shell.request_redraw();
        }

        match event {
            Event::Keyboard(keyboard::Event::KeyPressed {
                key: keyboard::Key::Named(key::Named::Space | key::Named::Enter), repeat, ..
            }) if state.focused && !shell.is_event_captured() => {
                if !repeat {
                    shell.publish((self.on_toggle)(!self.on));
                }
                shell.capture_event();
            }
            Event::Window(window::Event::Unfocused) => {
                if state.down {
                    state.down = false;
                    if state.pressed {
                        state.set_pressed(false, Instant::now(), motion);
                        shell.request_redraw();
                    }
                }
            }
            Event::Window(window::Event::RedrawRequested(frame)) => {
                let sliding = state.sliding(*frame);
                let stretching = state.stretching(*frame);
                if sliding || stretching {
                    shell.request_redraw_at(crate::vsync::next_redraw(*frame));
                }
                if !sliding {
                    state.slide_from = state.slide_target();
                    state.slide_start = None;
                }
                if !stretching {
                    state.stretch_from = state.stretch_target();
                    state.stretch_start = None;
                }
            }
            Event::Mouse(mouse::Event::ButtonPressed(mouse::Button::Left)) => {
                if over && !shell.is_event_captured() {
                    state.down = true;
                    state.set_pressed(true, Instant::now(), motion);
                    shell.capture_event();
                    shell.request_redraw();
                }
            }
            Event::Mouse(mouse::Event::CursorMoved { .. }) => {
                if state.down && over != state.pressed {
                    state.set_pressed(over, Instant::now(), motion);
                    shell.request_redraw();
                }
            }
            Event::Mouse(mouse::Event::ButtonReleased(mouse::Button::Left)) if state.down => {
                state.down = false;
                if state.pressed {
                    state.set_pressed(false, Instant::now(), motion);
                    shell.request_redraw();
                }
                if over {
                    shell.publish((self.on_toggle)(!self.on));
                    shell.capture_event();
                }
            }
            _ => {}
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
        let now = Instant::now();
        draw_at(
            renderer,
            layout.bounds(),
            self.palette,
            state.slide(now),
            state.stretch(now),
        );
        if state.focused {
            renderer.fill_quad(
                Quad {
                    bounds: layout.bounds().expand(4.0),
                    border: Border { color: self.palette.accent, width: 2.0, radius: (HEIGHT / 2.0 + 4.0).into() },
                    ..Quad::default()
                },
                Color::TRANSPARENT,
            );
        }
    }

    fn mouse_interaction(
        &self,
        _tree: &Tree,
        layout: Layout<'_>,
        cursor: Cursor,
        _viewport: &Rectangle,
        _renderer: &Renderer,
    ) -> mouse::Interaction {
        if cursor.is_over(layout.bounds().expand(2.0)) {
            mouse::Interaction::Pointer
        } else {
            mouse::Interaction::None
        }
    }
}

impl<'a, Message: Clone + 'a> From<Toggle<'a, Message>> for Element<'a, Message> {
    fn from(value: Toggle<'a, Message>) -> Self {
        Element::new(value)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    use crate::test_renderer as renderer;

    #[test]
    fn ease_out_quart_hits_endpoints_and_advances_early() {
        assert_eq!(ease_out_quart(0.0), 0.0);
        assert_eq!(ease_out_quart(1.0), 1.0);
        assert!((ease_out_quart(0.5) - 0.9375).abs() < 1e-6);
    }

    #[test]
    fn slide_and_stretch_ease_and_reverse_smoothly() {
        let start = Instant::now();
        let mut state = State::new(false);
        assert_eq!(state.slide(start), 0.0);
        assert_eq!(state.stretch(start), 0.0);

        state.set_on(true, start, true);
        let mid_time = start + SLIDE_DURATION / 2;
        let mid = state.slide(mid_time);
        assert!((mid - 0.9375).abs() < 1e-4);
        assert!(state.sliding(mid_time));
        assert_eq!(state.slide(start + SLIDE_DURATION), 1.0);
        assert!(!state.sliding(start + SLIDE_DURATION));

        // Flipping back before the slide ends starts from the current position.
        state.set_on(false, mid_time, true);
        assert!((state.slide(mid_time) - mid).abs() < 1e-4);
        assert_eq!(state.slide(mid_time + SLIDE_DURATION), 0.0);

        state.set_pressed(true, start, true);
        let stretch_mid = start + STRETCH_DURATION / 2;
        assert!(state.stretching(stretch_mid));
        assert!((state.stretch(stretch_mid) - 0.9375).abs() < 1e-4);
        assert_eq!(state.stretch(start + STRETCH_DURATION), 1.0);
        assert!(!state.stretching(start + STRETCH_DURATION));

        state.set_pressed(false, start + STRETCH_DURATION, true);
        assert_eq!(state.stretch(start + STRETCH_DURATION * 2), 0.0);
    }

    #[test]
    fn reduced_motion_jumps_slide_and_stretch_to_end() {
        let now = Instant::now();
        let mut state = State::new(false);

        state.set_on(true, now, false);
        assert_eq!(state.slide(now), 1.0);
        assert!(!state.sliding(now));

        state.set_pressed(true, now, false);
        assert_eq!(state.stretch(now), 1.0);
        assert!(!state.stretching(now));
    }

    #[test]
    fn release_inside_toggles_and_dragging_outside_cancels() {
        let renderer = renderer();
        let viewport = Rectangle::with_size(Size::new(100.0, 100.0));
        let limits = layout::Limits::new(Size::ZERO, viewport.size());

        let mut element: Element<'_, bool> =
            toggle(Palette::DARK.solid(), false, |next| next).into();
        let mut tree = Tree::new(element.as_widget());
        let node = element
            .as_widget_mut()
            .layout(&mut tree, &renderer, &limits);
        assert_eq!(node.size(), Size::new(36.0, 20.0));

        let send =
            |element: &mut Element<'_, bool>, tree: &mut Tree, event: &Event, cursor: Cursor| {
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

        let inside = Cursor::Available(Point::new(18.0, 10.0));
        let outside = Cursor::Available(Point::new(80.0, 80.0));
        let down = Event::Mouse(mouse::Event::ButtonPressed(mouse::Button::Left));
        let moved_out = Event::Mouse(mouse::Event::CursorMoved {
            position: Point::new(80.0, 80.0),
        });
        let up = Event::Mouse(mouse::Event::ButtonReleased(mouse::Button::Left));

        // Pressing does not publish yet; releasing inside publishes `!on`.
        let (messages, captured) = send(&mut element, &mut tree, &down, inside);
        assert!(messages.is_empty());
        assert!(captured);
        assert!(tree.state.downcast_ref::<State>().pressed);

        let (messages, captured) = send(&mut element, &mut tree, &up, inside);
        assert_eq!(messages, [true]);
        assert!(captured);
        assert!(!tree.state.downcast_ref::<State>().pressed);

        // Dragging outside and releasing cancels without publishing.
        let (messages, captured) = send(&mut element, &mut tree, &down, inside);
        assert!(messages.is_empty());
        assert!(captured);
        let _ = send(&mut element, &mut tree, &moved_out, outside);
        assert!(!tree.state.downcast_ref::<State>().pressed);
        let (messages, _) = send(&mut element, &mut tree, &up, outside);
        assert!(messages.is_empty());
        assert!(!tree.state.downcast_ref::<State>().down);

        // Losing the window drops the press, so a later release does nothing.
        let _ = send(&mut element, &mut tree, &down, inside);
        let _ = send(&mut element, &mut tree, &Event::Window(window::Event::Unfocused), inside);
        assert!(!tree.state.downcast_ref::<State>().pressed);
        let (messages, _) = send(&mut element, &mut tree, &up, inside);
        assert!(messages.is_empty());
    }

    #[test]
    #[ignore = "writes PNG files into target/widget-preview"]
    fn render_toggle_previews() {
        use iced::advanced::renderer::Headless as _;

        let out =
            std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target/widget-preview");
        std::fs::create_dir_all(&out).unwrap();

        let scale = 3.0_f32;
        let canvas = Size::new(60.0, 44.0);
        let physical = Size::new(
            (canvas.width * scale) as u32,
            (canvas.height * scale) as u32,
        );
        let bounds = Rectangle::new(Point::new(12.0, 12.0), Size::new(WIDTH, HEIGHT));

        let variants = [
            ("dark", Palette::DARK.solid()),
            ("light", Palette::LIGHT.solid()),
        ];
        let states = [
            ("off", 0.0_f32, 0.0_f32),
            ("mid", 0.5_f32, 0.0_f32),
            ("on", 1.0_f32, 0.0_f32),
            ("pressed", 0.0_f32, 1.0_f32),
            ("pressed-on", 1.0_f32, 1.0_f32),
        ];

        for (theme_name, palette) in variants {
            for (state_name, k, stretch) in states {
                let mut renderer = renderer();
                draw_at(&mut renderer, bounds, palette, k, stretch);
                let pixels = renderer.screenshot(physical, scale, palette.surface);
                let path = out.join(format!("toggle-{theme_name}-{state_name}.png"));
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
