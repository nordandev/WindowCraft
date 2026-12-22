// Made by Nordan
//! The System & Gaming Inspector page.

use super::*;
use iced::widget::{column, row};

pub(super) fn inspector_page(app: &App, p: Palette) -> El<'_> {
    let content: El<'_> = match app.inspector_tab {
        InspectorTab::Interrupts => interrupts(app, p),
        InspectorTab::Display => display(app, p),
        InspectorTab::Autoruns => autoruns_view(app, p),
        InspectorTab::Cleaner => cleaner_view(app, p),
        InspectorTab::Dns => dns_view(app, p),
    };
    scroll_area(p, content)
}

pub(super) fn interrupts(app: &App, p: Palette) -> El<'_> {
    if app.devices.is_empty() {
        return empty_state(p, Icon::Gauge, t(app.language, Msg::NoPcieDevicesFound), None);
    }
    let rows: Vec<El<'_>> = app
        .devices
        .iter()
        .enumerate()
        .map(|(index, device)| {
            let trailing = row![
                badge(p, i18n::device_class(app.language, device.class), p.ink_secondary),
                select(
                    p,
                    InterruptPriority::ALL.iter().map(|value| i18n::interrupt_priority(app.language, *value).to_owned()).collect(),
                    Some(i18n::interrupt_priority(app.language, device.priority).to_owned()),
                    move |label: String| {
                        let priority = InterruptPriority::ALL
                            .into_iter()
                            .find(|value| i18n::interrupt_priority(app.language, *value) == label)
                            .unwrap_or(InterruptPriority::Undefined);
                        Message::InspectorPage(InspectorPageMessage::SetPriority(index, priority))
                    },
                ),
                switch(p, device.msi_enabled, move |on| Message::InspectorPage(InspectorPageMessage::SetMsi(index, on))),
            ]
            .spacing(10)
            .align_y(Alignment::Center);
            list_row(p, None, device.name.as_str(), device.instance.as_str(), trailing.into(), None)
        })
        .collect();
    group_titled(p, t(app.language, Msg::PcieDevicesTitle), rows)
}

pub(super) fn display(app: &App, p: Palette) -> El<'_> {
    let toggles: Vec<El<'_>> = app
        .display_toggles
        .iter()
        .map(|tweak| {
            let on = app.detections.get(&tweak.id) == Some(&Detection::Applied);
            let id = tweak.id.clone();
            let (name, detail) = i18n::display_toggle(app.language, &tweak.id).unwrap_or((tweak.name.as_str(), tweak.description.as_str()));
            list_row(p, None, name, detail, switch(p, on, move |value| Message::Tweaks(TweaksMessage::Toggle(id.clone(), value))), None)
        })
        .collect();
    let timer: Vec<El<'_>> = app.timer.map_or_else(Vec::new, |timer| {
        vec![
            list_row(p, None, t(app.language, Msg::CurrentTimer), "NtQueryTimerResolution", mono(format!("{:>7.3} ms", timer.current_ms), p.ink).into(), None),
            list_row(p, None, t(app.language, Msg::FinestTimer), t(app.language, Msg::TimerMaxResolution), mono(format!("{:>7.3} ms", timer.finest_ms), p.ink).into(), None),
            list_row(p, None, t(app.language, Msg::CoarsestTimer), t(app.language, Msg::TimerMinResolution), mono(format!("{:>7.3} ms", timer.coarsest_ms), p.ink).into(), None),
        ]
    });
    column![
        group_titled(p, t(app.language, Msg::GpuAndDisplay), toggles),
        group_titled(p, t(app.language, Msg::KernelTimer), timer),
    ]
    .spacing(16)
    .into()
}

pub(super) fn autoruns_view(app: &App, p: Palette) -> El<'_> {
    if app.autoruns.is_empty() {
        return empty_state(p, Icon::Gauge, t(app.language, Msg::ScanningStartupEntries), None);
    }
    let mut sections = Column::new().spacing(16);
    for source in [EntrySource::RunKey, EntrySource::StartupFolder, EntrySource::Task, EntrySource::Service] {
        let rows: Vec<El<'_>> = app
            .autoruns
            .iter()
            .enumerate()
            .filter(|(_, entry)| entry.source == source)
            .map(|(index, entry)| {
                let publisher = entry.publisher.clone().unwrap_or_else(|| t(app.language, Msg::UnsignedPublisher).to_owned());
                // The engine refuses these anyway, so no control pretends otherwise.
                let control: El<'_> = if entry.source == EntrySource::Service && is_protected(&entry.name) {
                    badge(p, t(app.language, Msg::ProtectedBadge), p.ink_tertiary)
                } else {
                    switch(p, entry.enabled, move |on| Message::InspectorPage(InspectorPageMessage::SetAutorun(index, on)))
                };
                let trailing = row![dot(if entry.signed { p.green } else { p.amber }), mono(publisher, p.ink_secondary), control]
                    .spacing(8)
                    .align_y(Alignment::Center);
                list_row(p, None, entry.name.as_str(), entry.command.as_str(), trailing.into(), None)
            })
            .collect();
        if !rows.is_empty() {
            sections = sections.push(group_titled(p, i18n::entry_source(app.language, source), rows));
        }
    }
    sections.into()
}

