//! Counts how often windows were placed, and with which actions.

use std::collections::BTreeMap;
use std::io;
use std::path::Path;

use serde::{Deserialize, Serialize};

use crate::action::Direction;
use crate::settings;

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Usage {
    pub total: u64,
    /// By name, so a file from a newer version with other actions can still be read.
    pub actions: BTreeMap<String, u64>,
}

impl Usage {
    pub fn add(&mut self, action: Direction) {
        self.total += 1;
        *self.actions.entry(format!("{action:?}")).or_default() += 1;
    }

    /// The actions used most, starting with the first.
    pub fn favorites(&self, most: usize) -> Vec<(Direction, u64)> {
        let mut all: Vec<_> = Direction::all()
            .filter_map(|d| self.actions.get(&format!("{d:?}")).map(|&n| (d, n)))
            .filter(|(_, n)| *n > 0)
            .collect();
        all.sort_by_key(|(_, n)| std::cmp::Reverse(*n));
        all.truncate(most);
        all
    }

    pub fn load(path: &Path) -> Self {
        let Ok(text) = std::fs::read_to_string(path) else { return Self::default() };
        serde_json::from_str(&text).unwrap_or_else(|_| {
            // Kept, so the numbers can still be rescued by hand
            let _ = std::fs::rename(path, path.with_extension("broken.json"));
            Self::default()
        })
    }

    pub fn save(&self, path: &Path) -> io::Result<()> {
        settings::write_file(path, &serde_json::to_string_pretty(self)?)
    }
}
