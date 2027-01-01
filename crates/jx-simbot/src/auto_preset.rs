//! Shared SHXT (`<= 9x`) faction Auto-Play presets reusing `jx_auto::AutoConfig`.
//!
//! Every skill ID below is verified against SHXT 2006 `settings/skills.txt` and `SECT_BASIC_SKILLS`
//! (`<= 9x` only; no passives in `buff_skills`, no attacks in `aura_skills`, no 120/150+ skills).

use jx_auto::AutoConfig;

use crate::config::ArchetypeConfig;

/// Auto preset combining shared `jx_auto::AutoConfig` with faction skill priority (SHXT <= 9x).
#[derive(Clone, Debug, PartialEq)]
pub struct FactionAutoPreset {
    pub auto: AutoConfig,
    pub primary_skills: Vec<u16>,
    pub buff_skills: Vec<u16>,
    pub aura_skills: Vec<u16>,
    pub preferred_range: f32,
}

impl Default for FactionAutoPreset {
    fn default() -> Self {
        let mut preset = Self {
            auto: AutoConfig::default(),
            primary_skills: vec![53, 1, 2],
            buff_skills: Vec::new(),
            aura_skills: Vec::new(),
            preferred_range: 120.0,
        };
        preset.sync_auto_slots();
        preset
    }
}

impl FactionAutoPreset {
    /// Mirror top primary/buff/aura skills into `jx_auto::AutoConfig` fixed slots.
    pub fn sync_auto_slots(&mut self) {
        self.auto.combat_skills = [0; 5];
        for (dst, &src) in self.auto.combat_skills.iter_mut().zip(self.primary_skills.iter()) {
            *dst = src;
        }
        self.auto.support_skills = [0; 3];
        for (dst, &src) in self.auto.support_skills.iter_mut().zip(self.buff_skills.iter()) {
            *dst = src;
        }
        self.auto.aura_skills = [0; 3];
        for (dst, &src) in self.auto.aura_skills.iter_mut().zip(self.aura_skills.iter()) {
            *dst = src;
        }
    }
}

fn non_zero_slice(arr: &[u16]) -> Vec<u16> {
    arr.iter().copied().filter(|&id| id != 0).collect()
}

