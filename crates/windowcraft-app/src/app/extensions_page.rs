// Made by Nordan
//! Extensions: the list, install, uninstall and running an installed one.

use super::*;

/// Messages of the Extensions page.
#[derive(Debug, Clone)]
pub enum ExtensionMessage {
    Scanned(u64, Vec<Installed>),
    Fetch,
    Fetched(Result<Vec<Listing>, String>),
    Install(String),
    Uninstall(String),
    /// Opens the file picker of an installed extension.
    Run(String),
    /// The id, the value picked in the list, and the files.
    FilesPicked(String, Option<String>, Vec<PathBuf>),
    FormatGroup(usize),
    Convert(String),
    CancelConversion,
    /// A value picked in the list of an installed extension.
    Choice(String, String),
    /// The text in the link field of an installed extension.
    Link(String, String),
    /// Opens the folder picker for the folder link extensions save into.
    BrowseFolder,
    FolderPicked(Option<PathBuf>),
}

/// A selection stays local until the user picks a compatible output format.
pub struct Conversion {
    files: Vec<PathBuf>,
    pub groups: Vec<(Msg, Vec<String>)>,
    pub group: usize,
}

impl Conversion {
    pub fn applies_to(listing: &Listing) -> bool {
        listing.id == "file-converter" && listing.ui.as_ref().is_some_and(|ui| ui.link.is_none() && ui.choices.is_some())
    }

    fn new(files: Vec<PathBuf>, ui: &extensions::Ui) -> Option<Self> {
        let inputs = files.iter().map(|file| file.extension()?.to_str().map(str::to_ascii_lowercase)).collect::<Option<BTreeSet<_>>>()?;
        let mut groups: Vec<(Msg, Vec<String>)> = Vec::new();
        for option in &ui.choices.as_ref()?.options {
            let value = option.value.as_str();
            let patterns = option.patterns.as_deref().unwrap_or(&ui.patterns);
            if !inputs.iter().all(|ext| {
                let canonical = match ext.as_str() {
                    "jpeg" | "jfif" => "jpg",
                    "tif" => "tiff",
                    "aif" => "aiff",
                    "yml" => "yaml",
                    "ndjson" => "jsonl",
                    other => other,
                };
                canonical != value && patterns.split(';').any(|pattern| pattern.strip_prefix("*.") == Some(ext.as_str()))
            }) {
                continue;
            }
            let section = match value {
                "mp3" | "wav" | "aiff" | "flac" | "opus" | "m4a" | "au" | "caf" => Msg::FormatAudio,
                "mp4" | "mov" | "mkv" | "webm" => Msg::FormatVideo,
                "json" | "jsonl" | "yaml" | "toml" | "csv" | "tsv" => Msg::FormatData,
                "pdf" | "html" | "txt" => Msg::FormatDocument,
                _ => Msg::FormatImage,
            };
            if let Some((_, outputs)) = groups.iter_mut().find(|(kind, _)| *kind == section) {
                outputs.push(value.to_ascii_uppercase());
            } else {
                groups.push((section, vec![value.to_ascii_uppercase()]));
            }
        }
        (!groups.is_empty()).then_some(Self { files, groups, group: 0 })
    }

    pub fn summary(&self) -> String {
        let name = self.files[0].file_name().unwrap_or_default().to_string_lossy();
        if self.files.len() == 1 { name.into_owned() } else { format!("{name}  +{}", self.files.len() - 1) }
    }

    pub fn hint(&self) -> Option<Msg> {
        let (_, targets) = &self.groups[self.group];
        if targets.iter().any(|target| target == "SVG") {
            Some(Msg::FormatSvgHint)
        } else if targets.iter().any(|target| matches!(target.as_str(), "MP4" | "MKV" | "M4A" | "OPUS")) {
            Some(Msg::FormatTrackHint)
        } else if self.files.iter().any(|file| file.extension().is_some_and(|ext| ext.eq_ignore_ascii_case("pdf"))) {
            Some(Msg::FormatPdfHint)
        } else {
            None
        }
    }
}

impl App {
    pub(crate) fn extension_actions_enabled(&self) -> bool {
        !self.extensions_scanning && self.job.is_none()
    }

    pub(super) fn refresh_extensions(&mut self) -> Task<Message> {
        self.conversion = None;
        self.extensions_scanning = true;
        self.extension_scan = self.extension_scan.wrapping_add(1);
        let scan = self.extension_scan;
        self.blocking(|_| extensions::installed(), move |items| Message::Extension(ExtensionMessage::Scanned(scan, items)))
    }

