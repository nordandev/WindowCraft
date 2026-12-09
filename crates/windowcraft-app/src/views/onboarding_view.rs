// Made by Nordan
//! Page tips and the first-start questions.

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

/// Side of the number key on a choice card.
pub(super) const KEY_SIZE: f32 = 26.0;

/// One large answer on a question screen, with the number key that picks it.
pub(super) fn choice<'a>(p: Palette, number: usize, title: &'a str, detail: String, selected: bool, on_press: Message) -> El<'a> {
    let (fill, edge, width) = if selected { (p.selected, p.accent, 2.0) } else { (p.surface, p.border, 1.0) };
    // A square key with the digit centered both ways.
    let key = container(
        iced::widget::text(number.to_string()).size(12).font(MONO).color(if selected { p.on_accent } else { p.ink_secondary }),
    )
    .width(KEY_SIZE)
    .height(KEY_SIZE)
    .center_x(KEY_SIZE)
    .center_y(KEY_SIZE)
    .style(move |_| container::Style {
        background: Some(if selected { p.accent_fill } else { p.elevated }.into()),
        border: Border { color: if selected { p.accent_fill } else { p.border }, width: 1.0, radius: CONTROL_RADIUS.into() },
        ..container::Style::default()
    });
    press(
        container(
            row![key, column![strong(title, p.ink), caption(detail, p.ink_secondary)].spacing(3).width(Length::Fill)]
                .spacing(14)
                .align_y(Alignment::Center),
        )
            .width(Length::Fill)
            .padding([14.0, 16.0])
            .style(move |_| container::Style {
                background: Some(fill.into()),
                border: Border { color: edge, width, radius: GROUP_RADIUS.into() },
                ..container::Style::default()
            }),
    )
    .colors(Color { a: 0.05, ..p.ink }, p.selected)
    .radius(GROUP_RADIUS)
    .on_press(on_press)
    .into()
}

/// The rows of the summary screen: where each part of the plan is, and what it holds.
pub(super) fn plan_rows(app: &App, answers: windowcraft_config::Answers) -> Vec<(String, String)> {
    let lang = app.language;
    let plan = answers.plan();
    let inspector = |tab: InspectorTab| format!("{} · {}", Page::Inspector.title_in(lang), tab.title_in(lang));
    let mut rows = vec![(
        Page::Tweaks.title_in(lang).to_owned(),
        format_1(t(lang, Msg::OnbPlanTweaks), &app.catalog.preset(plan.preset).len().to_string()),
    )];
    if plan.appx_defaults {
        rows.push((
            format!("{} · {}", Page::Tweaks.title_in(lang), TweakTab::Appx.title_in(lang)),
            format_1(t(lang, Msg::OnbPlanAppx), &app.catalog.presets.appx_default.len().to_string()),
        ));
    }
    if plan.interrupts {
        rows.push((inspector(InspectorTab::Interrupts), t(lang, Msg::OnbPlanInterrupts).to_owned()));
    }
    let clean = match plan.clean {
        CleanScope::TempOnly => Msg::OnbPlanCleanTemp,
        CleanScope::Caches => Msg::OnbPlanCleanCaches,
    };
    rows.push((inspector(InspectorTab::Cleaner), t(lang, clean).to_owned()));
    if plan.iso {
        rows.push((Page::Iso.title_in(lang).to_owned(), t(lang, Msg::OnbPlanIso).to_owned()));
    }
    rows.push((Page::TimeMachine.title_in(lang).to_owned(), t(lang, Msg::OnbPlanTimeMachine).to_owned()));
    rows
}

/// Height of everything on the question card except its body: the padding,
/// the gaps, the header row and the footer row.
pub(super) const WIZARD_CHROME: f32 = 22.0 * 2.0 + 16.0 * 2.0 + 34.0 * 2.0;

/// The first-start questions. Every screen has Skip, and every screen after
/// the first has Back. The body scrolls when the window is too low for it,
/// while the header and the footer stay in view.
pub(super) fn wizard_view(app: &App, p: Palette, wizard: Wizard) -> El<'_> {
    opaque(
        container(iced::widget::responsive(move |size| {
            let body = (size.height - WIZARD_CHROME).max(48.0);
            container(wizard_card(app, p, wizard, body)).center_x(Length::Fill).center_y(Length::Fill).into()
        }))
        .width(Length::Fill)
        .height(Length::Fill)
        .padding(16)
        .style(|_| container::background(Color { a: 0.5, ..Color::BLACK })),
    )
}

