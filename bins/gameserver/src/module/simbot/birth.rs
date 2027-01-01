//! The character of a simbot: created like a player's, saved and loaded in the player's format (#656).

use std::sync::atomic::Ordering;

use crate::player::faction_id_u8 as faction_id_from_str;
use jx_role::starter_role_data;
use jx_simbot::{ArchetypeConfig, BotProfile};
use jx_simbot::companion_paths::CompanionPath;

use crate::late_maps::Lookup;
use crate::item::{equip_slots_for_detail, ITEM_GENRE_EQUIP};
use crate::listen::{Role, World};
use crate::player::StatKind;

use super::{bot_card, life, spread_spawn_pos, travel, BOT_ACCOUNT_PREFIX};

/// A player joins a faction at level 10.
const FACTION_LEVEL: i32 = 10;

pub fn account_of(profile: &BotProfile) -> String {
    format!("{BOT_ACCOUNT_PREFIX}{}", profile.bot_id)
}

/// The live character of a bot: loaded from its save, or created on its first day.
pub fn build_role(world: &World, profile: &BotProfile, arch: Option<&ArchetypeConfig>) -> Role {
    build_role_with_path(world, profile, arch, None)
}

/// Create a companion using its faction-specific priorities. Existing saves are loaded unchanged.
#[allow(dead_code)]
pub fn build_companion_role(world: &World, profile: &BotProfile, path: &CompanionPath) -> Role {
    assert_eq!(faction_id_from_str(&profile.faction), faction_id_from_str(&path.faction));
    let arch = ArchetypeConfig {
        id: path.id.clone(),
        faction: path.faction.clone(),
        skill_priority: path.skill_priority(),
        buff_skills: Vec::new(),
        aura_skills: Vec::new(),
        auto: None,
        role: path.role.clone(),
    };
    build_role_with_path(world, profile, Some(&arch), Some(path))
}

fn build_role_with_path(
    world: &World,
    profile: &BotProfile,
    arch: Option<&ArchetypeConfig>,
    path: Option<&CompanionPath>,
) -> Role {
    let (vx, vy) = spread_spawn_pos(world.spawn_x, world.spawn_y, profile.bot_id.saturating_sub(1) as usize);
    let village = (world.spawn_world, vx, vy);
    let load = |data: &jx_role::RoleData| {
        let mut role = Role::from_role_data(data, &world.player_tables, &world.item_catalog, &world.obstacles, village);
        world.map_rules.apply(data.world, &mut role.stats);
        role
    };
    let mut role = match profile.role.as_deref() {
        Some(data) => {
            world.next_uid.fetch_max(data.max_item_uid().saturating_add(1), Ordering::Relaxed);
            load(data)
        }
        None => {
            let fid = faction_id_from_str(&profile.faction).map(usize::from);
            let series = fid.and_then(crate::module::admin_card::faction_series).unwrap_or((profile.bot_id % 5) as u8);
            let sex = (profile.bot_id / 5 % 2) as i32;
            let data = starter_role_data(&account_of(profile), &profile.name, series, sex, world.spawn_world);
            let mut role = load(&data);
            role.stats.set_level(i32::from(profile.level.max(1)), &world.player_tables);
            role.stats.exp = profile.exp.min(role.stats.next_exp.max(1) as u64 - 1) as i32;
            role.stats.cash = profile.cash.max(0);
            if let Some(fid) = fid.filter(|_| !profile.start_factionless && role.stats.level >= FACTION_LEVEL) {
                crate::module::admin_card::join_faction(&mut role, world, fid);
            }
            // Skills of a version 1 save. They were paid with points, so they do not come on top.
            for s in &profile.skills {
                let spent = (s.level - role.stats.have_magic(s.id).max(0)).clamp(0, role.stats.skill_points);
                if role.stats.have_magic(s.id) >= 0 && spent > 0 {
                    role.stats.learn_magic(s.id, role.stats.have_magic(s.id) + spent);
                    role.stats.skill_points -= spent;
                }
            }
            if let Some(path) = path {
                spend_companion_points(&mut role, world, path);
            } else {
                spend_points(&mut role, world, arch);
            }
            dress(&mut role, world, arch, path, profile.bot_id);
            // Medicine of its level.
            for (detail, count) in [(0, 30), (1, 15)] {
                let level = (role.stats.level / 20 + 1).min(5);
                let _ = role.stats.add_potion(&world.item_catalog, detail, level, count, &mut || world.next_uid.fetch_add(1, Ordering::Relaxed));
            }
            if travel::is_open(world, profile.world, profile.x, profile.y) {
                (role.world, role.x, role.y) = (profile.world, profile.x, profile.y);
            }
            // Outside a town a player is ready to fight.
            let in_town = role.world == world.spawn_world || world.safe_zones.contains_key(&role.world);
            role.stats.set_fight_state(i32::from(!in_town));
            role
        }
    };
    if !role.stats.bag.iter().any(bot_card::is_bot_bound_instance) {
        role.stats.bag.extend(bot_card::make_bot_talismans(world));
        role.stats.ensure_grids_placed();
    }
    let _ = crate::listen::sync_zone_fight_state(&world.safe_zones, &mut role);
    role.is_simbot = true;
    {
        let tongs = world.tongs.lock().expect("tongs");
        crate::tong::sync_role_with_manager(&tongs, &mut role);
    }
    role
}

