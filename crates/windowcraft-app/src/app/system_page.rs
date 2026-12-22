// Made by Nordan

use super::*;

/// Messages of the System Config & Fixes and Windows Updates pages.
#[derive(Debug, Clone)]
pub enum SystemMessage {
    FeatureChecked(String),
    InstallFeatures,
    RunFix(String),
    FixMode(String),
    UpdateMode(String),
    UpdateModeLoaded(String),
}

impl App {
    pub(super) fn update_system(&mut self, message: SystemMessage) -> Task<Message> {
        match message {
            SystemMessage::FeatureChecked(id) => {
                toggle(&mut self.selected_features, id);
                self.update_dock();
            }
            SystemMessage::InstallFeatures => {
                let features: Vec<Feature> =
                    self.selected_features.iter().filter_map(|id| self.catalog.feature(id)).cloned().collect();
                return self.feature_job(t(self.language, Msg::JobEnablingFeatures), Some(Queue::Features), features);
            }
            SystemMessage::RunFix(id) => {
                if self.catalog.feature(&id).is_some_and(|feature| feature.irreversible) {
                    self.confirm = Some(Confirm::RunFeature(id));
                } else {
                    return self.run_feature(&id);
                }
            }
            SystemMessage::FixMode(mode) => {
                self.fix_modes.insert("update".to_owned(), mode);
            }
            SystemMessage::UpdateMode(id) => {
                if self.catalog.update_mode(&id).is_some_and(|mode| mode.confirm) {
                    self.confirm = Some(Confirm::DisableUpdates);
                    return Task::none();
                }
                return self.update_mode_job(id);
            }
            SystemMessage::UpdateModeLoaded(mode) => self.update_mode = mode,
        }
        Task::none()
    }

    pub(super) fn run_feature(&mut self, id: &str) -> Task<Message> {
        let Some(feature) = self.catalog.feature(id).cloned() else { return Task::none() };
        self.feature_job(&feature.name.clone(), None, vec![feature])
    }
}
