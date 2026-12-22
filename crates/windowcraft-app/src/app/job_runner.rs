// Made by Nordan
//! Starting the background jobs for the pages and handling their events.

use super::*;

impl App {
    pub(super) fn package_job(&mut self, label: &str, install: bool) -> Task<Message> {
        let manager = self.manager;
        let apps: Vec<windowcraft_config::App> =
            self.selected_apps.iter().filter_map(|id| self.catalog.app(id)).cloned().collect();
        let lang = self.language;
        self.start_tracked_job(label, Some(Queue::Apps), move |context, done| {
            let total = apps.len().max(1) as f32;
            let mut failure_count = 0;
            let mut first_error = None;
            for (index, app) in apps.iter().enumerate() {
                context.cancel.check()?;
                context.progress(index as f32 / total, &app.name);
                let outcome = if install {
                    packages::install(manager, app, &context.cancel, &mut |line| context.log(line))
                } else {
                    packages::uninstall(manager, app, &context.cancel, &mut |line| context.log(line))
                };
                if let Err(error) = outcome {
                    if matches!(error, EngineError::Cancelled) {
                        return Err(error);
                    }
                    let message = format!("{}: {}", app.name, i18n::error_text(lang, &error));
                    context.log(&message);
                    failure_count += 1;
                    first_error.get_or_insert(message);
                } else {
                    done(&app.id);
                }
            }
            if let Some(first) = first_error {
                Err(batch_failure(lang, failure_count, first))
            } else {
                Ok(format_1(t(lang, Msg::NoticeApplicationsProcessed), &apps.len().to_string()))
            }
        })
    }

    pub(super) fn feature_job(&mut self, label: &str, queue: Option<Queue>, features: Vec<Feature>) -> Task<Message> {
        let engine = self.engine.clone();
        let option = self.fix_modes.get("update").cloned();
        let lang = self.language;
        self.start_tracked_job(label, queue, move |context, done| {
            let total = features.len().max(1) as f32;
            let mut scan = None;
            for (index, feature) in features.iter().enumerate() {
                context.cancel.check()?;
                context.progress(index as f32 / total, &feature.name);
                if feature.apply.contains(&NativeOp::FixSystemScan) {
                    let results = fixes::system_scan(&context.cancel, |fraction, line| {
                        context.progress((index as f32 + fraction) / total, line);
                    })?;
                    let summary = fixes::scan_summary(&results);
                    context.log(&summary);
                    fixes::require_clean(&results)?;
                    scan = Some(summary);
                } else {
                    engine.apply_feature(feature, option.as_deref(), &context.cancel)?;
                }
                done(&feature.id);
            }
            Ok(scan.unwrap_or_else(|| format_1(t(lang, Msg::NoticeItemsCompleted), &features.len().to_string())))
        })
    }

    pub(super) fn update_mode_job(&mut self, id: String) -> Task<Message> {
        let engine = self.engine.clone();
        let catalog = self.catalog.clone();
        let lang = self.language;
        self.start_job(t(lang, Msg::JobChangingUpdatePolicy), move |context| {
            let mode = catalog.update_mode(&id).ok_or_else(|| EngineError::NotFound(id.clone()))?;
            let session = engine.apply_update_mode_with_cancel(mode, &context.cancel)?;
            let mut message = format_1(t(lang, Msg::NoticeWindowsUpdatesSetTo), &mode.name);
            if let Some(result) = engine.store.cleanup_result(session)? {
                message.push_str(". ");
                message.push_str(&actions::cleanup_summary(lang, &result));
            }
            Ok(message)
        })
    }

    /// Builds the image. Without a disk the result is an ISO at the output
    /// path; with one the build stops at the media tree, which then goes to
    /// the USB drive.
    pub(super) fn iso_job(&mut self, disk: Option<(u32, DiskIdentity)>) -> Task<Message> {
        if !self.iso.ready() {
            return Task::none();
        }
        let Some(selected) = self.iso.images.iter().find(|image| Some(image.index) == self.iso.selected).cloned() else {
            return Task::none();
        };
        let edition_index = selected.index;
        let updates = self.iso.recipe.updates.iter().map(|path| windowcraft_iso::report::UpdateDigest {
            source: PathBuf::from(path),
            staged: PathBuf::new(),
            sha256: self.iso.update_hashes[path].clone(),
        }).collect();
        let profile = (self.iso.recipe.options.bundle_apps && !self.selected_apps.is_empty()).then(|| {
            let mut profile = Profile::new();
            profile.apps = self.selected_apps.iter().cloned().collect();
            profile
        });
        let request = BuildRequest {
            source_iso: PathBuf::from(&self.iso.path),
            edition_index,
            recipe: self.current_recipe(),
            output: if disk.is_some() { PathBuf::new() } else { PathBuf::from(&self.iso.output) },
            keep_working_files: self.iso.keep_work,
            profile,
        };
        let (work, catalog, lang) = (work_dir(), self.catalog.clone(), self.language);
        self.start_job(t(lang, Msg::JobBuildingMedia), move |context| {
            let report = builder::build_checked(&request, &work, &catalog, context, Some(&selected), updates)
                .map_err(|error| build_error(lang, error))?;
            match disk {
                Some((number, identity)) => {
                    pipeline::write_built_media_to_usb(&work, number, &identity, context).map_err(iso_error)?;
                    Ok(t(lang, Msg::NoticeUsbDriveReady).to_owned())
                }
                None => Ok(built_notice(lang, &report)),
            }
        })
    }