/// Spend only on the selected path, respecting the same limits as the player commands.
fn spend_companion_points(role: &mut Role, world: &World, path: &CompanionPath) {
    let tables = &world.player_tables;
    let priority = path.skill_priority();
    // The normal faction unlock grants the first level of its 90 skills.
    // A skill unlocked earlier by its data can also be used at its required level.
    let (required, _) = tables.skill_limits(path.main);
    if role.stats.level >= required
        && tables.skill_def(path.main).is_some()
        && role.stats.have_magic(path.main) < 1
    {
        role.stats.learn_magic(path.main, 1);
    }
    while role.stats.skill_points > 0 {
        let mut spent = false;
        for &id in &priority {
            if role.stats.add_skill(id, tables).is_ok() {
                spent = true;
                break;
            }
        }
        if !spent {
            break;
        }
    }
    let kinds = [StatKind::Strength, StatKind::Dexterity, StatKind::Vitality, StatKind::Energy];
    while role.stats.attr_points > 0 {
        let values = [role.stats.strength, role.stats.dexterity, role.stats.vitality, role.stats.energy];
        let index = (0..4)
            .filter(|&i| path.weights[i] > 0)
            .min_by_key(|&i| i64::from(values[i]) * 100 / i64::from(path.weights[i]));
        let Some(i) = index else { break };
        if role.stats.add_stat(kinds[i], 1, tables).is_err() {
            break;
        }
    }
    role.stats.life = role.stats.life_max;
    role.stats.mana = role.stats.mana_max;
}

/// Spend the points of a character that starts at a high level, as a player did on the way up.
fn spend_points(role: &mut Role, world: &World, arch: Option<&ArchetypeConfig>) {
    let tables = &world.player_tables;
    while let Some(id) = life::skill_to_raise(&role.stats, tables, arch) {
        if role.stats.add_skill(id, tables).is_err() {
            break;
        }
    }
    let skill = life::main_skill(&role.stats, tables, arch, |_| true).unwrap_or(0);
    while role.stats.attr_points > 0 {
        let kind = StatKind::parse(life::stat_to_raise(&role.stats, tables, skill)).expect("name of an attribute");
        let n = role.stats.attr_points.min(5);
        if role.stats.add_stat(kind, n, tables).is_err() {
            break;
        }
    }
    role.stats.life = role.stats.life_max;
    role.stats.mana = role.stats.mana_max;
}

