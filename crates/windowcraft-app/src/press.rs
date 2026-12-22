// Made by Nordan
//! Interactive surface that responds on pointer down, not on click.
//!
//! The press starts on the frame the button goes down and eases in over a
//! few frames; on release it eases back out a little slower. Dragging past
//! the hit padding cancels, dragging back re-engages, and losing window focus
//! releases the press so it can never stick.
//!
//! Small controls such as buttons and chips shrink a little while pressed.
//! A row of a grouped list never shrinks: its tint covers the whole row and
//! takes the corners of the group edge it touches, and a press only deepens
//! the hover tint a little, so nothing flashes. The hover fades the same way.
//!
//! Tab and Shift+Tab move keyboard focus between surfaces that have an
//! action (the app sends the focus operations). Enter or Space activates the
//! focused one, and a ring in the accent color marks it. A mouse press
//! anywhere clears the ring, so it shows only while the keyboard is in use.

use iced::advanced::layout::{self, Layout};
use iced::advanced::overlay;
use iced::advanced::renderer::{self, Quad};
use iced::advanced::widget::operation::Focusable;
use iced::advanced::widget::{Operation, Tree, Widget, tree};
use iced::advanced::{Clipboard, Renderer as _, Shell};
use iced::border::Radius;
use iced::mouse::{self, Cursor};
use iced::keyboard::{self, key};
use iced::{Border, Color, Element, Event, Length, Rectangle, Renderer, Size, Theme, Transformation, Vector, window};
use std::cell::Cell;
use std::time::{Duration, Instant};
use windowcraft_physics::PressTracker;

/// How far a small control shrinks while pressed.
const PRESSED_SCALE: f32 = 0.97;
const HOVER_FADE: Duration = Duration::from_millis(110);
const PRESS_IN: Duration = Duration::from_millis(120);
const PRESS_OUT: Duration = Duration::from_millis(240);
/// Controls narrower than this shrink while pressed; wider ones are rows.
const SMALL_CONTROL: f32 = 180.0;
/// A pressed row is this many times its hover tint, never a different color.
const ROW_PRESS_DEPTH: f32 = 2.0;
const RING_WIDTH: f32 = 2.0;

thread_local! {
    /// Bounds and corner radii of the `corners` slot being drawn right now.
    static SLOT: Cell<Option<(Rectangle, Radius)>> = const { Cell::new(None) };
    /// Color of the keyboard focus ring, set from the palette on every view.
    static RING: Cell<Color> = const { Cell::new(Color::from_rgb(0.04, 0.52, 1.0)) };
}

/// Sets the focus ring color for the next draw. Called once per view.
pub fn set_ring_color(color: Color) {
    RING.with(|ring| ring.set(color));
}

pub struct Press<'a, Message> {
    content: Element<'a, Message>,
    on_press: Option<Message>,
    hover: Option<Color>,
    pressed: Option<Color>,
    radius: f32,
    answer: Option<bool>,
    inert: bool,
}

#[derive(Default)]
struct State {
    press: PressTracker,
    hovered: bool,
    /// Tint level when the hover last changed, and when that was.
    fade_from: f32,
    fade_start: Option<Instant>,
    /// Press level when the press last changed, and when that was.
    press_from: f32,
    press_start: Option<Instant>,
    focused: bool,
}

impl Focusable for State {
    fn is_focused(&self) -> bool {
        self.focused
    }

    fn focus(&mut self) {
        self.focused = true;
    }

    fn unfocus(&mut self) {
        self.focused = false;
    }
}

impl State {
    /// Hover tint from 0 to 1 at `now`.
    fn hover_level(&self, now: Instant) -> f32 {
        let target = if self.hovered { 1.0 } else { 0.0 };
        let Some(start) = self.fade_start else { return target };
        let t = now.saturating_duration_since(start).as_secs_f32() / HOVER_FADE.as_secs_f32();
        if t >= 1.0 {
            return target;
        }
        let eased = 1.0 - (1.0 - t) * (1.0 - t);
        self.fade_from + (target - self.fade_from) * eased
    }

