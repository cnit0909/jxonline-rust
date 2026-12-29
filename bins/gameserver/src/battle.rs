//! Battle runtime state mirroring `BattleSpace::KBattle`, `KBattlePlayerData`,
//! and `KBattleGameData` in `re/dump/jx_linux_y` (6.0 Bạch Kim).
//!
//! Scope: SHXT Sơ/Trung/Cao (maps 323-325 -> battlefields 326-386) executed via
//! real Lua scripts in `data/server/script/battles/`. No cross-server (`TripMode`)
//! or post-SHXT systems are included.

use std::collections::HashMap;

use jx_data::DataRoot;

/// Valid `BATTLE_DATA_TYPE` range is `1..=49` (`type - 1 <= 0x30` in
/// `KBattlePlayerData::SetType2TaskID`, `0x0815df30`).
pub const MAX_BATTLE_DATA_TYPE: usize = 50;

/// Valid `BT_GetGameData` / `BT_SetGameData` range is `1..=14` (shifted by `+0x33`
/// to `0x34..=0x41` in `KBattleGameData::SetDataOnType`, `0x0815df80`).
pub const MAX_BATTLE_GAME_DATA: usize = 15;

/// `Lua_BT_ClearPlayerData` (`0x081dbe30`) clears types `0..=49` while explicitly
/// skipping `40..=49` (`0x28..=0x31`) so campaign identity (`PL_BATTLEID`,
/// `PL_RULEID`, `PL_BATTLECAMP`, `PL_BATTLESERIES`, `PL_KEYNUMBER`,
/// `PL_LASTDEATHTIME`, `PL_BATTLEPOINT`, `PL_ROUND`) is preserved.
pub const BATTLE_CLEAR_SKIP_START: usize = 40;
pub const BATTLE_CLEAR_SKIP_END: usize = 49;

/// `LuaGetGlbValue` (`0x08116b70`) / `LuaSetGlbValue` (`0x08116bf0`) accept
/// indices `0..=5000` (`0x1388`).
pub const MAX_GLB_VALUE_ID: i32 = 5000;

/// One ranked entry in `KBattle`'s top-10 ladder (`TLadderInfo`, `0x10c` bytes,
/// populated by `KBattle::SortLadder` `0x0815eac0` and queried by
/// `Lua_BT_GetTopTenInfo` `0x081daee0`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BattleLadderEntry {
    pub name: String,
    pub camp: i32,
    pub data: [i32; MAX_BATTLE_DATA_TYPE],
}

/// Per-SubWorld battle state (`KSubWorld::m_cBattle`).
#[derive(Clone, Debug)]
pub struct BattleWorldState {
    pub type2task: [i32; MAX_BATTLE_DATA_TYPE],
    pub game_data: [i32; MAX_BATTLE_GAME_DATA],
    /// `type_bonus[type][camp]` where `type` in `1..=49`, `camp` in `{1, 2}`.
    pub type_bonus: [[i32; 3]; MAX_BATTLE_DATA_TYPE],
    pub view_types: [bool; MAX_BATTLE_DATA_TYPE],
    pub battle_name: String,
    pub mission_name: String,
    pub mission_desc: String,
    pub rest_time: i32,
    pub battle_params: Vec<String>,
    pub top_ten: Vec<BattleLadderEntry>,
    pub last_result: i32,
    pub member_counts: [i32; 3],
}

impl Default for BattleWorldState {
    fn default() -> Self {
        Self {
            type2task: [0; MAX_BATTLE_DATA_TYPE],
            game_data: [0; MAX_BATTLE_GAME_DATA],
            type_bonus: [[0; 3]; MAX_BATTLE_DATA_TYPE],
            view_types: [false; MAX_BATTLE_DATA_TYPE],
            battle_name: String::new(),
            mission_name: String::new(),
            mission_desc: String::new(),
            rest_time: 0,
            battle_params: Vec::new(),
            top_ten: Vec::new(),
            last_result: 0,
            member_counts: [0; 3],
        }
    }
}