pub(super) fn format_bytes(bytes: u64) -> String {
    match bytes {
        0..=1_048_575 => format!("{:>8.1} KB", bytes as f64 / 1_024.0),
        1_048_576..=1_073_741_823 => format!("{:>8.1} MB", bytes as f64 / 1_048_576.0),
        _ => format!("{:>8.2} GB", bytes as f64 / 1_073_741_824.0),
    }
}

pub(super) fn cleaner_view(app: &App, p: Palette) -> El<'_> {
    let actions = row![
        button(p, t(app.language, Msg::CleanScan), Some(Icon::Search), Tone::Secondary, Some(Message::InspectorPage(InspectorPageMessage::CleanScan))),
        button(
            p,
            t(app.language, Msg::CleanSelected),
            Some(Icon::Trash),
            Tone::Destructive,
            (app.job.is_none() && !(app.clean_selected.is_empty() && app.selected_orphans.is_empty()))
                .then_some(Message::InspectorPage(InspectorPageMessage::CleanRun)),
        ),
    ]
    .spacing(8);
    let rows: Vec<El<'_>> = app
        .clean_results
        .iter()
        .map(|(target, result)| {
            let files_noun = app.language.plural(
                result.files as usize,
                t(app.language, Msg::FilesCountOne),
                t(app.language, Msg::FilesCountFew),
                t(app.language, Msg::FilesCountMany),
            );
            list_row(
                p,
                Some(check(p, app.clean_selected.contains(target.id), Message::InspectorPage(InspectorPageMessage::CleanToggled(target.id)))),
                i18n::clean_target(app.language, target).0,
                format_2(files_noun, i18n::clean_target(app.language, target).1, &result.files.to_string()),
                mono(format_bytes(result.bytes), p.ink).into(),
                Some(Message::InspectorPage(InspectorPageMessage::CleanToggled(target.id))),
            )
        })
        .collect();
    let orphans: Vec<El<'_>> = app
        .orphans
        .iter()
        .map(|orphan| {
            list_row(
                p,
                Some(check(p, app.selected_orphans.contains(&orphan.path), Message::InspectorPage(InspectorPageMessage::OrphanToggled(orphan.path.clone())))),
                orphan.path.file_name().map_or_else(String::new, |name| name.to_string_lossy().into_owned()),
                orphan.path.display().to_string(),
                mono(format_bytes(orphan.bytes), p.ink).into(),
                Some(Message::InspectorPage(InspectorPageMessage::OrphanToggled(orphan.path.clone()))),
            )
        })
        .collect();
    let mut sections = column![actions].spacing(14);
    if !rows.is_empty() {
        sections = sections.push(group(p, rows));
    }
    if !orphans.is_empty() {
        sections = sections.push(group_titled(p, t(app.language, Msg::PossiblyOrphanedFolders), orphans));
    }
    sections.into()
}

pub(super) fn dns_view(app: &App, p: Palette) -> El<'_> {
    let run = button(p, t(app.language, Msg::DnsRunBenchmark), Some(Icon::Play), Tone::Secondary, (!app.bench_running).then_some(Message::InspectorPage(InspectorPageMessage::BenchRun)));
    let mut rows: Vec<El<'_>> = Vec::new();
    for (index, result) in app.bench.iter().enumerate() {
        let fraction = app.timeline.channels.get(DNS_BARS + index).map_or(0.0, |channel| channel.value() as f32).clamp(0.0, 1.0);
        let figures = result
            .measurements
            .iter()
            .map(|measure| {
                if measure.average_ms.is_finite() {
                    format!("{} {:>6.1} / {:>6.1} / {:>5.1} ms", measure.protocol.label(), measure.min_ms, measure.average_ms, measure.jitter_ms)
                } else {
                    format_1(t(app.language, Msg::DnsProtocolFailedFormat), measure.protocol.label())
                }
            })
            .collect::<Vec<_>>()
            .join("   ");
        let failures: u32 = result.measurements.iter().map(|m| m.failures).sum();
        let score = result.score_with_timeouts(DNS_ROUNDS)
            .map_or_else(|| t(app.language, Msg::DnsNoAnswer).to_owned(), |score| format!("{score:>7.1} ms"));
        let mut summary = row![body(result.id.as_str(), p.ink).width(Length::Fill)]
            .align_y(Alignment::Center)
            .spacing(12);
        if failures > 0 {
            summary = summary.push(caption(format_1(t(app.language, Msg::DnsQueryFailures), &failures.to_string()), p.amber));
        }
        let track = container(
            container(space().height(3).width(Length::FillPortion((fraction * 1000.0) as u16 + 1)))
                .style(move |_| container::background(p.accent)),
        );
        rows.push(
            container(
                column![
                    summary.push(mono(score, p.ink)),
                    track.width(Length::Fixed(fraction * DNS_BAR_PIXELS as f32)),
                    mono(figures, p.ink_tertiary),
                ]
                .spacing(4),
            )
            .padding([9.0, ROW_INSET])
            .into(),
        );
    }
    let mut sections = column![run, caption(t(app.language, Msg::DnsMinAvgJitterCaption), p.ink_secondary)].spacing(10);
    if !rows.is_empty() {
        sections = sections.push(group(p, rows));
    }
    sections.into()
}
