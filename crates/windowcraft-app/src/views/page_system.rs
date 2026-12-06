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

/// Width of the shared trailing column holding the Active badge or an Apply button.
pub(super) fn updates_slot_width(lang: Language) -> f32 {
    let apply = t(lang, Msg::Apply);
    let active = t(lang, Msg::ActiveBadge);
    (text_width(apply, 13.0, SANS_STRONG) + 28.0 + 2.0)
        .max(text_width(active, STATUS_BADGE_TEXT, MONO) + 2.0 * STATUS_BADGE_PADDING + 2.0)
        .ceil()
}

pub(super) fn updates(app: &App, p: Palette) -> El<'_> {
    // The badge and the Apply buttons share one centred column.
    let apply = t(app.language, Msg::Apply);
    let active = t(app.language, Msg::ActiveBadge);
    let slot = updates_slot_width(app.language);
    let rows: Vec<El<'_>> = app
        .catalog
        .updates
        .iter()
        .map(|mode| {
            let trailing: El<'_> = if app.update_mode == mode.id {
                status_badge(p, active, p.green)
            } else {
                let tone = if mode.confirm { Tone::Destructive } else { Tone::Secondary };
                button(p, apply, None, tone, app.job.is_none().then(|| Message::System(SystemMessage::UpdateMode(mode.id.clone()))))
            };
            let trailing = container(trailing).center_x(slot);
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

    fn natural_width(mut element: El<'_>, renderer: &iced::Renderer) -> f32 {
        let mut tree = Tree::new(element.as_widget());
        let limits = layout::Limits::new(iced::Size::ZERO, iced::Size::INFINITE);
        element.as_widget_mut().layout(&mut tree, renderer, &limits).size().width
    }

    #[test]
    fn updates_slot_fits_apply_button_and_active_badge_in_every_language() {
        let renderer = renderer();
        let p = Palette::DARK;
        let mut failures = Vec::new();
        for &lang in Language::ALL {
            let slot = updates_slot_width(lang);
            let apply = button(p, t(lang, Msg::Apply), None, Tone::Secondary, None);
            let active = status_badge(p, t(lang, Msg::ActiveBadge), p.green);
            let apply_width = natural_width(apply, &renderer);
            let active_width = natural_width(active, &renderer);
            if slot < apply_width {
                failures.push(format!("{lang:?}: slot {slot} px < Apply button {apply_width} px"));
            }
            if slot < active_width {
                failures.push(format!("{lang:?}: slot {slot} px < Active badge {active_width} px"));
            }
        }
        assert!(failures.is_empty(), "{}", failures.join("\n"));
    }
}
