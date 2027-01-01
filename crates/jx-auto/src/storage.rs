//! Per-character Auto-Play configuration persistence, named preset export/import
//! with pre-import backup, tolerant loading for corrupt/partial files, and safe reset (#675).
//!
//! Pure standard-library + `serde_json` (zero Bevy dependency) so unit tests and headless
//! clients/bots can exercise every persistence path directly.

use std::fs;
use std::path::{Path, PathBuf};

use serde_json::Value;

use crate::{AutoConfig, PickupFilter};

pub const MIN_RADIUS: f32 = 200.0;
pub const MAX_RADIUS: f32 = 1500.0;
pub const MIN_PCT: i32 = 1;
pub const MAX_PCT: i32 = 99;

/// Result of reading or parsing an Auto configuration file.
#[derive(Clone, Debug, PartialEq)]
pub struct LoadOutcome {
    pub config: AutoConfig,
    /// Human-readable Vietnamese warnings when a file is corrupt or has missing/invalid keys.
    pub warnings: Vec<String>,
    /// `true` if a file existed on disk; `false` when freshly falling back to defaults.
    pub found: bool,
}

/// Result of importing a named preset into a character's configuration.
#[derive(Clone, Debug, PartialEq)]
pub struct ImportOutcome {
    pub load: LoadOutcome,
    pub preset_path: PathBuf,
    pub backup_path: PathBuf,
    pub saved_path: PathBuf,
}

fn fnv1a_32(s: &str) -> u32 {
    let mut h: u32 = 0x811c_9dc5;
    for b in s.as_bytes() {
        h ^= *b as u32;
        h = h.wrapping_mul(0x0100_0193);
    }
    h
}

/// Converts an arbitrary account, character, or preset name into a safe single path segment
/// that cannot traverse directories and never collides on non-ASCII / case / punctuation differences.
pub fn safe_segment(raw: &str) -> String {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return "mac_dinh".to_string();
    }
    let mut slug = String::with_capacity(trimmed.len());
    let mut exact_ascii_lower = true;
    for ch in trimmed.chars() {
        if ch.is_ascii_lowercase() || ch.is_ascii_digit() || ch == '_' || ch == '-' {
            slug.push(ch);
        } else if ch.is_ascii_uppercase() {
            slug.push(ch.to_ascii_lowercase());
            exact_ascii_lower = false;
        } else {
            exact_ascii_lower = false;
            if !slug.ends_with('_') {
                slug.push('_');
            }
        }
    }
    let cleaned = slug.trim_matches('_');
    let base = if cleaned.is_empty() || cleaned == "." || cleaned == ".." {
        "cfg"
    } else {
        cleaned
    };
    if exact_ascii_lower && base == trimmed {
        base.to_string()
    } else {
        format!("{base}_{:08x}", fnv1a_32(trimmed))
    }
}

/// Path to a character's persisted Auto configuration:
/// `<base_dir>/chars/<account>/<role>.json`.
pub fn character_path(base_dir: &Path, account: &str, role: &str) -> PathBuf {
    base_dir
        .join("chars")
        .join(safe_segment(account))
        .join(format!("{}.json", safe_segment(role)))
}

/// Path to the pre-import backup of a character's Auto configuration:
/// `<base_dir>/chars/<account>/<role>.bak.json`.
pub fn character_backup_path(base_dir: &Path, account: &str, role: &str) -> PathBuf {
    base_dir
        .join("chars")
        .join(safe_segment(account))
        .join(format!("{}.bak.json", safe_segment(role)))
}

/// Path to a named exported preset:
/// `<base_dir>/presets/<preset_name>.json`.
pub fn preset_path(base_dir: &Path, preset_name: &str) -> Result<PathBuf, String> {
    let name = preset_name.trim();
    if name.is_empty() {
        return Err("Tên file cấu hình không được để trống.".to_string());
    }
    Ok(base_dir
        .join("presets")
        .join(format!("{}.json", safe_segment(name))))
}