impl BattleWorldState {
    /// `KBattlePlayerData::SetType2TaskID` (`0x0815df30`).
    pub fn set_type2task(&mut self, data_type: i32, task_id: i32) {
        if (1..MAX_BATTLE_DATA_TYPE as i32).contains(&data_type) {
            self.type2task[data_type as usize] = task_id;
        }
    }

    pub fn task_id_for_type(&self, data_type: i32) -> i32 {
        if (1..MAX_BATTLE_DATA_TYPE as i32).contains(&data_type) {
            self.type2task[data_type as usize]
        } else {
            0
        }
    }

    /// `KBattleGameData::SetDataOnType` (`0x0815df80`).
    pub fn set_game_data(&mut self, data_type: i32, val: i32) {
        if (1..MAX_BATTLE_GAME_DATA as i32).contains(&data_type) {
            self.game_data[data_type as usize] = val;
        }
    }

    /// `KBattleGameData::GetDataOnType` (`0x0815df60`).
    pub fn get_game_data(&self, data_type: i32) -> i32 {
        if (1..MAX_BATTLE_GAME_DATA as i32).contains(&data_type) {
            self.game_data[data_type as usize]
        } else {
            0
        }
    }

    /// `Lua_BT_SetTypeBonus` (`0x081daa00`).
    pub fn set_type_bonus(&mut self, data_type: i32, camp: i32, bonus: i32) {
        if (1..MAX_BATTLE_DATA_TYPE as i32).contains(&data_type) && (1..=2).contains(&camp) {
            self.type_bonus[data_type as usize][camp as usize] = bonus;
        }
    }

    /// `Lua_BT_GetTypeBonus` (`0x081dafe0`).
    pub fn get_type_bonus(&self, data_type: i32, camp: i32) -> i32 {
        if (1..MAX_BATTLE_DATA_TYPE as i32).contains(&data_type) && (1..=2).contains(&camp) {
            self.type_bonus[data_type as usize][camp as usize]
        } else {
            0
        }
    }

    /// `Lua_BT_SetView` (`0x081dab00`).
    pub fn set_view(&mut self, data_type: i32) {
        if (1..MAX_BATTLE_DATA_TYPE as i32).contains(&data_type) {
            self.view_types[data_type as usize] = true;
        }
    }

    /// `Lua_BT_SetBattleName` (`0x081db4b0`), capped at 32 bytes.
    pub fn set_battle_name(&mut self, name: &str) {
        let mut s = name.to_string();
        if s.len() > 32 {
            let mut end = 32;
            while end > 0 && !s.is_char_boundary(end) {
                end -= 1;
            }
            s.truncate(end);
        }
        self.battle_name = s;
    }

    /// `KBattle::SortLadder` (`0x0815eac0`) -> `KBattle::ChangeLadder` (`0x0815e570`).
    /// Updates or inserts `entry` in `top_ten` sorted descending by `data[1]` (`PL_TOTALPOINT`),
    /// returning 1-based rank (`1..=10`) or `0` if not in top 10.
    pub fn sort_ladder(&mut self, entry: BattleLadderEntry) -> usize {
        if entry.name.is_empty() {
            return 0;
        }
        let name = entry.name.clone();
        if let Some(existing) = self.top_ten.iter_mut().find(|e| e.name == name) {
            *existing = entry;
        } else {
            self.top_ten.push(entry);
        }
        self.top_ten.sort_by(|a, b| b.data[1].cmp(&a.data[1]));
        if self.top_ten.len() > 10 {
            self.top_ten.truncate(10);
        }
        self.top_ten
            .iter()
            .position(|e| e.name == name)
            .map(|i| i + 1)
            .unwrap_or(0)
    }

