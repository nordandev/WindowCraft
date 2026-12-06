// Made by Nordan
//! Messages of the Tweaks & Privacy page and of the tweak controls shown elsewhere.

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
                for id in self.catalog.clone().preset(preset) {
                    self.select_tweak(id.clone());
                }
                self.update_dock();
            }
            TweaksMessage::Clear => {
                self.selected_tweaks.clear();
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
                let needs_warning = self
                    .selected_tweaks
                    .iter()
                    .find(|id| self.catalog.tweak(id).is_some_and(|tweak| tweak.irreversible));
                if let Some(id) = needs_warning {
                    self.confirm = Some(Confirm::IrreversibleTweak(id.clone()));
                    return Task::none();
                }
                return self.apply_selected_tweaks();
            }
            TweaksMessage::Toggle(id, enabled) => {
                if let Some(tweak) = self.find_tweak(&id) {
                    return self.run_items(&tweak.name.clone(), vec![(tweak, TweakAction::Set(enabled))]);
                }
            }
            TweaksMessage::Segment(id, option) => {
                if let Some(tweak) = self.find_tweak(&id) {
                    return self.run_items(&tweak.name.clone(), vec![(tweak, TweakAction::Select(option))]);
                }
            }
            TweaksMessage::Dns(selection) => {
                self.dns_choice = selection.clone();
                let catalog = self.catalog.clone();
                let lang = self.language;
                return self.start_job(t(lang, Msg::JobConfiguringDns), move |_| actions::apply_dns(&catalog, &selection, lang));
            }
            TweaksMessage::RunAction(id) => {
                if let Some(tweak) = self.find_tweak(&id) {
                    return self.run_items(&tweak.name.clone(), vec![(tweak, TweakAction::Apply)]);
                }
            }
            TweaksMessage::Undo(id) => {
                if let Some(tweak) = self.find_tweak(&id) {
                    let engine = self.engine.clone();
                    let lang = self.language;
                    return self.start_job(t(lang, Msg::JobUndoingChange), move |_| {
                        engine.undo_tweak(&tweak)?;
                        Ok(format_1(t(lang, Msg::NoticeRevertedTweak), &tweak.name))
                    });
                }
            }
            TweaksMessage::AppxChecked(id) => {
                toggle(&mut self.selected_appx, id);
                self.update_dock();
            }
            TweaksMessage::AppxDefaults => {
                self.selected_appx = self.catalog.presets.appx_default.iter().cloned().collect();
                self.update_dock();
            }
            TweaksMessage::RemoveAppx => {
                let patterns: Vec<String> = self
                    .selected_appx
                    .iter()
                    .filter_map(|id| self.catalog.appx_package(id))
                    .map(|package| package.package_id.clone())
                    .collect();
                let engine = self.engine.clone();
                let lang = self.language;
                return self.start_queue_job(t(lang, Msg::JobRemovingAppx), Some(Queue::Appx), move |context| {
                    let total = patterns.len().max(1) as f32;
                    for (index, pattern) in patterns.iter().enumerate() {
                        context.progress(index as f32 / total, pattern);
                        engine.native.run(&NativeOp::RemoveAppx { pattern: pattern.clone() }, &context.cancel)?;
                    }
                    Ok(format_1(t(lang, Msg::NoticeRemovedPackages), &patterns.len().to_string()))
                });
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
                let done = Arc::new(std::sync::Mutex::new(Vec::new()));
                let installed = done.clone();
                let busy = self.job.is_some();
                let task = self.start_queue_job(t(lang, Msg::JobInstallingAppx), Some(Queue::Appx), move |context| {
                    let total = packages.len().max(1) as f32;
                    let mut skipped = Vec::new();
                    for (index, (id, name, store)) in packages.iter().enumerate() {
                        context.progress(index as f32 / total, name);
                        let Some(store) = store else {
                            skipped.push(name.as_str());
                            continue;
                        };
                        engine.native.run(&NativeOp::WingetInstall { id: store.clone() }, &context.cancel)?;
                        if let Ok(mut installed) = installed.lock() {
                            installed.push(id.clone());
                        }
                    }
                    let count = packages.len() - skipped.len();
                    let mut notice = format_1(t(lang, Msg::NoticeInstalledPackages), &count.to_string());
                    if !skipped.is_empty() {
                        notice.push_str(". ");
                        notice.push_str(&format_1(t(lang, Msg::NoticeAppxNoStore), &skipped.join(", ")));
                    }
                    Ok(notice)
                });
                if !busy && let Some(job) = &mut self.job {
                    job.done = Some(done);
                }
                return task;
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
                    self.notice = Some(t(self.language, Msg::NoticeAnotherOperationRunning).to_owned());
                } else if let Some(path) = path {
                    match std::fs::read_to_string(&path)
                        .map_err(|error| error.to_string())
                        .and_then(|text| windowcraft_config::import_any(&text, &self.catalog).map_err(|e| e.to_string()))
                    {
                        Ok(resolved) => {
                            let kept = self.apply_loaded_profile(resolved.profile);
                            let mut notice = format_1(t(self.language, Msg::NoticeImported), &path.display().to_string());
                            if kept {
                                notice.push_str(". ");
                                notice.push_str(t(self.language, Msg::NoticeImportedKept));
                            }
                            self.notice = Some(notice);
                        }
                        Err(error) => self.notice = Some(format_1(t(self.language, Msg::NoticeImportFailed), &error)),
                    }
                }
            }
            TweaksMessage::ExportProfile => {
                let path = windowcraft_engine::win::local_app_dir().join("profile.json");
                let text = self.selected_profile().to_json();
                return match std::fs::create_dir_all(windowcraft_engine::win::local_app_dir())
                    .and_then(|()| std::fs::write(&path, text))
                {
                    Ok(()) => {
                        let command = format!("windowcraft.exe --config \"{}\" --run", path.display());
                        self.notice = Some(format_1(t(self.language, Msg::NoticeProfileSavedCopied), &command));
                        iced::clipboard::write(command)
                    }
                    Err(error) => {
                        self.notice = Some(format_1(t(self.language, Msg::NoticeExportFailed), &error.to_string()));
                        Task::none()
                    }
                };
            }
        }
        Task::none()
    }
}