/// Serializes an [`AutoConfig`] into readable JSON.
pub fn serialize_config(config: &AutoConfig) -> Result<String, String> {
    serde_json::to_string_pretty(config)
        .map_err(|e| format!("Không thể mã hóa cấu hình Auto: {e}"))
}

/// Parses JSON tolerantly:
/// - Corrupt JSON or non-object root falls back to [`AutoConfig::safe_default`] with a warning.
/// - Valid JSON objects preserve every valid field and substitute safe defaults only for
///   missing or invalid-type fields, reporting the affected keys in `warnings`.
pub fn parse_config_tolerant(raw: &str) -> LoadOutcome {
    let def = AutoConfig::safe_default();
    let value: Value = match serde_json::from_str(raw) {
        Ok(v) => v,
        Err(_) => {
            return LoadOutcome {
                config: def,
                warnings: vec![
                    "File cấu hình Auto bị hỏng, đã dùng mặc định an toàn.".to_string(),
                ],
                found: true,
            };
        }
    };
    let Some(obj) = value.as_object() else {
        return LoadOutcome {
            config: def,
            warnings: vec![
                "File cấu hình Auto không đúng định dạng đối tượng JSON, đã dùng mặc định an toàn."
                    .to_string(),
            ],
            found: true,
        };
    };

    let mut cfg = def.clone();
    let mut missing: Vec<&'static str> = Vec::new();
    let mut invalid: Vec<&'static str> = Vec::new();

    let parse_bool = |key: &'static str, out: &mut bool, missing: &mut Vec<&'static str>, invalid: &mut Vec<&'static str>| {
        match obj.get(key) {
            None => missing.push(key),
            Some(v) => match v.as_bool() {
                Some(b) => *out = b,
                None => invalid.push(key),
            },
        }
    };
    let parse_f32_range = |key: &'static str, min: f32, max: f32, out: &mut f32, missing: &mut Vec<&'static str>, invalid: &mut Vec<&'static str>| {
        match obj.get(key) {
            None => missing.push(key),
            Some(v) => match v.as_f64() {
                Some(r) if r.is_finite() && (r as f32) >= min && (r as f32) <= max => *out = r as f32,
                Some(r) if r.is_finite() => {
                    *out = (r as f32).clamp(min, max);
                    invalid.push(key);
                }
                _ => invalid.push(key),
            },
        }
    };
    let parse_u16 = |key: &'static str, out: &mut u16, missing: &mut Vec<&'static str>, invalid: &mut Vec<&'static str>| {
        match obj.get(key) {
            None => missing.push(key),
            Some(v) => match v.as_u64() {
                Some(n) if n <= u16::MAX as u64 => *out = n as u16,
                _ => invalid.push(key),
            },
        }
    };
    let parse_u16_range = |key: &'static str, min: u16, max: u16, out: &mut u16, missing: &mut Vec<&'static str>, invalid: &mut Vec<&'static str>| {
        match obj.get(key) {
            None => missing.push(key),
            Some(v) => match v.as_u64() {
                Some(n) if n >= min as u64 && n <= max as u64 => *out = n as u16,
                Some(n) => {
                    *out = (n as u16).clamp(min, max);
                    invalid.push(key);
                }
                None => invalid.push(key),
            },
        }
    };
    let parse_i32_range = |key: &'static str, min: i32, max: i32, out: &mut i32, missing: &mut Vec<&'static str>, invalid: &mut Vec<&'static str>| {
        match obj.get(key) {
            None => missing.push(key),
            Some(v) => match v.as_i64() {
                Some(n) if n >= min as i64 && n <= max as i64 => *out = n as i32,
                Some(n) => {
                    *out = (n as i32).clamp(min, max);
                    invalid.push(key);
                }
                None => invalid.push(key),
            },
        }
    };
    let parse_u32_range = |key: &'static str, min: u32, max: u32, out: &mut u32, missing: &mut Vec<&'static str>, invalid: &mut Vec<&'static str>| {
        match obj.get(key) {
            None => missing.push(key),
            Some(v) => match v.as_u64() {
                Some(n) if n >= min as u64 && n <= max as u64 => *out = n as u32,
                Some(n) => {
                    *out = (n as u32).clamp(min, max);
                    invalid.push(key);
                }
                None => invalid.push(key),
            },
        }
    };

    parse_f32_range("radius", MIN_RADIUS, MAX_RADIUS, &mut cfg.radius, &mut missing, &mut invalid);
    parse_bool("kill_npc", &mut cfg.kill_npc, &mut missing, &mut invalid);
    parse_bool("fight_near", &mut cfg.fight_near, &mut missing, &mut invalid);
    parse_f32_range("fight_near_dist", 0.0, 1500.0, &mut cfg.fight_near_dist, &mut missing, &mut invalid);
    parse_f32_range("keep_distance", 0.0, 1000.0, &mut cfg.keep_distance, &mut missing, &mut invalid);
    parse_bool("follow_target", &mut cfg.follow_target, &mut missing, &mut invalid);
    parse_bool("anchor_radius_enabled", &mut cfg.anchor_radius_enabled, &mut missing, &mut invalid);
    parse_bool("over_target", &mut cfg.over_target, &mut missing, &mut invalid);
    match obj.get("combat_skills") {
        None => missing.push("combat_skills"),
        Some(v) => match serde_json::from_value::<[u16; 5]>(v.clone()) {
            Ok(skills) => cfg.combat_skills = skills,
            Err(_) => invalid.push("combat_skills"),
        },
    }
    parse_u16("opener_skill", &mut cfg.opener_skill, &mut missing, &mut invalid);
    parse_u16("boss_skill", &mut cfg.boss_skill, &mut missing, &mut invalid);

    parse_bool("life_enabled", &mut cfg.life_enabled, &mut missing, &mut invalid);
    parse_i32_range("life_val", 0, 999_999, &mut cfg.life_val, &mut missing, &mut invalid);
    parse_i32_range("hp_pct", MIN_PCT, MAX_PCT, &mut cfg.hp_pct, &mut missing, &mut invalid);
    parse_u32_range("life_cd_ms", 100, 60_000, &mut cfg.life_cd_ms, &mut missing, &mut invalid);
    parse_bool("mana_enabled", &mut cfg.mana_enabled, &mut missing, &mut invalid);
    parse_i32_range("mana_val", 0, 999_999, &mut cfg.mana_val, &mut missing, &mut invalid);
    parse_i32_range("mp_pct", MIN_PCT, MAX_PCT, &mut cfg.mp_pct, &mut missing, &mut invalid);
    parse_u32_range("mana_cd_ms", 100, 60_000, &mut cfg.mana_cd_ms, &mut missing, &mut invalid);
    parse_bool("combo_life_enabled", &mut cfg.combo_life_enabled, &mut missing, &mut invalid);
    parse_i32_range("combo_life_stop_pct", MIN_PCT, 100, &mut cfg.combo_life_stop_pct, &mut missing, &mut invalid);
    parse_u32_range("combo_life_gap_ms", 50, 10_000, &mut cfg.combo_life_gap_ms, &mut missing, &mut invalid);
    match obj.get("combo_life_slots") {
        None => missing.push("combo_life_slots"),
        Some(v) => match serde_json::from_value::<[u8; 3]>(v.clone()) {
            Ok(slots) if slots.iter().all(|&s| (1..=3).contains(&s)) => cfg.combo_life_slots = slots,
            _ => invalid.push("combo_life_slots"),
        },
    }
    parse_bool("auto_buff", &mut cfg.auto_buff, &mut missing, &mut invalid);
    match obj.get("support_skills") {
        None => missing.push("support_skills"),
        Some(v) => match serde_json::from_value::<[u16; 3]>(v.clone()) {
            Ok(s) => cfg.support_skills = s,
            Err(_) => invalid.push("support_skills"),
        },
    }
    match obj.get("support_repeat_ms") {
        None => missing.push("support_repeat_ms"),
        Some(v) => match serde_json::from_value::<[u32; 3]>(v.clone()) {
            Ok(s) => cfg.support_repeat_ms = s.map(|n| n.clamp(1000, 300_000)),
            Err(_) => invalid.push("support_repeat_ms"),
        },
    }
    match obj.get("aura_skills") {
        None => missing.push("aura_skills"),
        Some(v) => match serde_json::from_value::<[u16; 3]>(v.clone()) {
            Ok(s) => cfg.aura_skills = s,
            Err(_) => invalid.push("aura_skills"),
        },
    }
    match obj.get("aura_repeat_ms") {
        None => missing.push("aura_repeat_ms"),
        Some(v) => match serde_json::from_value::<[u32; 3]>(v.clone()) {
            Ok(s) => cfg.aura_repeat_ms = s.map(|n| n.clamp(1000, 300_000)),
            Err(_) => invalid.push("aura_repeat_ms"),
        },
    }
    match obj.get("buff_mode") {
        None => missing.push("buff_mode"),
        Some(v) => match serde_json::from_value::<crate::BuffMode>(v.clone()) {
            Ok(m) => cfg.buff_mode = m,
            Err(_) => invalid.push("buff_mode"),
        },
    }
    parse_bool("life_rep_enabled", &mut cfg.life_rep_enabled, &mut missing, &mut invalid);
    parse_i32_range("life_rep_pct", MIN_PCT, MAX_PCT, &mut cfg.life_rep_pct, &mut missing, &mut invalid);
    parse_u16("life_rep_skill", &mut cfg.life_rep_skill, &mut missing, &mut invalid);
    parse_bool("anti_poison", &mut cfg.anti_poison, &mut missing, &mut invalid);

    match obj.get("pickup") {
        None => missing.push("pickup"),
        Some(v) => match serde_json::from_value::<PickupFilter>(v.clone()) {
            Ok(p) => cfg.pickup = p,
            Err(_) => invalid.push("pickup"),
        },
    }
    parse_bool("auto_repair", &mut cfg.auto_repair, &mut missing, &mut invalid);
    parse_bool("sell_trash", &mut cfg.sell_trash, &mut missing, &mut invalid);
    parse_i32_range("save_trash_price", 0, 100_000_000, &mut cfg.save_trash_price, &mut missing, &mut invalid);
    parse_bool("buy_hp_enabled", &mut cfg.buy_hp_enabled, &mut missing, &mut invalid);
    parse_u16_range("buy_hp_target", 1, 200, &mut cfg.buy_hp_target, &mut missing, &mut invalid);
    parse_u16_range("buy_hp_threshold", 0, 200, &mut cfg.buy_hp_threshold, &mut missing, &mut invalid);
    parse_bool("buy_mp_enabled", &mut cfg.buy_mp_enabled, &mut missing, &mut invalid);
    parse_u16_range("buy_mp_target", 1, 200, &mut cfg.buy_mp_target, &mut missing, &mut invalid);
    parse_u16_range("buy_mp_threshold", 0, 200, &mut cfg.buy_mp_threshold, &mut missing, &mut invalid);
    parse_bool("pick_money", &mut cfg.pick_money, &mut missing, &mut invalid);
    parse_bool("pick_equip", &mut cfg.pick_equip, &mut missing, &mut invalid);
    parse_bool("pick_not_equip", &mut cfg.pick_not_equip, &mut missing, &mut invalid);
    match obj.get("pick_kind") {
        None => missing.push("pick_kind"),
        Some(v) => match serde_json::from_value::<crate::PickKind>(v.clone()) {
            Ok(k) => cfg.pick_kind = k,
            Err(_) => invalid.push("pick_kind"),
        },
    }
    parse_bool("follow_pick", &mut cfg.follow_pick, &mut missing, &mut invalid);
    parse_bool("pick_fight_none", &mut cfg.pick_fight_none, &mut missing, &mut invalid);
    parse_bool("save_jewelry", &mut cfg.save_jewelry, &mut missing, &mut invalid);
    parse_bool("filter_equip_enabled", &mut cfg.filter_equip_enabled, &mut missing, &mut invalid);
    match obj.get("filter_magic") {
        None => missing.push("filter_magic"),
        Some(v) => match serde_json::from_value::<Vec<crate::MagicFilterRule>>(v.clone()) {
            Ok(rules) => cfg.filter_magic = rules,
            Err(_) => invalid.push("filter_magic"),
        },
    }
    parse_bool("stash_items", &mut cfg.stash_items, &mut missing, &mut invalid);
    parse_bool("stash_money", &mut cfg.stash_money, &mut missing, &mut invalid);
    parse_i32_range("stash_keep_money", 0, 1_000_000_000, &mut cfg.stash_keep_money, &mut missing, &mut invalid);
    parse_bool("withdraw_money", &mut cfg.withdraw_money, &mut missing, &mut invalid);
    parse_i32_range("withdraw_target_money", 0, 1_000_000_000, &mut cfg.withdraw_target_money, &mut missing, &mut invalid);
    parse_bool("sort_bag", &mut cfg.sort_bag, &mut missing, &mut invalid);
    parse_u32_range("sort_bag_interval_secs", 10, 600, &mut cfg.sort_bag_interval_secs, &mut missing, &mut invalid);
    parse_bool("follow_enabled", &mut cfg.follow_enabled, &mut missing, &mut invalid);
    match obj.get("follow_name") {
        None => missing.push("follow_name"),
        Some(v) => match v.as_str() {
            Some(s) => cfg.follow_name = s.to_string(),
            None => invalid.push("follow_name"),
        },
    }
    match obj.get("follow_radius") {
        None => missing.push("follow_radius"),
        Some(v) => match v.as_f64() {
            Some(r) if r.is_finite() => cfg.follow_radius = (r as f32).clamp(40.0, 1200.0),
            _ => invalid.push("follow_radius"),
        },
    }
    parse_bool("move_waypoints_enabled", &mut cfg.move_waypoints_enabled, &mut missing, &mut invalid);
    match obj.get("move_waypoints") {
        None => missing.push("move_waypoints"),
        Some(v) => match serde_json::from_value::<Vec<[i32; 2]>>(v.clone()) {
            Ok(wps) => cfg.move_waypoints = wps,
            Err(_) => invalid.push("move_waypoints"),
        },
    }
    parse_bool("party_enabled", &mut cfg.party_enabled, &mut missing, &mut invalid);
    match obj.get("party_kind") {
        None => missing.push("party_kind"),
        Some(v) => match serde_json::from_value::<crate::PartyKind>(v.clone()) {
            Ok(k) => cfg.party_kind = k,
            Err(_) => invalid.push("party_kind"),
        },
    }
    match obj.get("party_list") {
        None => missing.push("party_list"),
        Some(v) => match serde_json::from_value::<Vec<String>>(v.clone()) {
            Ok(list) => cfg.party_list = list,
            Err(_) => invalid.push("party_list"),
        },
    }
    parse_bool("auto_horse", &mut cfg.auto_horse, &mut missing, &mut invalid);
    parse_bool("return_to_anchor", &mut cfg.return_to_anchor, &mut missing, &mut invalid);
    parse_bool("auto_portal", &mut cfg.auto_portal, &mut missing, &mut invalid);
    parse_bool("tp_life_less", &mut cfg.tp_life_less, &mut missing, &mut invalid);
    parse_i32_range("tp_life_val", 0, 999_999, &mut cfg.tp_life_val, &mut missing, &mut invalid);
    parse_bool("tp_mana_less", &mut cfg.tp_mana_less, &mut missing, &mut invalid);
    parse_i32_range("tp_mana_val", 0, 999_999, &mut cfg.tp_mana_val, &mut missing, &mut invalid);
    parse_bool("tp_no_blood", &mut cfg.tp_no_blood, &mut missing, &mut invalid);
    parse_bool("tp_no_mana", &mut cfg.tp_no_mana, &mut missing, &mut invalid);
    parse_bool("tp_high_money", &mut cfg.tp_high_money, &mut missing, &mut invalid);
    parse_i32_range("tp_high_money_van", 0, 100_000, &mut cfg.tp_high_money_van, &mut missing, &mut invalid);
    parse_bool("tp_damage_equip", &mut cfg.tp_damage_equip, &mut missing, &mut invalid);
    parse_i32_range("tp_damage_dur", 0, 999, &mut cfg.tp_damage_dur, &mut missing, &mut invalid);
    parse_bool("tp_bag_full", &mut cfg.tp_bag_full, &mut missing, &mut invalid);
    parse_i32_range("tp_bag_free_min", 0, 60, &mut cfg.tp_bag_free_min, &mut missing, &mut invalid);
    parse_bool("return_from_portal", &mut cfg.return_from_portal, &mut missing, &mut invalid);
    parse_u32_range("return_from_portal_secs", 0, 300, &mut cfg.return_from_portal_secs, &mut missing, &mut invalid);

    let mut warnings = Vec::new();
    if !missing.is_empty() {
        warnings.push(format!(
            "Cấu hình Auto thiếu khóa ({}), đã dùng mặc định cho phần thiếu.",
            missing.join(", ")
        ));
    }
    if !invalid.is_empty() {
        warnings.push(format!(
            "Cấu hình Auto có giá trị không hợp lệ ({}), đã điều chỉnh về mặc định an toàn.",
            invalid.join(", ")
        ));
    }

    LoadOutcome {
        config: cfg,
        warnings,
        found: true,
    }
}

