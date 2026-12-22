// Made by Nordan
//! The Tweaks & Privacy page and the tweak rows.

use super::*;

fn tweak_detail(lang: Language, tweak: &Tweak, detection: Option<&Detection>) -> String {
    tweak.registry.first().map_or_else(
        || {
            tweak.services.first().map_or_else(
                || tweak.apply.first().map_or_else(String::new, windowcraft_config::NativeOp::describe),
                |rule| format_2(t(lang, Msg::ServiceRuleFormat), &rule.name, i18n::service_startup(lang, rule.startup)),
            )
        },
        |entry| {
            let more = match detection {
                Some(Detection::Partial { total, .. }) => total.saturating_sub(1),
                _ => tweak.registry.len() + tweak.services.len() - 1,
            };
            let value = entry.value.as_deref().unwrap_or(t(lang, Msg::PerOption));
            let suffix = if more > 0 { format!("  +{more}") } else { String::new() };
            format!("{}\\{} = {value}{suffix}", entry.path, entry.name)
        },
    )
}

pub(super) fn tweak_row<'a>(app: &'a App, p: Palette, tweak: &'a Tweak) -> El<'a> {
    let detection = app.detections.get(&tweak.id);
    let inspect = icon_button(p, Icon::Eye, Message::Inspect(Inspected::Tweak(tweak.id.clone())));
    let id = tweak.id.clone();

    let (leading, control, on_press): (Option<El<'a>>, El<'a>, Option<Message>) = match tweak.kind {
        _ if detection == Some(&Detection::Unavailable) => (None, space().width(0).into(), None),
        TweakKind::Toggle if detection == Some(&Detection::Unknown) =>
            (None, space().width(0).into(), None),
        TweakKind::Toggle if matches!(detection, Some(Detection::Partial { .. })) => {
            let options = vec![
                Choice { value: "on".into(), label: t(app.language, Msg::SetOn).into() },
                Choice { value: "off".into(), label: t(app.language, Msg::SetOff).into() },
            ];
            let state = Choice { value: String::new(), label: t(app.language, Msg::StatusPartly).into() };
            (None, select(p, options, Some(state), move |choice: Choice| {
                Message::Tweaks(TweaksMessage::Toggle(id.clone(), choice.value == "on"))
            }), None)
        }
        TweakKind::Check => {
            let selected = app.selected_tweaks.contains(&tweak.id);
            (
                Some(check(p, selected, Message::Tweaks(TweaksMessage::Checked(id.clone())))),
                space().width(0).into(),
                Some(Message::Tweaks(TweaksMessage::Checked(id))),
            )
        }
        TweakKind::Toggle => {
            let on = detection == Some(&Detection::Applied);
            (None, switch(p, on, move |value| Message::Tweaks(TweaksMessage::Toggle(id.clone(), value))), None)
        }
        TweakKind::Segmented => {
            let options = choices(&tweak.options);
            let current = chosen(&options, app.options.get(&tweak.id).map(String::as_str));
            (None, select(p, options, current, move |choice: Choice| Message::Tweaks(TweaksMessage::Segment(id.clone(), choice.value))), None)
        }
        TweakKind::Action => (
            None,
            button(p, t(app.language, Msg::Run), Some(Icon::Play), Tone::Secondary, app.job.is_none().then_some(Message::Tweaks(TweaksMessage::RunAction(id)))),
            None,
        ),
        TweakKind::Dns => {
            let mut options = choices(&tweak.options);
            options.retain(|option| option.value != "Default");
            let id = if app.dns_choice == "Default" { "DHCP" } else { &app.dns_choice };
            let current = chosen(&options, Some(id)).or_else(|| Some(Choice {
                value: String::new(), label: t(app.language, Msg::DnsPick).into(),
            }));
            (None, select(p, options, current, |choice: Choice| Message::Tweaks(TweaksMessage::Dns(choice.value))), None)
        }
    };

    let mut trailing = Row::new().spacing(10).align_y(Alignment::Center);
    if tweak.group == TweakGroup::Advanced {
        trailing = trailing.push(badge(p, t(app.language, Msg::CautionBadge), p.amber));
    }
    if tweak.is_detectable() || matches!(detection, Some(Detection::Unavailable | Detection::Applied)) {
        match detection {
            Some(Detection::Applied) => trailing = trailing.push(caption(t(app.language, Msg::StatusApplied), p.green).size(13)),
            Some(Detection::Partial { matched, total }) if tweak.kind != TweakKind::Toggle => {
                let label = format!("{} {matched}/{total}", t(app.language, Msg::StatusPartly));
                let hint = format_2(t(app.language, Msg::MatchingSettings), &matched.to_string(), &total.to_string());
                trailing = trailing.push(text_hint(
                    p, caption(label, p.amber).size(13).into(), hint, iced::widget::tooltip::Position::Top,
                ));
            }
            Some(Detection::Unknown) => trailing = trailing.push(caption(t(app.language, Msg::StatusReadFailed), p.red)),
            Some(Detection::Unavailable) => trailing = trailing.push(caption(t(app.language, Msg::StatusUnavailable), p.ink_secondary)),
            _ => {}
        }
    }
    trailing = trailing.push(control).push(inspect);
    list_row(p, leading, tweak.name.as_str(), tweak_detail(app.language, tweak, detection), trailing.into(), on_press)
}

pub(super) fn tweaks(app: &App, p: Palette) -> El<'_> {
    let groups: &[TweakGroup] = match app.tab {
        TweakTab::Essential => &[TweakGroup::Essential],
        TweakTab::Advanced => &[TweakGroup::Advanced],
        _ => &[TweakGroup::Preferences, TweakGroup::Performance],
    };
    let mut sections = Column::new().spacing(16);
    for group_kind in groups {
        let rows: Vec<El<'_>> = app
            .catalog
            .tweaks
            .iter()
            .filter(|tweak| tweak.group == *group_kind && !tweak.is_retired())
            .map(|tweak| tweak_row(app, p, tweak))
            .collect();
        sections = sections.push(group_titled(p, i18n::tweak_group(app.language, *group_kind), rows));
    }
    scroll_area(p, sections)
}

pub(super) fn appx_page(app: &App, p: Palette) -> El<'_> {
    let mut sections = Column::new().spacing(16);
    for category in app.catalog.appx_categories() {
        let rows: Vec<El<'_>> = app
            .catalog
            .appx
            .iter()
            .filter(|package| !package.is_protected() && package.category == category)
            .map(|package| {
                let selected = app.selected_appx.contains(&package.id);
                let mut trailing = Row::new().spacing(8).align_y(Alignment::Center);
                if package.warning.is_some() {
                    trailing = trailing.push(badge(p, t(app.language, Msg::DependencyBadge), p.amber));
                }
                trailing = trailing.push(icon_button(p, Icon::Eye, Message::Inspect(Inspected::Appx(package.id.clone()))));
                list_row(
                    p,
                    Some(check(p, selected, Message::Tweaks(TweaksMessage::AppxChecked(package.id.clone())))),
                    package.name.as_str(),
                    package.package_id.as_str(),
                    trailing.into(),
                    Some(Message::Tweaks(TweaksMessage::AppxChecked(package.id.clone()))),
                )
            })
            .collect();
        sections = sections.push(group_titled(p, category, rows));
    }
    scroll_area(p, sections)
}