    /// `Lua_BT_GetTopTenInfo` (`0x081daee0`): 1-based `rank` (`1..=10`), `data_type` (`0..50`).
    pub fn top_ten_info(&self, rank: i32, data_type: i32) -> Option<(&str, i32)> {
        if !(1..=10).contains(&rank) {
            return None;
        }
        let entry = self.top_ten.get((rank - 1) as usize)?;
        if entry.name.is_empty() {
            return None;
        }
        let val = if (0..MAX_BATTLE_DATA_TYPE as i32).contains(&data_type) {
            entry.data[data_type as usize]
        } else {
            0
        };
        Some((entry.name.as_str(), val))
    }

    pub fn remove_from_ladder(&mut self, name: &str) {
        if !name.is_empty() {
            self.top_ten.retain(|e| e.name != name);
        }
    }

    /// `Lua_BT_GetBattleParam` (`0x081dc150`): 1-based parameter lookup.
    pub fn battle_param(&self, idx: i32) -> &str {
        if idx < 1 {
            return "";
        }
        self.battle_params
            .get((idx - 1) as usize)
            .map(|s| s.as_str())
            .unwrap_or("")
    }
}

/// Server-wide manager for per-SubWorld `KBattle` state and global `GlbValue` slots.
#[derive(Clone, Debug, Default)]
pub struct BattleManager {
    pub worlds: HashMap<i32, BattleWorldState>,
    pub glb_values: HashMap<i32, i32>,
}

impl BattleManager {
    pub fn world(&self, world_id: i32) -> Option<&BattleWorldState> {
        self.worlds.get(&world_id)
    }

    pub fn world_mut(&mut self, world_id: i32) -> &mut BattleWorldState {
        self.worlds.entry(world_id).or_default()
    }

    /// `LuaGetGlbValue` (`0x08116b70`): valid `0..=5000`.
    pub fn get_glb(&self, id: i32) -> i32 {
        if (0..=MAX_GLB_VALUE_ID).contains(&id) {
            self.glb_values.get(&id).copied().unwrap_or(0)
        } else {
            0
        }
    }

    /// `LuaSetGlbValue` (`0x08116bf0`): valid `0..=5000`.
    pub fn set_glb(&mut self, id: i32, val: i32) {
        if (0..=MAX_GLB_VALUE_ID).contains(&id) {
            self.glb_values.insert(id, val);
        }
    }
}

/// Normalizes a JX virtual path by turning `/` into `\` and collapsing repeated `\\`.
pub fn normalize_jx_path(raw: &str) -> String {
    let mut out = String::with_capacity(raw.len());
    let mut prev_slash = false;
    for ch in raw.trim().chars() {
        let c = if ch == '/' { '\\' } else { ch };
        if c == '\\' {
            if !prev_slash {
                out.push('\\');
            }
            prev_slash = true;
        } else {
            out.push(c);
            prev_slash = false;
        }
    }
    out
}

