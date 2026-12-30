// Made by Nordan
//! Page tips and the sidebar order used by Next.

use serde::{Deserialize, Serialize};
use std::collections::BTreeSet;

/// A page that has its own tip. The names match the sidebar.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Area {
    Applications,
    Tweaks,
    System,
    Updates,
    Iso,
    TimeMachine,
    Inspector,
    Extensions,
}

impl Area {
    pub const ALL: [Self; 8] = [
        Self::Applications,
        Self::Tweaks,
        Self::System,
        Self::Updates,
        Self::Iso,
        Self::TimeMachine,
        Self::Inspector,
        Self::Extensions,
    ];
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Tips {
    pub seen: BTreeSet<Area>,
    pub off: bool,
}

impl Tips {
    pub fn due(&self, area: Area) -> bool {
        !self.off && !self.seen.contains(&area)
    }

    pub fn quiet() -> Self {
        Self { off: true, ..Self::default() }
    }
}
