//! Persistent companion squad storage (`data/simbot/companions.json`) for `#713`.
//!
//! Companion bots belong to a GM account, use IDs starting at `1_000_001` (`simbot:1000001`+),
//! and are stored separately from ordinary world bots in `bots.json`.

use std::collections::HashSet;
use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::companion_paths::companion_paths;
use crate::model::BotProfile;
use crate::store::StoreError;

pub const COMPANIONS_SCHEMA_VERSION: u32 = 1;
pub const COMPANION_ID_START: u32 = 1_000_001;
pub const MAX_COMPANIONS_PER_OWNER: usize = 7;
pub const MIN_COMPANION_LEVEL: u16 = 10;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct CompanionProfile {
    pub owner: String,
    pub path: String,
    pub auto_build: bool,
    pub profile: BotProfile,
}

impl CompanionProfile {
    pub fn account_key(&self) -> String {
        format!("simbot:{}", self.profile.bot_id)
    }

    pub fn format_row(&self) -> String {
        format!(
            "companion_row {} {} {} {} {} {}",
            self.profile.bot_id,
            self.profile.name,
            self.profile.faction,
            self.path,
            self.profile.level,
            self.auto_build as u8
        )
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct CompanionSnapshot {
    pub schema_version: u32,
    pub next_id: u32,
    pub companions: Vec<CompanionProfile>,
}

impl Default for CompanionSnapshot {
    fn default() -> Self {
        Self {
            schema_version: COMPANIONS_SCHEMA_VERSION,
            next_id: COMPANION_ID_START,
            companions: Vec::new(),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CompanionError {
    Denied,
    NotFound,
    MaxReached,
    InvalidName,
    DuplicateName,
    InvalidSex,
    InvalidPath,
    InvalidLevel,
}

impl CompanionError {
    pub fn code(self) -> &'static str {
        match self {
            Self::Denied => "companion_denied",
            Self::NotFound => "companion_not_found",
            Self::MaxReached => "companion_max",
            Self::InvalidName => "companion_invalid_name",
            Self::DuplicateName => "companion_duplicate_name",
            Self::InvalidSex => "companion_invalid_sex",
            Self::InvalidPath => "companion_invalid_path",
            Self::InvalidLevel => "companion_invalid_level",
        }
    }

    pub fn message(self) -> &'static str {
        match self {
            Self::Denied => "Bạn không có quyền thao tác đội bot này.",
            Self::NotFound => "Không tìm thấy bot trong đội.",
            Self::MaxReached => "Mỗi tài khoản GM chỉ có tối đa 7 bot trong đội.",
            Self::InvalidName => "Tên bot không hợp lệ.",
            Self::DuplicateName => "Tên bot đã trùng với nhân vật khác.",
            Self::InvalidSex => "Giới tính không phù hợp với môn phái.",
            Self::InvalidPath => "Môn phái hoặc nhánh kỹ năng không hợp lệ.",
            Self::InvalidLevel => "Cấp độ bot phải từ 10 đến cấp tối đa.",
        }
    }

    pub fn to_reply(self) -> String {
        format!("msg {}\nfail {}\n", self.message(), self.code())
    }
}

/// Validates gender restrictions matching SHXT 10 sects (`0` = male, `1` = female).
pub fn is_valid_sex_for_faction(faction: &str, sex: u8) -> bool {
    match faction {
        "shaolin" | "tianwang" => sex == 0,
        "emei" | "cuiyan" => sex == 1,
        _ => sex <= 1,
    }
}

pub fn is_valid_companion_name(name: &str) -> bool {
    let trimmed = name.trim();
    let len = trimmed.chars().count();
    (2..=16).contains(&len) && !trimmed.contains(char::is_whitespace)
}

#[derive(Clone, Debug)]
pub struct CompanionStore {
    dir: PathBuf,
}

impl CompanionStore {
    pub fn new(dir: impl Into<PathBuf>) -> Self {
        Self { dir: dir.into() }
    }

    pub fn path(&self) -> PathBuf {
        self.dir.join("companions.json")
    }

    /// Loads `companions.json`. Corrupt files return `Err` and are NEVER overwritten.
    pub fn load(&self) -> Result<CompanionSnapshot, StoreError> {
        let path = self.path();
        if !path.exists() {
            return Ok(CompanionSnapshot::default());
        }
        let raw = fs::read_to_string(&path)?;
        let mut snap: CompanionSnapshot = serde_json::from_str(&raw)?;
        if snap.next_id < COMPANION_ID_START {
            snap.next_id = COMPANION_ID_START;
        }
        snap.companions
            .iter_mut()
            .for_each(|c| BotProfile::read_role(&mut c.profile));
        Ok(snap)
    }

    /// Saves `companions.json` atomically via `.tmp` + `sync_all` + `rename`.
    pub fn save(&self, snapshot: &CompanionSnapshot) -> Result<(), StoreError> {
        fs::create_dir_all(&self.dir)?;
        let path = self.path();
        let tmp = self.dir.join("companions.json.tmp");
        let json = serde_json::to_string(snapshot)?;
        {
            let mut f = fs::File::create(&tmp)?;
            f.write_all(json.as_bytes())?;
            f.sync_all()?;
        }
        fs::rename(&tmp, &path)?;
        Ok(())
    }
}

pub fn list_for_owner<'a>(snap: &'a CompanionSnapshot, owner: &str) -> Vec<&'a CompanionProfile> {
    snap.companions.iter().filter(|c| c.owner == owner).collect()
}

pub fn show_for_owner<'a>(
    snap: &'a CompanionSnapshot,
    owner: &str,
    bot_id: u32,
) -> Result<&'a CompanionProfile, CompanionError> {
    let found = snap
        .companions
        .iter()
        .find(|c| c.profile.bot_id == bot_id)
        .ok_or(CompanionError::NotFound)?;
    if found.owner != owner {
        return Err(CompanionError::Denied);
    }
    Ok(found)
}

