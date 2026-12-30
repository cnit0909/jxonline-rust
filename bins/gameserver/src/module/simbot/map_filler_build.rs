//! Ephemeral SHXT character and gear builder for dynamic per-map filler bots (#948).
//!
//! Strictly capped at SHXT scope (levels 10-99, 24 sect build paths <= 9x skills,
//! blue/purple/HKMP gear only) with two-pass tiềm năng allocation so every bot can
//! wear all rolled items and stay healthy against training-map monsters.

use std::collections::HashSet;
use std::sync::atomic::Ordering;

use jx_item::{ItemInstance, ItemTemplate, ITEM_GENRE_EQUIP, ITEM_GENRE_MEDICINE, QUALITY_PURPLE};
use jx_role::starter_role_data;
use jx_simbot::companion_paths::CompanionPath;
use jx_simbot::ArchetypeConfig;

use crate::item::equip_slots_for_detail;
use crate::listen::{Role, World};
use crate::module::admin_card;
use crate::player::{faction_id_u8 as faction_id_from_str, StatKind};

use super::{bot_card, BOT_ACCOUNT_PREFIX};

/// Start of the dedicated account-ID namespace for ephemeral map-filler bots.
/// World bots use `1..1_000_000`; player companions use `1_000_001..2_000_000`.
pub const MAP_BOT_ID_START: u32 = 2_000_001;

/// SHXT general Hoàng Kim sets eligible for high-level (`>= 80`) xịn rolls.
const SHXT_GENERAL_GOLD_SETS: [u16; 4] = [33, 34, 36, 38];

/// Equipment `detail` slots supported by `magicattriblevel.txt` purple crafting.
const PURPLE_DETAILS: [u16; 7] = [0, 1, 2, 5, 6, 7, 8];

/// Vietnamese martial-arts display names for ephemeral training bots.
const FILLER_NAMES: &[&str] = &[
    "BachLong",
    "ThanhPhong",
    "TuyetSon",
    "CoDocKiem",
    "ThietChuyVuong",
    "HoangHoaDao",
    "LamKiemKhach",
    "NhatKiem",
    "VoAnhCuoc",
    "BangTamNu",
    "HoaVuong",
    "HuyenVu",
    "LuuThuy",
    "PhiLong",
    "TruongGiang",
    "DaiHiep",
    "TuongDuong",
    "TieuDaoTu",
    "LienHoaChưởng",
    "KiemVoTinh",
    "DocCoKiem",
    "LaHanQuyen",
    "ThienVuongThuong",
    "DuongMonAmKhi",
    "NguDocChuong",
    "NgaMiTam",
    "ThuyYenTuyet",
    "CaiBangRong",
    "ThienNhanHoa",
    "VoDangDao",
    "ConLonLoi",
    "NamCung",
    "DongPhuong",
    "TayMon",
    "BacCai",
    "TrungThan",
    "MaGiaoKhach",
    "HongNhan",
    "BichNgoc",
    "ThanhVan",
    "PhuongHoang",
    "KyLan",
    "SongKiem",
    "TuyetAnh",
    "PhiTuyet",
    "HoangKimKhach",
    "LoiDinh",
    "HanSuong",
    "ThienLoi",
    "DiaSat",
    "VuongTu",
    "HacLong",
    "KimSieu",
    "MocKiem",
    "ThuyKiem",
    "HoaDao",
    "ThoCon",
    "MinhNguyet",
    "TinhPhong",
    "LangTu",
];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum GearTier {
    NormalBlue,
    GoodBlue,
    Purple,
    XinGold,
}

pub fn is_map_filler_id(id: u32) -> bool {
    id >= MAP_BOT_ID_START
}

pub fn parse_bot_id(account: &str) -> Option<u32> {
    account.strip_prefix(BOT_ACCOUNT_PREFIX)?.parse::<u32>().ok()
}

pub fn is_map_filler_account(account: &str) -> bool {
    parse_bot_id(account).is_some_and(is_map_filler_id)
}

pub fn filler_account_key(bot_id: u32) -> String {
    format!("{BOT_ACCOUNT_PREFIX}{bot_id}")
}

