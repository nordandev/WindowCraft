// Made by Nordan
//! The Applications page.

use super::*;
use iced::advanced::widget::{Operation, Tree, Widget, tree};
use iced::advanced::{Clipboard, Layout, Shell, layout, renderer};
use iced::{Element, Event, Point, Rectangle, Renderer, Size, Theme};
use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;
use windowcraft_config::Catalog;

pub(super) fn applications(app: &App, p: Palette) -> El<'_> {
    // Keep the list in its own slot while searching. Clearing the query can
    // reuse the shaped text instead of laying out the entire catalog again.
    let hidden = !app.query.trim().is_empty();
    let list = Element::new(ApplicationList { app, palette: p, hidden });
    scroll_area(p, Column::new().push(list).extend(hidden.then(|| search_results(app, p))))
}

// Keep the scrollable outside the cache. Its offset, keyboard focus and
// pointer events must still work while the sidebar or inspector animates.
struct ApplicationList<'a> {
    app: &'a App,
    palette: Palette,
    hidden: bool,
}

struct Rows {
    catalog: Arc<Catalog>,
    language: Language,
    palette: Palette,
    manager: PackageManager,
    categories: BTreeSet<String>,
    selected: BTreeSet<String>,
    installed: BTreeMap<String, String>,
    upgrades: BTreeMap<String, String>,
    content: El<'static>,
    hidden: bool,
    limits: Option<layout::Limits>,
    node: layout::Node,
}

impl Rows {
    fn new(app: &App, palette: Palette) -> Self {
        Self {
            catalog: Arc::clone(&app.catalog),
            language: app.language,
            palette,
            manager: app.manager,
            categories: app.categories.clone(),
            selected: app.selected_apps.clone(),
            installed: app.installed.clone(),
            upgrades: app.upgrades.clone(),
            content: sections(app, palette),
            hidden: false,
            limits: None,
            node: layout::Node::new(Size::ZERO),
        }
    }

    fn matches(&self, app: &App, palette: Palette) -> bool {
        Arc::ptr_eq(&self.catalog, &app.catalog)
            && self.language == app.language
            && self.palette == palette
            && self.manager == app.manager
            && self.categories == app.categories
            && self.selected == app.selected_apps
            && self.installed == app.installed
            && self.upgrades == app.upgrades
    }
}