fn write_atomic(path: &Path, bytes: &[u8]) -> Result<(), String> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)
            .map_err(|e| format!("Không thể tạo thư mục {}: {e}", parent.display()))?;
    }
    let tmp = path.with_extension("tmp");
    fs::write(&tmp, bytes).map_err(|e| format!("Không thể ghi file tạm {}: {e}", tmp.display()))?;
    fs::rename(&tmp, path).map_err(|e| {
        let _ = fs::remove_file(&tmp);
        format!("Không thể lưu file {}: {e}", path.display())
    })
}

/// Saves a character's Auto configuration atomically.
pub fn save_character(
    base_dir: &Path,
    account: &str,
    role: &str,
    config: &AutoConfig,
) -> Result<PathBuf, String> {
    let path = character_path(base_dir, account, role);
    let json = serialize_config(config)?;
    write_atomic(&path, json.as_bytes())?;
    Ok(path)
}

/// Loads a character's Auto configuration. Never panics on missing or corrupt files.
pub fn load_character(base_dir: &Path, account: &str, role: &str) -> LoadOutcome {
    let path = character_path(base_dir, account, role);
    if !path.exists() {
        return LoadOutcome {
            config: AutoConfig::safe_default(),
            warnings: Vec::new(),
            found: false,
        };
    }
    match fs::read_to_string(&path) {
        Ok(raw) => parse_config_tolerant(&raw),
        Err(e) => LoadOutcome {
            config: AutoConfig::safe_default(),
            warnings: vec![format!(
                "Không thể đọc file cấu hình Auto ({e}), đã dùng mặc định an toàn."
            )],
            found: true,
        },
    }
}

