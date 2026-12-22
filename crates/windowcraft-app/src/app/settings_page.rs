// Made by Nordan

use super::*;

/// Messages of the Settings page, the drift check schedule and the app's own updates.
#[derive(Debug, Clone)]
pub enum SettingsMessage {
    Language(Language),
    Appearance(Appearance),
    Interval(CheckInterval),
    AfterUpdates(bool),
    /// The outcome and whether the task was made to exist.
    ScheduleApplied(Result<(), String>, bool),
    ScheduleSynced(Result<(), String>, bool),
    CheckDriftNow,
    DriftChecked(Result<Vec<Drift>, String>, String),
    UpdateMode(UpdateMode),
    CheckAppUpdate,
    /// A newer release, or `None` when this build is the newest.
    AppUpdateChecked(Result<Option<Release>, String>),
    DismissAppUpdate,
    InstallAppUpdate,
    /// The checked setup, ready to run.
    AppUpdateDownloaded(Result<PathBuf, String>),
    ShowOnboardingAgain,
    ShowTipsAgain,
}

impl App {
    pub(super) fn update_settings(&mut self, message: SettingsMessage) -> Task<Message> {
        match message {
            SettingsMessage::Appearance(appearance) => self.set_appearance(appearance),
            SettingsMessage::Interval(interval) => {
                self.settings.interval = interval;
                return self.save_schedule();
            }
            SettingsMessage::AfterUpdates(on) => {
                self.settings.after_updates = on;
                return self.save_schedule();
            }
            SettingsMessage::ScheduleSynced(result, wanted) => {
                self.schedule_busy = false;
                self.schedule_error = result.err().map(|error| format_1(t(self.language, Msg::NoticeScheduleFailed), &error));
                if wanted != self.settings.wants_schedule() {
                    return self.save_schedule();
                }
            }
            SettingsMessage::ScheduleApplied(result, wanted) => {
                self.schedule_busy = false;
                self.schedule_error = result.err().map(|error| format_1(t(self.language, Msg::NoticeScheduleFailed), &error));
                if let Some(error) = &self.schedule_error {
                    self.show_warning(error.clone());
                }
                if wanted != self.settings.wants_schedule() {
                    // The choice changed while the task was being written.
                    return self.save_schedule();
                }
            }
            SettingsMessage::CheckDriftNow => {
                return self.blocking(
                    |engine| {
                        let build = sysinfo::query().map(|info| info.full_build()).unwrap_or_default();
                        (engine.detect_drift().map_err(|error| error.to_string()), build)
                    },
                    |(drift, build)| Message::Settings(SettingsMessage::DriftChecked(drift, build)),
                );
            }
            SettingsMessage::DriftChecked(drift, build) => {
                // A failed check is not a clean one: the list and the date stay.
                let drift = match drift {
                    Ok(drift) => drift,
                    Err(error) => {
                        self.show_warning(format_1(t(self.language, Msg::NoticeDriftCheckFailed), &error));
                        return Task::none();
                    }
                };
                if drift.is_empty() {
                    self.show_notice(t(self.language, Msg::NoticeNoDrift).to_owned());
                }
                self.drift = drift;
                self.settings.last_check = windowcraft_engine::snapshot::unix_now();
                if !build.is_empty() {
                    self.settings.last_build = build;
                }
                self.save_settings();
            }
            SettingsMessage::UpdateMode(mode) => {
                let was_off = self.settings.update_mode == UpdateMode::Off;
                self.settings.update_mode = mode;
                if mode == UpdateMode::Off {
                    self.app_update_banner = false;
                    return self.save_schedule();
                }
                let schedule = self.save_schedule();
                if was_off || self.app_update == AppUpdate::NotChecked {
                    return Task::batch([schedule, self.check_app_update()]);
                }
                return schedule;
            }
            SettingsMessage::CheckAppUpdate => return self.check_app_update(),
            SettingsMessage::AppUpdateChecked(result) => {
                self.app_update = match result {
                    Ok(Some(release)) => {
                        self.app_update_banner = true;
                        AppUpdate::Available(release)
                    }
                    Ok(None) => AppUpdate::Newest,
                    Err(error) => AppUpdate::Failed(error),
                };
                // Install mode updates the installed copy unasked, but never
                // in the middle of a job.
                // It tries each version once: when the setup fails or the user
                // declines it, the next start only shows the banner.
                if let AppUpdate::Available(release) = &self.app_update
                    && self.job.is_none() && self.confirm.is_none() && self.queues().next().is_none()
                    && self.settings.auto_install_due(&release.version, app_update::is_installed_copy())
                {
                    self.settings.update_attempted = release.version.clone();
                    self.save_settings();
                    return self.update(Message::Settings(SettingsMessage::InstallAppUpdate));
                }
            }
            SettingsMessage::DismissAppUpdate => self.app_update_banner = false,
            SettingsMessage::InstallAppUpdate => {
                let AppUpdate::Available(release) = &self.app_update else { return Task::none() };
                if self.job.is_some() {
                    self.show_notice(t(self.language, Msg::AppUpdateAfterJob).to_owned());
                    return Task::none();
                }
                let release = release.clone();
                self.app_update = AppUpdate::Downloading(release.clone());
                self.app_update_banner = true;
                let lang = self.language;
                return self.blocking(
                    move |_| {
                        app_update::download_setup(&release, &CancelToken::new())
                            .map_err(|error| i18n::error_text(lang, &error))
                    },
                    |value| Message::Settings(SettingsMessage::AppUpdateDownloaded(value)),
                );
            }
            SettingsMessage::AppUpdateDownloaded(result) => {
                match result {
                    Ok(setup) => {
                        if let AppUpdate::Downloading(release) = &self.app_update {
                            self.app_update = AppUpdate::Available(release.clone());
                        }
                        if self.confirm.is_none() {
                            return self.request_exit(ExitAction::Update(setup));
                        }
                    }
                    Err(error) => self.app_update = AppUpdate::Failed(error),
                }
            }
            // Both buttons are an explicit request, so they also turn guidance
            // on in a window that a deep link opened.
            SettingsMessage::ShowOnboardingAgain => {
                self.settings.onboarding.ask_again();
                self.save_settings();
                self.tip = None;
                self.guided = true;
                self.wizard = Some(Wizard { step: 0, answers: self.settings.onboarding.answers });
            }
            SettingsMessage::ShowTipsAgain => {
                self.guided = true;
                self.settings.onboarding.reset_tips();
                // Tips wait for the questions. Questions that are not on screen
                // count as skipped here, or the tips would never come back.
                if self.settings.onboarding.wants_questions() && self.wizard.is_none() {
                    let answers = self.settings.onboarding.answers;
                    self.settings.onboarding.skip(answers);
                }
                if self.save_settings() {
                    self.show_notice(t(self.language, Msg::NoticeTipsReset).to_owned());
                }
            }
            SettingsMessage::Language(lang) => {
                self.language = lang;
                i18n::set_current(lang);
                match Catalog::load_in(lang.tag()) {
                    Ok(catalog) => {
                        self.catalog = Arc::new(catalog);
                        // Category filters hold the shown names.
                        self.categories.clear();
                        if !self.query.trim().is_empty() {
                            self.hits = windowcraft_config::search(&self.catalog, &self.query, 60);
                        }
                    }
                    Err(error) => self.show_warning(error),
                }
                if let Err(error) = i18n::save_settings_language(lang) {
                    self.show_warning(format_1(t(self.language, Msg::NoticeFailedToSaveSettings), &error));
                }
            }
        }
        Task::none()
    }
}
