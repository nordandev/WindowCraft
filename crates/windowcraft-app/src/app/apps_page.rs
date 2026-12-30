// Made by Nordan

use super::*;

/// Messages of the Applications page.
#[derive(Debug, Clone)]
pub enum AppsMessage {
    Toggled(String),
    Category(String),
    Manager(PackageManager),
    Clear,
    ShowInstalled,
    InstalledLoaded(BTreeMap<String, String>),
    UpgradesLoaded(Vec<(String, String)>),
    UpgradesFailed(String),
    Install,
    Uninstall,
    UpgradeAll,
}

impl App {
    pub(super) fn update_apps(&mut self, message: AppsMessage) -> Task<Message> {
        match message {
            AppsMessage::Toggled(id) => {
                if !self.selected_apps.contains(&id)
                    && self.catalog.app(&id).and_then(|app| self.manager.package_id(app)).is_none()
                {
                    return Task::none();
                }
                toggle(&mut self.selected_apps, id);
                self.update_dock();
            }
            AppsMessage::Category(name) => {
                if self.modifiers.control() {
                    toggle(&mut self.categories, name);
                } else if self.categories.len() == 1 && self.categories.contains(&name) {
                    self.categories.clear();
                } else {
                    self.categories = BTreeSet::from([name]);
                }
            }
            AppsMessage::Manager(manager) => {
                self.manager = manager;
                self.animate(TAB, manager_index(manager));
            }
            AppsMessage::Clear => {
                self.selected_apps.clear();
                self.update_dock();
            }
            AppsMessage::ShowInstalled => {
                if self.checking_upgrades {
                    return Task::none();
                }
                // The registry scan is instant and WinGet takes seconds, so
                // installed versions appear first and latest versions follow.
                self.upgrades.clear();
                self.checking_upgrades = true;
                let lang = self.language;
                return Task::batch([
                    self.blocking(
                        |engine| packages::installed_versions(&engine.catalog.apps, &packages::installed_programs()),
                        |versions| Message::Apps(AppsMessage::InstalledLoaded(versions)),
                    ),
                    self.blocking(
                        |_| packages::available_upgrades(&CancelToken::new()),
                        move |value| Message::Apps(match value {
                            Ok(upgrades) => AppsMessage::UpgradesLoaded(upgrades),
                            Err(error) => AppsMessage::UpgradesFailed(i18n::error_text(lang, &error)),
                        }),
                    ),
                ]);
            }
            AppsMessage::InstalledLoaded(versions) => self.installed = versions,
            AppsMessage::UpgradesFailed(error) => {
                self.checking_upgrades = false;
                self.show_warning(format_1(t(self.language, Msg::NoticeFailedPrefix), &error));
            }
            AppsMessage::UpgradesLoaded(upgrades) => {
                self.upgrades = upgrades.into_iter().collect();
                self.checking_upgrades = false;
            }
            AppsMessage::Install => return self.package_job(t(self.language, Msg::JobInstallingApps), true),
            AppsMessage::Uninstall => return self.package_job(t(self.language, Msg::JobUninstallingApps), false),
            AppsMessage::UpgradeAll => {
                let manager = self.manager;
                let lang = self.language;
                return self.start_job(t(lang, Msg::JobUpgradingAllPackages), move |context| {
                    packages::upgrade_all(manager, &context.cancel, &mut |line| context.log(line))?;
                    Ok(t(lang, Msg::NoticeAllPackagesUpgraded).to_owned())
                });
            }
        }
        Task::none()
    }
}
