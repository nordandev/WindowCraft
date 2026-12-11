// Made by Nordan
//! The Extensions page.

use super::*;
use iced::widget::{column, row};

/// One extension from the list: name and version, what it does, who made
/// it, and Install when this computer can run it.
pub(super) fn listing_row<'a>(app: &'a App, p: Palette, listing: &'a Listing) -> El<'a> {
    let lang = app.language;
    let mut lines = column![
        row![body(listing.name(lang.tag()), p.ink), mono(listing.version.as_str(), p.ink_tertiary)]
            .spacing(8)
            .align_y(Alignment::Center),
        caption(listing.summary(lang.tag()), p.ink_secondary),
        caption(format_2(t(lang, Msg::ExtByLine), &listing.author, &listing.license), p.ink_tertiary),
    ]
    .spacing(2)
    .width(Length::Fill);
    let too_old = listing.needs_newer_app(APP_VERSION);
    if too_old {
        lines = lines.push(caption(format_1(t(lang, Msg::ExtNeedsNewerApp), listing.min_app.as_deref().unwrap_or_default()), p.amber));
    } else if listing.download_here().is_none() {
        lines = lines.push(caption(t(lang, Msg::ExtNotForThisPc), p.amber));
    }
    let can_install = app.job.is_none() && !too_old && listing.download_here().is_some();
    let install = small_button(
        p,
        t(lang, Msg::ExtInstall),
        Some(Icon::Download),
        Tone::Primary,
        can_install.then(|| Message::Extension(ExtensionMessage::Install(listing.id.clone()))),
    );
    container(row![lines, install].spacing(16).align_y(Alignment::Center)).width(Length::Fill).padding([10.0, ROW_INSET]).into()
}

/// The list of an installed extension, when it has one.
pub(super) fn choice_list<'a>(app: &'a App, p: Palette, installed: &'a Installed, ui: &'a extensions::Ui) -> Option<El<'a>> {
    let tag = app.language.tag();
    let choices = ui.choices.as_ref()?;
    let options: Vec<Choice> = choices
        .options
        .iter()
        .map(|option| Choice { value: option.value.clone(), label: extensions::localized(&option.label, tag).to_owned() })
        .collect();
    let current = chosen(&options, app.extension_choice(installed).as_deref());
    let id = installed.listing.id.clone();
    let list = select(p, options, current, move |choice: Choice| Message::Extension(ExtensionMessage::Choice(id.clone(), choice.value)));
    Some(row![caption(extensions::localized(&choices.label, tag), p.ink_secondary), list].spacing(8).align_y(Alignment::Center).into())
}

/// Rows of an extension that takes a link: what it does with its list, the
/// link field with its button, the folder it saves into, and its note.
pub(super) fn link_rows<'a>(app: &'a App, p: Palette, installed: &'a Installed, ui: &'a extensions::Ui) -> Vec<El<'a>> {
    let lang = app.language;
    let tag = lang.tag();
    let listing = &installed.listing;
    let Some(link) = ui.link.as_ref() else {
        return Vec::new();
    };
    let text = app.extension_link(&listing.id);
    let accepted = link.accepts(text);
    let id = listing.id.clone();
    let field = text_input(extensions::localized(&link.placeholder, tag), text)
        .on_input(move |value| Message::Extension(ExtensionMessage::Link(id.clone(), value)))
        .on_submit_maybe((app.job.is_none() && accepted).then(|| Message::Extension(ExtensionMessage::Run(listing.id.clone()))))
        .size(12)
        .font(MONO)
        .padding([6.0, 10.0])
        .width(Length::Fill)
        .style(move |_, _| text_input::Style {
            background: p.elevated.into(),
            border: Border { color: p.border, width: 1.0, radius: CONTROL_RADIUS.into() },
            icon: p.ink_secondary,
            placeholder: p.ink_tertiary,
            value: p.ink,
            selection: Color { a: 0.35, ..p.accent },
        });
    let run = (app.job.is_none() && accepted).then(|| Message::Extension(ExtensionMessage::Run(listing.id.clone())));
    let start = button(p, extensions::localized(&ui.button, tag), Some(Icon::Download), Tone::Primary, run);
    let mut entry = column![row![field, start].spacing(8).align_y(Alignment::Center)].spacing(6);
    if !text.trim().is_empty() && !accepted {
        entry = entry.push(caption(t(lang, Msg::ExtLinkRefused), p.amber));
    }
    let browse = small_button(p, t(lang, Msg::Browse), Some(Icon::Folder), Tone::Secondary, app.job.is_none().then_some(Message::Extension(ExtensionMessage::BrowseFolder)));
    let folder = row![
        caption(t(lang, Msg::ExtSaveTo), p.ink_secondary),
        mono(app.save_folder().display().to_string(), p.ink).width(Length::Fill),
        browse,
    ]
    .spacing(8)
    .align_y(Alignment::Center);
    let trailing = choice_list(app, p, installed, ui).unwrap_or_else(|| space().width(0).into());
    let mut rows = vec![
        setting_row(p, extensions::localized(&ui.title, tag), listing.summary(tag), trailing),
        container(entry).width(Length::Fill).padding([10.0, ROW_INSET]).into(),
        container(folder).width(Length::Fill).padding([10.0, ROW_INSET]).into(),
    ];
    if let Some(note) = &ui.note {
        rows.push(note_row(extensions::localized(note, tag), p.ink_tertiary));
    }
    rows
}

