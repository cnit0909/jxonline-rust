//! Legacy JX `.txt`/`.tsv` loaders for `jx-combat` (`NpcS.txt`, `NpcGoldTemplate.txt`, `vi_dict.tsv`).

use std::collections::HashMap;

use jx_combat::npc_eval::{NpcFormulaParams, NpcLevelDataParams};
use jx_combat::{
    parse_pipe_base_int, NpcBaseElemDamage, NpcGoldTemplate, NpcGoldTemplateTable, NpcTemplate,
    NpcTemplateTable,
};
use jx_data::{DataRoot, TabFile};

fn col_f64(tab: &TabFile, row: usize, col: &str, default: f64) -> f64 {
    tab.get(row, col)
        .and_then(|s| s.trim().parse::<f64>().ok())
        .unwrap_or(default)
}


fn parse_pipe_range(raw: &str) -> (i32, i32) {
    let s = raw.trim();
    if s.is_empty() {
        return (0, 0);
    }
    let mut it = s.split('|');
    let lo = it
        .next()
        .and_then(|v| v.trim().parse::<i32>().ok())
        .unwrap_or(0);
    let hi = it
        .next()
        .and_then(|v| v.trim().parse::<i32>().ok())
        .unwrap_or(lo);
    if hi < lo { (lo, lo) } else { (lo, hi) }
}


pub fn load_npc_gold_templates(root: &DataRoot) -> NpcGoldTemplateTable {
        let Ok(txt) = root.read_text(r"\settings\npc\NpcGoldTemplate.txt") else {
            return NpcGoldTemplateTable::default();
        };
        let tab = TabFile::parse(&txt);
        let mut rows = Vec::with_capacity(tab.data_rows());
        for row in 2..=tab.height() {
            let label = tab.get(row, "类型").unwrap_or("").trim();
            if label.is_empty() {
                continue;
            }
            rows.push(NpcGoldTemplate {
                exp_mul: tab.get_int(row, "Exp", 1).max(1),
                life_mul: tab.get_int(row, "Life", 1).max(1),
                ar_mul: tab.get_int(row, "AttackRating", 1).max(1),
                def_mul: tab.get_int(row, "Defense", 1).max(1),
                min_dmg_mul: tab.get_int(row, "MinDamage", 1).max(1),
                max_dmg_mul: tab.get_int(row, "MaxDamage", 1).max(1),
                walk_speed_add: tab.get_int(row, "WalkSpeed", 0),
                fire_res: tab.get_int(row, "FireResist", 0),
                cold_res: tab.get_int(row, "ColdResist", 0),
                light_res: tab.get_int(row, "LightingResist", 0),
                poison_res: tab.get_int(row, "PoisonResist", 0),
                phys_res: tab.get_int(row, "PhycicsResist", 0),
                treasure: tab.get_int(row, "Treasure", 0),
            });
        }
        NpcGoldTemplateTable { rows }
    }