/// Exports the current configuration to a named preset file.
pub fn export_preset(
    base_dir: &Path,
    preset_name: &str,
    config: &AutoConfig,
) -> Result<PathBuf, String> {
    let path = preset_path(base_dir, preset_name)?;
    let json = serialize_config(config)?;
    write_atomic(&path, json.as_bytes())?;
    Ok(path)
}

/// Imports a named preset into a character's configuration, backing up the character's
/// previous configuration to `.bak.json` BEFORE overwriting.
pub fn import_preset(
    base_dir: &Path,
    account: &str,
    role: &str,
    preset_name: &str,
    current_config: &AutoConfig,
) -> Result<ImportOutcome, String> {
    let src = preset_path(base_dir, preset_name)?;
    if !src.exists() {
        return Err(format!(
            "Không tìm thấy cấu hình \"{}\" ({}).",
            preset_name.trim(),
            src.display()
        ));
    }
    let raw = fs::read_to_string(&src)
        .map_err(|e| format!("Không thể đọc cấu hình \"{}\": {e}", preset_name.trim()))?;
    let load = parse_config_tolerant(&raw);

    // Backup existing character file (or current in-memory config if not saved yet) BEFORE writing.
    let char_path = character_path(base_dir, account, role);
    let backup_path = character_backup_path(base_dir, account, role);
    if char_path.exists() {
        let old_bytes = fs::read(&char_path)
            .map_err(|e| format!("Không thể sao lưu cấu hình cũ: {e}"))?;
        write_atomic(&backup_path, &old_bytes)?;
    } else {
        let old_json = serialize_config(current_config)?;
        write_atomic(&backup_path, old_json.as_bytes())?;
    }

    let saved_path = save_character(base_dir, account, role, &load.config)?;
    Ok(ImportOutcome {
        load,
        preset_path: src,
        backup_path,
        saved_path,
    })
}

