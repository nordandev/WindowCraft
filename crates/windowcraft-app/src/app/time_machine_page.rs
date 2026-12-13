// Made by Nordan
//! Messages of the Time Machine page.

use super::*;

/// Messages of the Time Machine page.
#[derive(Debug, Clone)]
pub enum TimeMachineMessage {
    /// None keeps what is shown, because the read failed.
    Refreshed(Option<Vec<Session>>, Option<Vec<Drift>>),
    SelectSession(u64),
    Changes(u64, Vec<ChangeView>),
    RollbackChange(u64, u32),
}

impl App {
    pub fn drift_dismissed(&self) -> bool {
        !self.settings.drift_dismissed.is_empty() && self.settings.drift_dismissed == drift_fingerprint(&self.drift)
    }

    pub(super) fn update_time_machine(&mut self, message: TimeMachineMessage) -> Task<Message> {
        match message {
            TimeMachineMessage::Refreshed(sessions, drift) => {
                if let Some(sessions) = sessions {
                    self.sessions = sessions;
                }
                if let Some(drift) = drift {
                    self.drift = drift;
                }
            }
            TimeMachineMessage::SelectSession(id) => {
                if self.open_session == Some(id) {
                    self.open_session = None;
                    self.animate(ACCORDION, 0.0);
                    return Task::none();
                }
                self.open_session = Some(id);
                self.timeline.channels[ACCORDION].snap(0.0);
                return self.load_changes(id);
            }
            TimeMachineMessage::Changes(id, views) => {
                if self.open_session == Some(id) {
                    let height = views.len() as f64 * 52.0;
                    self.changes = views;
                    self.animate(ACCORDION, height);
                }
            }
            TimeMachineMessage::RollbackChange(session, index) => {
                let engine = self.engine.clone();
                let lang = self.language;
                return self.start_job(t(lang, Msg::JobRollingBackOneChange), move |_| {
                    engine.rollback_change(session, index)?;
                    Ok(t(lang, Msg::NoticeChangeRolledBack).to_owned())
                });
            }
        }
        Task::none()
    }
}