impl Widget<Message, Theme, Renderer> for ApplicationList<'_> {
    fn tag(&self) -> tree::Tag {
        tree::Tag::of::<Rows>()
    }

    fn state(&self) -> tree::State {
        tree::State::new(Rows::new(self.app, self.palette))
    }

    fn size(&self) -> Size<Length> {
        Size::new(Length::Fill, Length::Shrink)
    }

    fn diff(&self, tree: &mut Tree) {
        let rows = tree.state.downcast_mut::<Rows>();
        if self.hidden {
            if !rows.hidden && let Some(child) = tree.children.first_mut() {
                crate::press::reset_interaction(child);
            }
        } else if !rows.matches(self.app, self.palette) {
            *rows = Rows::new(self.app, self.palette);
        }
        rows.hidden = self.hidden;
    }

    fn layout(&mut self, tree: &mut Tree, renderer: &Renderer, limits: &layout::Limits) -> layout::Node {
        if self.hidden {
            return layout::Node::new(Size::ZERO);
        }
        let rows = tree.state.downcast_mut::<Rows>();
        if rows.limits.is_none() {
            // Reconcile changed rows with the existing checkbox and focus states.
            if let Some(child) = tree.children.first_mut() {
                child.diff(rows.content.as_widget());
            } else {
                tree.children.push(Tree::new(rows.content.as_widget()));
            }
        }
        if rows.limits.as_ref() != Some(limits) {
            rows.node = rows.content.as_widget_mut().layout(&mut tree.children[0], renderer, limits);
            rows.limits = Some(*limits);
        }
        layout::Node::new(rows.node.size())
    }

    fn operate(&mut self, tree: &mut Tree, layout: Layout<'_>, renderer: &Renderer, operation: &mut dyn Operation) {
        if self.hidden {
            return;
        }
        let rows = tree.state.downcast_mut::<Rows>();
        let inner = Layout::with_offset(layout.position() - Point::ORIGIN, &rows.node);
        rows.content.as_widget_mut().operate(&mut tree.children[0], inner, renderer, operation);
    }

    fn update(
        &mut self, tree: &mut Tree, event: &Event, layout: Layout<'_>, cursor: mouse::Cursor,
        renderer: &Renderer, clipboard: &mut dyn Clipboard, shell: &mut Shell<'_, Message>, viewport: &Rectangle,
    ) {
        if self.hidden {
            return;
        }
        let rows = tree.state.downcast_mut::<Rows>();
        let inner = Layout::with_offset(layout.position() - Point::ORIGIN, &rows.node);
        let already_invalid = shell.is_layout_invalid();
        rows.content.as_widget_mut().update(&mut tree.children[0], event, inner, cursor, renderer, clipboard, shell, viewport);
        if !already_invalid && shell.is_layout_invalid() {
            rows.limits = None;
        }
    }

    fn draw(
        &self, tree: &Tree, renderer: &mut Renderer, theme: &Theme, style: &renderer::Style,
        layout: Layout<'_>, cursor: mouse::Cursor, viewport: &Rectangle,
    ) {
        if self.hidden {
            return;
        }
        let rows = tree.state.downcast_ref::<Rows>();
        let inner = Layout::with_offset(layout.position() - Point::ORIGIN, &rows.node);
        rows.content.as_widget().draw(&tree.children[0], renderer, theme, style, inner, cursor, viewport);
    }

    fn mouse_interaction(
        &self, tree: &Tree, layout: Layout<'_>, cursor: mouse::Cursor, viewport: &Rectangle, renderer: &Renderer,
    ) -> mouse::Interaction {
        if self.hidden {
            return mouse::Interaction::None;
        }
        let rows = tree.state.downcast_ref::<Rows>();
        let inner = Layout::with_offset(layout.position() - Point::ORIGIN, &rows.node);
        rows.content.as_widget().mouse_interaction(&tree.children[0], inner, cursor, viewport, renderer)
    }

    // The list contains only text, icons, checkboxes and presses, no overlays.
}

fn sections(app: &App, p: Palette) -> El<'static> {
    let mut sections = Column::new().spacing(16);
    for category in app.catalog.app_categories() {
        if !app.categories.is_empty() && !app.categories.contains(category) {
            continue;
        }
        let mut rows: Vec<El<'_>> = Vec::new();
        for item in app.catalog.apps.iter().filter(|item| item.category == category) {
            let selected = app.selected_apps.contains(&item.id);
            let package = app.manager.package_id(item);
            // A selection made before a source change or imported from a
            // profile stays visible until the user clears it.
            if package.is_none() && !selected {
                continue;
            }
            let mut trailing = Row::new().spacing(8).align_y(Alignment::Center);
            if let Some(installed) = app.installed.get(&item.id) {
                let latest = item.winget.as_ref().and_then(|id| app.upgrades.get(id));
                let version = match latest {
                    Some(latest) => format!("{installed} -> {latest}"),
                    None => installed.clone(),
                };
                trailing = trailing.push(dot(if latest.is_some() { p.amber } else { p.green }));
                trailing = trailing.push(mono(version, p.ink_secondary));
            }
            if item.foss {
                trailing = trailing.push(badge(p, t(app.language, Msg::FossBadge), p.ink_tertiary));
            }
            trailing = trailing.push(icon_button(p, Icon::Eye, Message::Inspect(Inspected::App(item.id.clone()))));
            rows.push(list_row(
                p,
                Some(check(p, selected, Message::Apps(AppsMessage::Toggled(item.id.clone())))),
                item.name.clone(),
                package.unwrap_or(t(app.language, Msg::NotAvailableFromSource)).to_owned(),
                trailing.into(),
                Some(Message::Apps(AppsMessage::Toggled(item.id.clone()))),
            ));
        }
        if !rows.is_empty() {
            sections = sections.push(group_titled(p, category.to_owned(), rows));
        }
    }
    sections.into()
}