    pub(super) fn update_extension(&mut self, message: ExtensionMessage) -> Task<Message> {
        // Keep the last list visible while checking the disk, but ignore
        // actions queued from rows that may have changed.
        if self.extensions_scanning
            && matches!(message, ExtensionMessage::Install(_) | ExtensionMessage::Uninstall(_) | ExtensionMessage::Run(_))
        {
            return Task::none();
        }
        match message {
            ExtensionMessage::Scanned(scan, items) => {
                if self.extension_scan == scan {
                    self.installed_extensions = items;
                    self.extensions_scanning = false;
                }
            }
            ExtensionMessage::Fetch => {
                if self.extensions == ExtensionList::Fetching {
                    return Task::none();
                }
                self.extensions = ExtensionList::Fetching;
                let lang = self.language;
                return self.blocking(
                    move |_| extensions::fetch_index().map_err(|error| extension_list_error(lang, error)),
                    |value| Message::Extension(ExtensionMessage::Fetched(value)),
                );
            }
            ExtensionMessage::Fetched(result) => {
                self.extensions = match result {
                    Ok(listings) => ExtensionList::Fetched(listings),
                    Err(sentence) => ExtensionList::Failed(sentence),
                };
            }
            ExtensionMessage::Install(id) => {
                let Some(listing) = self.available_extension(&id).cloned() else {
                    return Task::none();
                };
                let lang = self.language;
                let name = listing.name(lang.tag()).to_owned();
                let label = format_1(t(lang, Msg::JobInstallingExtension), &name);
                return self.start_job_of_kind(&label, JobKind::ExtensionChange, move |context| {
                    extensions::install(&listing, &context.cancel, |stage| {
                        let (fraction, step) = install_step(lang, stage);
                        context.progress(fraction, step);
                    })
                    .map_err(|error| readable(lang, error))?;
                    Ok(format_1(t(lang, Msg::NoticeExtensionInstalled), &name))
                });
            }
            ExtensionMessage::Uninstall(id) => {
                let Some(installed) = self.installed_extension(&id) else {
                    return Task::none();
                };
                let lang = self.language;
                let name = installed.listing.name(lang.tag()).to_owned();
                let label = format_1(t(lang, Msg::JobRemovingExtension), &name);
                return self.start_job_of_kind(&label, JobKind::ExtensionChange, move |_| {
                    extensions::uninstall(&id)?;
                    Ok(format_1(t(lang, Msg::NoticeExtensionRemoved), &name))
                });
            }
            ExtensionMessage::Run(id) => {
                let Some(installed) = self.installed_extension(&id) else {
                    return Task::none();
                };
                let Some(ui) = installed.listing.ui.as_ref() else {
                    return Task::none();
                };
                let choice = self.extension_choice(installed);
                if let Some(link) = &ui.link {
                    let text = self.extension_link(&id).trim().to_owned();
                    if !link.accepts(&text) {
                        return Task::none();
                    }
                    let installed = installed.clone();
                    let folder = self.save_folder();
                    let lang = self.language;
                    let label = installed.listing.name(lang.tag()).to_owned();
                    return self.start_job_of_kind(&label, JobKind::ExtensionRun, move |context| {
                        let target = extensions::Target::Link(&text, &folder);
                        extensions::run(&installed, lang.tag(), choice.as_deref(), target, &context.cancel, |share, step| context.progress(share, step))
                            .map_err(|error| extension_error(lang, error))
                    });
                }
                let tag = self.language.tag();
                let (title, label) = (extensions::localized(&ui.dialog, tag).to_owned(), extensions::localized(&ui.files, tag).to_owned());
                let choice = if Conversion::applies_to(&installed.listing) { None } else { choice };
                let patterns = ui.patterns_for(choice.as_deref()).to_owned();
                return Task::perform(platform::pick_open_files(title, label, patterns), move |files| {
                    Message::Extension(ExtensionMessage::FilesPicked(id.clone(), choice, files))
                });
            }
            ExtensionMessage::Choice(id, value) => {
                self.extension_choices.insert(id, value);
            }
            ExtensionMessage::Link(id, text) => {
                self.extension_links.insert(id, text);
            }
            ExtensionMessage::BrowseFolder => {
                return Task::perform(platform::pick_folder(t(self.language, Msg::ExtChooseFolder)), |value| Message::Extension(ExtensionMessage::FolderPicked(value)));
            }
            ExtensionMessage::FolderPicked(folder) => {
                if let Some(folder) = folder {
                    self.save_folder = Some(folder);
                }
            }
            ExtensionMessage::FormatGroup(index) => {
                if let Some(pick) = &mut self.conversion && index < pick.groups.len() {
                    pick.group = index;
                }
            }
            ExtensionMessage::CancelConversion => self.conversion = None,
            ExtensionMessage::Convert(value) => {
                let Some(pick) = &self.conversion else { return Task::none() };
                if !self.extension_actions_enabled() || !pick.groups[pick.group].1.contains(&value) {
                    return Task::none();
                }
                let Some(pick) = self.conversion.take() else { return Task::none() };
                return self.run_files("file-converter", Some(value.to_ascii_lowercase()), pick.files);
            }
            ExtensionMessage::FilesPicked(id, choice, files) => {
                if files.is_empty() || self.page != Page::Extensions || !self.extension_actions_enabled() {
                    return Task::none();
                }
                if let Some(installed) = self.installed_extension(&id)
                    && Conversion::applies_to(&installed.listing)
                    && let Some(ui) = installed.listing.ui.as_ref()
                {
                    self.conversion = Conversion::new(files, ui);
                    if self.conversion.is_none() {
                        self.show_warning(t(self.language, Msg::FormatIncompatible).to_owned());
                    }
                    return Task::none();
                }
                return self.run_files(&id, choice, files);
            }
        }
        Task::none()
    }

    fn run_files(&mut self, id: &str, choice: Option<String>, files: Vec<PathBuf>) -> Task<Message> {
        let Some(installed) = self.installed_extension(id).cloned() else { return Task::none() };
        let lang = self.language;
        let label = installed.listing.name(lang.tag()).to_owned();
        self.start_job_of_kind(&label, JobKind::ExtensionRun, move |context| {
            let target = extensions::Target::Files(&files);
            extensions::run(&installed, lang.tag(), choice.as_deref(), target, &context.cancel, |share, step| context.progress(share, step))
                .map_err(|error| extension_error(lang, error))
        })
    }
}
