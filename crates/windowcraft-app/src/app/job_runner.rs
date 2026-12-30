// Made by Nordan
//! Starting the background jobs for the pages and handling their events.

use super::*;

/// Independent selections can fail separately. A failure to record changes,
/// a request for elevation or cancellation stops the entire job.
pub(super) fn run_batch<'a, T>(
    lang: Language,
    elevated: bool,
    context: &JobContext,
    done: &dyn Fn(&str),
    items: impl ExactSizeIterator<Item = (&'a str, &'a str, T)>,
    mut run: impl FnMut(T) -> EngineResult<()>,
) -> EngineResult<()> {
    let total = items.len() as f32;
    let mut failures = 0;
    let mut first = None;
    for (index, (id, name, item)) in items.enumerate() {
        context.cancel.check()?;
        context.progress(index as f32 / total, name);
        match run(item) {
            Ok(()) => done(id),
            Err(error @ (EngineError::Cancelled | EngineError::Store(_) | EngineError::StoreBusy)) => {
                return Err(error);
            }
            Err(error @ EngineError::NeedsElevation(_)) if !elevated => return Err(error),
            Err(error) => {
                // Win32 also returns access denied for a protected item in an elevated process.
                let detail = match &error {
                    EngineError::NeedsElevation(target) => format_1(t(lang, Msg::ErrAccessDenied), target),
                    _ => i18n::error_text(lang, &error),
                };
                let message = if detail.contains(name) { detail } else { format!("{name}: {detail}") };
                context.log(&message);
                failures += 1;
                first.get_or_insert(message);
            }
        }
    }
    match first {
        Some(message) => Err(batch_failure(lang, failures, message)),
        None => Ok(()),
    }
}

impl App {
    pub(super) fn package_job(&mut self, label: &str, install: bool) -> Task<Message> {
        let manager = self.manager;
        let elevated = self.info.elevated;
        let lang = self.language;
        let mut apps = Vec::with_capacity(self.selected_apps.len());
        let mut unavailable = Vec::new();
        for id in &self.selected_apps {
            let Some(app) = self.catalog.app(id) else {
                self.show_engine_error(&EngineError::NotFound(id.clone()));
                return Task::none();
            };
            if manager.package_id(app).is_none() {
                unavailable.push(app.name.as_str());
            } else {
                apps.push(app.clone());
            }
        }
        if !unavailable.is_empty() {
            self.show_warning(format!("{} ({})", t(lang, Msg::NotAvailableFromSource), unavailable.join(", ")));
            return Task::none();
        }
        if apps.is_empty() {
            return Task::none();
        }
        self.start_tracked_job(label, Some(Queue::Apps), move |context, done| {
            let items = apps.iter().map(|app| (app.id.as_str(), app.name.as_str(), app));
            run_batch(lang, elevated, context, done, items, |app| {
                if install {
                    packages::install(manager, app, &context.cancel, &mut |line| context.log(line))
                } else {
                    packages::uninstall(manager, app, &context.cancel, &mut |line| context.log(line))
                }
            })?;
            Ok(format_1(t(lang, Msg::NoticeApplicationsProcessed), &apps.len().to_string()))
        })
    }

