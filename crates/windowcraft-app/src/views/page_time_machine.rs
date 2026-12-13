// Made by Nordan
//! The Time Machine page.

use super::*;
use iced::widget::{column, row};

pub(super) fn relative_time(lang: Language, unix: u64) -> String {
    let seconds = unix_now().saturating_sub(unix);
    match seconds {
        0..=59 => t(lang, Msg::JustNow).to_owned(),
        60..=3_599 => format_1(t(lang, Msg::MinAgo), &(seconds / 60).to_string()),
        3_600..=86_399 => format_1(t(lang, Msg::HoursAgo), &(seconds / 3_600).to_string()),
        _ => format_1(t(lang, Msg::DaysAgo), &(seconds / 86_400).to_string()),
    }
}

pub(super) fn change_row<'a>(lang: Language, p: Palette, view: &'a ChangeView) -> El<'a> {
    let (before, after) = match &view.record.change {
        Change::Registry { before, after, .. } => (
            before.as_ref().map_or_else(|| t(lang, Msg::NotSet).to_owned(), windowcraft_engine::RegValue::display),
            after.as_ref().map_or_else(|| t(lang, Msg::Removed).to_owned(), windowcraft_engine::RegValue::display),
        ),
        Change::Service { before, after, .. } => (
            before.map_or_else(|| t(lang, Msg::Absent).to_owned(), |value| i18n::service_startup(lang, value).to_owned()),
            i18n::service_startup(lang, *after).to_owned(),
        ),
        Change::Task { before, after, .. } => (before.to_string(), after.to_string()),
        Change::Native { .. } => (String::new(), String::new()),
    };
    let reversible = !matches!(view.record.change, Change::Native { .. }) && !view.record.rolled_back;
    let trailing: El<'a> = if view.record.rolled_back {
        badge(p, t(lang, Msg::RolledBackBadge), p.ink_tertiary)
    } else if reversible {
        icon_button(p, Icon::Undo, Message::TimeMachine(TimeMachineMessage::RollbackChange(view.record.session, view.record.index)))
    } else {
        space().width(0).into()
    };
    let drifted = !view.live.is_empty() && view.live != after && !view.record.rolled_back;
    let line = if view.live.is_empty() {
        before.clone()
    } else {
        format_3(t(lang, Msg::LiveFormat), &before, &after, &view.live)
    };
    container(
        row![
            column![mono(view.record.change.target(), p.ink), mono(line, if drifted { p.amber } else { p.ink_tertiary })]
                .spacing(2)
                .width(Length::Fill),
            trailing,
        ]
        .spacing(10)
        .align_y(Alignment::Center),
    )
    .height(52)
    .padding([0.0, ROW_INSET])
    .center_y(52)
    .into()
}

pub(super) fn time_machine(app: &App, p: Palette) -> El<'_> {
    let mut sections = Column::new().spacing(16);
    if !app.drift.is_empty() {
        let rows: Vec<El<'_>> = app
            .drift
            .iter()
            .flat_map(|drift| {
                drift.entries.iter().map(move |(target, expected, live)| {
                    let detail = format_3(t(app.language, Msg::DriftDetailFormat), target, expected, live);
                    let name = app.catalog.tweak(&drift.tweak_id).map_or(drift.tweak_name.as_str(), |tweak| tweak.name.as_str());
                    list_row(p, None, name, detail, dot(p.amber), None)
                })
            })
            .collect();
        // Keep manual repair available after the shared banner is closed.
        let title = t(app.language, Msg::ConfigurationDrift);
        sections = sections.push(if app.drift_dismissed() {
            let repair = small_button(p, t(app.language, Msg::ReApply), None, Tone::Secondary, Some(Message::RepairDrift));
            group_titled_badged(p, title, repair, rows)
        } else {
            group_titled(p, title, rows)
        });
    }

    if app.sessions.is_empty() {
        sections = sections.push(empty_state(p, Icon::Clock, t(app.language, Msg::NoChangesRecorded), None));
    } else {
        let mut rows: Vec<El<'_>> = Vec::new();
        for session in &app.sessions {
            let state_color = match session.state {
                SessionState::Committed => p.green,
                SessionState::RolledBack => p.ink_tertiary,
                SessionState::Failed | SessionState::Open | SessionState::PartlyRolledBack => p.amber,
            };
            let mut trailing = row![dot(state_color), caption(i18n::session_state(app.language, session.state), p.ink_secondary)]
                .spacing(6)
                .align_y(Alignment::Center);
            // An interrupted or failed session is exactly what the write-ahead
            // record is for: a feature set can fail after some of it was enabled.
            if matches!(session.state, SessionState::Committed | SessionState::Open | SessionState::Failed) {
                trailing = trailing.push(button(
                    p,
                    t(app.language, Msg::RollBack),
                    Some(Icon::Undo),
                    Tone::Secondary,
                    app.job.is_none().then_some(Message::Ask(Confirm::RollbackSession(session.id))),
                ));
            }
            rows.push(list_row(
                p,
                None,
                session.label.as_str(),
                format_2(t(app.language, Msg::SessionFormat), &session.id.to_string(), &relative_time(app.language, session.created_unix)),
                trailing.into(),
                Some(Message::TimeMachine(TimeMachineMessage::SelectSession(session.id))),
            ));
            if app.open_session == Some(session.id) {
                let height = app.timeline.channels[ACCORDION].value() as f32;
                let mut changes = Column::new();
                for view in &app.changes {
                    changes = changes.push(change_row(app.language, p, view));
                }
                rows.push(container(changes).height(height).clip(true).width(Length::Fill).into());
            }
        }
        sections = sections.push(group_titled(p, t(app.language, Msg::SnapshotTimeline), rows));
    }
    sections = sections.push(button(p, t(app.language, Msg::ExportEnvironmentReport), Some(Icon::Terminal), Tone::Secondary, app.job.is_none().then_some(Message::ExportReport)));
    if !app.last_log.is_empty() {
        let mut lines = Column::new().spacing(2);
        for line in app.last_log.iter().rev().take(LOG_LINES_SHOWN).rev() {
            lines = lines.push(mono(line.as_str(), p.ink_secondary));
        }
        let log: El<'_> = container(lines).padding(ROW_INSET).width(Length::Fill).into();
        sections = sections.push(group_titled(p, app.last_log_label.as_str(), vec![log]));
        sections = sections.push(caption(t(app.language, Msg::FullHistoryLog), p.ink_tertiary));
    }
    scroll_area(p, sections)
}