pub fn load_npc_templates(root: &DataRoot) -> NpcTemplateTable {
        let Ok(txt) = root.read_text(r"\settings\NpcS.txt") else {
            return NpcTemplateTable::default();
        };
        let tab = TabFile::parse(&txt);
        let mut rows = Vec::with_capacity(tab.data_rows());
        for row in 2..=tab.height() {
            let kind = tab.get_int(row, "Kind", 0) as i16;
            let series = tab.get_int(row, "Series", 0);
            let level_script = tab.get(row, "LevelScript").unwrap_or("").trim().to_string();
            let walk_speed = tab.get_int(row, "WalkSpeed", 4);
            let run_speed = tab.get_int(row, "RunSpeed", 10);
            let raw_attack_frame = tab.get_int(row, "AttackSpeed", 20);
            let attack_frame = if raw_attack_frame > 0 {
                raw_attack_frame as u64
            } else {
                20
            };
            let raw_cast_frame = tab.get_int(row, "CastSpeed", 20);
            let cast_frame = if raw_cast_frame > 0 {
                raw_cast_frame as u64
            } else {
                20
            };
            let vision_radius = tab.get_int(row, "VisionRadius", 400);
            let active_radius = tab.get_int(row, "ActiveRadius", 700);
            let ai_mode = parse_pipe_base_int(tab.get(row, "AIMode").unwrap_or(""), 4);
            let ai_params = [
                parse_pipe_base_int(tab.get(row, "AIParam1").unwrap_or(""), 0),
                parse_pipe_base_int(tab.get(row, "AIParam2").unwrap_or(""), 0),
                parse_pipe_base_int(tab.get(row, "AIParam3").unwrap_or(""), 0),
                parse_pipe_base_int(tab.get(row, "AIParam4").unwrap_or(""), 0),
                parse_pipe_base_int(tab.get(row, "AIParam5").unwrap_or(""), 0),
                parse_pipe_base_int(tab.get(row, "AIParam6").unwrap_or(""), 0),
                parse_pipe_base_int(tab.get(row, "AIParam7").unwrap_or(""), 0),
                parse_pipe_base_int(tab.get(row, "AIParam8").unwrap_or(""), 0),
                parse_pipe_base_int(tab.get(row, "AIParam9").unwrap_or(""), 0),
            ];
            let ai_max_time = tab.get_int(row, "AIMaxTime", 25).clamp(0, 255) as u8;
            let skill_cols = [
                ("Skill1", "Level1"),
                ("Skill2", "Level2"),
                ("Skill3", "Level3"),
                ("Skill4", "Level4"),
            ];
            let mut skills = [(0u16, 0i32); 4];
            let mut skill_level_exprs = [String::new(), String::new(), String::new(), String::new()];
            for (idx, (sk_col, lv_col)) in skill_cols.iter().enumerate() {
                let id = parse_pipe_base_int(tab.get(row, sk_col).unwrap_or(""), 0);
                let lv_expr = tab.get(row, lv_col).unwrap_or("").trim().to_string();
                if (1..2000).contains(&id) {
                    let base_lv = parse_pipe_base_int(&lv_expr, 1).max(0);
                    skills[idx] = (id as u16, base_lv);
                }
                skill_level_exprs[idx] = lv_expr;
            }
            let aura_id = tab.get_int(row, "AuraSkillId", 0);
            let aura_skill = if aura_id > 0 {
                let lv = parse_pipe_base_int(tab.get(row, "AuraSkillLevel").unwrap_or(""), 0).max(0);
                (aura_id as u16, lv)
            } else {
                (0, 0)
            };
            let passive_id = tab.get_int(row, "PasstSkillId", 0);
            let passive_skill = if passive_id > 0 {
                let lv = parse_pipe_base_int(tab.get(row, "PasstSkillLevel").unwrap_or(""), 0).max(0);
                (passive_id as u16, lv)
            } else {
                (0, 0)
            };
            let range_col = |col: &str| parse_pipe_range(tab.get(row, col).unwrap_or(""));
            let base_elem_damage = NpcBaseElemDamage {
                damage_base: [
                    range_col("PhysicalDamageBase"),
                    range_col("PoisonDamageBase"),
                    range_col("ColdDamageBase"),
                    range_col("FireDamageBase"),
                    range_col("LightingDamageBase"),
                ],
                magic_base: [
                    range_col("PhysicalMagicBase"),
                    range_col("PoisonMagicBase"),
                    range_col("ColdMagicBase"),
                    range_col("FireMagicBase"),
                    range_col("LightingMagicBase"),
                ],
            };
            let revive_frame = tab.get_int(row, "ReviveFrame", 0);
            let drop_rate_file = tab.get(row, "DropRateFile").unwrap_or("").trim().to_string();
            let treasure = tab.get_int(row, "Treasure", 0);
            let has_drops = !drop_rate_file.is_empty() && treasure > 0;
            let revive_ticks = if revive_frame > 0 {
                (revive_frame as u64).max(180)
            } else if walk_speed == 0 {
                // Training dummies (ReviveFrame=0, static) respawn quickly for Võ Sư quest
                27
            } else {
                360
            };
            let params = NpcFormulaParams {
                exp_param: col_f64(&tab, row, "ExpParam", 100.0),
                exp_p1: col_f64(&tab, row, "ExpParam1", 0.0),
                exp_p2: col_f64(&tab, row, "ExpParam2", 0.0),
                exp_p3: col_f64(&tab, row, "ExpParam3", 0.0),
                life_param: col_f64(&tab, row, "LifeParam", 100.0),
                life_p1: col_f64(&tab, row, "LifeParam1", 0.0),
                life_p2: col_f64(&tab, row, "LifeParam2", 0.0),
                life_p3: col_f64(&tab, row, "LifeParam3", 100.0),
                ar_param: col_f64(&tab, row, "ARParam", 100.0),
                ar_p1: col_f64(&tab, row, "ARParam1", 0.0),
                ar_p2: col_f64(&tab, row, "ARParam2", 0.0),
                ar_p3: col_f64(&tab, row, "ARParam3", 10.0),
                def_param: col_f64(&tab, row, "DefenseParam", 100.0),
                def_p1: col_f64(&tab, row, "DefenseParam1", 0.0),
                def_p2: col_f64(&tab, row, "DefenseParam2", 0.0),
                def_p3: col_f64(&tab, row, "DefenseParam3", 0.0),
                min_dmg_param: col_f64(&tab, row, "MinDamageParam", 100.0),
                min_dmg_p1: col_f64(&tab, row, "MinDamageParam1", 0.0),
                min_dmg_p2: col_f64(&tab, row, "MinDamageParam2", 0.0),
                min_dmg_p3: col_f64(&tab, row, "MinDamageParam3", 0.0),
                max_dmg_param: col_f64(&tab, row, "MaxDamageParam", 100.0),
                max_dmg_p1: col_f64(&tab, row, "MaxDamageParam1", 0.0),
                max_dmg_p2: col_f64(&tab, row, "MaxDamageParam2", 0.0),
                max_dmg_p3: col_f64(&tab, row, "MaxDamageParam3", 0.0),
            };
            let col_param = |col: &str| -> String {
                let s = tab.get(row, col).unwrap_or("").trim();
                if s.is_empty() { "0|0".to_string() } else { s.to_string() }
            };
            let level_data = NpcLevelDataParams {
                life_replenish: col_param("LifeReplenish"),
                fire_resist: col_param("FireResist"),
                cold_resist: col_param("ColdResist"),
                light_resist: col_param("LightResist"),
                poison_resist: col_param("PoisonResist"),
                physics_resist: col_param("PhysicsResist"),
            };
            let raw_hurt_frame = tab.get_int(row, "HurtFrame", 10);
            let hurt_frame = if raw_hurt_frame > 0 { raw_hurt_frame } else { 10 };
            let hit_recover = tab.get_int(row, "HitRecover", 0);
            let phys_res_max = tab.get_int(row, "PhysicsResistMax", 0);
            let fire_res_max = tab.get_int(row, "FireResistMax", 0);
            let cold_res_max = tab.get_int(row, "ColdResistMax", 0);
            let light_res_max = tab.get_int(row, "LightResistMax", 0);
            let poison_res_max = tab.get_int(row, "PoisonResistMax", 0);
            rows.push(NpcTemplate {
                kind,
                series,
                level_script,
                params,
                level_data,
                walk_speed,
                run_speed,
                attack_frame,
                cast_frame,
                hurt_frame,
                hit_recover,
                phys_res_max,
                fire_res_max,
                cold_res_max,
                light_res_max,
                poison_res_max,
                vision_radius,
                active_radius,
                ai_mode,
                ai_params,
                ai_max_time,
                skills,
                skill_level_exprs,
                aura_skill,
                passive_skill,
                base_elem_damage,
                revive_ticks,
                has_drops,
                drop_rate_file,
                treasure,
            });
        }
        NpcTemplateTable { rows }
    }


pub fn translate_npc_name_vi(root: &DataRoot, raw_name: &str) -> String {
    let trimmed = raw_name.trim();
    if trimmed.is_empty() {
        return String::new();
    }
    let dict = load_npc_names_vi(root);
    dict.get(trimmed).cloned().unwrap_or_else(|| trimmed.to_string())
}

pub fn load_npc_names_vi(root: &DataRoot) -> HashMap<String, String> {
    let mut out = HashMap::new();
    let Ok(txt) = root.read_text(r"\settings\vi_dict.tsv") else {
        return out;
    };
    for raw in txt.lines() {
        let line = raw.trim_end_matches('\r');
        let mut cols = line.splitn(3, '\t');
        let (Some(kind), Some(zh), Some(vi)) = (cols.next(), cols.next(), cols.next()) else {
            continue;
        };
        if kind.trim() != "npc" {
            continue;
        }
        let zh = zh.trim();
        let vi = vi.trim();
        if !zh.is_empty() && !vi.is_empty() {
            out.insert(zh.to_string(), vi.to_string());
        }
    }
    out
}

