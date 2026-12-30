// Made by Nordan
//! ISO Builder: picking, downloading and opening an image, the build options, the build and the USB write.

use super::*;
use std::path::Path;

/// Messages of the ISO Builder page.
#[derive(Debug, Clone)]
pub enum IsoMessage {
    Path(String),
    Browse,
    Picked(Option<PathBuf>),
    DownloadUrl(String),
    DownloadHash(String),
    Download,
    MsArch(msdownload::Arch),
    MsFetch,
    MsFetched(Result<msdownload::Release, String>),
    MsLanguage(String),
    MsDownload,
    Open,
    Images(u64, Result<Vec<ImageInfo>, String>),
    Edition(u32),
    Mode(Mode),
    StartFrom(IsoStart),
    Group(String, bool),
    DisableOnly(String, bool),
    Flag(IsoFlag, bool),
    Compression(Compression),
    SizeLimit(String),
    AddUpdates,
    UpdatesPicked(Vec<PathBuf>),
    UpdateHashes(u64, Vec<(String, Result<String, String>)>),
    RemoveUpdate(usize),
    SaveRecipe,
    RecipeSaveTo(Option<PathBuf>),
    LoadRecipe,
    RecipeLoadFrom(Option<PathBuf>),
    ExportInventory,
    InventoryTo(Option<PathBuf>),
    Output(String),
    BrowseOutput,
    OutputPicked(Option<PathBuf>),
    Build,
    Resume,
    RemoveSizeLimit,
    Recover,
    RefreshDisks,
    Disks(Vec<DiskFacts>),
    WriteUsb(u32),
}

fn download_notice(expected: Option<&str>) -> Msg {
    if expected.is_some_and(|s| !s.trim().is_empty()) { Msg::NoticeDownloadVerified } else { Msg::NoticeDownloadUnverified }
}

impl IsoState {
    fn clear_editions(&mut self) {
        self.image_request = self.image_request.wrapping_add(1);
        self.images.clear();
        self.selected = None;
        self.opening = false;
    }

    pub(super) fn set_source(&mut self, path: String) {
        self.clear_editions();
        self.preferred_edition.clear();
        self.path = path;
    }

    pub(super) fn choose_edition(&mut self) {
        let image = if self.preferred_edition.is_empty() {
            pipeline::default_edition(&self.images)
        } else {
            self.images.iter().find(|image| image.edition == self.preferred_edition)
        };
        self.selected = image.map(|image| image.index);
    }

    pub fn ready(&self) -> bool {
        !self.opening && self.images.iter().any(|image| Some(image.index) == self.selected)
            && self.recipe.updates.iter().all(|path| self.update_hashes.contains_key(path))
    }

    pub(crate) fn resume_changes(&self, remove_size_limit: bool) -> Option<ResumeChanges> {
        let info = self.resume.as_ref().filter(|info| info.can_resume)?;
        let output = PathBuf::from(&self.output);
        if output.as_os_str().is_empty() && !info.output.as_os_str().is_empty() {
            return None;
        }
        Some(ResumeChanges {
            output: (output != info.output).then_some(output),
            keep_working_files: Some(self.keep_work),
            compression: Some(self.recipe.compression),
            remove_size_limit,
        })
    }
}

impl App {
    fn can_export(&mut self, path: &Path, extension: &str) -> bool {
        let output = Path::new(&self.iso.output);
        let report = (!output.as_os_str().is_empty()).then(|| windowcraft_iso::report::report_path_for_iso(output));
        let inputs = [Path::new(&self.iso.path), output].into_iter()
            .filter(|path| !path.as_os_str().is_empty())
            .chain(report.as_deref())
            .chain(self.iso.recipe.updates.iter().map(Path::new));
        if windowcraft_iso::preflight::check_export(&work_dir(), inputs, path, extension).is_err() {
            self.show_warning(format_1(t(self.language, Msg::NoticeExportLocation), &format!(".{extension}")));
            return false;
        }
        true
    }

    fn hash_updates(&mut self) -> Task<Message> {
        self.iso.update_request = self.iso.update_request.wrapping_add(1);
        let request = self.iso.update_request;
        let pending: Vec<_> = self.iso.recipe.updates.iter()
            .filter(|path| !self.iso.update_hashes.contains_key(*path)).cloned().collect();
        if pending.is_empty() {
            return Task::none();
        }
        self.blocking(move |_| pending.into_iter().map(|path| {
            let hash = windowcraft_engine::download::sha256_file(Path::new(&path)).map_err(|e| e.to_string());
            (path, hash)
        }).collect(), move |result| Message::Iso(IsoMessage::UpdateHashes(request, result)))
    }

