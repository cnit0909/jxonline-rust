//! Build priorities for the companion team. Ordinary world bots retain their own presets.
use serde::Deserialize;
use std::sync::OnceLock;

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CompanionPath {
    pub id: String,
    pub name: String,
    pub faction: String,
    pub role: String,
    pub main: u16,
    pub synergy: Vec<u16>,
    pub weapon: Vec<u16>,
    pub buffs: Vec<u16>,
    /// Relative weights for strength, dexterity, vitality and energy.
    pub weights: [u32; 4],
}

impl CompanionPath {
    pub fn skill_priority(&self) -> Vec<u16> {
        let mut ids = Vec::new();
        for id in std::iter::once(self.main)
            .chain(self.synergy.iter().copied())
            .chain(self.weapon.iter().copied())
            .chain(self.buffs.iter().copied())
        {
            if !ids.contains(&id) {
                ids.push(id);
            }
        }
        ids
    }
}

pub fn companion_paths() -> &'static [CompanionPath] {
    static PATHS: OnceLock<Vec<CompanionPath>> = OnceLock::new();
    PATHS.get_or_init(|| {
        serde_json::from_str(include_str!("companion_paths.json"))
            .expect("invalid embedded companion paths")
    })
}
