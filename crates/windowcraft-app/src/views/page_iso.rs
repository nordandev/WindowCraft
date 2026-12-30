// Made by Nordan
//! The ISO Studio page.

use super::*;
use iced::widget::{column, row};

fn mode_choice<'a>(p: Palette, number: usize, title: &'a str, detail: String, selected: bool, on_press: Message) -> El<'a> {
    const KEY_SIZE: f32 = 26.0;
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

pub(super) fn iso_option<'a>(p: Palette, title: &'a str, detail: &'a str, flag: IsoFlag, value: bool) -> El<'a> {
    setting_row(p, title, detail, switch(p, value, move |on| Message::Iso(IsoMessage::Flag(flag, on))))
}

pub(super) fn iso_category(lang: Language, category: groups::Category) -> &'static str {
    t(
        lang,
        match category {
            groups::Category::Apps => Msg::IsoCategoryApps,
            groups::Category::System => Msg::IsoCategorySystem,
            groups::Category::Privacy => Msg::IsoCategoryPrivacy,
            groups::Category::Setup => Msg::IsoCategorySetup,
            groups::Category::Servicing => Msg::IsoCategoryServicing,
            groups::Category::Payload => Msg::IsoCategoryPayload,
        },
    )
}

/// One removal group: a tick, its name and what it does. Groups that stop
/// updates carry a tag, and groups that can switch things off instead of
/// deleting them get a chip for that.
pub(super) fn iso_group_row<'a>(app: &'a App, p: Palette, group: &'static groups::RemovalGroup, selected: &[&str]) -> El<'a> {
    let lang = app.language;
    let on = selected.contains(&group.id.as_str());
    let (name, description) = groups::localized(&group.id, lang.tag());
    let mut title = row![body(name, p.ink)].spacing(8).align_y(Alignment::Center);
    if group.breaks_servicing {
        title = title.push(badge(p, t(lang, Msg::IsoTagNoUpdates), p.amber));
    }
    let mut trailing = row![].spacing(8).align_y(Alignment::Center);
    if group.disable_only && on {
        let soft = app.iso.recipe.disable_only.contains(&group.id);
        trailing = trailing.push(option_button(p, t(lang, Msg::IsoDisableOnly), soft, Message::Iso(IsoMessage::DisableOnly(group.id.clone(), !soft))));
    }
    let toggle = Message::Iso(IsoMessage::Group(group.id.clone(), !on));
    press(
        container(
            row![
                check(p, on, toggle.clone()),
                column![title, caption(description, p.ink_tertiary)].spacing(1).width(Length::Fill),
                trailing,
            ]
            .spacing(12)
            .align_y(Alignment::Center),
        )
        .width(Length::Fill)
        .padding([8.0, ROW_INSET]),
    )
    .colors(Color { a: 0.04, ..p.ink }, p.selected)
    .radius(0.0)
    .on_press(toggle)
    .into()
}

pub(super) fn iso_source(app: &App, p: Palette) -> El<'_> {
    let iso = &app.iso;
    let lang = app.language;
    let ready = app.job.is_none();

    let arch = |value: msdownload::Arch, label: &'static str| option_button(p, label, iso.ms_arch == value, Message::Iso(IsoMessage::MsArch(value)));
    let mut microsoft = row![
        arch(msdownload::Arch::X64, "x64"),
        arch(msdownload::Arch::Arm64, "ARM64"),
        button(p, t(lang, Msg::IsoMsFindLanguages), None, Tone::Secondary, ready.then_some(Message::Iso(IsoMessage::MsFetch))),
    ]
    .spacing(8)
    .align_y(Alignment::Center);
    if let Some(release) = &iso.ms_release {
        let options: Vec<Pick<String>> = release
            .languages
            .iter()
            .map(|language| Pick { value: language.sku_id.clone(), label: language.localized.clone() })
            .collect();
        let chosen = iso.ms_language.as_ref().and_then(|sku| options.iter().find(|option| option.value == *sku).cloned());
        microsoft = microsoft
            .push(select(p, options, chosen, |pick: Pick<String>| Message::Iso(IsoMessage::MsLanguage(pick.value))))
            .push(button(
                p,
                t(lang, Msg::Download),
                Some(Icon::Download),
                Tone::Primary,
                (ready && iso.ms_language.is_some()).then_some(Message::Iso(IsoMessage::MsDownload)),
            ));
    }

    let open_label = if iso.opening { t(lang, Msg::IsoOpening) } else { t(lang, Msg::Open) };
    let rows = column![
        column![body(t(lang, Msg::IsoMsTitle), p.ink), caption(t(lang, Msg::IsoMsDetail), p.ink_tertiary)].spacing(1),
        microsoft,
        row![
            input(p, r"C:\Downloads\Win11.iso", &iso.path, |value| Message::Iso(IsoMessage::Path(value))),
            button(p, t(lang, Msg::Browse), Some(Icon::Folder), Tone::Secondary, Some(Message::Iso(IsoMessage::Browse))),
            button(p, open_label, None, Tone::Primary, (ready && !iso.opening && !iso.path.is_empty()).then_some(Message::Iso(IsoMessage::Open))),
        ]
        .spacing(8),
        row![
            input(p, t(lang, Msg::IsoDirectDownloadUrlPlaceholder), &iso.url, |value| Message::Iso(IsoMessage::DownloadUrl(value))),
            input(p, t(lang, Msg::IsoExpectedSha256Placeholder), &iso.hash, |value| Message::Iso(IsoMessage::DownloadHash(value))),
            button(p, t(lang, Msg::Download), Some(Icon::Download), Tone::Secondary, (ready && !iso.url.is_empty()).then_some(Message::Iso(IsoMessage::Download))),
        ]
        .spacing(8),
    ]
    .spacing(10);
    group_titled(p, t(lang, Msg::IsoSourceTitle), vec![container(rows).padding(ROW_INSET).into()])
}

