// Made by Nordan
//! ISO Builder: picking, downloading and opening an image, the build options, the build and the USB write.

use super::*;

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
    Images(Result<Vec<ImageInfo>, String>),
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

impl App {
    pub(super) fn update_iso(&mut self, message: IsoMessage) -> Task<Message> {
        match message {
            IsoMessage::Path(path) => self.iso.path = path,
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
                    self.iso.path = path.display().to_string();
                }
            }
            IsoMessage::DownloadUrl(url) => self.iso.url = url,
            IsoMessage::DownloadHash(hash) => self.iso.hash = hash,
            IsoMessage::Download => {
                let (url, hash) = (self.iso.url.clone(), self.iso.hash.trim().to_owned());
                let destination = work_dir().join("Win11.iso");
                self.iso.path = destination.display().to_string();
                let lang = self.language;
                return self.start_job(t(lang, Msg::JobDownloadingWin11), move |context| {
                    let hash = (!hash.is_empty()).then_some(hash);
                    pipeline::download_iso(&url, &destination, hash.as_deref(), context)
                        .map_err(iso_error)?;
                    Ok(t(lang, Msg::NoticeDownloadVerified).to_owned())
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
                Err(sentence) => self.notice = Some(sentence),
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
                self.iso.path = destination.display().to_string();
                let lang = self.language;
                return self.start_job(t(lang, Msg::JobDownloadingWin11), move |context| {
                    let link = msdownload::fetch_link(&release, &language, arch)
                        .map_err(|error| EngineError::Message(microsoft_error(lang, &error)))?;
                    msdownload::download_official(&link, &destination, context).map_err(iso_error)?;
                    let notice = if link.sha256.is_some() { Msg::NoticeDownloadVerified } else { Msg::NoticeDownloadUnverified };
                    Ok(t(lang, notice).to_owned())
                });
            }
            IsoMessage::Open => {
                self.iso.opening = true;
                let iso = PathBuf::from(&self.iso.path);
                return self.blocking(
                    move |_| pipeline::read_editions(&iso).map_err(|error| error.to_string()),
                    |value| Message::Iso(IsoMessage::Images(value)),
                );
            }
            IsoMessage::Images(result) => {
                self.iso.opening = false;
                match result {
                    Ok(images) => {
                        self.iso.selected = pipeline::default_edition(&images).map(|image| image.index);
                        self.iso.images = images;
                    }
                    Err(error) => self.notice = Some(error),
                }
            }
            IsoMessage::Edition(index) => self.iso.selected = Some(index),
            IsoMessage::Mode(mode) => {
                if mode == Mode::Custom && self.iso.recipe.mode != Mode::Custom {
                    // Custom starts from the groups the page showed a moment ago.
                    self.iso.recipe.groups = preset_ids(self.iso.recipe.mode);
                    self.iso.recipe.base = None;
                }
                self.iso.recipe.mode = mode;
            }
            IsoMessage::StartFrom(start) => {
                self.iso.recipe.groups = match start {
                    IsoStart::Nothing => Vec::new(),
                    IsoStart::Lite => preset_ids(Mode::Lite),
                    IsoStart::Core => preset_ids(Mode::Core),
                };
                self.iso.recipe.base = None;
                self.iso.recipe.disable_only.clear();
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
            }
            IsoMessage::RemoveUpdate(index) => {
                if index < self.iso.recipe.updates.len() {
                    self.iso.recipe.updates.remove(index);
                }
            }
            IsoMessage::SaveRecipe => {
                return Task::perform(
                    platform::pick_save_file(t(self.language, Msg::DialogSaveRecipeTitle), "windowcraft-recipe.json"),
                    |value| Message::Iso(IsoMessage::RecipeSaveTo(value)),
                );
            }
            IsoMessage::RecipeSaveTo(path) => {
                if let Some(path) = path {
                    let text = recipe::save(&self.current_recipe());
                    self.notice = Some(match windowcraft_engine::atomicfs::atomic_write(&path, text.as_bytes()) {
                        Ok(()) => format_1(t(self.language, Msg::NoticeRecipeSaved), &path.display().to_string()),
                        Err(error) => error.to_string(),
                    });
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
                    self.notice = Some(match loaded {
                        Ok(loaded) => {
                            self.apply_recipe(loaded);
                            format_1(t(self.language, Msg::NoticeRecipeLoaded), &path.display().to_string())
                        }
                        Err(error) => format_1(t(self.language, Msg::NoticeRecipeInvalid), &error),
                    });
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
                let (iso, work, lang) = (PathBuf::from(&self.iso.path), work_dir(), self.language);
                return self.start_job(t(lang, Msg::JobExportingInventory), move |context| {
                    windowcraft_iso::export_inventory(&iso, index, &work, &path, context).map_err(iso_error)?;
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
            IsoMessage::Resume => {
                let output = (!self.iso.output.is_empty()).then(|| PathBuf::from(&self.iso.output));
                let changes = ResumeChanges { output, keep_working_files: Some(self.iso.keep_work), ..ResumeChanges::default() };
                return self.resume_job(changes);
            }
            IsoMessage::RemoveSizeLimit => {
                let changes = ResumeChanges { remove_size_limit: true, ..ResumeChanges::default() };
                return self.resume_job(changes);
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
