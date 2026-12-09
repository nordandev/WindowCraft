// Made by Nordan
//! The Settings page.

use super::*;
use iced::widget::{column, row};

pub(super) fn interval_label(lang: Language, interval: CheckInterval) -> String {
    let msg = match interval {
        CheckInterval::Off => Msg::IntervalOff,
        CheckInterval::Daily => Msg::IntervalDaily,
        CheckInterval::Weekly => Msg::IntervalWeekly,
        CheckInterval::Monthly => Msg::IntervalMonthly,
    };
    t(lang, msg).to_owned()
}

pub(super) fn settings_page(app: &App, p: Palette) -> El<'_> {
    let lang = app.language;
    let mut themes = Row::new().spacing(6);
    for (appearance, msg) in
        [(Appearance::System, Msg::ThemeSystem), (Appearance::Dark, Msg::ThemeDark), (Appearance::Light, Msg::ThemeLight)]
    {
        themes = themes.push(chip(p, t(lang, msg).to_owned(), app.appearance == appearance, Message::Settings(SettingsMessage::Appearance(appearance))));
    }
    let general = vec![
        setting_row(
            p,
            t(lang, Msg::SettingsLanguage),
            t(lang, Msg::SettingsLanguageDetail),
            select(p, Language::ALL.to_vec(), Some(lang), |value| Message::Settings(SettingsMessage::Language(value))),
        ),
        setting_row(p, t(lang, Msg::SettingsTheme), t(lang, Msg::SettingsThemeDetail), themes.into()),
    ];

    let mut intervals = Row::new().spacing(6);
    for interval in CheckInterval::ALL {
        intervals = intervals.push(chip(
            p,
            interval_label(lang, interval),
            app.settings.interval == interval,
            Message::Settings(SettingsMessage::Interval(interval)),
        ));
    }
    let last = if app.settings.last_check == 0 {
        t(lang, Msg::SettingsNeverChecked).to_owned()
    } else {
        format_1(t(lang, Msg::SettingsLastCheck), &relative_time(lang, app.settings.last_check))
    };
    let checks = vec![
        setting_row(p, t(lang, Msg::SettingsInterval), t(lang, Msg::SettingsIntervalDetail), intervals.into()),
        setting_row(
            p,
            t(lang, Msg::SettingsAfterUpdates),
            t(lang, Msg::SettingsAfterUpdatesDetail),
            switch(p, app.settings.after_updates, |value| Message::Settings(SettingsMessage::AfterUpdates(value))),
        ),
        container(
            row![
                body(last, p.ink_secondary).width(Length::Fill),
                button(p, t(lang, Msg::SettingsCheckNow), Some(Icon::Refresh), Tone::Secondary, Some(Message::Settings(SettingsMessage::CheckDriftNow)))
            ]
            .spacing(16)
            .align_y(Alignment::Center),
        )
        .padding([10.0, ROW_INSET])
        .into(),
    ];

    let guide = vec![
        setting_row(
            p,
            t(lang, Msg::SettingsOnboardingAgain),
            t(lang, Msg::SettingsOnboardingAgainDetail),
            button(p, t(lang, Msg::SettingsOnboardingAgainButton), None, Tone::Secondary, Some(Message::Settings(SettingsMessage::ShowOnboardingAgain))),
        ),
        setting_row(
            p,
            t(lang, Msg::SettingsTipsAgain),
            t(lang, Msg::SettingsTipsAgainDetail),
            button(p, t(lang, Msg::SettingsTipsAgainButton), None, Tone::Secondary, Some(Message::Settings(SettingsMessage::ShowTipsAgain))),
        ),
        setting_row(
            p,
            t(lang, Msg::SettingsIntro),
            t(lang, Msg::SettingsIntroDetail),
            switch(p, app.settings.intro, |value| Message::Settings(SettingsMessage::Intro(value))),
        ),
    ];

    let update_status = match &app.app_update {
        AppUpdate::NotChecked => t(lang, Msg::AppUpdateNotChecked).to_owned(),
        AppUpdate::Checking => t(lang, Msg::AppUpdateChecking).to_owned(),
        AppUpdate::Newest => format_1(t(lang, Msg::AppUpdateNewest), APP_VERSION),
        AppUpdate::Available(release) => format_2(t(lang, Msg::AppUpdateAvailable), &release.version, APP_VERSION),
        AppUpdate::Downloading(release) => format_1(t(lang, Msg::AppUpdateDownloading), &release.version),
        AppUpdate::Failed(error) => format_1(t(lang, Msg::AppUpdateFailed), error),
    };
    let mut update_row = row![body(update_status, p.ink_secondary).width(Length::Fill)].spacing(16).align_y(Alignment::Center);
    if let AppUpdate::Available(release) = &app.app_update {
        let (label, message) = update_action(lang, release);
        update_row = update_row.push(button(p, label, None, Tone::Primary, Some(message)));
    }
    let busy = matches!(app.app_update, AppUpdate::Checking | AppUpdate::Downloading(_));
    update_row = update_row.push(button(
        p,
        t(lang, Msg::SettingsCheckNow),
        Some(Icon::Refresh),
        Tone::Secondary,
        (!busy).then_some(Message::Settings(SettingsMessage::CheckAppUpdate)),
    ));
    let mut modes = Row::new().spacing(6);
    for (mode, msg) in
        [(UpdateMode::Off, Msg::UpdateModeOff), (UpdateMode::Notify, Msg::UpdateModeNotify), (UpdateMode::Install, Msg::UpdateModeInstall)]
    {
        modes = modes.push(chip(p, t(lang, msg).to_owned(), app.settings.update_mode == mode, Message::Settings(SettingsMessage::UpdateMode(mode))));
    }

    // The addresses are not translated, so the buttons show them as they are.
    let about = vec![
        setting_row(p, t(lang, Msg::SettingsVersion), t(lang, Msg::MadeBy), mono(APP_VERSION, p.ink_secondary).size(13).into()),
        setting_row(p, t(lang, Msg::SettingsAppUpdates), t(lang, Msg::SettingsAppUpdatesDetail), modes.into()),
        container(update_row).padding([10.0, ROW_INSET]).into(),
        setting_row(
            p,
            t(lang, Msg::SettingsSupport),
            t(lang, Msg::SettingsSupportDetail),
            button(p, SUPPORT_EMAIL, None, Tone::Secondary, Some(Message::Launch(format!("mailto:{SUPPORT_EMAIL}")))),
        ),
        setting_row(
            p,
            t(lang, Msg::SettingsWebsite),
            t(lang, Msg::SettingsWebsiteDetail),
            button(p, "windowcraft.dev", None, Tone::Secondary, Some(Message::Launch(WEBSITE_URL.to_owned()))),
        ),
    ];

    scroll_area(
        p,
        column![
            group_titled(p, t(lang, Msg::SettingsGeneral), general),
            group_titled(p, t(lang, Msg::SettingsDriftGroup), checks),
            group_titled(p, t(lang, Msg::SettingsGuideGroup), guide),
            group_titled(p, t(lang, Msg::SettingsAboutGroup), about),
        ]
        .spacing(16),
    )
}