/// Starting clothes and weapon of the level: common blue items, never gold or purple ones.
pub(super) fn dress(role: &mut Role, world: &World, arch: Option<&ArchetypeConfig>, path: Option<&CompanionPath>, seed: u32) {
    let tables = &world.player_tables;
    // Kiếm for a character without attack skills.
    // Equip the chosen path's weapon even before its level-90 skill is unlocked.
    let skill = path
        .map(|p| p.main)
        .or_else(|| life::main_skill(&role.stats, tables, arch, |_| true));
    let limit = skill
        .and_then(|id| tables.skill_def(id))
        .map_or(0, |d| d.eqt_limit);
    let weapon = match limit {
        // The skill works with bare hands only.
        -1 => None,
        code if code >= 0 => Some((code as u16 / 100, Some(code as u16 % 100))),
        _ => Some((0, None)),
    };
    let clothes = [2, 3, 3, 4, 5, 6, 7, 8, 9].map(|detail| (detail, None));
    for (n, (detail, kind)) in weapon.into_iter().chain(clothes).enumerate() {
        let mut fits: Vec<_> = world
            .item_catalog
            .templates
            .iter()
            .filter(|t| u16::from(t.detail) == detail && kind.is_none_or(|k| u16::from(t.particular) == k))
            .filter(|t| t.req_level <= role.stats.level && t.req_faction.is_none())
            .collect();
        // The best level first. Bots of one level wear different models.
        fits.sort_by_key(|t| {
            let mix = (u32::from(t.particular) + seed * 7 + n as u32).wrapping_mul(2_654_435_761);
            (std::cmp::Reverse(t.level), mix)
        });
        let free = equip_slots_for_detail(detail).iter().copied().find(|&s| role.stats.equipped[s].is_none());
        let Some(slot) = free else { continue };
        for t in fits.into_iter().take(if path.is_some() { usize::MAX } else { 12 }) {
            let uid = world.next_uid.fetch_add(1, Ordering::Relaxed);
            let tier = (role.stats.level / 15 + 1).min(6);
            let magic = [tier, tier, (tier - 1).max(0), 0, 0, 0];
            let series = role.stats.series;
            let made = world.item_catalog.make_lua_item_with_levels(
                ITEM_GENRE_EQUIP, detail, t.particular.into(), t.level, series, 0, Some(magic), uid,
            );
            let Some(item) = made else { continue };
            role.stats.bag.push(item);
            // The same checks as for a player: sex, series and attributes.
            let result = role.stats.equip_from_bag_slot(uid, Some(slot), tables);
            if result.is_ok() {
                break;
            }
            role.stats.bag.retain(|i| i.uid != uid);
        }
    }
    role.stats.recalc_equip_bonuses(tables);
}

/// Copy the live characters of `profiles` to their saves, with items that lie in an open trade.
pub fn save_roles<'a>(world: &World, profiles: impl Iterator<Item = &'a mut BotProfile>) {
    let mut saved = Vec::new();
    {
        let accounts = world.accounts.lock().expect("accounts");
        for p in profiles {
            let key = account_of(p);
            if let Some(role) = accounts.get(&key).and_then(|a| a.role.as_ref()).filter(|r| r.is_simbot) {
                let data = role.to_role_data(&key);
                saved.push((p, key, data));
            }
        }
    }
    for (p, key, mut data) in saved {
        data.bag.extend(crate::listen::escrowed_data(world, &key));
        p.set_role(data);
    }
}

#[cfg(test)]
mod companion_tests {
    use super::*;
    use jx_simbot::companion_paths::companion_paths;
    use std::collections::HashSet;