/// Lists available preset file stems under `<base_dir>/presets/`.
pub fn list_presets(base_dir: &Path) -> Vec<String> {
    let dir = base_dir.join("presets");
    let Ok(entries) = fs::read_dir(dir) else {
        return Vec::new();
    };
    let mut names: Vec<String> = entries
        .flatten()
        .filter_map(|e| {
            let p = e.path();
            if p.extension().and_then(|s| s.to_str()) == Some("json") {
                p.file_stem().and_then(|s| s.to_str()).map(str::to_string)
            } else {
                None
            }
        })
        .collect();
    names.sort();
    names
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicU64, Ordering};

    static TMP_SEQ: AtomicU64 = AtomicU64::new(1);

    fn temp_dir(tag: &str) -> PathBuf {
        let id = TMP_SEQ.fetch_add(1, Ordering::Relaxed);
        let dir = std::env::temp_dir().join(format!(
            "jx_auto_test_{tag}_{}_{id}",
            std::process::id()
        ));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn save_and_load_preserves_all_fields_and_isolates_characters() {
        let dir = temp_dir("isolate");

        let cfg_a = AutoConfig {
            radius: 1100.0,
            hp_pct: 80,
            mp_pct: 60,
            auto_buff: false,
            pickup: PickupFilter::GoldAndMoney,
            return_to_anchor: false,
            auto_portal: true,
            ..AutoConfig::default()
        };
        let cfg_b = AutoConfig {
            radius: 450.0,
            hp_pct: 50,
            mp_pct: 30,
            auto_buff: true,
            pickup: PickupFilter::Off,
            return_to_anchor: true,
            auto_portal: false,
            ..AutoConfig::default()
        };

        // Two characters on the same account with accented vs unaccented Vietnamese names must never collide.
        save_character(&dir, "acc1", "Thuy", &cfg_a).unwrap();
        save_character(&dir, "acc1", "Thúy", &cfg_b).unwrap();
        // Same character name on a different account must also be isolated.
        save_character(&dir, "acc2", "Thuy", &cfg_b).unwrap();

        let la = load_character(&dir, "acc1", "Thuy");
        let lb = load_character(&dir, "acc1", "Thúy");
        let lc = load_character(&dir, "acc2", "Thuy");

        assert!(la.found && la.warnings.is_empty());
        assert!(lb.found && lb.warnings.is_empty());
        assert!(lc.found && lc.warnings.is_empty());
        assert_eq!(la.config, cfg_a);
        assert_eq!(lb.config, cfg_b);
        assert_eq!(lc.config, cfg_b);

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn corrupt_or_partial_config_never_panics_and_warns_player() {
        let dir = temp_dir("corrupt");

        // 1. Completely corrupt JSON file.
        let p_bad = character_path(&dir, "acc", "BadJson");
        fs::create_dir_all(p_bad.parent().unwrap()).unwrap();
        fs::write(&p_bad, "{not valid json!!!").unwrap();
        let bad = load_character(&dir, "acc", "BadJson");
        assert!(bad.found);
        assert_eq!(bad.config, AutoConfig::safe_default());
        assert!(!bad.warnings.is_empty());

        // 2. Partial JSON missing some keys + one wrong-type key: valid fields are kept, missing/bad get defaults.
        let p_part = character_path(&dir, "acc", "Partial");
        fs::write(
            &p_part,
            r#"{"radius": 1100.0, "hp_pct": "oops", "pickup": "GoldAndMoney"}"#,
        )
        .unwrap();
        let part = load_character(&dir, "acc", "Partial");
        assert!(part.found);
        assert_eq!(part.config.radius, 1100.0);
        assert_eq!(part.config.pickup, PickupFilter::GoldAndMoney);
        assert_eq!(part.config.hp_pct, AutoConfig::safe_default().hp_pct);
        assert_eq!(part.config.auto_portal, AutoConfig::safe_default().auto_portal);
        assert_eq!(part.warnings.len(), 2, "expected both missing-keys and invalid-keys warnings");

        // 3. Non-existent character returns clean default without warnings.
        let fresh = load_character(&dir, "acc", "BrandNew");
        assert!(!fresh.found);
        assert_eq!(fresh.config, AutoConfig::safe_default());
        assert!(fresh.warnings.is_empty());

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn export_and_import_preset_creates_backup_before_overwriting() {
        let dir = temp_dir("export_import");

        let old_cfg = AutoConfig {
            radius: 450.0,
            hp_pct: 55,
            mp_pct: 35,
            auto_buff: false,
            pickup: PickupFilter::Off,
            return_to_anchor: false,
            auto_portal: false,
            ..AutoConfig::default()
        };
        let preset_cfg = AutoConfig {
            radius: 1100.0,
            hp_pct: 80,
            mp_pct: 60,
            auto_buff: true,
            pickup: PickupFilter::GoldAndMoney,
            return_to_anchor: true,
            auto_portal: true,
            ..AutoConfig::default()
        };

        save_character(&dir, "huy", "NgaMi", &old_cfg).unwrap();
        let exported = export_preset(&dir, "Nga Mi Bãi 9x", &preset_cfg).unwrap();
        assert!(exported.exists());
        assert_eq!(list_presets(&dir).len(), 1);

        let imp = import_preset(&dir, "huy", "NgaMi", "Nga Mi Bãi 9x", &old_cfg).unwrap();
        assert_eq!(imp.load.config, preset_cfg);
        assert!(imp.load.warnings.is_empty());
        assert!(imp.backup_path.exists());

        // Backup contains the previous config verbatim.
        let bak_raw = fs::read_to_string(&imp.backup_path).unwrap();
        let bak = parse_config_tolerant(&bak_raw);
        assert_eq!(bak.config, old_cfg);

        // Character file now contains the imported config.
        let reloaded = load_character(&dir, "huy", "NgaMi");
        assert_eq!(reloaded.config, preset_cfg);

        // Importing a non-existent preset returns Err and leaves character config intact.
        assert!(import_preset(&dir, "huy", "NgaMi", "khong_ton_tai", &preset_cfg).is_err());
        assert_eq!(load_character(&dir, "huy", "NgaMi").config, preset_cfg);

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn safe_default_disables_risky_options_and_path_traversal_stays_contained() {
        let def = AutoConfig::safe_default();
        assert!(!def.auto_portal, "risky exit/spend options must default off");

        let dir = temp_dir("traversal");
        let p = preset_path(&dir, "../../etc/passwd").unwrap();
        assert!(p.starts_with(dir.join("presets")));
        assert!(preset_path(&dir, "   ").is_err());

        let _ = fs::remove_dir_all(&dir);
    }
}