pub(crate) fn mix64(mut x: u64) -> u64 {
    x = x.wrapping_add(0x9E37_79B9_7F4A_7C15);
    x = (x ^ (x >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
    x = (x ^ (x >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
    x ^ (x >> 31)
}

/// Weighted SHXT gear tier roll scaled by `bot_level`.
pub fn roll_gear_tier(bot_level: i32, seed: u64) -> GearTier {
    let pct = (mix64(seed ^ 0x4745_4152) % 100) as u32;
    if bot_level < 30 {
        if pct < 50 {
            GearTier::NormalBlue
        } else {
            GearTier::GoodBlue
        }
    } else if bot_level < 80 {
        if pct < 35 {
            GearTier::NormalBlue
        } else if pct < 75 {
            GearTier::GoodBlue
        } else {
            GearTier::Purple
        }
    } else if pct < 25 {
        GearTier::NormalBlue
    } else if pct < 60 {
        GearTier::GoodBlue
    } else if pct < 88 {
        GearTier::Purple
    } else {
        GearTier::XinGold
    }
}

/// Sex obeying SHXT sect restrictions (Thiếu Lâm male-only; Nga Mi & Thúy Yên female-only).
pub fn pick_sex_for_faction(faction: &str, seed: u64) -> i32 {
    match faction {
        "shaolin" => 0,
        "emei" | "cuiyan" => 1,
        _ => (mix64(seed ^ 0x5345_5800) % 2) as i32,
    }
}

/// Pick a unique display name that does not collide with `used`.
pub fn pick_unique_name(used: &HashSet<String>, seed: u64) -> String {
    let start = (mix64(seed ^ 0x4E41_4D45) as usize) % FILLER_NAMES.len();
    for offset in 0..FILLER_NAMES.len() {
        let base = FILLER_NAMES[(start + offset) % FILLER_NAMES.len()];
        // Keep ASCII-safe martial names without stray accents that might break legacy fonts.
        let clean = if base == "LienHoaChưởng" {
            "LienHoaChuong"
        } else {
            base
        };
        if !used.contains(clean) {
            return clean.to_string();
        }
    }
    let base = FILLER_NAMES[start];
    let clean = if base == "LienHoaChưởng" {
        "LienHoaChuong"
    } else {
        base
    };
    for suffix in 2..=9999u32 {
        let cand = format!("{clean}{suffix}");
        if !used.contains(&cand) {
            return cand;
        }
    }
    format!("HiepKhach{seed}")
}

/// Median regular monster level for a map, filtering out high-level boss outliers (`>= 95`)
/// when the map's lower quartile is below 70.
pub fn compute_map_level(npc_levels: &[i16]) -> Option<i32> {
    let mut sorted: Vec<i16> = npc_levels.iter().copied().filter(|&lv| lv > 0).collect();
    if sorted.is_empty() {
        return None;
    }
    sorted.sort_unstable();
    let filtered: Vec<i16> = if sorted.len() >= 4 && sorted[sorted.len() / 4] < 70 {
        let regular: Vec<i16> = sorted.iter().copied().filter(|&lv| lv < 95).collect();
        if regular.is_empty() {
            sorted
        } else {
            regular
        }
    } else {
        sorted
    };
    Some(i32::from(filtered[filtered.len() / 2]))
}

/// Natural bot level around `map_level` (`-3..=+5` jitter), clamped to SHXT `[10, 99]`.
pub fn roll_bot_level(map_level: i32, seed: u64) -> i32 {
    let jitter = (mix64(seed ^ 0x4C56_4C00) % 9) as i32 - 3;
    (map_level + jitter).clamp(10, 99)
}

/// Build an [`ArchetypeConfig`] from a [`CompanionPath`] so `Life` uses the exact SHXT build.
pub fn archetype_for_path(path: &CompanionPath, tables: &crate::player::PlayerTables) -> ArchetypeConfig {
    let mut buff_skills = Vec::new();
    let mut aura_skills = Vec::new();
    for &id in &path.buffs {
        if tables.skill_def(id).is_some_and(|d| d.is_aura) {
            aura_skills.push(id);
        } else {
            buff_skills.push(id);
        }
    }
    ArchetypeConfig {
        id: path.id.clone(),
        faction: path.faction.clone(),
        skill_priority: path.skill_priority(),
        buff_skills,
        aura_skills,
        auto: None,
        role: path.role.clone(),
    }
}

/// Relocate an ephemeral map-filler bot back onto its training map after firing its bound
/// `Thần Hành Phù` when the map/cave has no `shenxingfu.lua` menu entry.
pub fn relocate_after_talisman(world: &World, role: &mut Role, dest: (i32, i32, i32)) {
    (role.world, role.x, role.y) = dest;
    role.dialog = None;
    role.stats.set_fight_state(1);
    let _ = crate::listen::sync_zone_fight_state(&world.safe_zones, role);
}

/// Ensure a map-filler bot holds healthy HP (40) and MP (20) potion stacks for its level.
pub fn top_up_potions(role: &mut Role, world: &World) {
    let pot_level = (role.stats.level / 20 + 1).clamp(1, 5);
    for (detail, target_count) in [(0u16, 40i32), (1u16, 20i32)] {
        let have: i32 = role
            .stats
            .bag
            .iter()
            .filter(|i| i.genre == ITEM_GENRE_MEDICINE && i.detail == detail)
            .map(|i| i.count.max(1) as i32)
            .sum();
        let need = (target_count - have).max(0) as u16;
        if need > 0 {
            let _ = role.stats.add_potion(
                &world.item_catalog,
                detail as u8,
                pot_level,
                need,
                &mut || world.next_uid.fetch_add(1, Ordering::Relaxed),
            );
        }
    }
    role.stats.ensure_grids_placed();
}

/// Candidate equipment piece paired with its target equip slot index.
struct CandidateEquip {
    slot: usize,
    detail: u16,
    kind: Option<u16>,
    item: ItemInstance,
}

fn weapon_spec_for_path(path: &CompanionPath, world: &World) -> Option<(u16, Option<u16>)> {
    let limit = world
        .player_tables
        .skill_def(path.main)
        .map_or(0, |d| d.eqt_limit);
    match limit {
        -1 => None,
        code if code >= 0 => Some((code as u16 / 100, Some(code as u16 % 100))),
        _ => Some((0, None)),
    }
}

fn template_matches_role(
    tpl: &ItemTemplate,
    detail: u16,
    kind: Option<u16>,
    bot_level: i32,
    sex: i32,
    fid: Option<u8>,
) -> bool {
    u16::from(tpl.detail) == detail
        && kind.is_none_or(|k| u16::from(tpl.particular) == k)
        && tpl.req_level <= bot_level
        && tpl.req_sex.is_none_or(|rs| i32::from(rs) == sex)
        && tpl.req_faction.is_none_or(|rf| fid == Some(rf))
}

fn make_blue_for_template(
    world: &World,
    tpl: &ItemTemplate,
    series: u8,
    good: bool,
    bot_level: i32,
    uid: u32,
) -> Option<ItemInstance> {
    let grade = (bot_level / 10).clamp(1, 10);
    let magic = if good {
        let m = grade.clamp(2, 6);
        [m, m, (m - 1).max(1), (m - 2).max(0), 0, 0]
    } else {
        let m = (grade / 2).clamp(1, 3);
        [m, (m - 1).max(0), 0, 0, 0, 0]
    };
    world.item_catalog.make_lua_item_with_levels(
        ITEM_GENRE_EQUIP,
        u16::from(tpl.detail),
        u16::from(tpl.particular),
        tpl.level,
        series,
        0,
        Some(magic),
        uid,
    )
}

fn pick_best_template<'a>(
    world: &'a World,
    detail: u16,
    kind: Option<u16>,
    bot_level: i32,
    sex: i32,
    fid: Option<u8>,
    max_req_budget: Option<(i32, i32, i32, i32)>,
    seed: u64,
) -> Option<&'a ItemTemplate> {
    let mut fits: Vec<&ItemTemplate> = world
        .item_catalog
        .templates
        .iter()
        .filter(|t| template_matches_role(t, detail, kind, bot_level, sex, fid))
        .filter(|t| {
            max_req_budget.is_none_or(|(ms, md, mv, me)| {
                t.req_str <= ms && t.req_dex <= md && t.req_vit <= mv && t.req_eng <= me
            })
        })
        .collect();
    if fits.is_empty() {
        return None;
    }
    fits.sort_by_key(|t| {
        let mix = mix64(seed ^ u64::from(t.particular).wrapping_mul(0x9E37_79B9) ^ (t.level as u64));
        (std::cmp::Reverse(t.level), mix)
    });
    // Pick among the top few templates of the highest level band for visual variety.
    let top_level = fits[0].level;
    let top_band: Vec<&ItemTemplate> = fits.into_iter().filter(|t| t.level >= top_level - 1).take(6).collect();
    Some(top_band[(mix64(seed ^ 0x5450_4C00) as usize) % top_band.len()])
}

fn roll_slot_item(
    world: &World,
    detail: u16,
    kind: Option<u16>,
    bot_level: i32,
    sex: i32,
    series: u8,
    fid: Option<u8>,
    tier: GearTier,
    seed: u64,
) -> Option<ItemInstance> {
    let tpl = pick_best_template(world, detail, kind, bot_level, sex, fid, None, seed)?;
    let uid = world.next_uid.fetch_add(1, Ordering::Relaxed);
    match tier {
        GearTier::NormalBlue => make_blue_for_template(world, tpl, series, false, bot_level, uid),
        GearTier::GoodBlue => make_blue_for_template(world, tpl, series, true, bot_level, uid),
        GearTier::Purple | GearTier::XinGold => {
            if PURPLE_DETAILS.contains(&detail) {
                if let Some(p) = world.item_catalog.roll_purple_for_template(tpl, series, seed, uid) {
                    if p.quality == QUALITY_PURPLE && p.req_level <= bot_level {
                        return Some(p);
                    }
                }
            }
            make_blue_for_template(world, tpl, series, true, bot_level, uid)
        }
    }
}

fn roll_xin_gold_pieces(
    world: &World,
    path: &CompanionPath,
    bot_level: i32,
    sex: i32,
    fid: Option<u8>,
    seed: u64,
) -> Vec<ItemInstance> {
    if bot_level < 80 {
        return Vec::new();
    }
    let main_def = world.player_tables.skill_def(path.main);
    let mut pool: Vec<i32> = world
        .item_catalog
        .gold_equips
        .iter()
        .filter(|g| g.genre == ITEM_GENRE_EQUIP && g.detail < 10)
        .filter(|g| g.req_level <= bot_level)
        .filter(|g| g.req_sex.is_none_or(|rs| i32::from(rs) == sex))
        .filter(|g| {
            (fid.is_some() && g.req_faction == fid)
                || (g.req_faction.is_none() && SHXT_GENERAL_GOLD_SETS.contains(&g.set_id))
        })
        .filter(|g| {
            if g.detail <= 1 {
                let code = i32::from(g.detail) * 100 + i32::from(g.particular);
                main_def.is_none_or(|d| d.check_weapon(code).is_ok())
            } else {
                true
            }
        })
        .map(|g| i32::from(g.gold_id))
        .collect();
    if pool.is_empty() {
        return Vec::new();
    }
    pool.sort_by_key(|&gid| mix64(seed ^ (gid as u64).wrapping_mul(0x517C_C1B7)));
    let target_count = 1 + (mix64(seed ^ 0x474F_4C44) % 3) as usize;
    let mut used_slots = HashSet::new();
    let mut out = Vec::new();
    for gid in pool {
        if out.len() >= target_count {
            break;
        }
        let uid = world.next_uid.fetch_add(1, Ordering::Relaxed);
        let Some(item) = world.item_catalog.make_gold_equip_by_id(gid, uid, seed ^ u64::from(uid)) else {
            continue;
        };
        let Some(&slot) = equip_slots_for_detail(item.detail).iter().find(|s| !used_slots.contains(*s)) else {
            continue;
        };
        used_slots.insert(slot);
        out.push(item);
    }
    out
}

fn roll_horse_for_level(world: &World, path: &CompanionPath, bot_level: i32, seed: u64) -> Option<ItemInstance> {
    if bot_level < 20 {
        return None;
    }
    if world
        .player_tables
        .skill_def(path.main)
        .is_some_and(|d| d.check_horse(true).is_err())
    {
        return None;
    }
    let max_req = if bot_level >= 80 {
        80
    } else if bot_level >= 60 {
        60
    } else {
        50
    };
    let mut horses: Vec<&ItemTemplate> = world
        .item_catalog
        .templates
        .iter()
        .filter(|t| t.detail == 10 && t.req_level <= bot_level && t.req_level <= max_req)
        .collect();
    if horses.is_empty() {
        return None;
    }
    horses.sort_by_key(|t| (std::cmp::Reverse(t.req_level), std::cmp::Reverse(t.level), mix64(seed ^ u64::from(t.particular))));
    let best_req = horses[0].req_level;
    let band: Vec<&ItemTemplate> = horses.into_iter().filter(|t| t.req_level == best_req).collect();
    let tpl = band[(mix64(seed ^ 0x484F_5253) as usize) % band.len()];
    let uid = world.next_uid.fetch_add(1, Ordering::Relaxed);
    world
        .item_catalog
        .make_lua_item(ITEM_GENRE_EQUIP, 10, u16::from(tpl.particular), tpl.level, 0, uid)
}

/// Build an ephemeral map-filler `Role` strictly within SHXT rules.
#[allow(clippy::too_many_arguments)]
pub fn build_map_filler_role(
    world: &World,
    bot_id: u32,
    name: String,
    path: &CompanionPath,
    bot_level: i32,
    spawn_at: (i32, i32, i32),
    seed: u64,
    forced_tier: Option<GearTier>,
) -> (Role, GearTier) {
    let tables = &world.player_tables;
    let bot_level = bot_level.clamp(10, 99);
    let fid = faction_id_from_str(&path.faction);
    let series = fid
        .and_then(|f| admin_card::faction_series(usize::from(f)))
        .unwrap_or((seed % 5) as u8);
    let sex = pick_sex_for_faction(&path.faction, seed);
    let account = filler_account_key(bot_id);
    let data = starter_role_data(&account, &name, series, sex, spawn_at.0);
    let mut role = Role::from_role_data(
        &data,
        tables,
        &world.item_catalog,
        &world.obstacles,
        spawn_at,
    );
    world.map_rules.apply(spawn_at.0, &mut role.stats);
    role.stats.set_level(bot_level, tables);
    if let Some(f) = fid {
        admin_card::join_faction(&mut role, world, usize::from(f));
    }

    // Spend skill points strictly along the 24-path SHXT build priority (req_level <= 90).
    let priority = path.skill_priority();
    let (main_req, _) = tables.skill_limits(path.main);
    if bot_level >= main_req && tables.skill_def(path.main).is_some() && role.stats.have_magic(path.main) < 1 {
        role.stats.learn_magic(path.main, 1);
    }
    while role.stats.skill_points > 0 {
        let mut spent = false;
        for &id in &priority {
            let (req, _) = tables.skill_limits(id);
            if req <= 90 && role.stats.add_skill(id, tables).is_ok() {
                spent = true;
                break;
            }
        }
        if !spent {
            break;
        }
    }

    let tier = forced_tier.unwrap_or_else(|| roll_gear_tier(bot_level, seed));

    // Pass 1: roll candidate equipment set respecting weapon & sect constraints.
    let weapon_spec = weapon_spec_for_path(path, world);
    let mut candidates: Vec<CandidateEquip> = Vec::new();
    let mut used_slots: HashSet<usize> = HashSet::new();

    if tier == GearTier::XinGold {
        for item in roll_xin_gold_pieces(world, path, bot_level, sex, fid, seed) {
            if let Some(&slot) = equip_slots_for_detail(item.detail).iter().find(|s| !used_slots.contains(*s)) {
                used_slots.insert(slot);
                let kind = (item.detail <= 1).then_some(item.particular);
                candidates.push(CandidateEquip {
                    slot,
                    detail: item.detail,
                    kind,
                    item,
                });
            }
        }
    }

    let clothes = [2u16, 3, 3, 4, 5, 6, 7, 8, 9].map(|d| (d, None));
    for (idx, (detail, kind)) in weapon_spec.into_iter().chain(clothes).enumerate() {
        let Some(&slot) = equip_slots_for_detail(detail).iter().find(|s| !used_slots.contains(*s)) else {
            continue;
        };
        let slot_seed = mix64(seed ^ ((idx as u64 + 1) << 16) ^ u64::from(detail));
        if let Some(item) = roll_slot_item(world, detail, kind, bot_level, sex, series, fid, tier, slot_seed) {
            used_slots.insert(slot);
            candidates.push(CandidateEquip {
                slot,
                detail,
                kind,
                item,
            });
        }
    }

    // Two-pass tiềm năng allocation:
    // Ensure total attribute needs across candidates never exceed available `attr_points`.
    let base_s = (
        role.stats.strength,
        role.stats.dexterity,
        role.stats.vitality,
        role.stats.energy,
    );
    let budget = role.stats.attr_points.max(0);
    let mut req_s = base_s.0;
    let mut req_d = base_s.1;
    let mut req_v = base_s.2;
    let mut req_e = base_s.3;
    let need_cost = |rs: i32, rd: i32, rv: i32, re: i32| -> i32 {
        (rs - base_s.0).max(0)
            + (rd - base_s.1).max(0)
            + (rv - base_s.2).max(0)
            + (re - base_s.3).max(0)
    };

    for cand in &mut candidates {
        let next_s = req_s.max(cand.item.req_str);
        let next_d = req_d.max(cand.item.req_dex);
        let next_v = req_v.max(cand.item.req_vit);
        let next_e = req_e.max(cand.item.req_eng);
        if need_cost(next_s, next_d, next_v, next_e) <= budget {
            (req_s, req_d, req_v, req_e) = (next_s, next_d, next_v, next_e);
        } else {
            // Downgrade this slot to a template that fits inside the remaining attribute budget.
            let rem = (budget - need_cost(req_s, req_d, req_v, req_e)).max(0);
            let max_budget = (req_s + rem, req_d + rem, req_v + rem, req_e + rem);
            if let Some(tpl) = pick_best_template(
                world,
                cand.detail,
                cand.kind,
                bot_level,
                sex,
                fid,
                Some(max_budget),
                seed ^ (cand.slot as u64),
            ) {
                let uid = world.next_uid.fetch_add(1, Ordering::Relaxed);
                if let Some(fallback) = make_blue_for_template(world, tpl, series, false, bot_level, uid) {
                    let ns = req_s.max(fallback.req_str);
                    let nd = req_d.max(fallback.req_dex);
                    let nv = req_v.max(fallback.req_vit);
                    let ne = req_e.max(fallback.req_eng);
                    if need_cost(ns, nd, nv, ne) <= budget {
                        cand.item = fallback;
                        (req_s, req_d, req_v, req_e) = (ns, nd, nv, ne);
                    }
                }
            }
        }
    }

    // Spend Pass 1 stats to satisfy all rolled equipment requirements.
    for (kind, target) in [
        (StatKind::Strength, req_s),
        (StatKind::Dexterity, req_d),
        (StatKind::Vitality, req_v),
        (StatKind::Energy, req_e),
    ] {
        let cur = match kind {
            StatKind::Strength => role.stats.strength,
            StatKind::Dexterity => role.stats.dexterity,
            StatKind::Vitality => role.stats.vitality,
            StatKind::Energy => role.stats.energy,
        };
        let add = (target - cur).clamp(0, role.stats.attr_points);
        if add > 0 {
            let _ = role.stats.add_stat(kind, add, tables);
        }
    }

    // Equip all candidate items through real player equipment validation.
    for cand in candidates {
        let uid = cand.item.uid;
        role.stats.bag.push(cand.item);
        if role.stats.equip_from_bag_slot(uid, Some(cand.slot), tables).is_err() {
            role.stats.bag.retain(|i| i.uid != uid);
        }
    }

    // Equip a level-appropriate horse when allowed by `path.main`.
    let mut has_horse = false;
    if let Some(horse) = roll_horse_for_level(world, path, bot_level, seed) {
        let uid = horse.uid;
        role.stats.bag.push(horse);
        if let Some(&slot) = equip_slots_for_detail(10).first() {
            if role.stats.equip_from_bag_slot(uid, Some(slot), tables).is_ok() {
                has_horse = true;
            } else {
                role.stats.bag.retain(|i| i.uid != uid);
            }
        } else {
            role.stats.bag.retain(|i| i.uid != uid);
        }
    }

    // Pass 2: spend remaining `attr_points` with a survivability-first Vitality floor.
    let rem_total = role.stats.attr_points.max(0);
    if rem_total > 0 {
        let vit_pct = if path.role == "tank" { 70 } else { 55 };
        let vit_floor = (rem_total * vit_pct / 100).clamp(0, role.stats.attr_points);
        if vit_floor > 0 {
            let _ = role.stats.add_stat(StatKind::Vitality, vit_floor, tables);
        }
        let kinds = [
            StatKind::Strength,
            StatKind::Dexterity,
            StatKind::Vitality,
            StatKind::Energy,
        ];
        while role.stats.attr_points > 0 {
            let values = [
                role.stats.strength,
                role.stats.dexterity,
                role.stats.vitality,
                role.stats.energy,
            ];
            let idx = (0..4)
                .filter(|&i| path.weights[i] > 0)
                .min_by_key(|&i| i64::from(values[i]) * 100 / i64::from(path.weights[i]))
                .unwrap_or(2);
            if role.stats.add_stat(kinds[idx], 1, tables).is_err() {
                break;
            }
        }
    }

    role.stats.recalc_equip_bonuses(tables);
    role.stats.life = role.stats.life_max;
    role.stats.mana = role.stats.mana_max;
    role.stats.stamina = role.stats.stamina_max;
    role.stats.horse = has_horse
        && tables
            .skill_def(path.main)
            .is_none_or(|d| d.check_horse(true).is_ok());

    top_up_potions(&mut role, world);
    role.stats.bag.extend(bot_card::make_bot_talismans(world));
    role.stats.ensure_grids_placed();

    (role.world, role.x, role.y) = spawn_at;
    role.stats.set_fight_state(1);
    // 75% Luyện công (0), 25% Chiến đấu (1) so players can test both PK modes.
    role.stats.pk_mode = if mix64(seed ^ 0x504B_4D4F) % 4 == 0 { 1 } else { 0 };
    let _ = crate::listen::sync_zone_fight_state(&world.safe_zones, &mut role);
    role.is_simbot = true;
    // Zero farmable drops on PvP or PvE death (`pk.rs::settle`).
    role.stats.death_punish = false;

    (role, tier)
}

#[cfg(test)]
mod tests {
    use super::*;
    use jx_simbot::companion_paths::companion_paths;

    #[test]
    fn compute_map_level_filters_boss_outliers_and_uses_median() {
        assert_eq!(compute_map_level(&[]), None);
        assert_eq!(compute_map_level(&[0, -1]), None);
        // Normal map around Lv 20 with one Lv 95 golden boss -> median stays ~20.
        assert_eq!(compute_map_level(&[18, 20, 20, 22, 95]), Some(20));
        // Genuine high-level map (>= 70 lower quartile) keeps Lv 95 mobs.
        assert_eq!(compute_map_level(&[85, 90, 95, 95, 98]), Some(95));
    }

    #[test]
    fn roll_bot_level_clamps_to_shxt_range() {
        for seed in 0..200u64 {
            let low = roll_bot_level(3, seed);
            assert!((10..=15).contains(&low), "low={low}");
            let mid = roll_bot_level(50, seed);
            assert!((47..=55).contains(&mid), "mid={mid}");
            let high = roll_bot_level(98, seed);
            assert!((95..=99).contains(&high), "high={high}");
        }
    }

    #[test]
    fn gear_tier_distribution_respects_level_gates() {
        let mut c_low = [0u32; 4];
        let mut c_mid = [0u32; 4];
        let mut c_hi = [0u32; 4];
        let slot = |t: GearTier| match t {
            GearTier::NormalBlue => 0,
            GearTier::GoodBlue => 1,
            GearTier::Purple => 2,
            GearTier::XinGold => 3,
        };
        for seed in 0..1000u64 {
            c_low[slot(roll_gear_tier(20, seed))] += 1;
            c_mid[slot(roll_gear_tier(55, seed))] += 1;
            c_hi[slot(roll_gear_tier(90, seed))] += 1;
        }
        assert_eq!(c_low[2], 0, "no purple below 30");
        assert_eq!(c_low[3], 0, "no gold below 30");
        assert!(c_low[0] > 350 && c_low[1] > 350);

        assert!(c_mid[2] > 150, "purple enabled at 30..79");
        assert_eq!(c_mid[3], 0, "no gold below 80");

        assert!(c_hi[0] > 150 && c_hi[1] > 250 && c_hi[2] > 180 && c_hi[3] > 60);
    }

    #[test]
    fn unique_names_and_sect_sex_are_valid() {
        assert_eq!(pick_sex_for_faction("shaolin", 1), 0);
        assert_eq!(pick_sex_for_faction("emei", 0), 1);
        assert_eq!(pick_sex_for_faction("cuiyan", 0), 1);
        let mut used = HashSet::new();
        for i in 0..80u64 {
            let name = pick_unique_name(&used, i);
            assert!(used.insert(name));
        }
    }

    #[test]
    #[cfg_attr(no_server_data, ignore = "cần data/server")]
    fn all_24_paths_build_valid_shxt_fillers_across_levels_and_tiers() {
        let host = super::super::SimbotHost::from_config_path(
            std::env::temp_dir().join("jx-map-filler-build-test-no-config.json"),
        );
        let mut world = crate::listen::new_simbot_test_world(host);
        world.item_catalog = jx_legacy_loader::load_item_catalog(&world.root.lock().unwrap());
        let tables = &world.player_tables;

        let mut saw_purple = false;
        let mut saw_gold = false;

        for (i, path) in companion_paths().iter().enumerate() {
            for &level in &[10, 30, 55, 80, 95] {
                let forced = match level {
                    30 | 55 => Some(GearTier::Purple),
                    80 | 95 => Some(GearTier::XinGold),
                    _ => Some(GearTier::GoodBlue),
                };
                let (role, tier) = build_map_filler_role(
                    &world,
                    MAP_BOT_ID_START + (i as u32) * 10 + level as u32,
                    format!("TestBot{i}_{level}"),
                    path,
                    level,
                    (53, 1600, 3200),
                    (i as u64) * 97 + level as u64,
                    forced,
                );
                let s = &role.stats;
                assert!(role.is_simbot);
                assert!(!s.death_punish, "map filler must never drop gear/silver");
                assert_eq!(s.level, level);
                assert_eq!(s.attr_points, 0, "{} lv {level}", path.id);
                assert!(s.skill_points >= 0);
                assert!(s.life == s.life_max && s.life_max > 0);
                assert!(s.bag.iter().any(bot_card::is_bot_bound_instance));
                assert!(s.bag.iter().any(|it| it.genre == ITEM_GENRE_MEDICINE && it.detail == 0));

                // Sex constraints
                if path.faction == "shaolin" {
                    assert_eq!(s.sex, 0);
                }
                if matches!(path.faction.as_str(), "emei" | "cuiyan") {
                    assert_eq!(s.sex, 1);
                }

                // Strictly SHXT skills (<= 9x, no trap points spent) and valid weapon
                for sk in &s.skills {
                    if sk.level > 0 {
                        let (req, max) = tables.skill_limits(sk.id);
                        assert!(req <= 90, "{} skill {} req {req}", path.id, sk.id);
                        assert!(sk.level <= max, "{} skill {}", path.id, sk.id);
                        if tables.is_trap_skill(sk.id) {
                            assert!(
                                !path.skill_priority().contains(&sk.id) && sk.level <= 1,
                                "{} must not spend skill points on trap {}",
                                path.id,
                                sk.id
                            );
                        }
                    }
                }
                let main_def = tables.skill_def(path.main).unwrap();
                assert!(
                    main_def.check_weapon(s.equipped_weapon_code()).is_ok(),
                    "{} lv {level}: weapon {} incompatible with eqt_limit {}",
                    path.id,
                    s.equipped_weapon_code(),
                    main_def.eqt_limit
                );

                // Count purple/gold presence across the sweep
                if tier == GearTier::Purple && s.equipped.iter().flatten().any(|it| it.quality == QUALITY_PURPLE) {
                    saw_purple = true;
                }
                if tier == GearTier::XinGold && s.equipped.iter().flatten().any(|it| it.quality == 2) {
                    saw_gold = true;
                }
            }
        }
        assert!(saw_purple, "expected purple items at lv >= 30");
        assert!(saw_gold, "expected HKMP/SHXT gold items at lv >= 80");
    }
}
