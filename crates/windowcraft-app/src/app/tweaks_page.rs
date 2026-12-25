// Made by Nordan

use super::*;

/// Messages of the Tweaks & Privacy page and of the tweak controls shown elsewhere.
#[derive(Debug, Clone)]
pub enum TweaksMessage {
    Tab(TweakTab),
    Checked(String),
    Preset(PresetName),
    Clear,
    DetectApplied,
    Detected(BTreeMap<String, Detection>, BTreeMap<String, String>),
    Apply,
    Toggle(String, bool),
    Segment(String, String),
    Dns(String),
    RunAction(String),
    Undo(String),
    AppxChecked(String),
    AppxDefaults,
    RemoveAppx,
    InstallAppx,
    ImportProfile,
    ProfilePicked(Option<PathBuf>),
    ExportProfile,
}

impl App {
    pub(super) fn run_action(&mut self, id: &str) -> Task<Message> {
        if let Some(tweak) = self.find_tweak(id)
            && tweak.kind == TweakKind::Action && !tweak.is_retired()
        {
            return self.run_items(&tweak.name.clone(), vec![(tweak.clone(), TweakAction::Apply)]);
        }
        Task::none()
    }

    pub(super) fn remove_appx(&mut self, ids: Vec<String>) -> Task<Message> {
        if !self.selected_appx.iter().eq(ids.iter()) {
            return Task::none();
        }
        let packages: Vec<_> = ids.iter()
            .filter_map(|id| self.catalog.appx_package(id))
            .filter(|package| !package.is_protected())
            .map(|p| (p.id.clone(), p.package_id.clone()))
            .collect();
        let engine = self.engine.clone();
        let lang = self.language;
        self.start_tracked_job(t(lang, Msg::JobRemovingAppx), Some(Queue::Appx), move |context, done| {
            let total = packages.len().max(1) as f32;
            let (mut removed, mut deprovisioned) = (0, 0);
            for (index, (id, pattern)) in packages.iter().enumerate() {
                context.progress(index as f32 / total, pattern);
                let report = engine.native.remove_appx(pattern, &context.cancel)?;
                removed += report.removed;
                deprovisioned += report.deprovisioned;
                context.log(format!("{pattern}: {} removed, {} deprovisioned", report.removed, report.deprovisioned));
                done(id);
            }
            Ok(format_2(t(lang, Msg::NoticeRemovedPackages), &removed.to_string(), &deprovisioned.to_string()))
        })
    }