pub(super) fn iso_mode(app: &App, p: Palette) -> El<'_> {
    let lang = app.language;
    let mode = app.iso.recipe.mode;
    let mut cards = column![
        mode_choice(p, 1, t(lang, Msg::IsoModeLite), t(lang, Msg::IsoModeLiteDetail).to_owned(), mode == Mode::Lite, Message::Iso(IsoMessage::Mode(Mode::Lite))),
        mode_choice(p, 2, t(lang, Msg::IsoModeCore), t(lang, Msg::IsoModeCoreDetail).to_owned(), mode == Mode::Core, Message::Iso(IsoMessage::Mode(Mode::Core))),
        mode_choice(p, 3, t(lang, Msg::IsoModeCustom), t(lang, Msg::IsoModeCustomDetail).to_owned(), mode == Mode::Custom, Message::Iso(IsoMessage::Mode(Mode::Custom))),
    ]
    .spacing(10);
    if mode == Mode::Core {
        cards = cards.push(caption(t(lang, Msg::IsoCoreWarning), p.amber));
    }
    column![section(t(lang, Msg::IsoModeTitle), p.ink_secondary), cards].spacing(8).into()
}

pub(super) fn iso_groups(app: &App, p: Palette) -> El<'_> {
    let lang = app.language;
    let recipe = app.current_recipe();
    let selected = recipe::selected_groups(&recipe);
    let mut header = row![caption(
        format_2(t(lang, Msg::IsoGroupsCount), &selected.len().to_string(), &groups::all().len().to_string()),
        p.ink_secondary,
    )
    .width(Length::Fill)]
    .spacing(8)
    .align_y(Alignment::Center);
    if app.iso.recipe.mode == Mode::Custom {
        header = header
            .push(caption(t(lang, Msg::IsoStartFrom), p.ink_tertiary))
            .push(option_button(p, t(lang, Msg::IsoStartNothing), false, Message::Iso(IsoMessage::StartFrom(IsoStart::Nothing))))
            .push(option_button(p, t(lang, Msg::IsoModeLite), false, Message::Iso(IsoMessage::StartFrom(IsoStart::Lite))))
            .push(option_button(p, t(lang, Msg::IsoModeCore), false, Message::Iso(IsoMessage::StartFrom(IsoStart::Core))));
    }
    let mut rows: Vec<El<'_>> = vec![container(header).padding([10.0, ROW_INSET]).into()];
    let mut category = None;
    for group in groups::all() {
        if category != Some(group.category) {
            category = Some(group.category);
            rows.push(note_row(iso_category(lang, group.category), p.ink_secondary));
            if group.category == groups::Category::Servicing && !windowcraft_iso::offline::should_reset_base(&recipe, &selected) {
                rows.push(note_row(t(lang, Msg::IsoComponentCleanup), p.ink_tertiary));
            }
        }
        rows.push(iso_group_row(app, p, group, &selected));
    }
    group_titled(p, t(lang, Msg::IsoGroupsTitle), rows)
}

