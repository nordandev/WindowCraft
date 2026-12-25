// Made by Nordan

use super::*;

/// Messages of the System & Gaming Inspector page.
#[derive(Debug, Clone)]
pub enum InspectorPageMessage {
    Tab(InspectorTab),
    Devices(Vec<PciDevice>, Option<TimerResolution>),
    SetMsi(usize, bool),
    SetPriority(usize, InterruptPriority),
    Autoruns(Vec<AutorunEntry>),
    SetAutorun(usize, bool),
    CleanScan,
    CleanResults(Vec<(CleanTarget, ScanResult)>, Vec<OrphanCandidate>),
    CleanToggled(&'static str),
    OrphanToggled(PathBuf),
    CleanRun,
    BenchRun,
    BenchResults(Result<Vec<BenchResult>, String>),
}

impl App {
    pub(super) fn update_inspector_page(&mut self, message: InspectorPageMessage) -> Task<Message> {
        match message {
            InspectorPageMessage::Tab(tab) => {
                self.inspector_tab = tab;
                self.animate(TAB, tab.index() as f64);
                return Task::batch([scroll_page_to_top(), self.load_inspector_tab()]);
            }
            InspectorPageMessage::Devices(devices, timer) => {
                self.devices = devices;
                self.timer = timer;
            }
            InspectorPageMessage::SetMsi(index, enabled) => {
                if let Some(device) = self.devices.get_mut(index) {
                    match gaming::set_msi(&self.engine, device, enabled) {
                        Ok(_) => device.msi_enabled = enabled,
                        Err(error) => self.show_engine_error(&error),
                    }
                }
            }
            InspectorPageMessage::SetPriority(index, priority) => {
                if let Some(device) = self.devices.get_mut(index) {
                    match gaming::set_priority(&self.engine, device, priority) {
                        Ok(_) => device.priority = priority,
                        Err(error) => self.show_engine_error(&error),
                    }
                }
            }
            InspectorPageMessage::Autoruns(entries) => self.autoruns = entries,
            InspectorPageMessage::SetAutorun(index, enabled) => {
                if let Some(entry) = self.autoruns.get_mut(index) {
                    match autoruns::set_enabled_tracked(&self.engine, entry, enabled) {
                        Ok(_) => entry.enabled = enabled,
                        Err(error) => self.show_engine_error(&error),
                    }
                }
            }
            InspectorPageMessage::CleanScan => {
                return self.blocking(
                    |_| {
                        let results: Vec<(CleanTarget, ScanResult)> = cleaner::targets()
                            .into_iter()
                            .map(|target| {
                                let scan = cleaner::scan(&target);
                                (target, scan)
                            })
                            .collect();
                        let names: Vec<String> =
                            packages::installed_programs().into_iter().map(|program| program.name).collect();
                        (results, cleaner::orphan_candidates(&names))
                    },
                    |(results, orphans)| Message::InspectorPage(InspectorPageMessage::CleanResults(results, orphans)),
                );
            }
            InspectorPageMessage::CleanResults(results, orphans) => {
                self.clean_results = results;
                self.orphans = orphans;
                self.selected_orphans.clear();
                self.apply_clean_plan();
            }
            InspectorPageMessage::CleanToggled(id) => toggle(&mut self.clean_selected, id),
            InspectorPageMessage::OrphanToggled(path) => toggle(&mut self.selected_orphans, path),
            InspectorPageMessage::CleanRun => {
                let targets: Vec<CleanTarget> = self
                    .clean_results
                    .iter()
                    .filter(|(target, _)| self.clean_selected.contains(target.id))
                    .map(|(target, _)| target.clone())
                    .collect();
                let orphans: Vec<PathBuf> = self.selected_orphans.iter().cloned().collect();
                let iso_open = !self.iso.images.is_empty();
                let kind = if !iso_open && targets.iter().any(|target| target.id == cleaner::ISO_TARGET) {
                    JobKind::IsoBuild
                } else {
                    JobKind::Other
                };
                let lang = self.language;
                return self.start_job_of_kind(t(lang, Msg::JobCleaningCaches), kind, move |context| {
                    let total = (targets.len() + orphans.len()).max(1) as f32;
                    let mut result = cleaner::CleanResult::default();
                    for (index, target) in targets.iter().enumerate() {
                        context.cancel.check()?;
                        if target.id == cleaner::ISO_TARGET && iso_open {
                            result.skipped += 1;
                            context.progress(
                                index as f32 / total,
                                t(lang, Msg::NoticeIsoWorkFilesSkipped),
                            );
                            continue;
                        }
                        context.progress(index as f32 / total, i18n::clean_target(lang, target).0);
                        result = result.merge(cleaner::clean(target));
                    }
                    for (index, path) in orphans.iter().enumerate() {
                        context.cancel.check()?;
                        context.progress((targets.len() + index) as f32 / total, path.display().to_string());
                        result = result.merge(cleaner::remove_orphan(path));
                    }
                    Ok(actions::cleanup_summary(lang, &result))
                });
            }
            InspectorPageMessage::BenchRun => {
                self.bench_running = true;
                let targets: Vec<Target> = self.catalog.dns.iter().filter_map(Target::from_provider).collect();
                return Task::perform(
                    async move { dns_bench::benchmark(targets, DNS_ROUNDS).await.map_err(|e| e.to_string()) },
                    |value| Message::InspectorPage(InspectorPageMessage::BenchResults(value)),
                );
            }
            InspectorPageMessage::BenchResults(result) => {
                self.bench_running = false;
                match result {
                    Ok(results) => self.show_bench(results),
                    Err(error) => self.show_warning(error),
                }
            }
        }
        Task::none()
    }
}
