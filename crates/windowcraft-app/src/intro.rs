// Made by Nordan
//! The intro that plays once when the window opens.
//!
//! An accent bar slides in, hops over and lands, grows into the app tile, a
//! small window glyph drops onto it and opens the iguana, and the name slides
//! out from behind the tile. Then the intro fades into the base color and the
//! app shows. A click or a key skips it.
//!
//! Like `reveal`, the widget keeps its own clock and asks for redraws only.
//! Everything is drawn from quads and three SVG handles; the tile and the name
//! are fixed assets, so a frame never decodes the picture again. Only the
//! small bar and the glyph get a fresh SVG while they turn, see `turned`.

use crate::theme::Palette;
use iced::advanced::layout::{self, Layout};
use iced::advanced::renderer::{self, Quad};
use iced::advanced::svg::{Handle, Renderer as _, Svg};
use iced::advanced::widget::{Tree, Widget, tree};
use iced::advanced::{Clipboard, Renderer as _, Shell};
use iced::mouse::{self, Cursor};
use iced::{Border, Color, Element, Event, Length, Rectangle, Renderer, Shadow, Size, Theme, Vector, keyboard, window};
use std::sync::LazyLock;
use std::time::Instant;

/// Seconds from the first frame to the moment the app shows.
pub const LENGTH: f32 = 4.6;

/// The scene is laid out on this stage and scaled to the window.
const STAGE: Size = Size::new(1280.0, 720.0);
const TILE: f32 = 176.0;
const GAP: f32 = 34.0;
/// The name at 98 px; the asset is drawn at 100 px.
const WORD_SCALE: f32 = 0.98;
const WORD_ASSET: Size = Size::new(620.0, 78.6);
const NAVY: Color = Color::from_rgb8(0x15, 0x2A, 0x49);
const GLYPH: Color = Color::from_rgb8(0xED, 0xE6, 0xD3);

static TILE_SVG: LazyLock<Handle> = LazyLock::new(|| Handle::from_memory(include_bytes!("../assets/intro-tile.svg").as_slice()));
static WORD_SVG: LazyLock<Handle> = LazyLock::new(|| Handle::from_memory(include_bytes!("../assets/intro-wordmark.svg").as_slice()));
/// The window glyph, 40 by 30.
const GLYPH_SHAPE: &str = r##"<rect x="2" y="2" width="36" height="26" rx="4" fill="none" stroke="#fff" stroke-width="3"/><rect x="2" y="2" width="36" height="8" rx="4" fill="#fff"/>"##;

// ---------- easing ----------

fn clamp01(value: f32) -> f32 {
    value.clamp(0.0, 1.0)
}

fn lerp(a: f32, b: f32, k: f32) -> f32 {
    a + (b - a) * k
}

/// Share of the way from `a` to `b` that `t` has reached.
fn segment(t: f32, a: f32, b: f32) -> f32 {
    clamp01((t - a) / (b - a))
}

#[derive(Clone, Copy)]
enum Ease {
    InOut,
    Out,
    OutQuart,
    OutExpo,
    In,
    Back(f32),
    Spring,
}

impl Ease {
    fn apply(self, k: f32) -> f32 {
        match self {
            Self::InOut => {
                if k < 0.5 {
                    4.0 * k * k * k
                } else {
                    1.0 - (-2.0 * k + 2.0).powi(3) / 2.0
                }
            }
            Self::Out => 1.0 - (1.0 - k).powi(3),
            Self::OutQuart => 1.0 - (1.0 - k).powi(4),
            Self::OutExpo => {
                if k >= 1.0 {
                    1.0
                } else {
                    1.0 - 2f32.powf(-10.0 * k)
                }
            }
            Self::In => k * k * k,
            Self::Back(s) => 1.0 + (s + 1.0) * (k - 1.0).powi(3) + s * (k - 1.0).powi(2),
            // A damped spring that has settled by the end of the segment.
            Self::Spring => {
                if k >= 1.0 {
                    1.0
                } else {
                    let (zeta, omega) = (0.38_f32, 16.0_f32);
                    1.0 - (-zeta * omega * k).exp() * (omega * (1.0 - zeta * zeta).sqrt() * k).cos()
                }
            }
        }
    }
}