    pub(super) fn update_tweaks(&mut self, message: TweaksMessage) -> Task<Message> {
        match message {
            TweaksMessage::Tab(tab) => {
                self.tab = tab;
                self.animate(TAB, tab.index() as f64);
                self.update_dock();
                return scroll_page_to_top();
            }
            TweaksMessage::Checked(id) => {
                if self.selected_tweaks.contains(&id) {
                    self.selected_tweaks.remove(&id);
                } else {
                    self.select_tweak(id);
                }
                self.update_dock();
            }
            TweaksMessage::Preset(preset) => {
                self.selected_tweaks.clear();
                self.imported.tweaks.clear();
                self.imported.toggles.clear();
                self.imported.segmented.clear();
                for id in self.catalog.clone().preset(preset) {
                    self.select_tweak(id.clone());
                }
                self.skip_unavailable();
                self.update_dock();
            }
            TweaksMessage::Clear => {
                self.selected_tweaks.clear();
                self.imported.tweaks.clear();
                self.imported.toggles.clear();
                self.imported.segmented.clear();
                self.update_dock();
            }
            TweaksMessage::DetectApplied => {
                self.select_applied = true;
                return self.refresh_detection();
            }
            TweaksMessage::Detected(states, options) => {
                self.detections = states;
                self.options = options;
                self.skip_unavailable();
                if std::mem::take(&mut self.select_applied) {
                    let applied = self.detections.iter().filter(|(_, state)| **state == Detection::Applied);
                    let catalog = &self.catalog;
                    self.selected_tweaks = applied
                        .filter(|(id, _)| catalog.tweak(id).is_some_and(|tweak| tweak.kind == TweakKind::Check))
                        .map(|(id, _)| id.clone())
                        .collect();
                    self.update_dock();
                }
            }
            TweaksMessage::Apply => {
                let warnings = self.warnings();
                self.confirm = Some(match warnings.as_slice() {
                    [] => return self.apply_selected_tweaks(),
                    [id] => Confirm::IrreversibleTweak(id.clone()),
                    _ => Confirm::ReviewTweaks(warnings),
                });
            }
            TweaksMessage::Toggle(id, enabled) => {
                if let Some(tweak) = self.find_tweak(&id).cloned() {
                    return self.run_items_for(&tweak.name.clone(), Some(Queue::Tweaks), vec![(tweak, TweakAction::Set(enabled))]);
                }
            }
            TweaksMessage::Segment(id, option) => {
                if let Some(tweak) = self.find_tweak(&id).cloned() {
                    return self.run_items_for(&tweak.name.clone(), Some(Queue::Tweaks), vec![(tweak, TweakAction::Select(option))]);
                }
            }
            TweaksMessage::Dns(selection) => {
                if self.job.is_some() {
                    return Task::none();
                }
                self.dns_choice = selection.clone();
                let catalog = self.catalog.clone();
                let lang = self.language;
                return self.start_job_of_kind(t(lang, Msg::JobConfiguringDns), JobKind::Dns, move |context| {
                    actions::apply_dns_with_cancel(&catalog, &selection, lang, &context.cancel)
                });
            }
            TweaksMessage::RunAction(id) => {
                if self.catalog.tweak(&id).is_some_and(Tweak::requires_confirmation) {
                    self.confirm = Some(Confirm::RunAction(id));
                } else {
                    return self.run_action(&id);
                }
            }
            TweaksMessage::Undo(id) => {
                if let Some(tweak) = self.find_tweak(&id).cloned() {
                    let engine = self.engine.clone();
                    let lang = self.language;
                    return self.start_job(t(lang, Msg::JobUndoingChange), move |_| {
                        engine.undo_tweak(&tweak)?;
                        Ok(format_1(t(lang, Msg::NoticeRevertedTweak), &tweak.name))
                    });
                }
            }
            TweaksMessage::AppxChecked(id) => {
                if self.catalog.appx_package(&id).is_none_or(|p| p.is_protected()) {
                    return Task::none();
                }
                toggle(&mut self.selected_appx, id);
                self.update_dock();
            }
            TweaksMessage::AppxDefaults => {
                self.selected_appx = self.catalog.presets.appx_default.iter().cloned().collect();
                self.update_dock();
            }
            TweaksMessage::RemoveAppx => {
                self.confirm = Some(Confirm::RemoveAppx(self.selected_appx.iter().cloned().collect()));
            }
            TweaksMessage::InstallAppx => {
                let packages: Vec<(String, String, Option<String>)> = self
                    .selected_appx
                    .iter()
                    .filter_map(|id| self.catalog.appx_package(id))
                    .map(|package| (package.id.clone(), package.name.clone(), package.store_id.clone()))
                    .collect();
                let engine = self.engine.clone();
                let lang = self.language;
                // Only installed packages leave the selection. A package with no
                // Store id cannot be installed and stays ticked.
                return self.start_tracked_job(t(lang, Msg::JobInstallingAppx), Some(Queue::Appx), move |context, done| {
                    let total = packages.len().max(1) as f32;
                    let mut skipped = Vec::new();
                    for (index, (id, name, store)) in packages.iter().enumerate() {
                        context.progress(index as f32 / total, name);
                        let Some(store) = store else {
                            skipped.push(name.as_str());
                            continue;
                        };
                        engine.native.run(&NativeOp::WingetInstall { id: format!("msstore:{store}") }, &context.cancel)?;
                        done(id);
                    }
                    let count = packages.len() - skipped.len();
                    let mut notice = format_1(t(lang, Msg::NoticeInstalledPackages), &count.to_string());
                    if !skipped.is_empty() {
                        notice.push_str(". ");
                        notice.push_str(&format_1(t(lang, Msg::NoticeAppxNoStore), &skipped.join(", ")));
                    }
                    Ok(notice)
                });
            }
            TweaksMessage::ImportProfile => {
                return Task::perform(
                    platform::pick_open_file(
                        t(self.language, Msg::DialogImportConfigTitle),
                        t(self.language, Msg::DialogJsonProfilesLabel),
                        "*.json",
                    ),
                    |value| Message::Tweaks(TweaksMessage::ProfilePicked(value)),
                );
            }
            TweaksMessage::ProfilePicked(path) => {
                // A job that ends unticks what it applied from the imported
                // choices, so a new import during it would lose those ids.
                if path.is_some() && self.job.is_some() {
                    self.show_warning(t(self.language, Msg::NoticeAnotherOperationRunning).to_owned());
                } else if let Some(path) = path {
                    match std::fs::read_to_string(&path)
                        .map_err(|error| error.to_string())
                        .and_then(|text| windowcraft_config::import_any(&text, &self.catalog).map_err(|e| e.to_string()))
                    {
                        Ok(resolved) => {
                            self.dismiss_notice();
                            let kept = self.apply_loaded_profile(resolved);
                            let mut notice = format_1(t(self.language, Msg::NoticeImported), &path.display().to_string());
                            if let Some(skipped) = self.notice.take() {
                                notice.push_str(". ");
                                notice.push_str(&skipped);
                            }
                            if kept {
                                notice.push_str(". ");
                                notice.push_str(t(self.language, Msg::NoticeImportedKept));
                            }
                            self.notice = Some(notice);
                        }
                        Err(error) => self.show_warning(format_1(t(self.language, Msg::NoticeImportFailed), &error)),
                    }
                }
            }
            TweaksMessage::ExportProfile => {
                let path = windowcraft_engine::win::local_app_dir().join("profile.json");
                let text = self.selected_profile().to_json();
                return match std::fs::create_dir_all(windowcraft_engine::win::local_app_dir())
                    .map_err(|error| error.to_string())
                    .and_then(|()| windowcraft_engine::atomicfs::replace(&path, text.as_bytes()).map_err(|error| error.to_string()))
                {
                    Ok(()) => {
                        let command = format!("windowcraft.exe --config \"{}\" --run", path.display());
                        self.show_notice(format_1(t(self.language, Msg::NoticeProfileSavedCopied), &command));
                        iced::clipboard::write(command)
                    }
                    Err(error) => {
                        self.show_warning(format_1(t(self.language, Msg::NoticeExportFailed), &error));
                        Task::none()
                    }
                };
            }
        }
        Task::none()
    }
}
