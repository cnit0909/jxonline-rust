//! Companion edit, level/path/build updates, and free respec validation (`#722`).
//!
//! Enforces:
//! - Combat lock (`fail companion_fighting` within 10s of fighting)
//! - Total stat/skill points conserved across path switches and level changes
//! - Level range `10..=max_level`, no skills above 9x (`MAX_SHXT_SKILL_REQ = 90`).

use crate::companion_paths::companion_paths;
use crate::companion_store::MIN_COMPANION_LEVEL;

pub const EDIT_COMBAT_LOCK_SECS: f32 = 10.0;
pub const MAX_SHXT_SKILL_REQ: i32 = 90;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CompanionEditError {
    Fighting,
    InvalidLevel,
    InvalidPath,
    InvalidSkillTier,
    NotEnoughPoints,
}

impl CompanionEditError {
    pub fn code(self) -> &'static str {
        match self {
            Self::Fighting => "companion_fighting",
            Self::InvalidLevel => "companion_invalid_level",
            Self::InvalidPath => "companion_invalid_path",
            Self::InvalidSkillTier => "companion_invalid_skill",
            Self::NotEnoughPoints => "companion_no_points",
        }
    }

    pub fn message(self) -> &'static str {
        match self {
            Self::Fighting => "Bot vừa chiến đấu trong 10 giây, chưa thể chỉnh sửa.",
            Self::InvalidLevel => "Cấp độ phải từ 10 đến cấp tối đa.",
            Self::InvalidPath => "Nhánh kỹ năng không thuộc môn phái của bot.",
            Self::InvalidSkillTier => "Không hỗ trợ kỹ năng trên cấp 9x.",
            Self::NotEnoughPoints => "Không đủ điểm để cộng.",
        }
    }
}

/// Checks whether editing is allowed (`out_of_combat_secs >= 10.0`).
pub fn check_can_edit(out_of_combat_secs: f32) -> Result<(), CompanionEditError> {
    if out_of_combat_secs < EDIT_COMBAT_LOCK_SECS {
        return Err(CompanionEditError::Fighting);
    }
    Ok(())
}

/// Total stat points earned up to `level` (5 points per level above 1).
pub fn total_stat_points_for_level(level: i32) -> i32 {
    (level.max(1) - 1) * 5
}

