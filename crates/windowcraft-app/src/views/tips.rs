// Made by Nordan
//! Tips for individual pages.

use super::*;
use iced::widget::{column, row};

pub(super) fn tip_text(lang: Language, area: Area) -> &'static str {
    t(
        lang,
        match area {
            Area::Applications => Msg::TipApplications,
            Area::Tweaks => Msg::TipTweaks,
            Area::System => Msg::TipSystem,
            Area::Updates => Msg::TipUpdates,
            Area::Iso => Msg::TipIso,
            Area::TimeMachine => Msg::TipTimeMachine,
            Area::Inspector => Msg::TipInspector,
            Area::Extensions => Msg::TipExtensions,
        },
    )
}

/// A card in the lower right corner of the page column. It moves up while the
/// dock is out and left while the drawer is open, so it covers neither.
pub(super) fn tip_card(app: &App, p: Palette, area: Area, drawer_width: f32) -> El<'_> {
    let lang = app.language;
    // "Next" opens the next page with a tip; on the last one the button only closes.
    let next_label = if app.next_tip(area).is_some() { Msg::TipNext } else { Msg::TipDone };
    let card = container(
        column![
            strong(Page::of_area(area).title_in(lang), p.ink),
            body(tip_text(lang, area), p.ink_secondary),
            row![
                space().width(Length::Fill),
                button(p, t(lang, Msg::TipNever), None, Tone::Secondary, Some(Message::TipNever)),
                button(p, t(lang, next_label), None, Tone::Primary, Some(Message::TipNext)),
            ]
            .spacing(8)
            .align_y(Alignment::Center),
        ]
        .spacing(6),
    )
    .max_width(TIP_WIDTH)
    .padding(14)
    .style(move |_| container::Style {
        background: Some(p.elevated.into()),
        border: Border { color: p.specular, width: 1.0, radius: GROUP_RADIUS.into() },
        shadow: floating_shadow(),
        ..container::Style::default()
    });
    let dock = app.timeline.channels[DOCK].value().clamp(0.0, 1.0) as f32;
    container(opaque(card))
        .width(Length::Fill)
        .height(Length::Fill)
        .align_x(Alignment::End)
        .align_y(Alignment::End)
        .padding(Padding {
            top: 16.0,
            right: drawer_width + 22.0,
            bottom: 22.0 + dock * 84.0,
            left: app.sidebar_width() + 16.0,
        })
        .into()
}
