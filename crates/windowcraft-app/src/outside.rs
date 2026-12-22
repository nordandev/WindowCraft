// Made by Nordan
//! Transparent layers for window input and presses outside a floating card.

use iced::advanced::layout::{self, Layout};
use iced::advanced::renderer;
use iced::advanced::widget::{Tree, Widget};
use iced::advanced::{Clipboard, Shell};
use iced::mouse::{self, Cursor};
use iced::{Element, Event, Length, Rectangle, Renderer, Size, Theme, touch};

pub struct Outside<Message> {
    handler: Handler<Message>,
}

enum Handler<Message> {
    Press(Message),
    Window(fn(&Event) -> Option<Message>),
}

/// The bottom of the stack sees keys the focused control did not consume.
/// Deliver close requests in the same event pass, even if subscriptions are busy.
pub(crate) fn window_input() -> Outside<crate::app::Message> {
    use crate::app::Message;
    Outside {
        handler: Handler::Window(|event| match event {
            Event::Window(iced::window::Event::CloseRequested) => Some(Message::CloseRequested),
            Event::Keyboard(iced::keyboard::Event::KeyReleased { .. }) => None,
            Event::Keyboard(key) => Some(Message::Keyboard(key.clone())),
            _ => None,
        }),
    }
}

/// Fills its parent and publishes `on_press` for every button press over it.
pub fn outside<Message>(on_press: Message) -> Outside<Message> {
    Outside { handler: Handler::Press(on_press) }
}

impl<Message: Clone> Widget<Message, Theme, Renderer> for Outside<Message> {
    fn size(&self) -> Size<Length> {
        Size::new(Length::Fill, Length::Fill)
    }

    fn layout(&mut self, _tree: &mut Tree, _renderer: &Renderer, limits: &layout::Limits) -> layout::Node {
        layout::Node::new(limits.width(Length::Fill).height(Length::Fill).max())
    }

    fn update(
        &mut self,
        _tree: &mut Tree,
        event: &Event,
        layout: Layout<'_>,
        cursor: Cursor,
        _renderer: &Renderer,
        _clipboard: &mut dyn Clipboard,
        shell: &mut Shell<'_, Message>,
        _viewport: &Rectangle,
    ) {
        if shell.is_event_captured() {
            return;
        }
        match &self.handler {
            Handler::Window(map) => {
                if let Some(message) = map(event) {
                    shell.publish(message);
                }
            }
            Handler::Press(message) => {
                let pressed = matches!(
                    event,
                    Event::Mouse(mouse::Event::ButtonPressed(_)) | Event::Touch(touch::Event::FingerPressed { .. })
                );
                if pressed && cursor.is_over(layout.bounds()) {
                    shell.publish(message.clone());
                }
            }
        }
    }

    fn draw(
        &self,
        _tree: &Tree,
        _renderer: &mut Renderer,
        _theme: &Theme,
        _style: &renderer::Style,
        _layout: Layout<'_>,
        _cursor: Cursor,
        _viewport: &Rectangle,
    ) {
    }
}

impl<'a, Message: Clone + 'a> From<Outside<Message>> for Element<'a, Message> {
    fn from(widget: Outside<Message>) -> Self {
        Element::new(widget)
    }
}