/// Total skill points earned up to `level` (1 point per level above 1).
pub fn total_skill_points_for_level(level: i32) -> i32 {
    level.max(1) - 1
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CompanionPointsState {
    pub faction: String,
    pub path: String,
    pub level: i32,
    pub auto_build: bool,
    pub spent_stats: i32,
    pub free_stats: i32,
    pub spent_skills: i32,
    pub free_skills: i32,
    pub need_reequip: bool,
}

impl CompanionPointsState {
    pub fn total_stats(&self) -> i32 {
        self.spent_stats + self.free_stats
    }

    pub fn total_skills(&self) -> i32 {
        self.spent_skills + self.free_skills
    }

    /// Free full respec (`companion wash <id>`).
    pub fn wash(&mut self, out_of_combat_secs: f32) -> Result<(), CompanionEditError> {
        check_can_edit(out_of_combat_secs)?;
        self.free_stats = total_stat_points_for_level(self.level);
        self.spent_stats = 0;
        self.free_skills = total_skill_points_for_level(self.level);
        self.spent_skills = 0;
        Ok(())
    }

    /// Switch branch within the same faction (`companion set <id> path <path>`).
    /// Always refunds all points for free and flags free re-equip.
    pub fn set_path(
        &mut self,
        new_path: &str,
        out_of_combat_secs: f32,
    ) -> Result<(), CompanionEditError> {
        check_can_edit(out_of_combat_secs)?;
        let ok = companion_paths()
            .iter()
            .any(|p| p.id == new_path && p.faction == self.faction);
        if !ok {
            return Err(CompanionEditError::InvalidPath);
        }
        self.path = new_path.to_string();
        self.wash(out_of_combat_secs)?;
        self.need_reequip = true;
        Ok(())
    }

    /// Set level directly (`10..=max_level`). Lowering level refunds all points first.
    /// Flags free re-equip.
    pub fn set_level(
        &mut self,
        new_level: i32,
        max_level: i32,
        out_of_combat_secs: f32,
    ) -> Result<(), CompanionEditError> {
        check_can_edit(out_of_combat_secs)?;
        if new_level < MIN_COMPANION_LEVEL as i32 || new_level > max_level {
            return Err(CompanionEditError::InvalidLevel);
        }
        let lowering = new_level < self.level;
        self.level = new_level;
        if lowering {
            self.wash(out_of_combat_secs)?;
        } else {
            let new_stat_total = total_stat_points_for_level(new_level);
            let new_skill_total = total_skill_points_for_level(new_level);
            self.free_stats = (new_stat_total - self.spent_stats).max(0);
            self.free_skills = (new_skill_total - self.spent_skills).max(0);
        }
        self.need_reequip = true;
        Ok(())
    }

    /// Spend `amount` stat points (`companion stat <id> <str|dex|vit|eng> <n>`).
    pub fn spend_stat(
        &mut self,
        amount: i32,
        out_of_combat_secs: f32,
    ) -> Result<(), CompanionEditError> {
        check_can_edit(out_of_combat_secs)?;
        if amount <= 0 || amount > self.free_stats {
            return Err(CompanionEditError::NotEnoughPoints);
        }
        self.free_stats -= amount;
        self.spent_stats += amount;
        Ok(())
    }

    /// Spend `amount` skill points on a skill capped at SHXT 9x (`req_level <= 90`).
    pub fn spend_skill(
        &mut self,
        req_level: i32,
        amount: i32,
        out_of_combat_secs: f32,
    ) -> Result<(), CompanionEditError> {
        check_can_edit(out_of_combat_secs)?;
        if req_level > MAX_SHXT_SKILL_REQ {
            return Err(CompanionEditError::InvalidSkillTier);
        }
        if amount <= 0 || amount > self.free_skills {
            return Err(CompanionEditError::NotEnoughPoints);
        }
        self.free_skills -= amount;
        self.spent_skills += amount;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn emei_paths() -> (String, String) {
        let mut iter = companion_paths()
            .iter()
            .filter(|p| p.faction == "emei")
            .map(|p| p.id.clone());
        let p1 = iter.next().expect("emei path 1");
        let p2 = iter.next().expect("emei path 2");
        (p1, p2)
    }

    #[test]
    fn combat_lock_blocks_edits_within_10_seconds() {
        let (p1, p2) = emei_paths();
        let mut st = CompanionPointsState {
            faction: "emei".into(),
            path: p1,
            level: 60,
            auto_build: true,
            spent_stats: 0,
            free_stats: total_stat_points_for_level(60),
            spent_skills: 0,
            free_skills: total_skill_points_for_level(60),
            need_reequip: false,
        };
        assert_eq!(st.wash(5.0), Err(CompanionEditError::Fighting));
        assert_eq!(st.set_path(&p2, 9.9), Err(CompanionEditError::Fighting));
        assert_eq!(st.set_level(50, 150, 0.0), Err(CompanionEditError::Fighting));
        assert_eq!(st.spend_skill(120, 1, 15.0), Err(CompanionEditError::InvalidSkillTier));
    }

    #[test]
    fn switching_paths_and_levels_conserves_exact_total_points() {
        let (p1, p2) = emei_paths();
        let mut st = CompanionPointsState {
            faction: "emei".into(),
            path: p1.clone(),
            level: 50,
            auto_build: false,
            spent_stats: 0,
            free_stats: total_stat_points_for_level(50),
            spent_skills: 0,
            free_skills: total_skill_points_for_level(50),
            need_reequip: false,
        };

        st.spend_stat(100, 15.0).unwrap();
        st.spend_skill(60, 20, 15.0).unwrap();
        assert_eq!(st.total_stats(), total_stat_points_for_level(50));
        assert_eq!(st.total_skills(), total_skill_points_for_level(50));

        // Switch path -> refunds everything & flags reequip
        st.set_path(&p2, 15.0).unwrap();
        assert_eq!(st.path, p2);
        assert_eq!(st.spent_stats, 0);
        assert_eq!(st.free_stats, total_stat_points_for_level(50));
        assert_eq!(st.free_skills, total_skill_points_for_level(50));
        assert!(st.need_reequip);

        // Raise to 80, spend points, then lower to 30 -> refunds & matches level 30 totals
        st.set_level(80, 150, 15.0).unwrap();
        assert_eq!(st.total_stats(), total_stat_points_for_level(80));
        st.spend_stat(50, 15.0).unwrap();
        st.set_level(30, 150, 15.0).unwrap();
        assert_eq!(st.spent_stats, 0);
        assert_eq!(st.total_stats(), total_stat_points_for_level(30));
        assert_eq!(st.total_skills(), total_skill_points_for_level(30));
        assert_eq!(st.set_level(9, 150, 15.0), Err(CompanionEditError::InvalidLevel));
        assert_eq!(st.set_level(151, 150, 15.0), Err(CompanionEditError::InvalidLevel));
    }
}