    fn fading(&self, now: Instant) -> bool {
        self.fade_start.is_some_and(|start| now.saturating_duration_since(start) < HOVER_FADE)
    }

    fn set_hovered(&mut self, hovered: bool, now: Instant, motion: bool) {
        self.fade_from = self.hover_level(now);
        self.hovered = hovered;
        self.fade_start = motion.then_some(now);
    }

    /// Press from 0 to 1 at `now`: quick in, slower out, both eased out.
    fn press_level(&self, now: Instant) -> f32 {
        let target = if self.press.is_pressed() { 1.0 } else { 0.0 };
        let Some(start) = self.press_start else { return target };
        let length = if target > self.press_from { PRESS_IN } else { PRESS_OUT };
        let t = now.saturating_duration_since(start).as_secs_f32() / length.as_secs_f32();
        if t >= 1.0 {
            return target;
        }
        let eased = 1.0 - (1.0 - t).powi(3);
        self.press_from + (target - self.press_from) * eased
    }

    fn pressing(&self, now: Instant) -> bool {
        self.press_start.is_some_and(|start| now.saturating_duration_since(start) < PRESS_OUT)
    }

    /// Call after the press changed; `was` is the level drawn before it.
    fn press_changed(&mut self, was: f32, now: Instant, motion: bool) {
        self.press_from = was;
        self.press_start = motion.then_some(now);
    }
}

/// Radii for a fill drawn over `bounds`: the slot's own when the fill covers
/// the whole slot, otherwise `fallback` on every corner.
fn radius_for(bounds: Rectangle, fallback: f32) -> Radius {
    match SLOT.with(Cell::get) {
        Some((slot, radius))
            if (slot.x - bounds.x).abs() < 0.5
                && (slot.y - bounds.y).abs() < 0.5
                && (slot.width - bounds.width).abs() < 0.5
                && (slot.height - bounds.height).abs() < 0.5 =>
        {
            radius
        }
        _ => fallback.into(),
    }
}

/// True when `bounds` covers the `corners` slot being drawn, that is a row of a grouped list.
fn in_slot(bounds: Rectangle) -> bool {
    SLOT.with(Cell::get).is_some_and(|(slot, _)| {
        (slot.x - bounds.x).abs() < 0.5
            && (slot.y - bounds.y).abs() < 0.5
            && (slot.width - bounds.width).abs() < 0.5
            && (slot.height - bounds.height).abs() < 0.5
    })
}

fn mix(a: Color, b: Color, k: f32) -> Color {
    let k = k.clamp(0.0, 1.0);
    Color { r: a.r + (b.r - a.r) * k, g: a.g + (b.g - a.g) * k, b: a.b + (b.b - a.b) * k, a: a.a + (b.a - a.a) * k }
}

pub fn press<'a, Message>(content: impl Into<Element<'a, Message>>) -> Press<'a, Message> {
    Press { content: content.into(), on_press: None, hover: None, pressed: None, radius: 6.0, answer: None, inert: false }
}

impl<'a, Message> Press<'a, Message> {
    pub(crate) fn answer(mut self, answer: Option<bool>) -> Self {
        self.answer = answer;
        self
    }

    /// Keep the page's scroll and focus state while a modal owns input.
    pub(crate) fn inert(mut self, inert: bool) -> Self {
        self.inert = inert;
        self
    }

    pub fn on_press(mut self, message: Message) -> Self {
        self.on_press = Some(message);
        self
    }

    pub fn on_press_maybe(mut self, message: Option<Message>) -> Self {
        self.on_press = message;
        self
    }

    pub fn colors(mut self, hover: Color, pressed: Color) -> Self {
        self.hover = Some(hover);
        self.pressed = Some(pressed);
        self
    }

    pub fn radius(mut self, radius: f32) -> Self {
        self.radius = radius;
        self
    }
}