/// Rows of an installed extension: its button, its note, and what is
/// installed with Update and Uninstall.
pub(super) fn installed_rows<'a>(app: &'a App, p: Palette, installed: &'a Installed) -> Vec<El<'a>> {
    let lang = app.language;
    let tag = lang.tag();
    let listing = &installed.listing;
    let idle = app.job.is_none();
    let mut rows = Vec::new();
    match &listing.ui {
        Some(ui) if ui.link.is_some() => rows.extend(link_rows(app, p, installed, ui)),
        Some(ui) => {
            let run = idle.then(|| Message::Extension(ExtensionMessage::Run(listing.id.clone())));
            let start = button(p, extensions::localized(&ui.button, tag), Some(Icon::Folder), Tone::Primary, run);
            let trailing: El<'a> = match &ui.choices {
                Some(choices) => {
                    let options: Vec<Choice> = choices
                        .options
                        .iter()
                        .map(|option| Choice { value: option.value.clone(), label: extensions::localized(&option.label, tag).to_owned() })
                        .collect();
                    let current = chosen(&options, app.extension_choice(installed).as_deref());
                    let id = listing.id.clone();
                    let list = select(p, options, current, move |choice: Choice| Message::Extension(ExtensionMessage::Choice(id.clone(), choice.value)));
                    row![caption(extensions::localized(&choices.label, tag), p.ink_secondary), list, start]
                        .spacing(8)
                        .align_y(Alignment::Center)
                        .into()
                }
                None => start,
            };
            rows.push(setting_row(p, extensions::localized(&ui.title, tag), listing.summary(tag), trailing));
            if let Some(note) = &ui.note {
                rows.push(note_row(extensions::localized(note, tag), p.ink_tertiary));
            }
        }
        None => rows.push(setting_row(p, listing.name(tag), listing.summary(tag), space().width(0).into())),
    }
    let update = app
        .available_extension(&listing.id)
        .filter(|newer| newer.is_newer_than(listing) && newer.download_here().is_some() && !newer.needs_newer_app(APP_VERSION));
    let status = match update {
        Some(newer) => format_2(t(lang, Msg::ExtUpdateAvailable), &listing.version, &newer.version),
        None => format_1(t(lang, Msg::ExtInstalledVersion), &listing.version),
    };
    let mut controls = row![caption(status, p.ink_tertiary).width(Length::Fill)].spacing(8).align_y(Alignment::Center);
    if update.is_some() {
        let install = idle.then(|| Message::Extension(ExtensionMessage::Install(listing.id.clone())));
        controls = controls.push(small_button(p, t(lang, Msg::ExtUpdate), Some(Icon::Download), Tone::Primary, install));
    }
    let uninstall = idle.then(|| Message::Extension(ExtensionMessage::Uninstall(listing.id.clone())));
    controls = controls.push(small_button(p, t(lang, Msg::ExtUninstall), Some(Icon::Trash), Tone::Secondary, uninstall));
    rows.push(container(controls).width(Length::Fill).padding([10.0, ROW_INSET]).into());
    rows
}

pub(super) fn extensions_page(app: &App, p: Palette) -> El<'_> {
    let lang = app.language;
    let fetching = app.extensions == ExtensionList::Fetching;
    let (label, icon) = match app.extensions {
        ExtensionList::NotFetched | ExtensionList::Fetching => (t(lang, Msg::ExtFetch), Icon::Download),
        ExtensionList::Fetched(_) | ExtensionList::Failed(_) => (t(lang, Msg::ExtRefresh), Icon::Refresh),
    };
    // One short line with the button, so the list sits on top without
    // pushing the installed extensions down.
    let refresh = small_button(p, label, Some(icon), Tone::Primary, (!fetching).then_some(Message::Extension(ExtensionMessage::Fetch)));
    let mut list = vec![
        container(row![caption(t(lang, Msg::ExtListDetail), p.ink_tertiary).width(Length::Fill), refresh].spacing(16).align_y(Alignment::Center))
            .width(Length::Fill)
            .padding([6.0, ROW_INSET])
            .into(),
    ];
    match &app.extensions {
        ExtensionList::NotFetched => {}
        ExtensionList::Fetching => list.push(note_row(t(lang, Msg::ExtFetching), p.ink_tertiary)),
        ExtensionList::Failed(sentence) => list.push(empty_state(p, Icon::Alert, sentence.as_str(), None)),
        ExtensionList::Fetched(listings) if listings.is_empty() => list.push(empty_state(p, Icon::Layers, t(lang, Msg::ExtNoneYet), None)),
        ExtensionList::Fetched(listings) => {
            let mut shown = listings.iter().filter(|listing| app.installed_extension(&listing.id).is_none()).peekable();
            if shown.peek().is_none() {
                list.push(empty_state(p, Icon::Layers, t(lang, Msg::ExtAllInstalled), None));
            }
            list.extend(shown.map(|listing| listing_row(app, p, listing)));
        }
    }
    let mut page = column![
        container(caption(t(lang, Msg::ExtIntro), p.ink_secondary)).padding(Padding { left: 4.0, ..Padding::ZERO }),
        group_titled(p, t(lang, Msg::ExtListGroup), list),
    ]
    .spacing(16);
    for installed in &app.installed_extensions {
        page = page.push(group_titled(p, installed.listing.name(lang.tag()), installed_rows(app, p, installed)));
    }
    scroll_area(p, page)
}