/// Loads `<world_id>_MapInfo` paths from `\settings\MapList.ini` `[List]`, mirroring
/// `KSubWorld::LoadMap` (`KSubWorld.c:2031`) and `LuaGetMapInfoFile` (`0x08119ae0`).
pub fn load_map_info_files(root: &DataRoot) -> HashMap<i32, String> {
    let mut out = HashMap::new();
    let Ok(text) = root.read_text(r"\settings\MapList.ini") else {
        return out;
    };
    let mut in_list = false;
    for raw in text.lines() {
        let line = raw.trim().trim_start_matches('\u{feff}');
        if line.is_empty() || line.starts_with(';') || line.starts_with('#') {
            continue;
        }
        if let Some(sec) = line.strip_prefix('[').and_then(|s| s.strip_suffix(']')) {
            in_list = sec.trim().eq_ignore_ascii_case("list");
            continue;
        }
        if !in_list {
            continue;
        }
        let Some((k, v)) = line.split_once('=') else {
            continue;
        };
        let lower = k.trim().to_ascii_lowercase();
        if let Some(id_str) = lower.strip_suffix("_mapinfo") {
            if let Ok(world_id) = id_str.trim().parse::<i32>() {
                let norm = normalize_jx_path(v);
                if !norm.is_empty() {
                    out.insert(world_id, norm);
                }
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn battle_world_state_ranges_and_ladder_sorting() {
        let mut bw = BattleWorldState::default();

        // Valid `type2task` range is `1..=49` (`0x0815df30`).
        bw.set_type2task(0, 700);
        bw.set_type2task(1, 751);
        bw.set_type2task(49, 749);
        bw.set_type2task(50, 750);
        assert_eq!(bw.task_id_for_type(0), 0);
        assert_eq!(bw.task_id_for_type(1), 751);
        assert_eq!(bw.task_id_for_type(49), 749);
        assert_eq!(bw.task_id_for_type(50), 0);

        // Valid `game_data` range is `1..=14` (`0x0815df80`).
        bw.set_game_data(0, 99);
        bw.set_game_data(1, 12345);
        bw.set_game_data(14, 7);
        bw.set_game_data(15, 99);
        assert_eq!(bw.get_game_data(0), 0);
        assert_eq!(bw.get_game_data(1), 12345);
        assert_eq!(bw.get_game_data(14), 7);
        assert_eq!(bw.get_game_data(15), 0);

        // Valid `type_bonus`: `type 1..=49`, `camp 1..=2`.
        bw.set_type_bonus(2, 1, 75);
        bw.set_type_bonus(2, 2, 90);
        bw.set_type_bonus(2, 3, 999);
        assert_eq!(bw.get_type_bonus(2, 1), 75);
        assert_eq!(bw.get_type_bonus(2, 2), 90);
        assert_eq!(bw.get_type_bonus(2, 3), 0);

        // Battle name capped at 32 bytes.
        bw.set_battle_name("1234567890123456789012345678901234567890");
        assert_eq!(bw.battle_name.len(), 32);

        // Top-10 ladder sorting & update by name (`KBattle::SortLadder` `0x0815eac0`).
        for i in 1..=12 {
            let mut data = [0; MAX_BATTLE_DATA_TYPE];
            data[1] = i * 100;
            data[2] = i;
            bw.sort_ladder(BattleLadderEntry {
                name: format!("P{i}"),
                camp: 1,
                data,
            });
        }
        assert_eq!(bw.top_ten.len(), 10);
        assert_eq!(bw.top_ten_info(1, 1), Some(("P12", 1200)));
        assert_eq!(bw.top_ten_info(1, 2), Some(("P12", 12)));
        assert_eq!(bw.top_ten_info(10, 1), Some(("P3", 300)));
        assert_eq!(bw.top_ten_info(11, 1), None);

        // Updating existing player promotes them to #1 without duplicating.
        let mut boosted = [0; MAX_BATTLE_DATA_TYPE];
        boosted[1] = 5000;
        let rank = bw.sort_ladder(BattleLadderEntry {
            name: "P3".into(),
            camp: 1,
            data: boosted,
        });
        assert_eq!(rank, 1);
        assert_eq!(bw.top_ten_info(1, 1), Some(("P3", 5000)));
        bw.remove_from_ladder("P3");
        assert_eq!(bw.top_ten_info(1, 1), Some(("P12", 1200)));
    }

    #[test]
    fn battle_manager_glb_values_and_path_normalization() {
        let mut mgr = BattleManager::default();
        mgr.set_glb(-1, 5);
        mgr.set_glb(30, 1);
        mgr.set_glb(5000, 77);
        mgr.set_glb(5001, 88);
        assert_eq!(mgr.get_glb(-1), 0);
        assert_eq!(mgr.get_glb(30), 1);
        assert_eq!(mgr.get_glb(5000), 77);
        assert_eq!(mgr.get_glb(5001), 0);
        assert!(mgr.world(326).is_none());
        mgr.world_mut(326).set_game_data(4, 326);
        assert_eq!(mgr.world(326).unwrap().get_game_data(4), 326);
        assert_eq!(
            normalize_jx_path(r"\\settings\\battles\\maps/plain\\mapinfo.txt"),
            r"\settings\battles\maps\plain\mapinfo.txt"
        );
    }
}