impl<Message: Clone> Widget<Message, Theme, Renderer> for Press<'_, Message> {
    fn tag(&self) -> tree::Tag {
        tree::Tag::of::<State>()
    }

    fn state(&self) -> tree::State {
        tree::State::new(State { focused: self.answer == Some(false), ..State::default() })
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

    fn layout(&mut self, tree: &mut Tree, renderer: &Renderer, limits: &layout::Limits) -> layout::Node {
        self.content.as_widget_mut().layout(&mut tree.children[0], renderer, limits)
    }

    fn operate(
        &mut self,
        tree: &mut Tree,
        layout: Layout<'_>,
        renderer: &Renderer,
        operation: &mut dyn Operation,
    ) {
        if self.inert {
            return;
        }
        if self.on_press.is_some() {
            let id = self.answer.map(answer_id);
            operation.focusable(id.as_ref(), layout.bounds(), tree.state.downcast_mut::<State>());
        }
        self.content.as_widget_mut().operate(&mut tree.children[0], layout, renderer, operation);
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
        if self.inert && !matches!(event, Event::Window(_)) {
            return;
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

        let bounds = layout.bounds();
        let state = tree.state.downcast_mut::<State>();
        let now = Instant::now();
        let was_pressed = state.press.is_pressed();
        let level_before = state.press_level(now);
        let motion = crate::smooth::motion_enabled();

        if let Event::Window(window::Event::Unfocused) = event {
            if state.press.is_down() {
                state.press.cancel();
                state.press_changed(level_before, now, motion);
                shell.request_redraw();
            }
            return;
        }

        if let Event::Window(window::Event::RedrawRequested(frame)) = event {
            let hover_moving = self.hover.is_some() && state.fading(*frame);
            let press_moving = state.pressing(*frame);
            if hover_moving || press_moving {
                shell.request_redraw_at(crate::vsync::next_redraw(*frame));
            }
            if !hover_moving {
                state.fade_start = None;
            }
            if !press_moving {
                state.press_start = None;
            }
        }

        let over = cursor.is_over(bounds);
        if over != state.hovered {
            state.set_hovered(over, Instant::now(), crate::smooth::motion_enabled());
            if self.hover.is_some() {
                shell.request_redraw();
            }
        }

        if self.on_press.is_none() && state.focused {
            state.focused = false;
        }

        match event {
            Event::Keyboard(keyboard::Event::KeyPressed { key: keyboard::Key::Named(named), repeat, .. })
                if state.focused && !shell.is_event_captured() && matches!(named, key::Named::Enter | key::Named::Space) =>
            {
                if let Some(message) = &self.on_press {
                    if !repeat {
                        shell.publish(message.clone());
                    }
                    shell.capture_event();
                }
            }
            Event::Mouse(mouse::Event::ButtonPressed(button)) if state.focused => {
                state.focused = false;
                shell.request_redraw();
                if *button == mouse::Button::Left && over && self.on_press.is_some() && !shell.is_event_captured() {
                    state.press.pointer_down();
                    shell.capture_event();
                }
            }
            Event::Mouse(mouse::Event::ButtonPressed(mouse::Button::Left)) => {
                if over && self.on_press.is_some() && !shell.is_event_captured() {
                    state.press.pointer_down();
                    shell.capture_event();
                    shell.request_redraw();
                }
            }
            Event::Mouse(mouse::Event::CursorMoved { position }) => {
                if state.press.is_down() {
                    let before = state.press.is_pressed();
                    state.press.pointer_move(
                        f64::from(position.x - bounds.x),
                        f64::from(position.y - bounds.y),
                        f64::from(bounds.width),
                        f64::from(bounds.height),
                    );
                    if before != state.press.is_pressed() {
                        shell.request_redraw();
                    }
                }
            }
            Event::Mouse(mouse::Event::ButtonReleased(mouse::Button::Left)) if state.press.is_down() => {
                let activated = state.press.pointer_up();
                shell.request_redraw();
                if activated && let Some(message) = &self.on_press {
                    shell.publish(message.clone());
                    shell.capture_event();
                }
            }
            _ => {}
        }

        if state.press.is_pressed() != was_pressed {
            state.press_changed(level_before, now, motion);
            shell.request_redraw();
        }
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
        let bounds = layout.bounds();
        let now = Instant::now();
        let press = if self.on_press.is_some() { state.press_level(now) } else { 0.0 };
        let hover = if self.on_press.is_some() { state.hover_level(now) } else { 0.0 };
        let in_group = in_slot(bounds);
        // A row only deepens its own hover tint; a control blends toward its pressed color.
        let pressed = match (in_group, self.hover) {
            (true, Some(hover_color)) => Some(Color { a: (hover_color.a * ROW_PRESS_DEPTH).min(1.0), ..hover_color }),
            _ => self.pressed,
        };
        let fill = match (self.hover, pressed) {
            (Some(hover_color), Some(pressed_color)) => {
                let resting = Color { a: hover_color.a * hover, ..hover_color };
                let color = mix(resting, pressed_color, press);
                (color.a > 0.001).then_some(color)
            }
            (None, Some(pressed_color)) if press > 0.0 => Some(Color { a: pressed_color.a * press, ..pressed_color }),
            _ => None,
        };
        // A row of a grouped list takes the corners of the group edge it touches.
        let tint_bounds = bounds;
        let radius = radius_for(bounds, self.radius);

        let paint = |renderer: &mut Renderer| {
            if let Some(color) = fill {
                renderer.fill_quad(
                    Quad { bounds: tint_bounds, border: Border { radius, ..Border::default() }, snap: false, ..Quad::default() },
                    color,
                );
            }
            self.content.as_widget().draw(&tree.children[0], renderer, theme, style, layout, cursor, viewport);
        };

        let shrinks = !in_group && bounds.width < SMALL_CONTROL;
        if shrinks && press > 0.001 {
            let scale = 1.0 - (1.0 - PRESSED_SCALE) * press;
            let center = bounds.center();
            let transform = Transformation::translate(center.x, center.y)
                * Transformation::scale(scale)
                * Transformation::translate(-center.x, -center.y);
            renderer.with_transformation(transform, |renderer| paint(renderer));
        } else {
            paint(renderer);
        }

        // Drawn last and inside the bounds, so filled content cannot cover it
        // and a group that clips its rows keeps it.
        if state.focused {
            renderer.fill_quad(
                Quad { bounds, border: Border { color: RING.with(Cell::get), width: RING_WIDTH, radius }, ..Quad::default() },
                Color::TRANSPARENT,
            );
        }
    }

    fn mouse_interaction(
        &self,
        tree: &Tree,
        layout: Layout<'_>,
        cursor: Cursor,
        viewport: &Rectangle,
        renderer: &Renderer,
    ) -> mouse::Interaction {
        if self.inert {
            return mouse::Interaction::None;
        }
        let inner =
            self.content.as_widget().mouse_interaction(&tree.children[0], layout, cursor, viewport, renderer);
        if inner == mouse::Interaction::None && self.on_press.is_some() && cursor.is_over(layout.bounds()) {
            mouse::Interaction::Pointer
        } else {
            inner
        }
    }

    fn overlay<'b>(
        &'b mut self,
        tree: &'b mut Tree,
        layout: Layout<'b>,
        renderer: &Renderer,
        viewport: &Rectangle,
        translation: Vector,
    ) -> Option<overlay::Element<'b, Message, Theme, Renderer>> {
        if self.inert {
            return None;
        }
        self.content.as_widget_mut().overlay(&mut tree.children[0], layout, renderer, viewport, translation)
    }
}