#[allow(clippy::too_many_arguments)]
pub fn add_companion(
    snap: &mut CompanionSnapshot,
    owner: &str,
    name: &str,
    sex: u8,
    faction: &str,
    path_id: &str,
    level: u16,
    max_level: u16,
    existing_names: &HashSet<String>,
) -> Result<CompanionProfile, CompanionError> {
    if list_for_owner(snap, owner).len() >= MAX_COMPANIONS_PER_OWNER {
        return Err(CompanionError::MaxReached);
    }
    if !is_valid_companion_name(name) {
        return Err(CompanionError::InvalidName);
    }
    let name_lower = name.trim().to_lowercase();
    if existing_names.iter().any(|n| n.to_lowercase() == name_lower)
        || snap
            .companions
            .iter()
            .any(|c| c.profile.name.to_lowercase() == name_lower)
    {
        return Err(CompanionError::DuplicateName);
    }
    if level < MIN_COMPANION_LEVEL || level > max_level {
        return Err(CompanionError::InvalidLevel);
    }
    let valid_path = companion_paths()
        .iter()
        .any(|p| p.id == path_id && p.faction == faction);
    if !valid_path {
        return Err(CompanionError::InvalidPath);
    }
    if !is_valid_sex_for_faction(faction, sex) {
        return Err(CompanionError::InvalidSex);
    }

    let id = snap.next_id.max(COMPANION_ID_START);
    snap.next_id = id + 1;

    let mut profile = BotProfile::new(
        id,
        name.trim().to_string(),
        path_id.to_string(),
        faction.to_string(),
    );
    let mut role = jx_role::starter_role_data(
        &format!("simbot:{id}"),
        name.trim(),
        0,
        sex as i32,
        53,
    );
    role.level = level as i32;
    profile.set_role(role);

    let comp = CompanionProfile {
        owner: owner.to_string(),
        path: path_id.to_string(),
        auto_build: true,
        profile,
    };
    snap.companions.push(comp.clone());
    Ok(comp)
}

pub fn remove_companion(
    snap: &mut CompanionSnapshot,
    owner: &str,
    bot_id: u32,
) -> Result<CompanionProfile, CompanionError> {
    let idx = snap
        .companions
        .iter()
        .position(|c| c.profile.bot_id == bot_id)
        .ok_or(CompanionError::NotFound)?;
    if snap.companions[idx].owner != owner {
        return Err(CompanionError::Denied);
    }
    Ok(snap.companions.remove(idx))
}

