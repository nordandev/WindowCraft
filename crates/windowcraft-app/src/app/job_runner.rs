// Made by Nordan
//! Starting the background jobs for the pages and handling their events.

use super::*;

impl App {
    pub(super) fn package_job(&mut self, label: &str, install: bool) -> Task<Message> {
        let manager = self.manager;
        let apps: Vec<windowcraft_config::App> =
            self.selected_apps.iter().filter_map(|id| self.catalog.app(id)).cloned().collect();
        let lang = self.language;
        self.start_queue_job(label, Some(Queue::Apps), move |context| {
            let total = apps.len().max(1) as f32;
            let mut failures = Vec::new();
            for (index, app) in apps.iter().enumerate() {
                context.cancel.check()?;
                context.progress(index as f32 / total, &app.name);
                let outcome = if install {
                    packages::install(manager, app, &context.cancel, &mut |line| context.log(line))
                } else {
                    packages::uninstall(manager, app, &context.cancel, &mut |line| context.log(line))
                };
                if let Err(error) = outcome {
                    failures.push(format!("{}: {error}", app.name));
                }
            }
            if failures.is_empty() {
                Ok(format_1(t(lang, Msg::NoticeApplicationsProcessed), &apps.len().to_string()))
            } else {
                Err(EngineError::Invalid(format_2(t(lang, Msg::NoticeFailures), &failures.len().to_string(), &failures[0])))
            }
        })
    }

    pub(super) fn feature_job(&mut self, label: &str, queue: Option<Queue>, features: Vec<Feature>) -> Task<Message> {
        let engine = self.engine.clone();
        let option = self.fix_modes.get("update").cloned();
        let lang = self.language;
        self.start_queue_job(label, queue, move |context| {
            let total = features.len().max(1) as f32;
            for (index, feature) in features.iter().enumerate() {
                context.progress(index as f32 / total, &feature.name);
                // The scan reports per-stage results and live progress, which
                // the generic operation path has no way to carry.
                if feature.apply.contains(&NativeOp::FixSystemScan) {
                    let results = fixes::system_scan(&context.cancel, |fraction, line| context.progress(fraction, line))?;
                    fixes::require_clean(&results)?;
                    return Ok(fixes::scan_summary(&results));
                }
                engine.apply_feature(feature, option.as_deref(), &context.cancel)?;
            }
            Ok(format_1(t(lang, Msg::NoticeItemsCompleted), &features.len().to_string()))
        })
    }

    pub(super) fn update_mode_job(&mut self, id: String) -> Task<Message> {
        let engine = self.engine.clone();
        let catalog = self.catalog.clone();
        let lang = self.language;
        self.start_job(t(lang, Msg::JobChangingUpdatePolicy), move |_| {
            let mode = catalog.update_mode(&id).ok_or_else(|| EngineError::NotFound(id.clone()))?;
            engine.apply_update_mode(mode)?;
            Ok(format_1(t(lang, Msg::NoticeWindowsUpdatesSetTo), &mode.name))
        })
    }

    /// Builds the image. Without a disk the result is an ISO at the output
    /// path; with one the build stops at the media tree, which then goes to
    /// the USB drive.
    pub(super) fn iso_job(&mut self, disk: Option<(u32, DiskIdentity)>) -> Task<Message> {
        let Some(edition_index) = self.iso.selected else { return Task::none() };
        let profile = self.iso.recipe.options.bundle_apps.then(|| {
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
            let report = builder::build(&request, &work, &catalog, context).map_err(|error| build_error(lang, error))?;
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
                let mut lines = job.map_or_else(Vec::new, |job| job.log.snapshot());
                lines.push(match &outcome {
                    Ok(summary) => summary.clone(),
                    Err(error) => format_1(t(self.language, Msg::NoticeFailedPrefix), &failure_text(self.language, error)),
                });
                if kind != JobKind::ExtensionRun {
                    actions::append_log(&windowcraft_engine::win::local_app_dir().join("windowcraft.log"), &label, &lines);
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
                match outcome {
                    Ok(summary) => self.notice = Some(summary),
                    Err(error) => {
                        self.needs_elevation = error.needs_elevation;
                        self.notice = Some(format!("{label}: {}", failure_text(self.language, &error)));
                        self.notice_failed.clone_from(&self.notice);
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