pub(crate) fn answer_id(accept: bool) -> iced::widget::Id {
    iced::widget::Id::new(if accept { "confirm-accept" } else { "confirm-cancel" })
}

/// Move focus before the same redraw, even when animations are off.
pub(crate) fn cycle_answer<T: Send + 'static>() -> impl Operation<T> {
    use iced::advanced::widget::operation::{self, focusable};
    operation::then(focusable::is_focused(answer_id(false)), |cancel| focusable::focus(answer_id(cancel)))
}

impl<'a, Message: Clone + 'a> From<Press<'a, Message>> for Element<'a, Message> {
    fn from(value: Press<'a, Message>) -> Self {
        Element::new(value)
    }
}

/// Gives a row the corner radii of the group edge it touches.
pub struct Corners<'a, Message> {
    content: Element<'a, Message>,
    radius: Radius,
}

pub fn corners<'a, Message>(content: impl Into<Element<'a, Message>>, radius: Radius) -> Corners<'a, Message> {
    Corners { content: content.into(), radius }
}

impl<Message> Widget<Message, Theme, Renderer> for Corners<'_, Message> {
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

    fn layout(&mut self, tree: &mut Tree, renderer: &Renderer, limits: &layout::Limits) -> layout::Node {
        self.content.as_widget_mut().layout(&mut tree.children[0], renderer, limits)
    }

    fn operate(&mut self, tree: &mut Tree, layout: Layout<'_>, renderer: &Renderer, operation: &mut dyn Operation) {
        self.content.as_widget_mut().operate(&mut tree.children[0], layout, renderer, operation);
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
        self.content.as_widget_mut().update(&mut tree.children[0], event, layout, cursor, renderer, clipboard, shell, viewport);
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
        let outer = SLOT.with(|slot| slot.replace(Some((layout.bounds(), self.radius))));
        self.content.as_widget().draw(&tree.children[0], renderer, theme, style, layout, cursor, viewport);
        SLOT.with(|slot| slot.set(outer));
    }

    fn mouse_interaction(
        &self,
        tree: &Tree,
        layout: Layout<'_>,
        cursor: Cursor,
        viewport: &Rectangle,
        renderer: &Renderer,
    ) -> mouse::Interaction {
        self.content.as_widget().mouse_interaction(&tree.children[0], layout, cursor, viewport, renderer)
    }

    fn overlay<'b>(
        &'b mut self,
        tree: &'b mut Tree,
        layout: Layout<'b>,
        renderer: &Renderer,
        viewport: &Rectangle,
        translation: Vector,
    ) -> Option<overlay::Element<'b, Message, Theme, Renderer>> {
        self.content.as_widget_mut().overlay(&mut tree.children[0], layout, renderer, viewport, translation)
    }
}