    pub(super) fn update_iso(&mut self, message: IsoMessage) -> Task<Message> {
        match message {
            IsoMessage::Path(path) => self.iso.set_source(path),
            IsoMessage::Browse => {
                return Task::perform(
                    platform::pick_open_file(
                        t(self.language, Msg::DialogSelectIsoTitle),
                        t(self.language, Msg::DialogIsoImagesLabel),
                        "*.iso",
                    ),
                    |value| Message::Iso(IsoMessage::Picked(value)),
                );
            }
            IsoMessage::Picked(path) => {
                if let Some(path) = path {
                    self.iso.set_source(path.display().to_string());
                }
            }
            IsoMessage::DownloadUrl(url) => self.iso.url = url,
            IsoMessage::DownloadHash(hash) => self.iso.hash = hash,
            IsoMessage::Download => {
                let (url, hash) = (self.iso.url.clone(), self.iso.hash.trim().to_owned());
                let destination = work_dir().join("Win11.iso");
                self.iso.set_source(destination.display().to_string());
                let lang = self.language;
                return self.start_job(t(lang, Msg::JobDownloadingWin11), move |context| {
                    let hash = (!hash.is_empty()).then_some(hash);
                    pipeline::download_iso(&url, &destination, hash.as_deref(), context)
                        .map_err(iso_error)?;
                    Ok(t(lang, download_notice(hash.as_deref())).to_owned())
                });
            }
            IsoMessage::MsArch(arch) => {
                if self.iso.ms_arch != arch {
                    self.iso.ms_arch = arch;
                    self.iso.ms_release = None;
                    self.iso.ms_language = None;
                }
            }
            IsoMessage::MsFetch => {
                let (arch, lang) = (self.iso.ms_arch, self.language);
                return self.blocking(
                    move |_| msdownload::fetch_release(arch).map_err(|error| microsoft_error(lang, &error)),
                    |value| Message::Iso(IsoMessage::MsFetched(value)),
                );
            }
            IsoMessage::MsFetched(result) => match result {
                Ok(release) => {
                    let tag = msdownload::ui_language_tag();
                    self.iso.ms_language =
                        msdownload::match_language(&release, &tag).map(|language| language.sku_id.clone());
                    self.iso.ms_release = Some(release);
                }
                Err(sentence) => self.show_warning(sentence),
            },
            IsoMessage::MsLanguage(sku) => self.iso.ms_language = Some(sku),
            IsoMessage::MsDownload => {
                let Some(release) = self.iso.ms_release.clone() else { return Task::none() };
                let Some(language) = self
                    .iso
                    .ms_language
                    .as_ref()
                    .and_then(|sku| release.languages.iter().find(|language| &language.sku_id == sku))
                    .cloned()
                else {
                    return Task::none();
                };
                let arch = self.iso.ms_arch;
                let destination = work_dir().join("Win11.iso");
                self.iso.set_source(destination.display().to_string());
                let lang = self.language;
                return self.start_job(t(lang, Msg::JobDownloadingWin11), move |context| {
                    let link = msdownload::fetch_link(&release, &language, arch)
                        .map_err(|error| EngineError::Message(microsoft_error(lang, &error)))?;
                    msdownload::download_official(&link, &destination, context).map_err(iso_error)?;
                    Ok(t(lang, download_notice(link.sha256.as_deref())).to_owned())
                });
            }
            IsoMessage::Open => {
                self.iso.clear_editions();
                self.iso.opening = true;
                let request = self.iso.image_request;
                let iso = PathBuf::from(&self.iso.path);
                return self.blocking(
                    move |_| pipeline::read_editions(&iso).map_err(|error| error.to_string()),
                    move |value| Message::Iso(IsoMessage::Images(request, value)),
                );
            }
            IsoMessage::Images(request, result) => {
                if request != self.iso.image_request || !self.iso.opening {
                    return Task::none();
                }
                self.iso.opening = false;
                match result {
                    Ok(images) => {
                        self.iso.images = images;
                        self.iso.choose_edition();
                    }
                    Err(error) => self.show_warning(error),
                }
            }
            IsoMessage::Edition(index) => {
                if self.iso.images.iter().any(|image| image.index == index) {
                    self.iso.selected = Some(index);
                    self.iso.preferred_edition.clear();
                }
            }
            IsoMessage::Mode(mode) => {
                if mode == Mode::Custom && self.iso.recipe.mode != Mode::Custom {
                    // Custom starts from the groups the page showed a moment ago.
                    self.iso.recipe.groups = preset_ids(self.iso.recipe.mode);
                    self.iso.recipe.base = None;
                } else if mode != Mode::Custom && mode != self.iso.recipe.mode {
                    self.iso.recipe.disable_only = recipe::preset_disable_only(mode);
                }
                self.iso.recipe.mode = mode;
            }
            IsoMessage::StartFrom(start) => {
                let base = match start {
                    IsoStart::Nothing => Mode::Custom,
                    IsoStart::Lite => Mode::Lite,
                    IsoStart::Core => Mode::Core,
                };
                self.iso.recipe.groups = preset_ids(base);
                self.iso.recipe.base = None;
                self.iso.recipe.disable_only = recipe::preset_disable_only(base);
            }
            IsoMessage::Group(id, on) => {
                // A change to a Lite or Core list makes the build Custom.
                if self.iso.recipe.mode != Mode::Custom {
                    self.iso.recipe.groups = preset_ids(self.iso.recipe.mode);
                    self.iso.recipe.mode = Mode::Custom;
                    self.iso.recipe.base = None;
                }
                self.iso.recipe.groups.retain(|group| *group != id);
                if on {
                    self.iso.recipe.groups.push(id);
                } else {
                    self.iso.recipe.disable_only.retain(|group| *group != id);
                }
                sort_by_catalog(&mut self.iso.recipe.groups);
            }
            IsoMessage::DisableOnly(id, on) => {
                self.iso.recipe.disable_only.retain(|group| *group != id);
                if on {
                    self.iso.recipe.disable_only.push(id);
                    sort_by_catalog(&mut self.iso.recipe.disable_only);
                }
            }
            IsoMessage::Flag(IsoFlag::KeepWork, value) => self.iso.keep_work = value,
            IsoMessage::Flag(flag, value) => {
                let options = &mut self.iso.recipe.options;
                match flag {
                    IsoFlag::CompactInstall => options.compact_installation = value,
                    IsoFlag::Turbo => options.turbo = value,
                    IsoFlag::RemoveRedundant => options.remove_redundant_data = value,
                    IsoFlag::OmitNetfx3 => options.omit_netfx3_payload = value,
                    IsoFlag::EnableNetfx3 => options.enable_netfx3 = value,
                    IsoFlag::ShrinkBoot => options.shrink_boot_image = value,
                    IsoFlag::LocalAccount => options.prefer_local_account = value,
                    IsoFlag::DarkMode => options.dark_mode = value,
                    IsoFlag::PauseUpdates => options.pause_updates_during_oobe = value,
                    IsoFlag::InjectDrivers => options.inject_drivers = value,
                    IsoFlag::BundleApps => options.bundle_apps = value,
                    IsoFlag::KeepWork => {}
                }
            }
            IsoMessage::Compression(compression) => self.iso.recipe.compression = compression,
            IsoMessage::SizeLimit(text) => self.iso.size_limit = text.chars().filter(char::is_ascii_digit).take(6).collect(),
            IsoMessage::AddUpdates => {
                return Task::perform(
                    platform::pick_open_files(
                        t(self.language, Msg::DialogSelectUpdatesTitle).to_owned(),
                        t(self.language, Msg::DialogUpdatesLabel).to_owned(),
                        "*.cab;*.msu".to_owned(),
                    ),
                    |value| Message::Iso(IsoMessage::UpdatesPicked(value)),
                );
            }
            IsoMessage::UpdatesPicked(paths) => {
                for path in paths {
                    let path = path.display().to_string();
                    if !self.iso.recipe.updates.contains(&path) {
                        self.iso.recipe.updates.push(path);
                    }
                }
                return self.hash_updates();
            }
            IsoMessage::UpdateHashes(request, hashes) => {
                if request == self.iso.update_request {
                    for (path, hash) in hashes {
                        match hash {
                            Ok(value) => { self.iso.update_hashes.insert(path, value); }
                            Err(error) => self.show_warning(format!("{path}\n{error}")),
                        }
                    }
                }
            }
            IsoMessage::RemoveUpdate(index) => {
                if index < self.iso.recipe.updates.len() {
                    let path = self.iso.recipe.updates.remove(index);
                    self.iso.update_hashes.remove(&path);
                    return self.hash_updates();
                }
            }
            IsoMessage::SaveRecipe => {
                return Task::perform(
                    platform::pick_save_file(t(self.language, Msg::DialogSaveRecipeTitle), "windowcraft-recipe.json"),
                    |value| Message::Iso(IsoMessage::RecipeSaveTo(value)),
                );
            }
            IsoMessage::RecipeSaveTo(path) => {
                if let Some(path) = path && self.can_export(&path, "json") {
                    let text = recipe::save(&self.current_recipe());
                    match windowcraft_engine::atomicfs::atomic_write(&path, text.as_bytes()) {
                        Ok(()) => self.show_notice(format_1(t(self.language, Msg::NoticeRecipeSaved), &path.display().to_string())),
                        Err(error) => self.show_engine_error(&error),
                    }
                }
            }
            IsoMessage::LoadRecipe => {
                return Task::perform(
                    platform::pick_open_file(
                        t(self.language, Msg::DialogOpenRecipeTitle),
                        t(self.language, Msg::DialogRecipeLabel),
                        "*.json",
                    ),
                    |value| Message::Iso(IsoMessage::RecipeLoadFrom(value)),
                );
            }
            IsoMessage::RecipeLoadFrom(path) => {
                if let Some(path) = path {
                    let loaded = std::fs::read_to_string(&path)
                        .map_err(|error| error.to_string())
                        .and_then(|text| recipe::load(&text).map_err(|error| error.to_string()));
                    match loaded {
                        Ok(loaded) => {
                            self.apply_recipe(loaded);
                            self.show_notice(format_1(t(self.language, Msg::NoticeRecipeLoaded), &path.display().to_string()));
                            return self.hash_updates();
                        }
                        Err(error) => self.show_warning(format_1(t(self.language, Msg::NoticeRecipeInvalid), &error)),
                    }
                }
            }
            IsoMessage::ExportInventory => {
                return Task::perform(
                    platform::pick_save_file(t(self.language, Msg::DialogSaveInventoryTitle), "windows-components.txt"),
                    |value| Message::Iso(IsoMessage::InventoryTo(value)),
                );
            }
            IsoMessage::InventoryTo(path) => {
                let (Some(path), Some(index)) = (path, self.iso.selected) else { return Task::none() };
                if !self.can_export(&path, "txt") {
                    return Task::none();
                }
                let Some(expected) = self.iso.images.iter().find(|image| image.index == index).cloned() else {
                    return Task::none();
                };
                let (iso, work, lang) = (PathBuf::from(&self.iso.path), work_dir(), self.language);
                return self.start_job(t(lang, Msg::JobExportingInventory), move |context| {
                    windowcraft_iso::inventory::export_inventory_checked(&iso, index, &work, &path, context, Some(&expected))
                        .map_err(|error| build_error(lang, error))?;
                    Ok(format_1(t(lang, Msg::NoticeInventoryWritten), &path.display().to_string()))
                });
            }
            IsoMessage::Output(path) => self.iso.output = path,
            IsoMessage::BrowseOutput => {
                return Task::perform(
                    platform::pick_save_file(t(self.language, Msg::DialogSaveIsoTitle), "Windows11-WindowCraft.iso"),
                    |value| Message::Iso(IsoMessage::OutputPicked(value)),
                );
            }
            IsoMessage::OutputPicked(path) => {
                if let Some(path) = path {
                    self.iso.output = path.display().to_string();
                }
            }
            IsoMessage::Build => return self.request_iso_build(None),
            IsoMessage::Resume | IsoMessage::RemoveSizeLimit => {
                let remove = matches!(message, IsoMessage::RemoveSizeLimit);
                if let Some(changes) = self.iso.resume_changes(remove) {
                    self.confirm = Some(Confirm::IsoResume(changes));
                }
            }
            IsoMessage::Recover => self.confirm = Some(Confirm::IsoRecover),
            IsoMessage::RefreshDisks => return self.blocking(|_| usb::eligible_disks(), |value| Message::Iso(IsoMessage::Disks(value))),
            IsoMessage::Disks(disks) => self.iso.disks = disks,
            IsoMessage::WriteUsb(number) => {
                if let Some(disk) = self.iso.disks.iter().find(|disk| disk.number == number) {
                    self.confirm = Some(Confirm::EraseDisk { number, disk: disk.identity.clone() });
                }
            }
        }
        Task::none()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_checked_download_is_labeled_verified() {
        assert_eq!(download_notice(None), Msg::NoticeDownloadUnverified);
        assert_eq!(download_notice(Some("  ")), Msg::NoticeDownloadUnverified);
        assert_eq!(download_notice(Some(&"f".repeat(64))), Msg::NoticeDownloadVerified);
    }
}