pub(super) fn iso_options(app: &App, p: Palette) -> El<'_> {
    let lang = app.language;
    let options = &app.iso.recipe.options;
    let compressions: Vec<Pick<Compression>> = [
        (Compression::Recovery, Msg::IsoCompressionRecovery),
        (Compression::Max, Msg::IsoCompressionMax),
        (Compression::Fast, Msg::IsoCompressionFast),
    ]
    .into_iter()
    .map(|(value, label)| Pick { value, label: t(lang, label).to_owned() })
    .collect();
    let chosen = compressions.iter().find(|pick| pick.value == app.iso.recipe.compression).cloned();
    let rows = vec![
        setting_row(
            p,
            t(lang, Msg::IsoCompression),
            t(lang, Msg::IsoCompressionDetail),
            select(p, compressions, chosen, |pick: Pick<Compression>| Message::Iso(IsoMessage::Compression(pick.value))),
        ),
        iso_option(p, t(lang, Msg::IsoTurbo), t(lang, Msg::IsoTurboDetail), IsoFlag::Turbo, options.turbo),
        iso_option(p, t(lang, Msg::IsoCompact), t(lang, Msg::IsoCompactDetail), IsoFlag::CompactInstall, options.compact_installation),
        iso_option(p, t(lang, Msg::IsoRedundant), t(lang, Msg::IsoRedundantDetail), IsoFlag::RemoveRedundant, options.remove_redundant_data),
        iso_option(p, t(lang, Msg::IsoEnableNetfx), t(lang, Msg::IsoEnableNetfxDetail), IsoFlag::EnableNetfx3, options.enable_netfx3),
        iso_option(p, t(lang, Msg::IsoOmitNetfx), t(lang, Msg::IsoOmitNetfxDetail), IsoFlag::OmitNetfx3, options.omit_netfx3_payload),
        iso_option(p, t(lang, Msg::IsoShrinkBoot), t(lang, Msg::IsoShrinkBootDetail), IsoFlag::ShrinkBoot, options.shrink_boot_image),
        iso_option(p, t(lang, Msg::IsoLocalAccount), t(lang, Msg::IsoLocalAccountDetail), IsoFlag::LocalAccount, options.prefer_local_account),
        iso_option(p, t(lang, Msg::IsoDarkMode), t(lang, Msg::IsoDarkModeDetail), IsoFlag::DarkMode, options.dark_mode),
        iso_option(p, t(lang, Msg::IsoPauseUpdates), t(lang, Msg::IsoPauseUpdatesDetail), IsoFlag::PauseUpdates, options.pause_updates_during_oobe),
        iso_option(p, t(lang, Msg::IsoInjectDrivers), t(lang, Msg::IsoInjectDriversDetail), IsoFlag::InjectDrivers, options.inject_drivers),
        iso_option(p, t(lang, Msg::IsoBundleApps), t(lang, Msg::IsoBundleAppsDetail), IsoFlag::BundleApps, options.bundle_apps),
        setting_row(
            p,
            t(lang, Msg::IsoSizeLimit),
            t(lang, Msg::IsoSizeLimitDetail),
            container(input(p, "700", &app.iso.size_limit, |value| Message::Iso(IsoMessage::SizeLimit(value)))).width(90).into(),
        ),
    ];
    group_titled(p, t(lang, Msg::IsoConfigurationTitle), rows)
}

pub(super) fn iso_updates_and_recipe(app: &App, p: Palette) -> (El<'_>, El<'_>) {
    let lang = app.language;
    let ready = app.job.is_none();
    let mut updates: Vec<El<'_>> = vec![setting_row(
        p,
        t(lang, Msg::IsoUpdatesTitle),
        t(lang, Msg::IsoUpdatesDetail),
        button(p, t(lang, Msg::IsoAddUpdates), Some(Icon::Folder), Tone::Secondary, Some(Message::Iso(IsoMessage::AddUpdates))),
    )];
    for (index, path) in app.iso.recipe.updates.iter().enumerate() {
        let name = std::path::Path::new(path).file_name().map_or_else(|| path.clone(), |name| name.to_string_lossy().into_owned());
        updates.push(list_row(p, None, name, path.as_str(), icon_button(p, Icon::Close, Message::Iso(IsoMessage::RemoveUpdate(index))), None));
    }
    let has_edition = app.iso.selected.is_some();
    let recipe_rows = vec![
        setting_row(
            p,
            t(lang, Msg::IsoRecipeTitle),
            t(lang, Msg::IsoRecipeDetail),
            row![
                button(p, t(lang, Msg::IsoLoadRecipe), None, Tone::Secondary, Some(Message::Iso(IsoMessage::LoadRecipe))),
                button(p, t(lang, Msg::IsoSaveRecipe), None, Tone::Secondary, Some(Message::Iso(IsoMessage::SaveRecipe))),
            ]
            .spacing(8)
            .into(),
        ),
        setting_row(
            p,
            t(lang, Msg::IsoExportInventory),
            t(lang, Msg::IsoExportInventoryDetail),
            button(p, t(lang, Msg::IsoExportInventoryAction), None, Tone::Secondary, (ready && has_edition).then_some(Message::Iso(IsoMessage::ExportInventory))),
        ),
    ];
    (group(p, updates), group(p, recipe_rows))
}