    pub(super) fn feature_job(&mut self, label: &str, queue: Option<Queue>, features: Vec<Feature>) -> Task<Message> {
        let engine = self.engine.clone();
        let option = self.fix_modes.get("update").cloned();
        let elevated = self.info.elevated;
        let lang = self.language;
        self.start_tracked_job(label, queue, move |context, done| {
            if let [feature] = features.as_slice() && feature.apply.contains(&NativeOp::FixSystemScan) {
                let results = fixes::system_scan(&context.cancel, |fraction, line| context.progress(fraction, line))?;
                let summary = fixes::scan_summary(&results);
                context.log(&summary);
                fixes::require_clean(&results)?;
                done(&feature.id);
                return Ok(summary);
            }
            let items = features.iter().map(|feature| (feature.id.as_str(), feature.name.as_str(), feature));
            run_batch(lang, elevated, context, done, items, |feature| {
                engine.apply_feature(feature, option.as_deref(), &context.cancel).map(drop)
            })?;
            Ok(format_1(t(lang, Msg::NoticeItemsCompleted), &features.len().to_string()))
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
        self.start_job_of_kind(t(lang, Msg::JobBuildingMedia), JobKind::IsoBuild, move |context| {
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
                    // Skip taskbar updates within the same visible percentage.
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
                let mut lines = job.map_or_else(Vec::new, |job| job.log.tail(LOG_LINES_SHOWN - 1));
                lines.push(job_summary(self.language, &outcome));
                if kind == JobKind::Dns {
                    if outcome.is_ok() {
                        self.imported.dns = Some(self.dns_choice.clone());
                    } else {
                        self.dns_choice = self.imported.dns.clone().unwrap_or_default();
                    }
                }
                self.last_log_label.clone_from(&label);
                self.last_log = lines;
                if let Some(window) = self.window {
                    platform::taskbar_progress(window, None);
                }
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
                let mut tasks = vec![self.refresh_all()];
                if kind == JobKind::ExtensionChange {
                    tasks.push(self.refresh_extensions());
                }
                // An open session or X-Ray drawer would keep the values from
                // before the job, with an undo button for a change already undone.
                if let Some(id) = self.open_session {
                    tasks.push(self.load_changes(id));
                }
                if let Some(inspected) = self.inspected.clone() {
                    tasks.push(self.load_inspect_rows(inspected));
                }
                if kind == JobKind::IsoBuild {
                    self.iso.resume = builder::resumable(&work_dir());
                }
                Task::batch(tasks)
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::RefCell;

    #[test]
    fn unavailable_items_do_not_block_later_selections() {
        let job = jobs::spawn("partial-batch", |context| {
            let finished = RefCell::new(Vec::new());
            let items = [("a", "Sandbox", false), ("b", "WSL", true), ("c", "NFS", false)];
            let done = |id: &str| finished.borrow_mut().push(id.to_owned());
            let result = run_batch(Language::En, false, context, &done, items.into_iter(), |available| {
                if available { Ok(()) } else { Err(EngineError::NotFound("component".into())) }
            });
            assert_eq!(finished.into_inner(), ["b"]);
            let message = result.unwrap_err().to_string();
            assert!(message.contains('2') && message.contains("Sandbox"), "{message}");
            assert!(context.log.snapshot().iter().any(|line| line.starts_with("NFS: ")));
            Ok(String::new())
        });
        expect_success(job);
    }

    #[test]
    fn access_denied_while_elevated_is_a_failure_of_one_item() {
        let job = jobs::spawn("protected-item", |context| {
            let items = [("a", "App A", false), ("b", "App B", true)];
            let finished = RefCell::new(Vec::new());
            let done = |id: &str| finished.borrow_mut().push(id.to_owned());
            let result = run_batch(Language::En, true, context, &done, items.into_iter(), |allowed| {
                if allowed { Ok(()) } else { Err(EngineError::win32("write", "HKLM", 5)) }
            });
            assert_eq!(finished.into_inner(), ["b"]);
            let message = result.unwrap_err().to_string();
            assert!(message.contains("App A") && message.contains("denied access"), "{message}");
            Ok(String::new())
        });
        expect_success(job);
    }

    #[test]
    fn cancellation_and_session_errors_stop_the_queue() {
        let job = jobs::spawn("stop-batch", |context| {
            for error in [EngineError::NeedsElevation("HKLM".into()), EngineError::StoreBusy, EngineError::Cancelled] {
                let mut failure = Some(error);
                let items = [("a", "A", ()), ("b", "B", ())];
                let done = |_: &str| panic!("no completed items");
                let result = run_batch(Language::En, false, context, &done, items.into_iter(), |()| {
                    Err(failure.take().expect("the next operation must not run"))
                });
                assert!(matches!(result, Err(EngineError::NeedsElevation(_) | EngineError::StoreBusy | EngineError::Cancelled)));
            }
            Ok(String::new())
        });
        expect_success(job);
    }

    fn expect_success(mut job: jobs::JobHandle) {
        while let Some(event) = job.events.blocking_recv() {
            if let JobEvent::Finished { outcome } = event {
                outcome.expect("batch assertions in the worker");
                job.join();
                return;
            }
        }
        panic!("no job result");
    }
}