pub fn format_list_response(bots: &[&CompanionProfile], max: usize, lead_level: i32) -> String {
    let mut out = format!("companion_begin {} {} {}\n", bots.len(), max, lead_level);
    for b in bots {
        out.push_str(&b.format_row());
        out.push('\n');
    }
    out.push_str("companion_end\n");
    out
}

pub fn dir_exists(dir: &Path) -> bool {
    dir.exists()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_dir(tag: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "jx-simbot-companion-{tag}-{}",
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        let _ = fs::remove_dir_all(&dir);
        dir
    }

    #[test]
    fn add_show_remove_enforce_limits_duplicates_sex_and_ownership() {
        let paths = companion_paths();
        let emei = paths.iter().find(|p| p.faction == "emei").expect("emei path");
        let shaolin = paths.iter().find(|p| p.faction == "shaolin").expect("shaolin path");

        let mut snap = CompanionSnapshot::default();
        let existing = HashSet::from(["ExistingPlayer".to_string()]);

        // Duplicate against player rejected
        assert_eq!(
            add_companion(&mut snap, "gm1", "existingplayer", 1, &emei.faction, &emei.id, 50, 150, &existing),
            Err(CompanionError::DuplicateName)
        );
        // Wrong sex for sect rejected
        assert_eq!(
            add_companion(&mut snap, "gm1", "NuThieuLam", 1, &shaolin.faction, &shaolin.id, 50, 150, &existing),
            Err(CompanionError::InvalidSex)
        );
        // Invalid level rejected
        assert_eq!(
            add_companion(&mut snap, "gm1", "LowLvl", 1, &emei.faction, &emei.id, 5, 150, &existing),
            Err(CompanionError::InvalidLevel)
        );

        // Add 7 companions succeeds; IDs start at 1_000_001
        for i in 0..7 {
            let c = add_companion(
                &mut snap,
                "gm1",
                &format!("Bot{i}"),
                1,
                &emei.faction,
                &emei.id,
                50,
                150,
                &existing,
            )
            .unwrap();
            assert_eq!(c.profile.bot_id, COMPANION_ID_START + i as u32);
            assert_eq!(c.account_key(), format!("simbot:{}", COMPANION_ID_START + i as u32));
        }

        // 8th companion rejected
        assert_eq!(
            add_companion(&mut snap, "gm1", "Bot7", 1, &emei.faction, &emei.id, 50, 150, &existing),
            Err(CompanionError::MaxReached)
        );

        // Ownership enforced: gm2 cannot show or remove gm1's bot
        assert_eq!(show_for_owner(&snap, "gm2", COMPANION_ID_START), Err(CompanionError::Denied));
        assert_eq!(remove_companion(&mut snap, "gm2", COMPANION_ID_START), Err(CompanionError::Denied));

        // Owner can remove and format list
        let removed = remove_companion(&mut snap, "gm1", COMPANION_ID_START).unwrap();
        assert_eq!(removed.profile.name, "Bot0");
        let list = list_for_owner(&snap, "gm1");
        assert_eq!(list.len(), 6);
        let resp = format_list_response(&list, MAX_COMPANIONS_PER_OWNER, 19);
        assert!(resp.starts_with("companion_begin 6 7 19\n"));
        assert!(resp.ends_with("companion_end\n"));
    }

    #[test]
    fn corrupt_companions_file_errors_without_overwriting() {
        let dir = temp_dir("corrupt");
        fs::create_dir_all(&dir).unwrap();
        let store = CompanionStore::new(&dir);
        let raw_bad = "{corrupt json!!!";
        fs::write(store.path(), raw_bad).unwrap();

        assert!(store.load().is_err());
        assert_eq!(fs::read_to_string(store.path()).unwrap(), raw_bad);

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn atomic_save_and_reload_persists_companions() {
        let dir = temp_dir("persist");
        let store = CompanionStore::new(&dir);
        let emei = companion_paths().iter().find(|p| p.faction == "emei").unwrap();

        let mut snap = CompanionSnapshot::default();
        add_companion(&mut snap, "gm1", "TieuNga", 1, &emei.faction, &emei.id, 60, 150, &HashSet::new()).unwrap();
        store.save(&snap).unwrap();
        assert!(!dir.join("companions.json.tmp").exists());

        let reloaded = store.load().unwrap();
        assert_eq!(reloaded, snap);

        let _ = fs::remove_dir_all(&dir);
    }
}