/// Default SHXT (`<= 9x`) preset per sect. No 120/150+ skills.
pub fn default_preset_for_faction(faction: &str) -> FactionAutoPreset {
    let mut preset = match faction.trim().to_ascii_lowercase().as_str() {
        // Nga Mi: 9x Tam Nga (328) / Phong Sương (380); hồi máu Từ Hàng Phổ Độ (93);
        // hào quang Phổ Độ (332), Phật Tâm Từ Hựu (92), Lưu Thủy (86), Mộng Điệp (89), Thanh Âm (282).
        "emei" | "nga my" | "nga mi" | "峨嵋派" => FactionAutoPreset {
            auto: AutoConfig {
                radius: 750.0,
                hp_pct: 70,
                mp_pct: 45,
                auto_buff: true,
                life_rep_enabled: true,
                life_rep_skill: 93,
                ..AutoConfig::default()
            },
            primary_skills: vec![328, 380, 88, 91, 85, 80],
            buff_skills: vec![93],
            aura_skills: vec![332, 92, 86, 89, 282],
            preferred_range: 280.0,
        },
        // Thiên Vương: 9x Truy Tinh (323), Truy Phong (325), Phá Thiên (322);
        // tự buff Kim Chung Tráo (42), Tĩnh Tâm Quyết (33).
        "tianwang" | "thien vuong" | "天王帮" => FactionAutoPreset {
            auto: AutoConfig {
                radius: 700.0,
                hp_pct: 65,
                mp_pct: 30,
                auto_buff: true,
                ..AutoConfig::default()
            },
            primary_skills: vec![323, 325, 322, 41, 324, 32, 35, 31, 37, 30, 29, 34],
            buff_skills: vec![42, 33],
            aura_skills: Vec::new(),
            preferred_range: 96.0,
        },
        // Thiếu Lâm: 9x Đạt Ma (318), Hoành Tảo (319), Vô Tướng (321);
        // tự buff Như Lai Thiên Diệp (273), Bất Động Minh Vương (15); hào quang La Hán Trận (16).
        "shaolin" | "thieu lam" | "少林派" => FactionAutoPreset {
            auto: AutoConfig {
                hp_pct: 65,
                mp_pct: 30,
                auto_buff: true,
                ..AutoConfig::default()
            },
            primary_skills: vec![318, 319, 321, 271, 11, 19, 14, 10],
            buff_skills: vec![273, 15],
            aura_skills: vec![16],
            preferred_range: 120.0,
        },
        // Võ Đang: 9x Thiên Địa Vô Cực (365), Nhân Kiếm Hợp Nhất (368);
        // tự buff Tọa Vọng Vô Ngã (157); hào quang Thất Tinh Trận (159).
        "wudang" | "vo dang" | "武当派" => FactionAutoPreset {
            auto: AutoConfig {
                hp_pct: 65,
                mp_pct: 50,
                auto_buff: true,
                ..AutoConfig::default()
            },
            primary_skills: vec![365, 368, 165, 267, 164, 153, 155],
            buff_skills: vec![157],
            aura_skills: vec![159],
            preferred_range: 300.0,
        },
        // Đường Môn: 9x Nhiếp Hồn (339), Bạo Vũ (302), Cửu Cung (342). (48 Tâm Nhãn là passive.)
        "tangmen" | "duong mon" | "唐门" => FactionAutoPreset {
            auto: AutoConfig {
                hp_pct: 60,
                mp_pct: 40,
                auto_buff: true,
                ..AutoConfig::default()
            },
            primary_skills: vec![339, 302, 342, 58, 341, 50, 54, 47, 45],
            buff_skills: Vec::new(),
            aura_skills: Vec::new(),
            preferred_range: 320.0,
        },
        // Ngũ Độc: 9x Âm Phong (353), Huyền Âm (355); hào quang Vô Hình Độc (69).
        "wudu" | "ngu doc" | "五毒教" => FactionAutoPreset {
            auto: AutoConfig {
                hp_pct: 65,
                mp_pct: 45,
                auto_buff: true,
                ..AutoConfig::default()
            },
            primary_skills: vec![353, 355, 74, 68, 63, 65],
            buff_skills: Vec::new(),
            aura_skills: vec![69],
            preferred_range: 260.0,
        },
        // Thúy Yên: 9x Băng Tung (336), Băng Tâm (337);
        // tự buff Tuyết Ảnh (109), Hộ Thể Hàn Băng (100).
        "cuiyan" | "thuy yen" | "翠烟门" => FactionAutoPreset {
            auto: AutoConfig {
                hp_pct: 65,
                mp_pct: 45,
                auto_buff: true,
                ..AutoConfig::default()
            },
            primary_skills: vec![336, 337, 108, 111, 113, 99, 102],
            buff_skills: vec![109, 100],
            aura_skills: Vec::new(),
            preferred_range: 280.0,
        },
        // Cái Bang: 9x Phi Long (357), Thiên Hạ Vô Cẩu (359);
        // tự buff Túy Điệp Cuồng Vũ (130), Đả Cẩu Bổng (124).
        "gaibang" | "cai bang" | "丐帮" => FactionAutoPreset {
            auto: AutoConfig {
                hp_pct: 65,
                mp_pct: 40,
                auto_buff: true,
                ..AutoConfig::default()
            },
            primary_skills: vec![357, 359, 128, 125, 122, 119],
            buff_skills: vec![130, 124],
            aura_skills: Vec::new(),
            preferred_range: 260.0,
        },
        // Thiên Nhẫn: 9x Vân Long Kích (361), Thiên Ngoại Lưu Tinh (362);
        // tự buff Thiên Ma Giải Thể (150).
        "tianren" | "thien nhan" | "天忍教" => FactionAutoPreset {
            auto: AutoConfig {
                hp_pct: 65,
                mp_pct: 40,
                auto_buff: true,
                ..AutoConfig::default()
            },
            primary_skills: vec![361, 362, 142, 148, 141, 138, 135, 145],
            buff_skills: vec![150],
            aura_skills: Vec::new(),
            preferred_range: 240.0,
        },
        // Côn Lôn: 9x Ngạo Tuyết (372), Lôi Động (375);
        // tự buff Nhất Khí Tam Thanh (178), Thanh Phong Phù (171), Thiên Thanh Địa Trọc (173).
        "kunlun" | "con lon" | "昆仑派" => FactionAutoPreset {
            auto: AutoConfig {
                hp_pct: 65,
                mp_pct: 45,
                auto_buff: true,
                ..AutoConfig::default()
            },
            primary_skills: vec![372, 375, 182, 175, 172, 169, 179],
            buff_skills: vec![178, 171, 173],
            aura_skills: Vec::new(),
            preferred_range: 290.0,
        },
        _ => FactionAutoPreset::default(),
    };
    preset.sync_auto_slots();
    preset
}