    #[test]
    fn paths_cover_all_factions_and_priorities_are_unique() {
        let paths = companion_paths();
        assert_eq!(paths.len(), 24);
        let mut ids = HashSet::new();
        let mut factions = HashSet::new();
        for p in paths {
            assert!(ids.insert(&p.id));
            factions.insert(&p.faction);
            assert!(matches!(p.role.as_str(), "damage" | "tank" | "support"));
            assert!(p.weights.iter().any(|&w| w > 0));
            let priority = p.skill_priority();
            assert_eq!(priority[0], p.main);
            assert_eq!(priority.len(), priority.iter().collect::<HashSet<_>>().len());
        }
        assert_eq!(factions.len(), 10);
    }

    #[test]
    #[cfg_attr(no_server_data, ignore = "cần data/server")]
    fn companion_builds_respect_skill_and_weapon_limits() {
        let host = super::super::SimbotHost::from_config_path(
            std::env::temp_dir().join("jx-companion-paths-test-no-config.json"),
        );
        let mut world = crate::listen::new_simbot_test_world(host);
        world.item_catalog = jx_legacy_loader::load_item_catalog(&world.root.lock().unwrap());
        let tables = &world.player_tables;
        for (n, path) in companion_paths().iter().enumerate() {
            let allowed = crate::player::sect_skill_list(&path.faction);
            let raw: Vec<_> = std::iter::once(path.main)
                .chain(path.synergy.iter().copied())
                .chain(path.weapon.iter().copied())
                .chain(path.buffs.iter().copied())
                .collect();
            assert_eq!(raw.len(), raw.iter().collect::<HashSet<_>>().len(), "{}", path.id);
            for id in raw {
                assert!(!tables.is_trap_skill(id), "{}: trap {id}", path.id);
                assert!(allowed.contains(&id), "{}: {id}", path.id);
                assert!(tables.skill_def(id).is_some(), "{}: {id}", path.id);
                assert!(tables.skill_limits(id).0 <= 90, "{}: {id}", path.id);
            }
            let main_weapon = tables.skill_def(path.main).unwrap().eqt_limit;
            if path.role != "support" {
                assert!(!path.weapon.is_empty(), "{}: missing weapon mastery", path.id);
            }
            for &id in &path.weapon {
                let wdef = tables.skill_def(id).unwrap();
                assert_eq!(wdef.skill_style, 3, "{}: weapon skill {id} must be passive", path.id);
                assert!(
                    wdef.eqt_limit == -2 || wdef.eqt_limit == main_weapon,
                    "{}: weapon {id} eqt {} incompatible with main {}",
                    path.id,
                    wdef.eqt_limit,
                    main_weapon
                );
            }
            for level in [10, 60, 90, 120] {
                let profile = BotProfile {
                    level,
                    ..BotProfile::new(n as u32 + 1, "Probe".into(), "d".into(), path.faction.clone())
                };
                let role = build_companion_role(&world, &profile, path);
                let s = &role.stats;
                assert_eq!(s.attr_points, 0, "{} {level}", path.id);
                assert!(s.skill_points >= 0);
                for skill in &s.skills {
                    let (req, max) = tables.skill_limits(skill.id);
                    assert!(skill.level <= max, "{} {}", path.id, skill.id);
                    if skill.level > 0 && path.skill_priority().contains(&skill.id) {
                        assert!(req <= i32::from(level), "{} {}", path.id, skill.id);
                    }
                }
                if i32::from(level) >= tables.skill_limits(path.main).0 {
                    assert!(s.have_magic(path.main) > 0, "{} {level}", path.id);
                }
                let def = tables.skill_def(path.main).unwrap();
                assert!(def.check_weapon(s.equipped_weapon_code()).is_ok(),
                    "{} {level}: weapon {} expected {}", path.id, s.equipped_weapon_code(), def.eqt_limit);
                for &id in &path.buffs {
                    let bdef = tables.skill_def(id).unwrap();
                    assert!(
                        bdef.check_weapon(s.equipped_weapon_code()).is_ok(),
                        "{} {level}: buff {id} eqt {} incompatible with weapon {}",
                        path.id,
                        bdef.eqt_limit,
                        s.equipped_weapon_code()
                    );
                }
            }
        }
    }
}