/// Keyframes `(time, value, easing into this key)`.
fn track(t: f32, keys: &[(f32, f32, Ease)]) -> f32 {
    let Some(first) = keys.first() else { return 0.0 };
    if t <= first.0 {
        return first.1;
    }
    for pair in keys.windows(2) {
        let (t0, v0, _) = pair[0];
        let (t1, v1, ease) = pair[1];
        if t <= t1 {
            return lerp(v0, v1, ease.apply(clamp01((t - t0) / (t1 - t0))));
        }
    }
    keys.last().map_or(0.0, |key| key.1)
}

fn mix(a: Color, b: Color, k: f32) -> Color {
    Color::from_rgb(lerp(a.r, b.r, k), lerp(a.g, b.g, k), lerp(a.b, b.b, k))
}

// ---------- the scene ----------

/// Everything one frame draws, in stage pixels.
#[derive(Debug, Clone, Copy, PartialEq)]
struct Frame {
    /// Centre, size, corner radius and turn of the bar that becomes the tile.
    piece: (f32, f32, f32, f32, f32, f32),
    /// 0 while accent, 1 once navy.
    navy: f32,
    /// Scale of the tile when the glyph lands.
    bump: f32,
    /// Share of the tile the iguana covers, from its centre.
    reveal: f32,
    /// Centre, turn in degrees, scale and opacity of the window glyph.
    glyph: (f32, f32, f32, f32, f32),
    /// Offset of the name from its resting place.
    word: f32,
    /// Opacity of the veil that hands over to the app.
    fade: f32,
}

/// Where the tile comes to rest: the tile and the name centred as a group.
fn tile_centre_x() -> f32 {
    let group = TILE + GAP + WORD_ASSET.width * WORD_SCALE;
    STAGE.width / 2.0 - group / 2.0 + TILE / 2.0
}

fn frame(t: f32) -> Frame {
    use Ease::*;
    let (lx, ly) = (tile_centre_x(), STAGE.height / 2.0);
    let cy = ly;

    let x = track(t, &[(0.0, STAGE.width + 60.0, InOut), (0.55, 860.0, OutExpo), (0.8, 850.0, InOut), (1.5, lx, InOut)]);
    let y = if t < 0.8 {
        cy + (segment(t, 0.5, 0.8) * std::f32::consts::PI).sin() * 4.0
    } else if t < 1.5 {
        let k = segment(t, 0.8, 1.5);
        cy - 230.0 * 4.0 * k * (1.0 - k) * (1.0 - 0.12 * k)
    } else {
        ly
    };
    let w = track(
        t,
        &[
            (0.0, 90.0, InOut),
            (0.55, 54.0, Out),
            (0.7, 46.0, Out),
            (0.8, 38.0, InOut),
            (1.5, 36.0, InOut),
            (1.56, 54.0, Out),
            (1.64, 40.0, Out),
            (2.1, TILE, Back(1.25)),
        ],
    );
    let h = track(
        t,
        &[
            (0.0, 12.0, InOut),
            (0.55, 14.0, Out),
            (0.7, 16.0, Out),
            (0.8, 30.0, InOut),
            (1.5, 36.0, InOut),
            (1.56, 22.0, Out),
            (1.64, 40.0, Out),
            (2.1, TILE, Back(1.25)),
        ],
    );
    let r = track(t, &[(0.0, 6.0, InOut), (0.8, 8.0, InOut), (1.64, 10.0, InOut), (2.1, 40.0, Out)]);
    let turn = track(t, &[(0.0, 0.0, InOut), (0.55, -4.0, Out), (0.8, 6.0, InOut), (1.5, -360.0, InOut)]);

    let g = InOut.apply(segment(t, 1.85, 2.45));
    let glyph = (
        track(t, &[(1.85, STAGE.width - 120.0, InOut), (2.45, lx, InOut)]),
        lerp(90.0, ly, g) - 220.0 * 4.0 * g * (1.0 - g),
        track(t, &[(1.85, 40.0, InOut), (2.45, -540.0, InOut)]),
        track(t, &[(1.85, 1.3, InOut), (2.3, 1.2, InOut), (2.45, 0.7, In), (2.52, 0.0, Out)]),
        if (1.85..=2.52).contains(&t) { 1.0 } else { 0.0 },
    );

    Frame {
        piece: (x, y, w, h, r, turn),
        navy: InOut.apply(segment(t, 1.7, 2.2)),
        bump: track(t, &[(2.45, 1.0, InOut), (2.53, 0.92, Out), (2.85, 1.0, Spring)]),
        reveal: track(t, &[(2.45, 0.0, InOut), (2.95, 1.0, OutQuart)]),
        glyph,
        word: track(t, &[(3.0, -(WORD_ASSET.width * WORD_SCALE + GAP + TILE / 2.0 + 20.0), InOut), (3.75, 0.0, Back(0.9))]),
        fade: track(t, &[(4.35, 0.0, InOut), (LENGTH, 1.0, Out)]),
    }
}