/// Resolve an archetype's effective preset, applying `config.json` overrides on top of faction defaults.
pub fn resolve_archetype_preset(arch: &ArchetypeConfig) -> FactionAutoPreset {
    let mut preset = default_preset_for_faction(&arch.faction);
    if let Some(auto) = &arch.auto {
        preset.auto = auto.clone();
        let auto_combat = non_zero_slice(&auto.combat_skills);
        if !auto_combat.is_empty() {
            preset.primary_skills = auto_combat;
        }
        let auto_support = non_zero_slice(&auto.support_skills);
        if !auto_support.is_empty() {
            preset.buff_skills = auto_support;
        }
        let auto_auras = non_zero_slice(&auto.aura_skills);
        if !auto_auras.is_empty() {
            preset.aura_skills = auto_auras;
        }
    }
    if !arch.skill_priority.is_empty() {
        preset.primary_skills = arch.skill_priority.clone();
    }
    if !arch.buff_skills.is_empty() {
        preset.buff_skills = arch.buff_skills.clone();
    }
    if !arch.aura_skills.is_empty() {
        preset.aura_skills = arch.aura_skills.clone();
    }
    preset.sync_auto_slots();
    preset
}

/// Select the next skill to cast for a bot following the shared Auto preset:
/// 1. Activate preferred aura if none is active.
/// 2. Cast preferred buff when `auto_buff && buff_ready`.
/// 3. Cast highest-priority available primary skill.
pub fn select_next_skill(
    preset: &FactionAutoPreset,
    available_skills: &[u16],
    active_aura: Option<u16>,
    buff_ready: bool,
) -> Option<u16> {
    if active_aura.is_none() {
        if let Some(&aura) = preset.aura_skills.iter().find(|id| available_skills.contains(id)) {
            return Some(aura);
        }
    }
    if preset.auto.auto_buff && buff_ready {
        if let Some(&buff) = preset.buff_skills.iter().find(|id| available_skills.contains(id)) {
            return Some(buff);
        }
    }
    preset
        .primary_skills
        .iter()
        .copied()
        .find(|id| available_skills.contains(id))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn distinct_factions_choose_distinct_auto_skills() {
        let emei = default_preset_for_faction("emei");
        let tw = default_preset_for_faction("tianwang");
        let wd = default_preset_for_faction("wudang");

        assert_ne!(emei.primary_skills, tw.primary_skills);
        assert_ne!(emei.auto.hp_pct, tw.auto.hp_pct);
        assert_eq!(emei.auto.aura_skills[0], 332);
        assert_eq!(tw.auto.support_skills[0], 42);
        assert_eq!(wd.auto.aura_skills[0], 159);
        assert_eq!(wd.auto.support_skills[0], 157);

        // Emei activates aura first (332 Phổ Độ / 92 Phật Tâm), then heal/buff (93), then primary (328)
        let emei_skills = [328, 93, 92];
        assert_eq!(select_next_skill(&emei, &emei_skills, None, true), Some(92));
        assert_eq!(select_next_skill(&emei, &emei_skills, Some(92), true), Some(93));
        assert_eq!(select_next_skill(&emei, &emei_skills, Some(92), false), Some(328));

        // Tianwang casts Kim Chung Tráo (42) when ready, then melee primary (323)
        let tw_skills = [323, 42, 33];
        assert_eq!(select_next_skill(&tw, &tw_skills, None, true), Some(42));
        assert_eq!(select_next_skill(&tw, &tw_skills, None, false), Some(323));

        // Wudang activates Thất Tinh Trận (159), then Tọa Vọng Vô Ngã (157), then 365
        let wd_skills = [365, 157, 159];
        assert_eq!(select_next_skill(&wd, &wd_skills, None, true), Some(159));
        assert_eq!(select_next_skill(&wd, &wd_skills, Some(159), true), Some(157));
        assert_eq!(select_next_skill(&wd, &wd_skills, Some(159), false), Some(365));
    }

    #[test]
    fn config_json_overrides_faction_preset() {
        let raw = r#"{
            "id": "tw_custom",
            "faction": "tianwang",
            "skill_priority": [325, 323],
            "buff_skills": [33],
            "auto": { "hp_pct": 80, "mp_pct": 25, "auto_buff": false, "radius": 600.0 }
        }"#;
        let arch: ArchetypeConfig = serde_json::from_str(raw).unwrap();
        let resolved = resolve_archetype_preset(&arch);
        assert_eq!(resolved.auto.hp_pct, 80);
        assert!(!resolved.auto.auto_buff);
        assert_eq!(resolved.primary_skills, vec![325, 323]);
        assert_eq!(resolved.auto.combat_skills[0], 325);
        // Buff skipped when auto_buff overridden to false
        assert_eq!(select_next_skill(&resolved, &[325, 33], None, true), Some(325));
    }

    #[test]
    fn all_ten_shxt_factions_have_valid_presets() {
        for faction in [
            "shaolin", "tianwang", "tangmen", "wudu", "emei",
            "cuiyan", "gaibang", "tianren", "wudang", "kunlun",
        ] {
            let p = default_preset_for_faction(faction);
            assert!(!p.primary_skills.is_empty(), "{faction} primary_skills empty");
            for &id in p.primary_skills.iter().chain(&p.buff_skills).chain(&p.aura_skills) {
                assert!(id < 400, "{faction} skill {id} looks post-SHXT");
            }
        }
    }
}