pub(super) fn wizard_card(app: &App, p: Palette, wizard: Wizard, body_height: f32) -> El<'_> {
    let lang = app.language;
    let answers = wizard.answers;
    let step_label = format_2(t(lang, Msg::OnbStep), &(wizard.step + 1).to_string(), &WIZARD_STEPS.to_string());
    let header = row![
        container(progress(p, (wizard.step + 1) as f32 / WIZARD_STEPS as f32)).width(Length::Fill),
        mono(step_label, p.ink_tertiary),
        button(p, t(lang, Msg::OnbSkip), None, Tone::Secondary, Some(Message::Onboarding(Onboard::Skip))),
    ]
    .spacing(12)
    .align_y(Alignment::Center);

    let preset_size = |depth: Depth| app.catalog.preset(depth.preset()).len().to_string();
    let mut content = Column::new().spacing(10);
    // Answers are numbered; keys 1 to 4 pick them, see `App::on_keyboard`.
    let mut number = 0;
    match wizard.step {
        0 => {
            content = content.push(heading(t(lang, Msg::OnbGoalQuestion), p.ink)).push(caption(t(lang, Msg::OnbIntro), p.ink_secondary));
            for (goal, title, detail) in [
                (Goal::CleanInstall, Msg::OnbGoalClean, Msg::OnbGoalCleanDetail),
                (Goal::Privacy, Msg::OnbGoalPrivacy, Msg::OnbGoalPrivacyDetail),
                (Goal::Gaming, Msg::OnbGoalGaming, Msg::OnbGoalGamingDetail),
                (Goal::Tidy, Msg::OnbGoalTidy, Msg::OnbGoalTidyDetail),
            ] {
                let selected = answers.goal == Some(goal);
                content = content.push(choice(p, { number += 1; number }, t(lang, title), t(lang, detail).to_owned(), selected, Message::Onboarding(Onboard::Goal(goal))));
            }
        }
        1 => {
            content = content.push(heading(t(lang, Msg::OnbFilesQuestion), p.ink)).push(caption(t(lang, Msg::OnbFilesHint), p.ink_secondary));
            for (keep, title, detail) in [(true, Msg::OnbFilesYes, Msg::OnbFilesYesDetail), (false, Msg::OnbFilesNo, Msg::OnbFilesNoDetail)] {
                let selected = answers.keep_files == Some(keep);
                content = content.push(choice(p, { number += 1; number }, t(lang, title), t(lang, detail).to_owned(), selected, Message::Onboarding(Onboard::KeepFiles(keep))));
            }
        }
        2 => {
            content = content.push(heading(t(lang, Msg::OnbIsoQuestion), p.ink));
            let yes = format_1(t(lang, Msg::OnbIsoYesDetail), Page::Iso.title_in(lang));
            for (build, title, detail) in [(true, Msg::OnbIsoYes, yes), (false, Msg::OnbIsoNo, t(lang, Msg::OnbIsoNoDetail).to_owned())] {
                let selected = answers.build_iso == Some(build);
                content = content.push(choice(p, { number += 1; number }, t(lang, title), detail, selected, Message::Onboarding(Onboard::BuildIso(build))));
            }
        }
        3 => {
            content = content.push(heading(t(lang, Msg::OnbDepthQuestion), p.ink));
            for (depth, title, detail) in [
                (Depth::Careful, Msg::OnbDepthCareful, Msg::OnbDepthCarefulDetail),
                (Depth::Standard, Msg::OnbDepthStandard, Msg::OnbDepthStandardDetail),
                (Depth::Everything, Msg::OnbDepthEverything, Msg::OnbDepthEverythingDetail),
            ] {
                let selected = answers.depth == Some(depth);
                let detail = format_1(t(lang, detail), &preset_size(depth));
                content = content.push(choice(p, { number += 1; number }, t(lang, title), detail, selected, Message::Onboarding(Onboard::Depth(depth))));
            }
        }
        _ => {
            let rows: Vec<El<'_>> = plan_rows(app, answers)
                .into_iter()
                .map(|(title, detail)| {
                    container(column![strong(title, p.ink), caption(detail, p.ink_secondary)].spacing(1))
                        .width(Length::Fill)
                        .padding([9.0, ROW_INSET])
                        .into()
                })
                .collect();
            content = content
                .push(heading(t(lang, Msg::OnbSummaryTitle), p.ink))
                .push(group(p, rows))
                .push(caption(t(lang, Msg::OnbSummaryNote), p.ink_secondary));
        }
    }

    let mut footer = Row::new().spacing(8).align_y(Alignment::Center);
    if wizard.step > 0 {
        footer = footer.push(button(p, t(lang, Msg::OnbBack), None, Tone::Secondary, Some(Message::Onboarding(Onboard::Back))));
    }
    footer = footer.push(space().width(Length::Fill));
    if wizard.step == SUMMARY_STEP {
        footer = footer.push(button(p, t(lang, Msg::OnbStart), Some(Icon::Play), Tone::Primary, Some(Message::Onboarding(Onboard::Start))));
    }

    let card = container(
        column![
            header,
            container(crate::smooth::smooth(
                scrollable(container(content).padding(Padding { right: 12.0, ..Padding::ZERO }))
                    .height(Length::Shrink)
                    .style(scroll_style(p)),
            ))
            .max_height(body_height),
            footer
        ]
        .spacing(16),
    )
    .max_width(560)
    .padding(22)
    .style(move |_| container::Style {
        background: Some(p.elevated.into()),
        border: Border { color: p.specular, width: 1.0, radius: GROUP_RADIUS.into() },
        shadow: floating_shadow(),
        ..container::Style::default()
    });
    card.into()
}