    pub(super) fn on_job_event(&mut self, event: JobEvent) -> Task<Message> {
        match event {
            JobEvent::Progress { fraction, step } => {
                let mut changed = false;
                if let Some(job) = &mut self.job {
                    // The taskbar call needs its own thread, so it only runs
                    // when the visible percentage moves.
                    changed = (job.fraction * 100.0) as u32 != (fraction * 100.0) as u32;
                    job.fraction = fraction;
                    job.step = step;
                }
                if changed && let Some(window) = self.window {
                    platform::taskbar_progress(window, Some(fraction));
                }
                Task::none()
            }
            JobEvent::Finished { outcome } => {
                let mut job = self.job.take();
                let label = job.as_ref().map(|job| job.label.clone()).unwrap_or_default();
                let queue = job.as_ref().and_then(|job| job.queue);
                let kind = job.as_ref().map_or(JobKind::Other, |job| job.kind);
                // Reported items leave the queue whatever the outcome; without
                // a report, a success means everything that was sent.
                let finished: Vec<String> = match job.as_mut() {
                    Some(job) => match &job.done {
                        Some(done) => done.lock().map(|done| done.clone()).unwrap_or_default(),
                        None if outcome.is_ok() => std::mem::take(&mut job.sent),
                        None => Vec::new(),
                    },
                    None => Vec::new(),
                };
                let cancelled = job.as_ref().is_some_and(|job| job.cancel.is_cancelled());
                let mut lines = job.map_or_else(Vec::new, |job| job.log.snapshot());
                lines.push(match &outcome {
                    Ok(summary) => summary.clone(),
                    Err(error) => format_1(t(self.language, Msg::NoticeFailedPrefix), &failure_text(self.language, error)),
                });
                if kind != JobKind::ExtensionRun {
                    actions::append_log(&windowcraft_engine::win::local_app_dir().join("windowcraft.log"), &label, &lines);
                }
                if kind == JobKind::Dns {
                    if outcome.is_ok() {
                        self.imported.dns = Some(self.dns_choice.clone());
                    } else {
                        self.dns_choice = self.imported.dns.clone().unwrap_or_default();
                    }
                }
                if kind == JobKind::ExtensionChange {
                    self.installed_extensions = extensions::installed();
                }
                self.last_log_label.clone_from(&label);
                self.last_log = lines;
                if self.quit_pending {
                    return iced::exit();
                }

                if let Some(queue) = queue {
                    let selection = self.selection_mut(queue);
                    for id in &finished {
                        selection.remove(id);
                    }
                    if queue == Queue::Tweaks {
                        for id in &finished {
                            self.imported.toggles.remove(id);
                            self.imported.segmented.remove(id);
                        }
                    }
                }
                if self.confirm == Some(Confirm::QuitDuringJob) {
                    let pending = self.queues().next().is_some();
                    self.confirm = pending.then_some(Confirm::DiscardQueue(ExitAction::Close));
                }
                match outcome {
                    Ok(summary) if cancelled => self.show_warning(summary),
                    Ok(summary) => self.show_notice(summary),
                    Err(error) => {
                        self.show_warning(format!("{label}: {}", failure_text(self.language, &error)));
                        self.needs_elevation = error.needs_elevation;
                    }
                }
                self.update_dock();
                if let Some(window) = self.window {
                    platform::taskbar_progress(window, None);
                }
                let mut tasks = vec![self.refresh_all()];
                // An open session or X-Ray drawer would keep the values from
                // before the job, with an undo button for a change already undone.
                if let Some(id) = self.open_session {
                    tasks.push(self.load_changes(id));
                }
                if let Some(inspected) = self.inspected.clone() {
                    tasks.push(self.load_inspect_rows(inspected));
                }
                // Any ISO job can leave or finish a build that can be resumed.
                self.iso.resume = builder::resumable(&work_dir());
                Task::batch(tasks)
            }
        }
    }
}