impl<'a, Message: 'a> From<Corners<'a, Message>> for Element<'a, Message> {
    fn from(value: Corners<'a, Message>) -> Self {
        Element::new(value)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use iced::widget::space;

    #[test]
    fn builder_configures_handlers_colors_radius_and_delegates_size_to_content() {
        let configured = press(space().width(120).height(36))
            .on_press("activate")
            .colors(Color::WHITE, Color::BLACK)
            .radius(10.0);
        assert_eq!(configured.on_press, Some("activate"));
        assert_eq!(configured.hover, Some(Color::WHITE));
        assert_eq!(configured.pressed, Some(Color::BLACK));
        assert_eq!(configured.radius, 10.0);

        let disabled = press::<&str>(space().width(80).height(24)).on_press_maybe(None);
        assert_eq!(disabled.on_press, None);
        let element: Element<'_, &str> = configured.into();
        assert_eq!(element.as_widget().size(), Size::new(Length::Fixed(120.0), Length::Fixed(36.0)));
        assert_eq!(element.as_widget().size_hint(), Size::new(Length::Fixed(120.0), Length::Fixed(36.0)));
    }

    #[test]
    fn a_fill_takes_the_slot_corners_only_when_it_covers_the_slot() {
        let slot = Rectangle { x: 10.0, y: 20.0, width: 300.0, height: 42.0 };
        let top = Radius { top_left: 8.0, top_right: 8.0, bottom_right: 0.0, bottom_left: 0.0 };
        assert_eq!(radius_for(slot, 0.0), Radius::from(0.0), "no slot, so the fallback applies");
        SLOT.with(|cell| cell.set(Some((slot, top))));
        assert_eq!(radius_for(slot, 0.0), top);
        let button = Rectangle { x: 250.0, y: 28.0, width: 26.0, height: 26.0 };
        assert_eq!(radius_for(button, 6.0), Radius::from(6.0), "a control inside the row keeps its own radius");
        SLOT.with(|cell| cell.set(None));
    }

    #[test]
    fn hover_fades_in_and_out_and_reverses_from_where_it_is() {
        let start = Instant::now();
        let mut state = State::default();
        assert_eq!(state.hover_level(start), 0.0);
        state.set_hovered(true, start, true);
        let mid = state.hover_level(start + HOVER_FADE / 2);
        assert!(mid > 0.0 && mid < 1.0);
        assert!(state.fading(start + HOVER_FADE / 2));
        assert_eq!(state.hover_level(start + HOVER_FADE), 1.0);
        assert!(!state.fading(start + HOVER_FADE));

        state.set_hovered(false, start + HOVER_FADE / 2, true);
        let reversed = state.hover_level(start + HOVER_FADE / 2);
        assert!((reversed - mid).abs() < 1e-4, "leaving mid-fade starts from the current tint, not from full");
        assert_eq!(state.hover_level(start + HOVER_FADE * 2), 0.0);
    }

    #[test]
    fn the_press_eases_in_quickly_and_out_slower() {
        let start = Instant::now();
        let mut state = State::default();
        state.press.pointer_down();
        state.press_changed(0.0, start, true);
        let early = state.press_level(start + PRESS_IN / 3);
        assert!(early > 0.0 && early < 1.0, "the press goes in over a few frames");
        assert_eq!(state.press_level(start + PRESS_IN), 1.0);

        let release = start + PRESS_IN;
        assert!(state.press.pointer_up());
        state.press_changed(1.0, release, true);
        let half_out = state.press_level(release + PRESS_IN);
        assert!(half_out > 0.0, "it comes back out slower than it went in");
        assert_eq!(state.press_level(release + PRESS_OUT), 0.0);

        // Without motion the level follows the press at once.
        state.press.pointer_down();
        state.press_changed(0.0, release, false);
        assert_eq!(state.press_level(release), 1.0);
    }

    #[test]
    fn widget_tree_initializes_and_preserves_press_state_across_view_diffs() {
        let first: Element<'_, &'static str> = press(space().width(100).height(40)).on_press("hit").into();
        let mut tree = Tree::new(&first);
        assert_eq!(tree.children.len(), 1);
        {
            let state = tree.state.downcast_mut::<State>();
            assert!(!state.hovered);
            assert!(!state.press.is_down());
            assert!(!state.press.is_pressed());
            state.hovered = true;
            state.press.pointer_down();
            state.press.pointer_move(50.0, 20.0, 100.0, 40.0);
            assert!(state.press.is_pressed());
        }

        let rebuilt: Element<'_, &'static str> = press(space().width(100).height(40)).on_press("hit").into();
        tree.diff(&rebuilt);
        let state = tree.state.downcast_mut::<State>();
        assert!(state.hovered, "diffing a rebuilt view must not reset hover state");
        assert!(state.press.is_pressed(), "diffing after pointer_down must keep the active press");
        assert!(state.press.pointer_up());
        assert!(!state.press.is_down());
    }

    use crate::test_renderer as renderer;

    #[test]
    fn tab_moves_the_dialog_ring_before_the_next_frame() {
        use iced::advanced::widget::operation::Outcome;
        let renderer = renderer();
        let button = |answer| press(space().width(90).height(32)).answer(Some(answer)).on_press(answer);
        let mut row: Element<'_, bool> = iced::widget::row![button(false), button(true)].into();
        let mut tree = Tree::new(&row);
        let limits = layout::Limits::new(Size::ZERO, Size::new(220.0, 40.0));
        let node = row.as_widget_mut().layout(&mut tree, &renderer, &limits);
        let focus = |tree: &Tree| tree.children.iter().map(|t| t.state.downcast_ref::<State>().focused).collect::<Vec<_>>();
        assert_eq!(focus(&tree), [true, false]);
        for expected in [[false, true], [true, false]] {
            let mut query = cycle_answer::<()>();
            row.as_widget_mut().operate(&mut tree, Layout::new(&node), &renderer, &mut query);
            let Outcome::Chain(mut change) = query.finish() else { panic!("focus change must run in this pass") };
            row.as_widget_mut().operate(&mut tree, Layout::new(&node), &renderer, change.as_mut());
            assert_eq!(focus(&tree), expected);
        }
    }

    fn key_pressed(named: key::Named) -> Event {
        let key = keyboard::Key::Named(named);
        Event::Keyboard(keyboard::Event::KeyPressed {
            modified_key: key.clone(),
            key,
            physical_key: keyboard::key::Physical::Unidentified(keyboard::key::NativeCode::Unidentified),
            location: keyboard::Location::Standard,
            modifiers: keyboard::Modifiers::default(),
            text: None,
            repeat: false,
        })
    }

    struct FocusFirst(usize);

    impl Operation for FocusFirst {
        fn traverse(&mut self, operate: &mut dyn FnMut(&mut dyn Operation)) {
            operate(self);
        }

        fn focusable(
            &mut self,
            _id: Option<&iced::advanced::widget::Id>,
            _bounds: Rectangle,
            state: &mut dyn Focusable,
        ) {
            self.0 += 1;
            if self.0 == 1 {
                state.focus();
            }
        }
    }

    #[test]
    fn focused_press_activates_on_enter_and_space_and_mouse_press_clears_focus() {
        let renderer = renderer();
        let viewport = Rectangle::with_size(Size::new(200.0, 200.0));
        let limits = layout::Limits::new(Size::ZERO, viewport.size());

        let mut element: Element<'_, &'static str> = press(space().width(100).height(40)).on_press("hit").into();
        let mut tree = Tree::new(element.as_widget());
        let node = element.as_widget_mut().layout(&mut tree, &renderer, &limits);

        let mut focus = FocusFirst(0);
        element.as_widget_mut().operate(&mut tree, Layout::new(&node), &renderer, &mut focus);
        assert_eq!(focus.0, 1);
        assert!(tree.state.downcast_ref::<State>().is_focused());

        let send_event = |element: &mut Element<'_, &'static str>, tree: &mut Tree, event: &Event, cursor: Cursor| {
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

        let (messages, captured) = send_event(&mut element, &mut tree, &key_pressed(key::Named::Enter), Cursor::Unavailable);
        assert_eq!(messages, ["hit"]);
        assert!(captured);
        assert!(tree.state.downcast_ref::<State>().is_focused());

        let (messages, captured) = send_event(&mut element, &mut tree, &key_pressed(key::Named::Space), Cursor::Unavailable);
        assert_eq!(messages, ["hit"]);
        assert!(captured);
        assert!(tree.state.downcast_ref::<State>().is_focused());

        // Another key does not activate.
        let (messages, captured) = send_event(&mut element, &mut tree, &key_pressed(key::Named::Escape), Cursor::Unavailable);
        assert!(messages.is_empty());
        assert!(!captured);

        // Any mouse press clears focus so keyboard activation stops.
        let click = Event::Mouse(mouse::Event::ButtonPressed(mouse::Button::Left));
        let (messages, _) = send_event(&mut element, &mut tree, &click, Cursor::Available(iced::Point::new(150.0, 150.0)));
        assert!(messages.is_empty());
        assert!(!tree.state.downcast_ref::<State>().is_focused());

        let (messages, captured) = send_event(&mut element, &mut tree, &key_pressed(key::Named::Enter), Cursor::Unavailable);
        assert!(messages.is_empty());
        assert!(!captured);

        // A surface without on_press does not register as focusable.
        let mut disabled: Element<'_, &'static str> = press(space().width(100).height(40)).into();
        let mut disabled_tree = Tree::new(disabled.as_widget());
        let disabled_node = disabled.as_widget_mut().layout(&mut disabled_tree, &renderer, &limits);
        let mut disabled_focus = FocusFirst(0);
        disabled.as_widget_mut().operate(&mut disabled_tree, Layout::new(&disabled_node), &renderer, &mut disabled_focus);
        assert_eq!(disabled_focus.0, 0);
        assert!(!disabled_tree.state.downcast_ref::<State>().is_focused());
    }
}

