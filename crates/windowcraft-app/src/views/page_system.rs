// Made by Nordan
//! The System Config & Fixes and Windows Updates pages.

use super::*;
use iced::widget::{column, row};

pub(super) fn system(app: &App, p: Palette) -> El<'_> {
    let features = |kind: FeatureKind| app.catalog.features.iter().filter(move |feature| feature.kind == kind);

    let feature_rows: Vec<El<'_>> = features(FeatureKind::Feature)
        .filter(|feature| !feature.features.is_empty() || !feature.apply.is_empty() || !feature.registry.is_empty())
        .map(|feature| {
            let selected = app.selected_features.contains(&feature.id);
            let detail = if feature.features.is_empty() { feature.description.clone() } else { feature.features.join(", ") };
            list_row(
                p,
                Some(check(p, selected, Message::System(SystemMessage::FeatureChecked(feature.id.clone())))),
                feature.name.as_str(),
                detail,
                icon_button(p, Icon::Eye, Message::Inspect(Inspected::Feature(feature.id.clone()))),
                Some(Message::System(SystemMessage::FeatureChecked(feature.id.clone()))),
            )
        })
        .collect();

    let action_rows = |kind: FeatureKind| -> Vec<El<'_>> {
        features(kind)
            .map(|feature| {
                let mut trailing = Row::new().spacing(8).align_y(Alignment::Center);
                if !feature.options.is_empty() {
                    let options = choices(&feature.options);
                    let current = chosen(&options, Some(app.fix_modes.get("update").map_or("Standard", String::as_str)));
                    trailing = trailing.push(select(p, options, current, |choice: Choice| Message::System(SystemMessage::FixMode(choice.value))));
                }
                trailing = trailing.push(button(
                    p,
                    t(app.language, Msg::Run),
                    Some(Icon::Play),
                    Tone::Secondary,
                    app.job.is_none().then(|| Message::System(SystemMessage::RunFix(feature.id.clone()))),
                ));
                list_row(p, None, feature.name.as_str(), feature.description.as_str(), trailing.into(), None)
            })
            .collect()
    };

    let panel_rows: Vec<El<'_>> = features(FeatureKind::Panel)
        .map(|feature| {
            let target = feature.target.clone().unwrap_or_default();
            list_row(
                p,
                None,
                feature.name.as_str(),
                target.clone(),
                Icon::Chevron.view(14.0, p.ink_tertiary).into(),
                Some(Message::Launch(target)),
            )
        })
        .collect();

    let mut remote = action_rows(FeatureKind::Profile);
    remote.extend(action_rows(FeatureKind::Remote));

    scroll_area(
        p,
        column![
            group_titled(p, t(app.language, Msg::WindowsOptionalFeatures), feature_rows),
            group_titled(p, t(app.language, Msg::OneClickFixes), action_rows(FeatureKind::Fix)),
            group_titled(p, t(app.language, Msg::PowerShellProfileAndOpenSsh), remote),
            group_titled(p, t(app.language, Msg::ClassicWindowsPanels), panel_rows),
        ]
        .spacing(16),
    )
}

pub(super) fn updates(app: &App, p: Palette) -> El<'_> {
    let apply = t(app.language, Msg::Apply);
    let active = t(app.language, Msg::ActiveBadge);
    let slot = button_width(&[apply, active]);
    let rows: Vec<El<'_>> = app
        .catalog
        .updates
        .iter()
        .map(|mode| {
            let trailing: El<'_> = if app.update_mode == mode.id {
                fixed_button(p, active, Tone::Active, None, slot)
            } else {
                let tone = if mode.confirm { Tone::Destructive } else { Tone::Secondary };
                let action = app.job.is_none().then(|| Message::System(SystemMessage::UpdateMode(mode.id.clone())));
                fixed_button(p, apply, tone, action, slot)
            };
            press(
                container(
                    row![
                        column![strong(mode.name.as_str(), p.ink), caption(mode.description.as_str(), p.ink_secondary)]
                            .spacing(2)
                            .width(Length::Fill),
                        trailing
                    ]
                    .spacing(16)
                    .align_y(Alignment::Center),
                )
                .padding([12.0, ROW_INSET]),
            )
            .into()
        })
        .collect();
    scroll_area(p, group(p, rows))
}

#[cfg(test)]
mod tests {
    use super::*;
    use iced::advanced::layout;
    use iced::advanced::widget::Tree;

    fn renderer() -> iced::Renderer {
        use iced::advanced::renderer::Headless as _;
        use std::task::{Context, Poll, Waker};
        let future = iced::Renderer::new(iced::Font::DEFAULT, iced::Pixels(16.0), Some("tiny-skia"));
        let mut future = std::pin::pin!(future);
        match future.as_mut().poll(&mut Context::from_waker(Waker::noop())) {
            Poll::Ready(Some(renderer)) => renderer,
            _ => panic!("tiny-skia must be available without waiting"),
        }
    }

    fn control_size(mut element: El<'_>, renderer: &iced::Renderer) -> iced::Size {
        let mut tree = Tree::new(element.as_widget());
        let limits = layout::Limits::new(iced::Size::ZERO, iced::Size::INFINITE);
        element.as_widget_mut().layout(&mut tree, renderer, &limits).size()
    }

    #[test]
    fn updates_buttons_match_and_fit_both_labels_in_every_language() {
        let renderer = renderer();
        let p = Palette::DARK;
        for &lang in Language::ALL {
            let apply = t(lang, Msg::Apply);
            let active = t(lang, Msg::ActiveBadge);
            let slot = button_width(&[apply, active]);
            for (label, tone) in [(apply, Tone::Secondary), (apply, Tone::Destructive), (active, Tone::Active)] {
                let natural = control_size(button(p, label, None, tone, None), &renderer);
                assert!(slot >= natural.width, "{lang:?}: {label} needs {} px, got {slot}", natural.width);
                let fixed = control_size(fixed_button(p, label, tone, None, slot), &renderer);
                assert_eq!(fixed, iced::Size::new(slot, CONTROL_HEIGHT), "{lang:?}: {label}");
            }
        }
    }
}