/// `shape`, `width` by `height`, turned `degrees` about its centre inside a
/// square that holds every turn. The side of that square comes back too.
///
/// The turn is part of the SVG because tiny-skia does not rotate an SVG it
/// draws: it only scales it by the cosine, so past 90 degrees nothing shows.
/// Whole degrees, so a spin reuses the shapes it already rasterised.
fn turned(shape: &str, width: f32, height: f32, degrees: f32) -> (Handle, f32) {
    let side = width.hypot(height).ceil();
    let (cx, cy) = (side / 2.0, side / 2.0);
    let (dx, dy) = (-width / 2.0, -height / 2.0);
    let degrees = degrees.round();
    let svg = format!(
        r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 {side} {side}"><g transform="translate({cx} {cy}) rotate({degrees}) translate({dx} {dy})">{shape}</g></svg>"##
    );
    (Handle::from_memory(svg.into_bytes()), side)
}

/// The bar as a rounded rectangle, at whole stage pixels.
fn bar_shape(width: f32, height: f32, radius: f32) -> (String, f32, f32) {
    let (w, h) = (width.round().max(1.0), height.round().max(1.0));
    let r = radius.round().min(w / 2.0).min(h / 2.0);
    (format!(r##"<rect width="{w}" height="{h}" rx="{r}" fill="#fff"/>"##), w, h)
}

// ---------- the widget ----------

pub struct Intro<Message> {
    palette: Palette,
    on_done: Message,
}

#[derive(Debug, Default)]
struct State {
    /// The first frame, so the time a window takes to open is not lost.
    start: Option<Instant>,
    done: bool,
}

impl State {
    fn elapsed(&self, now: Instant) -> f32 {
        self.start.map_or(0.0, |start| now.saturating_duration_since(start).as_secs_f32())
    }
}

/// The intro over the whole window. `on_done` arrives once, when it ends or is skipped.
pub fn intro<Message>(palette: Palette, on_done: Message) -> Intro<Message> {
    Intro { palette, on_done }
}

impl<Message: Clone> Widget<Message, Theme, Renderer> for Intro<Message> {
    fn tag(&self) -> tree::Tag {
        tree::Tag::of::<State>()
    }

    fn state(&self) -> tree::State {
        tree::State::new(State::default())
    }

    fn size(&self) -> Size<Length> {
        Size::new(Length::Fill, Length::Fill)
    }

    fn layout(&mut self, _tree: &mut Tree, _renderer: &Renderer, limits: &layout::Limits) -> layout::Node {
        layout::Node::new(limits.max())
    }

    fn update(
        &mut self,
        tree: &mut Tree,
        event: &Event,
        _layout: Layout<'_>,
        _cursor: Cursor,
        _renderer: &Renderer,
        _clipboard: &mut dyn Clipboard,
        shell: &mut Shell<'_, Message>,
        _viewport: &Rectangle,
    ) {
        let state = tree.state.downcast_mut::<State>();
        if state.done {
            return;
        }
        let finish = match event {
            Event::Window(window::Event::RedrawRequested(now)) => {
                let start = *state.start.get_or_insert(*now);
                let over = now.saturating_duration_since(start).as_secs_f32() >= LENGTH;
                if !over {
                    shell.request_redraw_at(crate::vsync::next_redraw(*now));
                }
                over
            }
            Event::Mouse(mouse::Event::ButtonPressed(_)) | Event::Keyboard(keyboard::Event::KeyPressed { .. }) => {
                shell.capture_event();
                true
            }
            // Nothing under the intro reacts while it plays.
            Event::Mouse(_) | Event::Touch(_) | Event::Keyboard(_) => {
                shell.capture_event();
                false
            }
            _ => false,
        };
        if finish {
            state.done = true;
            shell.publish(self.on_done.clone());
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
        paint(renderer, layout.bounds(), self.palette, state.elapsed(Instant::now()));
    }

    fn mouse_interaction(
        &self,
        _tree: &Tree,
        _layout: Layout<'_>,
        _cursor: Cursor,
        _viewport: &Rectangle,
        _renderer: &Renderer,
    ) -> mouse::Interaction {
        mouse::Interaction::Idle
    }
}

/// Draws the scene `t` seconds in.
fn paint(renderer: &mut Renderer, bounds: Rectangle, p: Palette, t: f32) {
    renderer.fill_quad(Quad { bounds, snap: true, ..Quad::default() }, p.base);

    let t = t.min(LENGTH);
    let f = frame(t);
    // The stage, scaled to fit and centred in the window.
    let k = (bounds.width / STAGE.width).min(bounds.height / STAGE.height);
    let origin = Vector::new(
        bounds.x + (bounds.width - STAGE.width * k) / 2.0,
        bounds.y + (bounds.height - STAGE.height * k) / 2.0,
    );
    let rect = |cx: f32, cy: f32, w: f32, h: f32| {
        Rectangle::new(
            iced::Point::new(origin.x + (cx - w / 2.0) * k, origin.y + (cy - h / 2.0) * k),
            Size::new(w * k, h * k),
        )
    };
    let (lx, ly) = (tile_centre_x(), STAGE.height / 2.0);

    // The name, cut off at the tile centre so it seems to come from behind it.
    if f.word > -(WORD_ASSET.width * WORD_SCALE + GAP + TILE / 2.0) {
        let (ww, wh) = (WORD_ASSET.width * WORD_SCALE, WORD_ASSET.height * WORD_SCALE);
        let left = lx + TILE / 2.0 + GAP + f.word;
        let clip = Rectangle { x: origin.x + lx * k, ..bounds };
        renderer.with_layer(clip, |renderer| {
            renderer.draw_svg(Svg::new(WORD_SVG.clone()).color(p.ink), rect(left + ww / 2.0, ly, ww, wh), clip);
        });
    }

    // The bar, then the tile it becomes.
    let (x, y, w, h, r, turn) = f.piece;
    let fill = mix(p.accent, NAVY, f.navy);
    if turn.abs() > 0.01 && turn.abs() < 359.99 {
        let (shape, w, h) = bar_shape(w, h, r);
        let (handle, side) = turned(&shape, w, h, turn);
        renderer.draw_svg(Svg::new(handle).color(fill), rect(x, y, side, side), bounds);
    } else {
        let (w, h, r) = (w * f.bump, h * f.bump, r * f.bump);
        let glow = segment(t, 1.6, 2.2);
        renderer.fill_quad(
            Quad {
                bounds: rect(x, y, w, h),
                border: Border { radius: (r * k).into(), ..Border::default() },
                shadow: Shadow {
                    color: Color { a: lerp(0.35, 0.12, segment(t, 1.6, 2.6)), ..p.accent },
                    offset: Vector::new(0.0, lerp(2.0, 18.0, glow) * k),
                    blur_radius: lerp(8.0, 48.0, glow) * k,
                },
                snap: false,
            },
            fill,
        );
        // The iguana opens from the centre like a window.
        if f.reveal > 0.0 {
            let tile = rect(x, y, w, h);
            let open = rect(x, y, w * f.reveal, h * f.reveal);
            renderer.with_layer(open, |renderer| {
                renderer.draw_svg(Svg::new(TILE_SVG.clone()), tile, open);
            });
        }
    }

    let (gx, gy, gturn, gscale, gopacity) = f.glyph;
    if gopacity > 0.0 && gscale > 0.01 {
        let (handle, side) = turned(GLYPH_SHAPE, 40.0, 30.0, gturn);
        renderer.draw_svg(Svg::new(handle).color(GLYPH), rect(gx, gy, side * gscale, side * gscale), bounds);
    }

    if f.fade > 0.0 {
        renderer.fill_quad(Quad { bounds, snap: true, ..Quad::default() }, Color { a: f.fade, ..p.base });
    }
}

impl<'a, Message: Clone + 'a> From<Intro<Message>> for Element<'a, Message> {
    fn from(value: Intro<Message>) -> Self {
        Element::new(value)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_easing_starts_at_zero_and_ends_at_one() {
        for ease in [Ease::InOut, Ease::Out, Ease::OutQuart, Ease::OutExpo, Ease::In, Ease::Back(1.25), Ease::Spring] {
            assert!(ease.apply(0.0).abs() < 1e-4, "starts at zero");
            assert!((ease.apply(1.0) - 1.0).abs() < 1e-4, "ends at one");
        }
    }

    #[test]
    fn the_bar_ends_as_a_still_tile_at_the_left_of_the_name() {
        let end = frame(4.4);
        let (x, y, w, h, r, turn) = end.piece;
        assert_eq!((w, h, r), (TILE, TILE, 40.0));
        assert!((turn + 360.0).abs() < 1e-3, "one full turn, so it rests upright");
        assert!((x - tile_centre_x()).abs() < 1e-3 && (y - STAGE.height / 2.0).abs() < 1e-3);
        assert_eq!((end.navy, end.reveal, end.word, end.bump), (1.0, 1.0, 0.0, 1.0));
        assert_eq!(end.glyph.4, 0.0, "the glyph is gone once it opened the tile");
    }

    #[test]
    fn the_scene_starts_empty_and_ends_in_the_base_color() {
        let start = frame(0.0);
        assert!(start.piece.0 > STAGE.width, "the bar waits outside the stage");
        assert_eq!(start.reveal, 0.0);
        assert_eq!(start.fade, 0.0);
        assert_eq!(frame(LENGTH).fade, 1.0);
    }

    #[test]
    fn the_group_of_tile_and_name_is_centred() {
        let left = tile_centre_x() - TILE / 2.0;
        let right = tile_centre_x() + TILE / 2.0 + GAP + WORD_ASSET.width * WORD_SCALE;
        assert!(((left + right) / 2.0 - STAGE.width / 2.0).abs() < 1e-3);
    }

    /// Draws every frame at 30 per second with tiny-skia, the way the window
    /// would, into target/intro-frames. Not part of the normal run:
    /// `cargo test -p windowcraft-app render_intro_frames -- --ignored`.
    #[test]
    #[ignore = "writes PNG files into target/intro-frames"]
    fn render_intro_frames() {
        use iced::advanced::renderer::Headless as _;
        use std::task::{Context, Poll, Waker};
        // A screenshot keeps the layers it drew, so each frame gets a fresh renderer.
        let fresh = || {
            let future = Renderer::new(iced::Font::DEFAULT, iced::Pixels(16.0), Some("tiny-skia"));
            let mut future = std::pin::pin!(future);
            let Poll::Ready(Some(renderer)) = future.as_mut().poll(&mut Context::from_waker(Waker::noop())) else {
                panic!("tiny-skia must be available without waiting");
            };
            renderer
        };
        let out = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target/intro-frames");
        std::fs::create_dir_all(&out).unwrap();
        let size = Size::new(1280.0, 720.0);
        let palette = Palette::DARK.solid();
        let frames = (LENGTH * 30.0).ceil() as u32 + 15;
        for index in 0..frames {
            let mut renderer = fresh();
            paint(&mut renderer, Rectangle::with_size(size), palette, index as f32 / 30.0);
            let pixels = renderer.screenshot(iced::Size::new(1280, 720), 1.0, palette.base);
            image::save_buffer(out.join(format!("{index:04}.png")), &pixels, 1280, 720, image::ColorType::Rgba8).unwrap();
        }
    }

    #[test]
    fn a_turned_shape_fits_its_square_at_every_angle() {
        let (_, side) = turned(GLYPH_SHAPE, 40.0, 30.0, 123.4);
        assert_eq!(side, 50.0, "the diagonal of 40 by 30");
        let (a, _) = turned(GLYPH_SHAPE, 40.0, 30.0, 10.2);
        let (b, _) = turned(GLYPH_SHAPE, 40.0, 30.0, 9.8);
        assert_eq!(a.id(), b.id(), "whole degrees, so a spin reuses its shapes");
    }

    #[test]
    fn the_assets_parse() {
        for data in [include_str!("../assets/intro-tile.svg"), include_str!("../assets/intro-wordmark.svg")] {
            assert!(data.starts_with("<svg") || data.starts_with("<!--"));
            assert!(data.trim_end().ends_with("</svg>"));
        }
    }
}
