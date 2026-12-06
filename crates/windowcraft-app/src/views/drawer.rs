// Made by Nordan
//! The drawer on the right that shows what an item changes.

use super::*;
use iced::widget::{column, row};

pub(super) fn inspector(app: &App, p: Palette) -> El<'_> {
    let grip = mouse_area(
        container(container(space()).width(1).height(Length::Fill).style(move |_| container::background(p.hairline)))
            .width(DRAWER_GRIP)
            .height(Length::Fill),
    )
    .interaction(mouse::Interaction::ResizingHorizontally)
    .on_enter(Message::GripEnter)
    .on_exit(Message::GripExit)
    .on_press(Message::GripPressed);

    // The overlay scrollbar sits on the right edge of the scrolled content,
    // so the content keeps 12 px clear for it (see the padding below).
    let mut content = Column::new().spacing(14).width(INSPECTOR_WIDTH - DRAWER_GRIP - 30.0);
    match &app.inspected {
        Some(Inspected::Tweak(id)) => {
            if let Some(tweak) = app.find_tweak(id) {
                let (name, detail) = i18n::display_toggle(app.language, id).unwrap_or((tweak.name.as_str(), tweak.description.as_str()));
                content = content.push(strong(name.to_owned(), p.ink));
                content = content.push(caption(detail.to_owned(), p.ink_secondary));
                if let Some(notice) = tweak.notice.clone() {
                    content = content.push(banner(p, Icon::Alert, p.amber, notice, Vec::new(), None));
                }
                for row_data in &app.inspect_rows {
                    content = content.push(
                        container(
                            column![
                                mono(row_data.target.as_str(), p.ink).wrapping(iced::widget::text::Wrapping::Glyph),
                                compare(p, t(app.language, Msg::InspectorCurrent), row_data.current.as_str(), if row_data.matches { p.green } else { p.ink }),
                                compare(p, t(app.language, Msg::InspectorTarget), row_data.desired.as_str(), p.ink),
                                compare(p, t(app.language, Msg::InspectorUndo), row_data.undo.as_str(), p.ink_secondary),
                                mono(row_data.kind.as_str(), p.ink_tertiary),
                            ]
                            .spacing(3),
                        )
                        .padding(10)
                        .width(Length::Fill)
                        .style(move |_| container::Style {
                            background: Some(p.elevated.into()),
                            border: Border { color: p.border, width: 1.0, radius: GROUP_RADIUS.into() },
                            ..container::Style::default()
                        }),
                    );
                }
                let operations = describe_ops(&tweak.prepare).into_iter().chain(describe_ops(&tweak.apply));
                let mut native = Column::new().spacing(3);
                let mut any = false;
                for operation in operations {
                    any = true;
                    native = native.push(mono(operation, p.ink_secondary));
                }
                if any {
                    content = content.push(section(t(app.language, Msg::NativeOperations), p.ink_secondary)).push(native);
                }
                // Undo on something never applied would write catalog defaults
                // over whatever this machine really has.
                let state = app.detections.get(&tweak.id);
                let undoable = matches!(state, Some(Detection::Applied | Detection::Partial { .. }))
                    || (state == Some(&Detection::Unknown) && !tweak.undo.is_empty());
                if tweak.irreversible {
                    content = content.push(caption(t(app.language, Msg::CannotUndoAutomatically), p.amber));
                } else if undoable {
                    content = content.push(button(
                        p,
                        t(app.language, Msg::UndoThisTweak),
                        Some(Icon::Undo),
                        Tone::Secondary,
                        app.job.is_none().then(|| Message::Tweaks(TweaksMessage::Undo(tweak.id.clone()))),
                    ));
                }
            }
        }
        Some(Inspected::App(id)) => {
            if let Some(item) = app.catalog.app(id) {
                content = content.push(strong(item.name.as_str(), p.ink));
                content = content.push(caption(item.description.as_str(), p.ink_secondary));
                content = content.push(compare(p, "WinGet", item.winget.as_deref().unwrap_or(t(app.language, Msg::NotAvailableFromSource)), p.ink));
                content = content.push(compare(p, "Chocolatey", item.choco.as_deref().unwrap_or(t(app.language, Msg::NotAvailableFromSource)), p.ink));
                content = content.push(compare(p, t(app.language, Msg::InspectorLicense), if item.foss { t(app.language, Msg::OpenSource) } else { t(app.language, Msg::Proprietary) }, p.ink));
                content = content.push(mono(item.link.as_str(), p.ink_tertiary));
            }
        }
        Some(Inspected::Feature(id)) => {
            if let Some(feature) = app.catalog.feature(id) {
                content = content.push(strong(feature.name.as_str(), p.ink));
                content = content.push(caption(feature.description.as_str(), p.ink_secondary));
                for name in &feature.features {
                    content = content.push(mono(format!("DismEnableFeature {name}"), p.ink_secondary));
                }
                for entry in &feature.registry {
                    content = content.push(mono(format!("{}\\{} = {}", entry.path, entry.name, entry.value.as_deref().unwrap_or_default()), p.ink_secondary));
                }
                for operation in describe_ops(&feature.apply) {
                    content = content.push(mono(operation, p.ink_secondary));
                }
            }
        }
        Some(Inspected::Appx(id)) => {
            if let Some(package) = app.catalog.appx_package(id) {
                content = content.push(strong(package.name.as_str(), p.ink));
                content = content.push(caption(package.description.as_str(), p.ink_secondary));
                content = content.push(compare(p, t(app.language, Msg::InspectorPackage), package.package_id.as_str(), p.ink));
                content = content.push(compare(p, t(app.language, Msg::InspectorStoreId), package.store_id.as_deref().unwrap_or(t(app.language, Msg::InspectorNone)), p.ink));
                if let Some(warning) = &package.warning {
                    content = content.push(banner(p, Icon::Alert, p.amber, warning.clone(), Vec::new(), None));
                }
            }
        }
        None => {}
    }

    let header = row![section(t(app.language, Msg::XRayInspector), p.ink_secondary).width(Length::Fill), icon_button(p, Icon::Close, Message::CloseInspector)]
        .align_y(Alignment::Center);

    let drawer = row![
        grip,
        container(
            column![
                header,
                crate::smooth::smooth(
                    iced::widget::scrollable(container(content).padding(Padding { right: 12.0, ..Padding::ZERO }))
                        .height(Length::Fill)
                )
            ]
            .spacing(10),
        )
            .padding(Padding { top: 14.0, right: 14.0, bottom: 14.0, left: 2.0 })
            .width(INSPECTOR_WIDTH - DRAWER_GRIP)
    ]
    .width(INSPECTOR_WIDTH);
    // A scrollable gives the content its full width while the parent animates.
    // Without it the drawer would re-wrap its text on every frame.
    iced::widget::scrollable(drawer)
        .direction(iced::widget::scrollable::Direction::Horizontal(
            iced::widget::scrollable::Scrollbar::new().width(0).scroller_width(0),
        ))
        .height(Length::Fill)
        .into()
}

pub(super) fn compare<'a>(p: Palette, label: &'a str, value: &'a str, color: Color) -> El<'a> {
    // Wider than the 72 it was, for labels such as "Valeur actuelle" or
    // "Identyfikator ze sklepu" in the translations.
    row![caption(label, p.ink_tertiary).width(110), mono(value, color).wrapping(iced::widget::text::Wrapping::Glyph)].spacing(6).into()
}
