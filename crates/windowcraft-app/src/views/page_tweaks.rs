// Made by Nordan
//! The Tweaks & Privacy page and the tweak rows.

use super::*;

pub(super) fn tweak_detail(lang: Language, tweak: &Tweak) -> String {
    tweak.registry.first().map_or_else(
        || {
            tweak.services.first().map_or_else(
                || tweak.apply.first().map_or_else(String::new, windowcraft_config::NativeOp::describe),
                |rule| format_2(t(lang, Msg::ServiceRuleFormat), &rule.name, i18n::service_startup(lang, rule.startup)),
            )
        },
        |entry| {
            let more = tweak.registry.len() - 1;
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
            let options = choices(&tweak.options);
            let current = chosen(&options, Some(&app.dns_choice));
            (None, select(p, options, current, |choice: Choice| Message::Tweaks(TweaksMessage::Dns(choice.value))), None)
        }
    };

    let mut trailing = Row::new().spacing(10).align_y(Alignment::Center);
    if tweak.group == TweakGroup::Advanced {
        trailing = trailing.push(badge(p, t(app.language, Msg::CautionBadge), p.amber));
    }
    // Said in words, and only when something is applied; an untouched tweak shows nothing.
    if tweak.is_detectable() {
        match detection {
            Some(Detection::Applied) => trailing = trailing.push(caption(t(app.language, Msg::StatusApplied), p.green).size(13)),
            Some(Detection::Partial { .. }) => trailing = trailing.push(caption(t(app.language, Msg::StatusPartly), p.amber).size(13)),
            _ => {}
        }
    }
    trailing = trailing.push(control).push(inspect);
    list_row(p, leading, tweak.name.as_str(), tweak_detail(app.language, tweak), trailing.into(), on_press)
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
            .filter(|tweak| tweak.group == *group_kind)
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
            .filter(|package| package.category == category)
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