/// A sentence about an earlier build in the work folder and what can be
/// done with it.
pub(super) fn iso_resume(app: &App, p: Palette) -> Option<El<'_>> {
    let lang = app.language;
    let info = app.iso.resume.as_ref()?;
    let ready = app.job.is_none();
    let (text, mut actions): (String, Vec<(&str, Message)>) = if info.needs_recovery {
        (t(lang, Msg::IsoResumeMounted).to_owned(), vec![(t(lang, Msg::IsoRecover), Message::Iso(IsoMessage::Recover))])
    } else if info.status == windowcraft_iso::BuildStatus::SizeLimitExceeded {
        let mb = |bytes: Option<u64>| (bytes.unwrap_or(0) / 1_000_000).to_string();
        (
            format_2(t(lang, Msg::IsoResumeTooLarge), &mb(info.oversized_bytes), &mb(info.size_limit_bytes)),
            vec![(t(lang, Msg::IsoRemoveLimit), Message::Iso(IsoMessage::RemoveSizeLimit))],
        )
    } else if info.can_resume {
        (
            format_1(t(lang, Msg::IsoResumeStopped), &i18n::build_stage(lang, info.stage_reached)),
            vec![(t(lang, Msg::IsoResume), Message::Iso(IsoMessage::Resume)), (t(lang, Msg::IsoRecover), Message::Iso(IsoMessage::Recover))],
        )
    } else {
        return None;
    };
    if !ready {
        actions.clear();
    } else if app.iso.resume_changes(false).is_none() {
        actions.retain(|(_, msg)| matches!(msg, Message::Iso(IsoMessage::Recover)));
    }
    Some(banner(p, Icon::Alert, p.amber, text, actions, None))
}

pub(super) fn iso_studio(app: &App, p: Palette) -> El<'_> {
    let iso = &app.iso;
    let lang = app.language;
    let ready = app.job.is_none();

    let editions: Vec<El<'_>> = iso
        .images
        .iter()
        .map(|image| {
            let active = iso.selected == Some(image.index);
            list_row(
                p,
                Some(check(p, active, Message::Iso(IsoMessage::Edition(image.index)))),
                image.name.as_str(),
                format_3(t(lang, Msg::IsoEditionFormat), &image.index.to_string(), &image.architecture, &image.build),
                space().width(0).into(),
                Some(Message::Iso(IsoMessage::Edition(image.index))),
            )
        })
        .collect();

    let configured = iso.ready();
    let mut export_rows: Vec<El<'_>> = vec![
        container(
            row![
                input(p, r"C:\Output\Windows11.iso", &iso.output, |value| Message::Iso(IsoMessage::Output(value))),
                button(p, t(lang, Msg::Browse), Some(Icon::Folder), Tone::Secondary, Some(Message::Iso(IsoMessage::BrowseOutput))),
                button(p, t(lang, Msg::IsoBuildIso), Some(Icon::Disc), Tone::Primary, (ready && configured && !iso.output.is_empty()).then_some(Message::Iso(IsoMessage::Build))),
            ]
            .spacing(8),
        )
        .padding(ROW_INSET)
        .into(),
        iso_option(p, t(lang, Msg::IsoKeepWork), t(lang, Msg::IsoKeepWorkDetail), IsoFlag::KeepWork, iso.keep_work),
        list_row(
            p,
            None,
            t(lang, Msg::IsoWriteToUsbDrive),
            t(lang, Msg::IsoUsbPartitionDetail),
            button(p, t(lang, Msg::IsoFindDrives), None, Tone::Secondary, Some(Message::Iso(IsoMessage::RefreshDisks))),
            None,
        ),
    ];
    for disk in &iso.disks {
        export_rows.push(list_row(
            p,
            None,
            disk.model.as_str(),
            format_3(t(lang, Msg::IsoDiskFormat), &disk.number.to_string(), &(disk.bytes >> 30).to_string(), &i18n::bus_type(lang, disk.bus)),
            button(p, t(lang, Msg::IsoEraseAndWrite), Some(Icon::Alert), Tone::Destructive, (ready && configured).then_some(Message::Iso(IsoMessage::WriteUsb(disk.number)))),
            None,
        ));
    }

    let mut sections = column![].spacing(16);
    if let Some(resume) = iso_resume(app, p) {
        sections = sections.push(resume);
    }
    sections = sections.push(iso_source(app, p));
    if !editions.is_empty() {
        sections = sections.push(group_titled(p, t(lang, Msg::IsoEditionTitle), editions));
    }
    let (updates, recipe_group) = iso_updates_and_recipe(app, p);
    sections = sections
        .push(iso_mode(app, p))
        .push(iso_groups(app, p))
        .push(iso_options(app, p))
        .push(updates)
        .push(recipe_group)
        .push(group_titled(p, t(lang, Msg::IsoExportTitle), export_rows));
    scroll_area(p, sections)
}
