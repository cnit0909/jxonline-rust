//! Solo/offline companion recruit and manual stat/skill customization commands.
//!
//! All commands stay strictly within SHXT scope (level 1-99, skills with req_level <= 90)
//! and reuse `Role::stats` validation (`add_stat`, `add_skill`, `reset_stats`,
//! `reset_skill_levels`). Recruited companions start with all potential and skill points
//! unspent so the player can customize their build immediately.

use std::sync::atomic::Ordering;

use crate::player::faction_id_u8 as faction_id_from_str;
use jx_role::starter_role_data;
use jx_simbot::BotProfile;

use crate::late_maps::Lookup;
use crate::listen::{Account, Role, World};
use crate::module::Call;
use crate::player::{sect_skill_list, StatKind};

use super::{account_of, bot_card, lock_host, BOT_ACCOUNT_PREFIX};

pub const COMMANDS: &[&str] = &[
    "simbot_recruit",
    "simbot_list",
    "simbot_get",
    "simbot_toggle",
    "simbot_delete",
    "simbot_summon",
    "simbot_addstat",
    "simbot_addskill",
    "simbot_addskill_fill",
    "simbot_set_level",
    "simbot_reset_stats",
    "simbot_reset_skills",
    "simbot_gear",
    "simbot_give_equip",
    "simbot_unequip",
];

const FACTION_LEVEL: i32 = 10;
const MIN_LEVEL: i32 = 1;
const MAX_LEVEL: i32 = 200;
const MAX_SHXT_SKILL_REQ: i32 = 90;

/// Vietnamese display names for the 10 SHXT sects (order matches `admin_card::FACTIONS`).
const FACTION_NAMES: &[(&str, &str)] = &[
    ("shaolin", "Thiếu Lâm"),
    ("tianwang", "Thiên Vương"),
    ("tangmen", "Đường Môn"),
    ("wudu", "Ngũ Độc"),
    ("emei", "Nga Mi"),
    ("cuiyan", "Thúy Yên"),
    ("gaibang", "Cái Bang"),
    ("tianren", "Thiên Nhẫn"),
    ("wudang", "Võ Đang"),
    ("kunlun", "Côn Lôn"),
];

pub fn faction_label(faction: &str) -> &'static str {
    FACTION_NAMES
        .iter()
        .find(|(id, _)| *id == faction)
        .map(|(_, label)| *label)
        .unwrap_or("Chưa nhập phái")
}

pub fn handle_command(world: &World, call: &Call) -> Option<String> {
    match call.name {
        "simbot_recruit" => Some(cmd_recruit(world, call.account, call.args)),
        "simbot_list" => Some(cmd_list(world, call.account)),
        "simbot_get" => Some(cmd_get(world, call.args)),
        "simbot_toggle" => Some(cmd_toggle(world, call.account, call.args)),
        "simbot_delete" => Some(cmd_delete(world, call.account, call.args)),
        "simbot_summon" => Some(cmd_summon(world, call.account)),
        "simbot_order" => Some(cmd_order(world, call.account, call.args)),
        "simbot_addstat" => Some(cmd_addstat(world, call.args)),
        "simbot_addskill" => Some(cmd_addskill(world, call.args, false)),
        "simbot_addskill_fill" => Some(cmd_addskill(world, call.args, true)),
        "simbot_set_level" => Some(cmd_set_level(world, call.account, call.args)),
        "simbot_reset_stats" => Some(cmd_reset_stats(world, call.args)),
        "simbot_reset_skills" => Some(cmd_reset_skills(world, call.args)),
        "simbot_gear" => Some(cmd_gear(world, call.account, call.args)),
        "simbot_give_equip" => Some(cmd_give_equip(world, call.account, call.args)),
        "simbot_unequip" => Some(cmd_unequip(world, call.account, call.args)),
        _ => None,
    }
}

fn bot_account_key(id_str: &str) -> Option<String> {
    let id = id_str.parse::<u32>().ok()?;
    if super::map_filler_build::is_map_filler_id(id) {
        return None;
    }
    Some(format!("{BOT_ACCOUNT_PREFIX}{id}"))
}

fn parse_bot_id(key: &str) -> Option<u32> {
    key.strip_prefix(BOT_ACCOUNT_PREFIX)?.parse::<u32>().ok()
}

fn next_companion_id(world: &World) -> u32 {
    let from_host = lock_host(world)
        .as_ref()
        .map(|h| {
            h.snapshot
                .bots
                .iter()
                .map(|b| b.bot_id)
                .filter(|&id| !super::map_filler_build::is_map_filler_id(id))
                .max()
                .unwrap_or(0)
        })
        .unwrap_or(0);
    let from_accounts = world
        .accounts
        .lock()
        .expect("accounts")
        .keys()
        .filter_map(|k| parse_bot_id(k))
        .filter(|&id| !super::map_filler_build::is_map_filler_id(id))
        .max()
        .unwrap_or(0);
    from_host.max(from_accounts).saturating_add(1).max(1)
}

fn caller_team_info(world: &World, caller_acct: &str) -> (u32, usize) {
    let accounts = world.accounts.lock().expect("accounts");
    let Some(me) = accounts.get(caller_acct).and_then(|a| a.role.as_ref()) else {
        return (0, 0);
    };
    if me.team_id == 0 {
        return (0, 0);
    }
    let others = accounts
        .iter()
        .filter(|(k, a)| {
            k.as_str() != caller_acct
                && a.role.as_ref().is_some_and(|r| r.team_id == me.team_id)
        })
        .count();
    (me.team_id, others)
}

fn invite_companion(world: &World, caller_acct: &str, bot_key: &str) -> bool {
    crate::team::clear_invite_cooldown(world, caller_acct);
    let invite_args = crate::team::fnv1a(bot_key).to_string();
    let invited = crate::team::command(
        world,
        caller_acct,
        "team_invite",
        &mut invite_args.split_whitespace(),
    );
    if invited.lines().any(|l| l.starts_with("fail ")) {
        return false;
    }
    let reply_args = format!("{} 1", crate::team::fnv1a(caller_acct));
    let replied = crate::team::command(
        world,
        bot_key,
        "team_reply",
        &mut reply_args.split_whitespace(),
    );
    !replied.lines().any(|l| l.starts_with("fail "))
}

fn format_entry(bot_id: u32, role: &Role, my_team_id: u32) -> String {
    let s = &role.stats;
    let faction = if s.faction.is_empty() { "none" } else { s.faction.as_str() };
    let active = i32::from(my_team_id != 0 && role.team_id == my_team_id);
    format!(
        "companion_entry {bot_id} {faction} {} {} {} {active} {}\n",
        s.level, s.attr_points, s.skill_points, role.name
    )
}

fn format_stat(bot_id: u32, role: &Role) -> String {
    let s = &role.stats;
    let faction = if s.faction.is_empty() { "none" } else { s.faction.as_str() };
    format!(
        "companion_stat {bot_id} {faction} {} {} {} {} {} {} {} {} {} {} {} {}\n",
        s.level,
        s.attr_points,
        s.skill_points,
        s.strength,
        s.dexterity,
        s.vitality,
        s.energy,
        s.life,
        s.life_max,
        s.mana,
        s.mana_max,
        role.name
    )
}

fn format_view(bot_id: u32, role: &Role, world: &World) -> String {
    let tables = &world.player_tables;
    let mut out = format!("companion_view_begin {bot_id} {}\n", role.name);
    for line in role.stats.stat_line(tables).lines() {
        out.push_str(&format!("companion_view {line}\n"));
    }
    for line in role.stats.skill_lines(tables).lines() {
        out.push_str(&format!("companion_view {line}\n"));
    }
    for line in role.stats.inv_lines().lines() {
        if line.starts_with("eq ") || line == "inv_end" {
            out.push_str(&format!("companion_view {line}\n"));
        }
    }
    out.push_str(&format!("companion_view_end {bot_id}\n"));
    out
}

fn format_skills(bot_id: u32, role: &Role, world: &World) -> String {
    let tables = &world.player_tables;
    let mut rows: Vec<(i32, u16, i32, i32, String)> = role
        .stats
        .skills
        .iter()
        .filter(|sk| !matches!(sk.id, 1 | 2 | 53 | 210 | 400))
        .filter_map(|sk| {
            let _def = tables.skill_def(sk.id)?;
            let (req, max) = tables.skill_limits(sk.id);
            if req > MAX_SHXT_SKILL_REQ {
                return None;
            }
            let name = format!("Skill {}", sk.id);
            Some((req, sk.id, sk.level.max(0), max.max(1), name))
        })
        .collect();
    rows.sort_by_key(|(req, id, _, _, _)| (*req, *id));
    let mut out = format!("companion_skills_begin {bot_id}\n");
    for (req, id, lv, max, name) in rows {
        out.push_str(&format!("companion_skill {id} {lv} {max} {req} {name}\n"));
    }
    out.push_str(&format!("companion_skills_end {bot_id}\n"));
    out
}

fn build_custom_companion(
    world: &World,
    bot_id: u32,
    faction: &str,
    level: i32,
    name: String,
    spawn: (i32, i32, i32),
) -> Role {
    let fid = faction_id_from_str(faction).map(usize::from).unwrap_or(0);
    let series = crate::module::admin_card::faction_series(fid).unwrap_or(0);
    let sex = (bot_id % 2) as i32;
    let key = format!("{BOT_ACCOUNT_PREFIX}{bot_id}");
    let data = starter_role_data(&key, &name, series, sex, spawn.0);
    let mut role = Role::from_role_data(
        &data,
        &world.player_tables,
        &world.item_catalog,
        &world.obstacles,
        spawn,
    );
    world.map_rules.apply(spawn.0, &mut role.stats);
    role.world = spawn.0;
    role.x = spawn.1;
    role.y = spawn.2;
    role.stats.set_level(level.clamp(MIN_LEVEL, MAX_LEVEL), &world.player_tables);
    role.stats.exp = 0;

    if role.stats.level >= FACTION_LEVEL {
        crate::module::admin_card::join_faction(&mut role, world, fid);
        // Reset any skills that `join_faction` granted above 0 so all skill points stay free
        // and ensure every SHXT skill of this sect is visible at level 0 to allocate manually.
        let _ = role.stats.reset_skill_levels(&world.player_tables);
        for &id in sect_skill_list(faction) {
            if world.player_tables.skill_def(id).is_some()
                && world.player_tables.skill_limits(id).0 <= MAX_SHXT_SKILL_REQ
                && role.stats.have_magic(id) < 0
            {
                role.stats.learn_magic(id, 0);
            }
        }
        // Grant the full level-based pool of free skill points: (level - 1).
        role.stats.skill_points = (role.stats.level - 1).max(0);
        // SHXT level-90 skills default to max level when companion level >= 90
        // (they are proficiency/exp-based and do not consume skill_points).
        max_default_90_skills(&mut role, &world.player_tables);
    }

    super::birth::dress(&mut role, world, None, None, bot_id);
    role.stats.recalc_equip_bonuses(&world.player_tables);
    role.stats.life = role.stats.life_max;
    role.stats.mana = role.stats.mana_max;

    if !role.stats.bag.iter().any(bot_card::is_bot_bound_instance) {
        role.stats.bag.extend(bot_card::make_bot_talismans(world));
        role.stats.ensure_grids_placed();
    }
    let _ = crate::listen::sync_zone_fight_state(&world.safe_zones, &mut role);
    role.is_simbot = true;
    let _ = world.next_uid.load(Ordering::Relaxed);
    role
}

fn is_default_90_skill(req: i32, is_exp_skill: bool) -> bool {
    req == MAX_SHXT_SKILL_REQ || (req >= 80 && req <= MAX_SHXT_SKILL_REQ && is_exp_skill)
}

/// Set SHXT level-90/9x skills (`req_level == 90`, or `req_level >= 80` with `is_exp_skill`)
/// to their max level by default once the companion reaches level 90+.
/// Does not consume `skill_points`.
fn max_default_90_skills(role: &mut Role, tables: &crate::player::PlayerTables) {
    if role.stats.level < MAX_SHXT_SKILL_REQ {
        return;
    }
    let to_max: Vec<(u16, i32)> = role
        .stats
        .skills
        .iter()
        .filter_map(|sk| {
            let def = tables.skill_def(sk.id)?;
            let (req, max) = tables.skill_limits(sk.id);
            let max_lv = max.max(1);
            if is_default_90_skill(req, def.is_exp_skill) && sk.level < max_lv {
                Some((sk.id, max_lv))
            } else {
                None
            }
        })
        .collect();
    for (id, max_lv) in to_max {
        role.stats.learn_magic(id, max_lv);
    }
}

fn random_companion_name(world: &World, bot_id: u32) -> String {
    const HO: &[&str] = &[
        "Tiêu", "Mộ", "Lệnh", "Dương", "Đoàn", "Trương", "Vương", "Lý",
        "Lâm", "Tô", "Triệu", "Hàn", "Chu", "Diệp", "Bạch", "Lục",
    ];
    const TEN: &[&str] = &[
        "Phong", "Vân", "Kính", "Sơ", "Thanh", "Minh", "Hạo", "Tử",
        "Yên", "Nhi", "Tâm", "Vũ", "Kiếm", "Trần", "Ảnh", "Băng",
        "Nguyệt", "Hàn", "Sương", "Long", "Hổ", "Ngọc", "Dao", "Lan",
    ];
    let used: std::collections::HashSet<String> = world
        .accounts
        .lock()
        .expect("accounts")
        .values()
        .filter_map(|a| a.role.as_ref().map(|r| r.name.clone()))
        .collect();
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0u64, |d| d.subsec_nanos() as u64);
    let mut seed = nanos ^ (u64::from(bot_id).wrapping_mul(2_654_435_761));
    for _ in 0..32 {
        seed = seed.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1_442_695_040_888_963_407);
        let h = HO[(seed as usize) % HO.len()];
        let t = TEN[((seed >> 16) as usize) % TEN.len()];
        let candidate = format!("{h} {t}");
        if !used.contains(&candidate) {
            return candidate;
        }
    }
    format!("Hiệp Khách #{bot_id}")
}

fn cmd_recruit(world: &World, caller_acct: &str, args: &[&str]) -> String {
    let Some(faction_raw) = args.first() else {
        return "fail simbot_recruit <faction> <level> [name]\n".into();
    };
    let faction = faction_raw.to_ascii_lowercase();
    if faction_id_from_str(&faction).is_none() {
        return format!("companion_msg Môn phái không hợp lệ: {faction}\nfail bad_faction\n");
    }
    let level = args
        .get(1)
        .and_then(|v| v.parse::<i32>().ok())
        .unwrap_or(FACTION_LEVEL)
        .clamp(MIN_LEVEL, MAX_LEVEL);

    let caller_pos = {
        let accounts = world.accounts.lock().expect("accounts");
        accounts
            .get(caller_acct)
            .and_then(|a| a.role.as_ref())
            .map(|r| (r.world, r.x + 64, r.y))
    };
    let spawn = caller_pos.unwrap_or((world.spawn_world, world.spawn_x, world.spawn_y));

    let bot_id = next_companion_id(world);
    let custom_name = if args.len() > 2 {
        args[2..].join(" ")
    } else {
        random_companion_name(world, bot_id)
    };
    let key = format!("{BOT_ACCOUNT_PREFIX}{bot_id}");
    let role = build_custom_companion(world, bot_id, &faction, level, custom_name.clone(), spawn);

    let mut out = String::new();
    out.push_str(&format_stat(bot_id, &role));
    out.push_str(&format_skills(bot_id, &role, world));

    // Persist profile into host if present.
    let saved_data = role.to_role_data(&key);
    {
        let mut host_guard = lock_host(world);
        if let Some(host) = host_guard.as_mut() {
            let mut profile = BotProfile::new(bot_id, custom_name.clone(), "custom".into(), faction.clone());
            profile.level = level as u16;
            profile.world = spawn.0;
            profile.x = spawn.1;
            profile.y = spawn.2;
            profile.set_role(saved_data);
            host.spawned_accounts.insert(account_of(&profile));
            host.snapshot.bots.push(profile);
            host.dirty = true;
        }
    }

    {
        let mut accounts = world.accounts.lock().expect("accounts");
        accounts.insert(
            key.clone(),
            Account {
                password: String::new(),
                role: Some(role),
                active_session: None,
            },
        );
    }

    // Auto-add to caller's party when there is room (< MAX_TEAM_MEMBER others).
    // If full, keep the newly recruited companion on the roster in the OFF (benched) state.
    let mut joined = false;
    if caller_pos.is_some() {
        let (_, others) = caller_team_info(world, caller_acct);
        if others < crate::team::MAX_TEAM_MEMBER {
            joined = invite_companion(world, caller_acct, &key);
        }
    }

    if joined {
        out.push_str(&format!(
            "companion_msg Đã chiêu mộ {custom_name} (Lv.{level}) và thêm vào tổ đội (ON).\n"
        ));
    } else if caller_pos.is_some() {
        out.push_str(&format!(
            "companion_msg Đội đã đầy ({}/{}) - {custom_name} được lưu ở trạng thái Tắt (OFF).\n",
            crate::team::MAX_TEAM_MEMBER + 1,
            crate::team::MAX_TEAM_MEMBER + 1
        ));
    } else {
        out.push_str(&format!(
            "companion_msg Đã chiêu mộ {custom_name} (Lv.{level}) - sẵn sàng tự cộng điểm.\n"
        ));
    }
    out.push_str(&cmd_list(world, caller_acct));
    out.push_str(&format!("ok simbot_recruit {bot_id}\n"));
    out
}

fn cmd_list(world: &World, caller_acct: &str) -> String {
    let custom_ids: Option<std::collections::HashSet<u32>> = lock_host(world).as_ref().map(|h| {
        h.snapshot
            .bots
            .iter()
            .filter(|b| b.archetype == "custom")
            .map(|b| b.bot_id)
            .collect()
    });
    let (my_team_id, _) = caller_team_info(world, caller_acct);
    let accounts = world.accounts.lock().expect("accounts");
    let mut rows: Vec<(u32, String)> = accounts
        .iter()
        .filter_map(|(k, a)| {
            let id = parse_bot_id(k)?;
            if let Some(allowed) = &custom_ids {
                if !allowed.contains(&id) {
                    return None;
                }
            }
            let role = a.role.as_ref().filter(|r| r.is_simbot)?;
            Some((id, format_entry(id, role, my_team_id)))
        })
        .collect();
    rows.sort_by_key(|(id, _)| *id);
    let mut out = String::from("companion_list_begin\n");
    for (_, line) in rows {
        out.push_str(&line);
    }
    out.push_str("companion_list_end\n");
    out
}

fn cmd_toggle(world: &World, caller_acct: &str, args: &[&str]) -> String {
    let (Some(id_str), Some(on_str)) = (args.first(), args.get(1)) else {
        return "fail simbot_toggle <bot_id> <0|1>\n".into();
    };
    let Some(bot_id) = id_str.parse::<u32>().ok() else {
        return "fail bad_bot_id\n".into();
    };
    let enable = *on_str == "1";
    let key = format!("{BOT_ACCOUNT_PREFIX}{bot_id}");
    let exists = world
        .accounts
        .lock()
        .expect("accounts")
        .get(&key)
        .and_then(|a| a.role.as_ref())
        .is_some_and(|r| r.is_simbot);
    if !exists {
        return "companion_msg Không tìm thấy đồng đội.\nfail companion_not_found\n".into();
    }
    let mut out = String::new();
    if enable {
        let (my_team_id, others) = caller_team_info(world, caller_acct);
        let already_in = world
            .accounts
            .lock()
            .expect("accounts")
            .get(&key)
            .and_then(|a| a.role.as_ref())
            .is_some_and(|r| my_team_id != 0 && r.team_id == my_team_id);
        if !already_in {
            if others >= crate::team::MAX_TEAM_MEMBER {
                out.push_str(&format!(
                    "companion_msg Đội đã đầy ({}/{}) - hãy Tắt bớt đồng đội trước.\n",
                    crate::team::MAX_TEAM_MEMBER + 1,
                    crate::team::MAX_TEAM_MEMBER + 1
                ));
                out.push_str(&cmd_list(world, caller_acct));
                out.push_str("fail team_full\n");
                return out;
            }
            // Move bot next to caller so team invite succeeds cleanly.
            let caller_pos = world
                .accounts
                .lock()
                .expect("accounts")
                .get(caller_acct)
                .and_then(|a| a.role.as_ref())
                .map(|r| (r.world, r.x + 64, r.y, r.stats.fight_state));
            if let Some((w, x, y, fs)) = caller_pos {
                if let Some(bot) = world
                    .accounts
                    .lock()
                    .expect("accounts")
                    .get_mut(&key)
                    .and_then(|a| a.role.as_mut())
                {
                    bot.world = w;
                    bot.x = x;
                    bot.y = y;
                    sync_companion_fight_state(world, bot, fs);
                }
            }
            if !invite_companion(world, caller_acct, &key) {
                out.push_str("companion_msg Không thể thêm vào tổ đội.\n");
                out.push_str(&cmd_list(world, caller_acct));
                out.push_str("fail team_invite\n");
                return out;
            }
        }
        out.push_str(&format!("companion_msg Đã bật đồng đội #{bot_id} (vào tổ đội).\n"));
    } else {
        crate::team::leave_party(world, &key);
        out.push_str(&format!("companion_msg Đã tắt đồng đội #{bot_id} (giữ nguyên điểm & kỹ năng).\n"));
    }
    out.push_str(&cmd_list(world, caller_acct));
    out.push_str(&format!("ok simbot_toggle {bot_id} {}\n", i32::from(enable)));
    out
}

fn cmd_delete(world: &World, caller_acct: &str, args: &[&str]) -> String {
    let Some(id_str) = args.first() else {
        return "fail simbot_delete <bot_id>\n".into();
    };
    let Some(bot_id) = id_str.parse::<u32>().ok() else {
        return "fail bad_bot_id\n".into();
    };
    let key = format!("{BOT_ACCOUNT_PREFIX}{bot_id}");
    // Only allow deleting player-recruited custom companions.
    let is_custom = lock_host(world).as_ref().is_some_and(|h| {
        h.snapshot
            .bots
            .iter()
            .any(|b| b.bot_id == bot_id && b.archetype == "custom")
    });
    if !is_custom {
        return "companion_msg Chỉ có thể xóa đồng đội tự chiêu mộ.\nfail not_custom\n".into();
    }
    crate::team::leave_party(world, &key);
    let old_world = {
        let mut accounts = world.accounts.lock().expect("accounts");
        accounts.remove(&key).and_then(|a| a.role).map(|r| r.world)
    };
    if let Some(w) = old_world {
        let hash = crate::team::fnv1a(&key);
        crate::listen::push_to_world_others(world, &key, w, &format!("pleave {hash}\n"));
    }
    if let Some(host) = lock_host(world).as_mut() {
        host.snapshot.bots.retain(|b| b.bot_id != bot_id);
        host.spawned_accounts.remove(&key);
        host.dirty = true;
    }
    let mut out = format!("companion_msg Đã xóa đồng đội #{bot_id}.\n");
    out.push_str(&cmd_list(world, caller_acct));
    out.push_str(&format!("ok simbot_delete {bot_id}\n"));
    out
}

fn max_bots_for_lead_level(lead_level: i32) -> usize {
    match lead_level {
        27.. => 7,
        19..=26 => 6,
        12..=18 => 5,
        6..=11 => 4,
        1..=5 => 3,
        _ => 0,
    }
}

fn required_lead_level_for_bots(desired_bots: usize) -> i32 {
    match desired_bots {
        0..=3 => 1,
        4 => 6,
        5 => 12,
        6 => 19,
        _ => 27,
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SquadOrders {
    pub follow: bool,
    pub attack: bool,
    pub stay_anchor: Option<(i32, i32, i32)>,
}

impl Default for SquadOrders {
    fn default() -> Self {
        Self {
            follow: true,
            attack: true,
            stay_anchor: None,
        }
    }
}

fn orders_map() -> &'static std::sync::Mutex<std::collections::HashMap<String, SquadOrders>> {
    static MAP: std::sync::OnceLock<
        std::sync::Mutex<std::collections::HashMap<String, SquadOrders>>,
    > = std::sync::OnceLock::new();
    MAP.get_or_init(|| std::sync::Mutex::new(std::collections::HashMap::new()))
}

pub fn orders_for_owner(owner: &str) -> SquadOrders {
    orders_map()
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .get(owner)
        .copied()
        .unwrap_or_default()
}

/// Build `team_id -> SquadOrders` from an already-locked `accounts` map (avoids re-locking `world.accounts` during `simbot::tick`).
pub fn squad_orders_map(
    accounts: &std::collections::HashMap<String, crate::listen::Account>,
) -> std::collections::HashMap<u32, SquadOrders> {
    let mut out = std::collections::HashMap::new();
    for (acct, a) in accounts {
        let Some(r) = a.role.as_ref() else { continue };
        if !r.is_simbot && r.team_id != 0 {
            out.insert(r.team_id, orders_for_owner(acct));
        }
    }
    out
}

fn reset_orders(owner: &str) {
    orders_map()
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .insert(owner.to_string(), SquadOrders::default());
}

fn cmd_order(world: &World, caller_acct: &str, args: &[&str]) -> String {
    let Some(cmd) = args.first().map(|s| s.to_ascii_lowercase()) else {
        return "fail simbot_order <follow|stay|attack|hold>\n".into();
    };
    let pos = world
        .accounts
        .lock()
        .expect("accounts")
        .get(caller_acct)
        .and_then(|a| a.role.as_ref())
        .map(|r| (r.world, r.x, r.y));
    let mut map = orders_map().lock().unwrap_or_else(|e| e.into_inner());
    let ord = map.entry(caller_acct.to_string()).or_default();
    let label = match cmd.as_str() {
        "follow" => {
            ord.follow = true;
            ord.stay_anchor = None;
            "Theo tôi"
        }
        "stay" => {
            ord.follow = false;
            ord.stay_anchor = pos;
            "Đứng yên"
        }
        "attack" => {
            ord.attack = true;
            "Đánh"
        }
        "hold" => {
            ord.attack = false;
            "Không đánh"
        }
        _ => return "fail simbot_order <follow|stay|attack|hold>\n".into(),
    };
    format!(
        "companion_order {} {}\ncompanion_msg Lệnh đội: {label}.\nok simbot_order {cmd}\n",
        if ord.follow { "follow" } else { "stay" },
        if ord.attack { "attack" } else { "hold" }
    )
}

fn cmd_summon(world: &World, caller_acct: &str) -> String {
    let caller_info = world
        .accounts
        .lock()
        .expect("accounts")
        .get(caller_acct)
        .and_then(|a| a.role.as_ref())
        .map(|r| (r.world, r.x, r.y, r.stats.faction.clone(), r.stats.lead_level, r.stats.fight_state));
    let Some((cw, cx, cy, faction, lead_level, c_fs)) = caller_info else {
        return "fail enter first\n".into();
    };
    if faction.is_empty() {
        return "companion_msg Bạn chưa vào môn phái nên chưa thể triệu hồi đồng đội có phái.\nfail no_faction\n".into();
    }
    reset_orders(caller_acct);
    let custom_ids: Vec<u32> = match lock_host(world).as_ref() {
        Some(h) => h
            .snapshot
            .bots
            .iter()
            .filter(|b| b.archetype == "custom")
            .map(|b| b.bot_id)
            .collect(),
        None => Vec::new(),
    };
    let total_custom = custom_ids.len();
    let max_by_lead = max_bots_for_lead_level(lead_level).min(crate::team::MAX_TEAM_MEMBER);
    let (my_team_id, mut others) = caller_team_info(world, caller_acct);
    let mut joined = 0usize;
    let mut moved = 0usize;
    for (idx, bot_id) in custom_ids.into_iter().enumerate() {
        let key = format!("{BOT_ACCOUNT_PREFIX}{bot_id}");
        let (in_party, old_world) = {
            let mut accounts = world.accounts.lock().expect("accounts");
            let Some(bot) = accounts.get_mut(&key).and_then(|a| a.role.as_mut()) else {
                continue;
            };
            let in_p = my_team_id != 0 && bot.team_id == my_team_id;
            let ow = bot.world;
            if in_p || others < max_by_lead {
                let off_x = ((idx as i32 % 4) - 1) * 48;
                let off_y = ((idx as i32 / 4) + 1) * 48;
                bot.world = cw;
                bot.x = cx + off_x;
                bot.y = cy + off_y;
                sync_companion_fight_state(world, bot, c_fs);
                moved += 1;
            }
            (in_p, ow)
        };
        if old_world != cw && (in_party || others < max_by_lead) {
            let hash = crate::team::fnv1a(&key);
            crate::listen::push_to_world_others(world, &key, old_world, &format!("pleave {hash}\n"));
        }
        if !in_party && others < max_by_lead {
            if invite_companion(world, caller_acct, &key) {
                others += 1;
                joined += 1;
            }
        }
    }
    let mut out = if total_custom > max_by_lead {
        let req = required_lead_level_for_bots(total_custom);
        format!(
            "companion_msg Đã triệu hồi {moved} đồng đội (thêm mới {joined}). Cấp lãnh đạo {lead_level} chỉ gọi được {max_by_lead} bot; cần cấp {req} để gọi {total_custom} bot.\n"
        )
    } else {
        format!(
            "companion_msg Đã triệu hồi {moved} đồng đội (thêm mới {joined} vào tổ đội).\n"
        )
    };
    out.push_str(&cmd_list(world, caller_acct));
    out.push_str(&format!("ok simbot_summon {joined}\n"));
    out
}

fn cmd_get(world: &World, args: &[&str]) -> String {
    let Some(id_str) = args.first() else {
        return "fail simbot_get <bot_id>\n".into();
    };
    let Some(bot_id) = id_str.parse::<u32>().ok() else {
        return "fail bad_bot_id\n".into();
    };
    let Some(key) = bot_account_key(id_str) else {
        return "fail bad_bot_id\n".into();
    };
    let accounts = world.accounts.lock().expect("accounts");
    let Some(role) = accounts.get(&key).and_then(|a| a.role.as_ref()).filter(|r| r.is_simbot) else {
        return "fail companion_not_found\n".into();
    };
    let mut out = format_stat(bot_id, role);
    out.push_str(&format_skills(bot_id, role, world));
    out.push_str(&format_view(bot_id, role, world));
    out.push_str(&format!("ok simbot_get {bot_id}\n"));
    out
}

fn cmd_addstat(world: &World, args: &[&str]) -> String {
    let (Some(id_str), Some(stat_str)) = (args.first(), args.get(1)) else {
        return "fail simbot_addstat <bot_id> <str|dex|vit|eng> [amount]\n".into();
    };
    let Some(bot_id) = id_str.parse::<u32>().ok() else {
        return "fail bad_bot_id\n".into();
    };
    let Some(kind) = StatKind::parse(stat_str) else {
        return "fail bad_stat\n".into();
    };
    let amount = args.get(2).and_then(|v| v.parse::<i32>().ok()).unwrap_or(1);
    let key = format!("{BOT_ACCOUNT_PREFIX}{bot_id}");
    let out = {
        let mut accounts = world.accounts.lock().expect("accounts");
        let Some(role) = accounts.get_mut(&key).and_then(|a| a.role.as_mut()).filter(|r| r.is_simbot) else {
            return "fail companion_not_found\n".into();
        };
        match role.stats.add_stat(kind, amount, &world.player_tables) {
            Ok(()) => {
                role.stats.life = role.stats.life.min(role.stats.life_max);
                role.stats.mana = role.stats.mana.min(role.stats.mana_max);
                format!(
                    "{}{}ok simbot_addstat {bot_id}\n",
                    format_stat(bot_id, role),
                    format_view(bot_id, role, world)
                )
            }
            Err(reason) => format!("companion_msg Không thể cộng điểm: {reason}\nfail {reason}\n"),
        }
    };
    mark_dirty(world);
    out
}

fn cmd_addskill(world: &World, args: &[&str], fill: bool) -> String {
    let (Some(id_str), Some(skill_str)) = (args.first(), args.get(1)) else {
        return "fail simbot_addskill <bot_id> <skill_id>\n".into();
    };
    let Some(bot_id) = id_str.parse::<u32>().ok() else {
        return "fail bad_bot_id\n".into();
    };
    let Some(skill_id) = skill_str.parse::<u16>().ok() else {
        return "fail bad_skill_id\n".into();
    };
    if world.player_tables.skill_limits(skill_id).0 > MAX_SHXT_SKILL_REQ {
        return "companion_msg Kỹ năng vượt phạm vi SHXT (tối đa cấp 90).\nfail out_of_scope\n".into();
    }
    let key = format!("{BOT_ACCOUNT_PREFIX}{bot_id}");
    let out = {
        let mut accounts = world.accounts.lock().expect("accounts");
        let Some(role) = accounts.get_mut(&key).and_then(|a| a.role.as_mut()).filter(|r| r.is_simbot) else {
            return "fail companion_not_found\n".into();
        };
        let mut added = 0i32;
        let first_err = loop {
            match role.stats.add_skill(skill_id, &world.player_tables) {
                Ok(_) => {
                    added += 1;
                    if !fill {
                        break None;
                    }
                }
                Err(reason) => break Some(reason),
            }
        };
        if added > 0 {
            let mut reply = format_stat(bot_id, role);
            reply.push_str(&format_skills(bot_id, role, world));
            reply.push_str(&format_view(bot_id, role, world));
            reply.push_str(&format!("ok simbot_addskill {bot_id} {skill_id}\n"));
            reply
        } else {
            let reason = first_err.unwrap_or("cannot_add");
            format!("companion_msg Không thể cộng kỹ năng: {reason}\nfail {reason}\n")
        }
    };
    mark_dirty(world);
    out
}

fn cmd_set_level(world: &World, caller_acct: &str, args: &[&str]) -> String {
    let Some(id_str) = args.first() else {
        return "fail simbot_set_level <bot_id> <level>\n".into();
    };
    let Some(bot_id) = id_str.parse::<u32>().ok() else {
        return "fail bad_bot_id\n".into();
    };
    let Some(raw_lv) = args.get(1).and_then(|v| v.parse::<i32>().ok()) else {
        return "fail bad_level\n".into();
    };
    let new_lv = raw_lv.clamp(MIN_LEVEL, MAX_LEVEL);
    let key = format!("{BOT_ACCOUNT_PREFIX}{bot_id}");
    let (stat_out, skill_out, saved_data, name) = {
        let mut accounts = world.accounts.lock().expect("accounts");
        let Some(role) = accounts
            .get_mut(&key)
            .and_then(|a| a.role.as_mut())
            .filter(|r| r.is_simbot)
        else {
            return "fail companion_not_found\n".into();
        };
        role.stats.set_level(new_lv, &world.player_tables);
        max_default_90_skills(role, &world.player_tables);
        role.stats.recalc_equip_bonuses(&world.player_tables);
        role.stats.life = role.stats.life_max;
        role.stats.mana = role.stats.mana_max;
        role.stat_dirty = true;
        (
            format_stat(bot_id, role),
            format_skills(bot_id, role, world),
            role.to_role_data(&key),
            role.name.clone(),
        )
    };
    if let Some(host) = lock_host(world).as_mut() {
        if let Some(profile) = host.snapshot.bots.iter_mut().find(|b| b.bot_id == bot_id) {
            profile.level = new_lv as u16;
            profile.set_role(saved_data);
            host.dirty = true;
            if let Err(err) = host.flush() {
                eprintln!("[simbot] flush after simbot_set_level({bot_id}, {new_lv}) failed: {err}");
            }
        }
    }
    let mut out = String::new();
    out.push_str(&stat_out);
    out.push_str(&skill_out);
    out.push_str(&format!("companion_msg Đã đổi cấp {name} thành Lv.{new_lv}.\n"));
    out.push_str(&cmd_list(world, caller_acct));
    out.push_str(&format!("ok simbot_set_level {bot_id} {new_lv}\n"));
    out
}

fn cmd_reset_stats(world: &World, args: &[&str]) -> String {
    let Some(id_str) = args.first() else {
        return "fail simbot_reset_stats <bot_id>\n".into();
    };
    let Some(bot_id) = id_str.parse::<u32>().ok() else {
        return "fail bad_bot_id\n".into();
    };
    let key = format!("{BOT_ACCOUNT_PREFIX}{bot_id}");
    let out = {
        let mut accounts = world.accounts.lock().expect("accounts");
        let Some(role) = accounts.get_mut(&key).and_then(|a| a.role.as_mut()).filter(|r| r.is_simbot) else {
            return "fail companion_not_found\n".into();
        };
        role.stats.reset_stats(&world.player_tables);
        role.stats.recalc_equip_bonuses(&world.player_tables);
        role.stats.life = role.stats.life_max;
        role.stats.mana = role.stats.mana_max;
        format!(
            "{}{}companion_msg Đã reset tiềm năng (miễn phí). Còn {} điểm để cộng.\nok simbot_reset_stats {bot_id}\n",
            format_stat(bot_id, role),
            format_view(bot_id, role, world),
            role.stats.attr_points
        )
    };
    mark_dirty(world);
    out
}

fn cmd_reset_skills(world: &World, args: &[&str]) -> String {
    let Some(id_str) = args.first() else {
        return "fail simbot_reset_skills <bot_id>\n".into();
    };
    let Some(bot_id) = id_str.parse::<u32>().ok() else {
        return "fail bad_bot_id\n".into();
    };
    let key = format!("{BOT_ACCOUNT_PREFIX}{bot_id}");
    let out = {
        let mut accounts = world.accounts.lock().expect("accounts");
        let Some(role) = accounts.get_mut(&key).and_then(|a| a.role.as_mut()).filter(|r| r.is_simbot) else {
            return "fail companion_not_found\n".into();
        };
        let refunded = role.stats.reset_skill_levels(&world.player_tables);
        role.stats.skill_points = role.stats.skill_points.saturating_add(refunded).max(0);
        role.stats.recalc_equip_bonuses(&world.player_tables);
        let mut reply = format_stat(bot_id, role);
        reply.push_str(&format_skills(bot_id, role, world));
        reply.push_str(&format_view(bot_id, role, world));
        reply.push_str(&format!(
            "companion_msg Đã reset kỹ năng (miễn phí), hoàn lại {refunded} điểm.\n"
        ));
        reply.push_str(&format!("ok simbot_reset_skills {bot_id}\n"));
        reply
    };
    mark_dirty(world);
    out
}

fn sync_companion_fight_state(world: &World, bot: &mut Role, leader_fight_state: i32) {
    if world.safe_zones.contains_key(&bot.world) {
        let _ = crate::listen::sync_zone_fight_state(&world.safe_zones, bot);
    } else if bot.stats.fight_state != leader_fight_state {
        bot.stats.set_fight_state(leader_fight_state);
        bot.stat_dirty = true;
    }
}

/// Pull any active custom companion onto its party leader's map when they are separated
/// by a teleport/map change (`Xa Phu`, `Thần Hành Phù`, `Thổ Địa Phù`).
pub fn sync_custom_companions_to_leader(world: &World) {
    let custom_ids: std::collections::HashSet<u32> = match lock_host(world).as_ref() {
        Some(h) => h
            .snapshot
            .bots
            .iter()
            .filter(|b| b.archetype == "custom")
            .map(|b| b.bot_id)
            .collect(),
        None => return,
    };
    if custom_ids.is_empty() {
        return;
    }
    let (moves, leader_states): (
        Vec<(String, i32, i32, i32, i32, i32)>,
        std::collections::HashMap<u32, (i32, i32)>,
    ) = {
        let accounts = world.accounts.lock().expect("accounts");
        let leaders: std::collections::HashMap<u32, (i32, i32, i32, i32)> = accounts
            .iter()
            .filter_map(|(acct, a)| {
                let r = a.role.as_ref()?;
                if r.is_simbot || r.team_id == 0 {
                    return None;
                }
                if r.stats.disabled_team || !r.stats.allow_create_team {
                    return None;
                }
                if !orders_for_owner(acct).follow {
                    return None;
                }
                Some((r.team_id, (r.world, r.x, r.y, r.stats.fight_state)))
            })
            .collect();
        let ls = leaders.iter().map(|(&tid, &(lw, _, _, lfs))| (tid, (lw, lfs))).collect();
        let mv = accounts
            .iter()
            .filter_map(|(k, a)| {
                let id = parse_bot_id(k)?;
                if !custom_ids.contains(&id) {
                    return None;
                }
                let r = a.role.as_ref()?;
                if r.team_id == 0 || r.stats.is_dead() {
                    return None;
                }
                let &(lw, lx, ly, lfs) = leaders.get(&r.team_id)?;
                let dist = crate::combat::scene_dist(r.x, r.y, lx, ly);
                if r.world != lw || dist > 1500.0 {
                    Some((k.clone(), r.world, lw, lx + 64, ly, lfs))
                } else {
                    None
                }
            })
            .collect();
        (mv, ls)
    };
    for (key, old_world, new_world, nx, ny, lfs) in moves {
        let hash = crate::team::fnv1a(&key);
        {
            let mut accounts = world.accounts.lock().expect("accounts");
            if let Some(bot) = accounts.get_mut(&key).and_then(|a| a.role.as_mut()) {
                bot.world = new_world;
                bot.x = nx;
                bot.y = ny;
                sync_companion_fight_state(world, bot, lfs);
            }
        }
        if old_world != new_world {
            crate::listen::push_to_world_others(world, &key, old_world, &format!("pleave {hash}\n"));
        }
    }
    // Keep wilderness/cave companions synced to leader's fight_state (avoids stuck "khu vực an toàn"),
    // and full-heal/repair equipped gear when a living companion is in town (fight_state == 0).
    let mut accounts = world.accounts.lock().expect("accounts");
    for (k, a) in accounts.iter_mut() {
        let Some(id) = parse_bot_id(k) else { continue };
        if !custom_ids.contains(&id) {
            continue;
        }
        let Some(bot) = a.role.as_mut() else { continue };
        if bot.team_id == 0 || bot.stats.is_dead() {
            continue;
        }
        if let Some(&(lw, lfs)) = leader_states.get(&bot.team_id) {
            if bot.world == lw && !world.safe_zones.contains_key(&bot.world) && bot.stats.fight_state != lfs {
                bot.stats.set_fight_state(lfs);
                bot.stat_dirty = true;
            }
        }
        if bot.stats.fight_state != 0 {
            continue;
        }
        bot.stats.life = bot.stats.life_max;
        bot.stats.mana = bot.stats.mana_max;
        bot.stats.stamina = bot.stats.stamina_max;
        for item in bot.stats.equipped.iter_mut().flatten() {
            if item.max_durability > 0 && item.durability >= 0 && item.durability < item.max_durability {
                item.durability = item.max_durability;
            }
        }
    }
}

fn format_gear(world: &World, caller_acct: &str, bot_id: u32) -> String {
    let key = format!("{BOT_ACCOUNT_PREFIX}{bot_id}");
    let accounts = world.accounts.lock().expect("accounts");
    let Some(bot) = accounts.get(&key).and_then(|a| a.role.as_ref()).filter(|r| r.is_simbot) else {
        return "fail companion_not_found\n".into();
    };
    let mut out = format!("companion_gear_begin {bot_id}\n");
    for slot in 0..crate::item::EQUIP_SLOT_COUNT {
        match bot.stats.equipped[slot].as_ref() {
            Some(it) => {
                let icon = if it.icon.is_empty() { "-" } else { it.icon.as_str() };
                out.push_str(&format!("companion_eq {slot} {} {icon} {}\n", it.quality, it.name));
            }
            None => {
                out.push_str(&format!("companion_eq {slot} 0 - -\n"));
            }
        }
    }
    if let Some(me) = accounts.get(caller_acct).and_then(|a| a.role.as_ref()) {
        for it in &me.stats.bag {
            if it.genre == crate::item::ITEM_GENRE_EQUIP && !bot_card::is_bot_bound_instance(it) {
                let icon = if it.icon.is_empty() { "-" } else { it.icon.as_str() };
                out.push_str(&format!(
                    "companion_pbag {} {} {} {icon} {}\n",
                    it.uid, it.detail, it.quality, it.name
                ));
            }
        }
    }
    out.push_str(&format!("companion_gear_end {bot_id}\n"));
    out
}

fn cmd_gear(world: &World, caller_acct: &str, args: &[&str]) -> String {
    let Some(bot_id) = args.first().and_then(|s| s.parse::<u32>().ok()) else {
        return "fail simbot_gear <bot_id>\n".into();
    };
    format!("{}ok simbot_gear {bot_id}\n", format_gear(world, caller_acct, bot_id))
}

fn cmd_give_equip(world: &World, caller_acct: &str, args: &[&str]) -> String {
    let (Some(bot_id), Some(uid)) = (
        args.first().and_then(|s| s.parse::<u32>().ok()),
        args.get(1).and_then(|s| s.parse::<u32>().ok()),
    ) else {
        return "fail simbot_give_equip <bot_id> <item_uid>\n".into();
    };
    let key = format!("{BOT_ACCOUNT_PREFIX}{bot_id}");
    let res = {
        let mut accounts = world.accounts.lock().expect("accounts");
        let Some(me_idx) = accounts
            .get(caller_acct)
            .and_then(|a| a.role.as_ref())
            .and_then(|r| r.stats.bag.iter().position(|i| i.uid == uid))
        else {
            return "companion_msg Không tìm thấy trang bị trong hành trang.\nfail item_not_found\n".into();
        };
        let item = {
            let me = accounts.get_mut(caller_acct).and_then(|a| a.role.as_mut()).unwrap();
            let it = me.stats.bag.remove(me_idx);
            if it.genre != crate::item::ITEM_GENRE_EQUIP || bot_card::is_bot_bound_instance(&it) {
                me.stats.bag.insert(me_idx, it);
                return "companion_msg Vật phẩm này không thể trang bị cho đồng đội.\nfail not_equip\n".into();
            }
            it
        };
        let Some(bot) = accounts.get_mut(&key).and_then(|a| a.role.as_mut()).filter(|r| r.is_simbot) else {
            let me = accounts.get_mut(caller_acct).and_then(|a| a.role.as_mut()).unwrap();
            me.stats.bag.push(item);
            me.stats.ensure_grids_placed();
            return "fail companion_not_found\n".into();
        };
        let item_name = item.name.clone();
        bot.stats.bag.push(item);
        match bot.stats.equip_from_bag_slot(uid, None, &world.player_tables) {
            Ok(_) => {
                bot.stats.recalc_equip_bonuses(&world.player_tables);
                Ok(item_name)
            }
            Err(reason) => {
                // Return the item back to the player's bag untouched.
                let returned = bot
                    .stats
                    .bag
                    .iter()
                    .position(|i| i.uid == uid)
                    .map(|p| bot.stats.bag.remove(p));
                if let Some(it) = returned {
                    if let Some(me) = accounts.get_mut(caller_acct).and_then(|a| a.role.as_mut()) {
                        me.stats.bag.push(it);
                        me.stats.ensure_grids_placed();
                    }
                }
                Err(reason)
            }
        }
    };
    mark_dirty(world);
    match res {
        Ok(name) => {
            let (inv_sync, view_sync) = {
                let accounts = world.accounts.lock().expect("accounts");
                let inv = accounts
                    .get(caller_acct)
                    .and_then(|a| a.role.as_ref())
                    .map(|r| format!("{}{}", r.stats.stat_line(&world.player_tables), r.stats.inv_lines()))
                    .unwrap_or_default();
                let view = accounts
                    .get(&key)
                    .and_then(|a| a.role.as_ref())
                    .map(|r| format_view(bot_id, r, world))
                    .unwrap_or_default();
                (inv, view)
            };
            format!(
                "{inv_sync}{view_sync}{}companion_msg Đã trang bị [{name}] cho đồng đội #{bot_id}.\nok simbot_give_equip {bot_id}\n",
                format_gear(world, caller_acct, bot_id)
            )
        }
        Err(reason) => format!(
            "{}companion_msg Đồng đội chưa đủ điều kiện mặc món này: {reason}\nfail {reason}\n",
            format_gear(world, caller_acct, bot_id)
        ),
    }
}

fn cmd_unequip(world: &World, caller_acct: &str, args: &[&str]) -> String {
    let (Some(bot_id), Some(slot)) = (
        args.first().and_then(|s| s.parse::<u32>().ok()),
        args.get(1).and_then(|s| s.parse::<usize>().ok()),
    ) else {
        return "fail simbot_unequip <bot_id> <slot>\n".into();
    };
    if slot >= crate::item::EQUIP_SLOT_COUNT {
        return "fail bad_slot\n".into();
    }
    let key = format!("{BOT_ACCOUNT_PREFIX}{bot_id}");
    let removed = {
        let mut accounts = world.accounts.lock().expect("accounts");
        let Some(bot) = accounts.get_mut(&key).and_then(|a| a.role.as_mut()).filter(|r| r.is_simbot) else {
            return "fail companion_not_found\n".into();
        };
        let Some(item) = bot.stats.equipped[slot].take() else {
            return "companion_msg Ô trang bị đang trống.\nfail empty_slot\n".into();
        };
        bot.stats.recalc_equip_bonuses(&world.player_tables);
        let name = item.name.clone();
        if let Some(me) = accounts.get_mut(caller_acct).and_then(|a| a.role.as_mut()) {
            me.stats.bag.push(item);
            me.stats.ensure_grids_placed();
        }
        name
    };
    mark_dirty(world);
    let (inv_sync, view_sync) = {
        let accounts = world.accounts.lock().expect("accounts");
        let inv = accounts
            .get(caller_acct)
            .and_then(|a| a.role.as_ref())
            .map(|r| format!("{}{}", r.stats.stat_line(&world.player_tables), r.stats.inv_lines()))
            .unwrap_or_default();
        let view = accounts
            .get(&key)
            .and_then(|a| a.role.as_ref())
            .map(|r| format_view(bot_id, r, world))
            .unwrap_or_default();
        (inv, view)
    };
    format!(
        "{inv_sync}{view_sync}{}companion_msg Đã tháo [{removed}] về hành trang của bạn.\nok simbot_unequip {bot_id} {slot}\n",
        format_gear(world, caller_acct, bot_id)
    )
}

fn mark_dirty(world: &World) {
    if let Some(host) = lock_host(world).as_mut() {
        host.dirty = true;
        // Flush `data/simbot/bots.json` on the next tick so changes survive quick restarts/logouts.
        host.last_save_tick = 0;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn test_world() -> World {
        let host = super::super::SimbotHost::from_config_path(
            std::env::temp_dir().join("jx-companion-custom-test-no-config.json"),
        );
        let mut world = crate::listen::new_simbot_test_world(host);
        world.item_catalog = jx_legacy_loader::load_item_catalog(&world.root.lock().unwrap());
        world
    }

    #[test]
    #[cfg_attr(no_server_data, ignore = "cần data/server")]
    fn recruit_starts_unspent_and_supports_free_respec() {
        let world = test_world();
        let out = cmd_recruit(&world, "player1", &["wudang", "60"]);
        assert!(out.contains("ok simbot_recruit 1"), "{out}");
        assert!(out.contains("companion_stat 1 wudang 60"), "{out}");

        let key = format!("{BOT_ACCOUNT_PREFIX}1");
        let (init_attr, init_skill, base_str) = {
            let accounts = world.accounts.lock().unwrap();
            let role = accounts.get(&key).unwrap().role.as_ref().unwrap();
            assert!(role.is_simbot);
            assert!(role.stats.attr_points > 0, "attr points must start unspent");
            assert_eq!(role.stats.skill_points, 59, "skill points must start unspent");
            (role.stats.attr_points, role.stats.skill_points, role.stats.strength)
        };

        let out = cmd_addstat(&world, &["1", "str", "10"]);
        assert!(out.contains("ok simbot_addstat 1"), "{out}");
        {
            let accounts = world.accounts.lock().unwrap();
            let role = accounts.get(&key).unwrap().role.as_ref().unwrap();
            assert_eq!(role.stats.strength, base_str + 10);
            assert_eq!(role.stats.attr_points, init_attr - 10);
        }

        let out = cmd_reset_stats(&world, &["1"]);
        assert!(out.contains("ok simbot_reset_stats 1"), "{out}");
        {
            let accounts = world.accounts.lock().unwrap();
            let role = accounts.get(&key).unwrap().role.as_ref().unwrap();
            assert_eq!(role.stats.strength, base_str);
            assert_eq!(role.stats.attr_points, init_attr);
        }

        let first_skill_id = {
            let accounts = world.accounts.lock().unwrap();
            let role = accounts.get(&key).unwrap().role.as_ref().unwrap();
            role.stats
                .skills
                .iter()
                .find(|sk| {
                    !matches!(sk.id, 1 | 2 | 53 | 210 | 400)
                        && world.player_tables.skill_limits(sk.id).0 <= 60
                })
                .map(|sk| sk.id)
                .expect("at least one SHXT skill for wudang lv 60")
        };

        let first_skill_id_str = first_skill_id.to_string();
        let out = cmd_addskill(&world, &["1", &first_skill_id_str], false);
        assert!(out.contains("ok simbot_addskill 1"), "{out}");
        let out = cmd_reset_skills(&world, &["1"]);
        assert!(out.contains("ok simbot_reset_skills 1"), "{out}");
        {
            let accounts = world.accounts.lock().unwrap();
            let role = accounts.get(&key).unwrap().role.as_ref().unwrap();
            assert_eq!(role.stats.skill_points, init_skill);
            assert_eq!(role.stats.have_magic(first_skill_id), 0);
        }
    }

    #[test]
    #[cfg_attr(no_server_data, ignore = "cần data/server")]
    fn toggle_caps_party_and_preserves_stats_and_summon_delete_work() {
        let world = test_world();
        let starter_data = jx_role::starter_role_data("player1", "Leader", 0, 0, world.spawn_world);
        let mut leader = Role::from_role_data(
            &starter_data,
            &world.player_tables,
            &world.item_catalog,
            &world.obstacles,
            (world.spawn_world, world.spawn_x, world.spawn_y),
        );
        leader.stats.camp = 1;
        leader.stats.cur_camp = 1;
        leader.stats.faction = "wudang".into();
        leader.stats.lead_level = 50;
        world.accounts.lock().unwrap().insert(
            "player1".into(),
            Account { password: String::new(), role: Some(leader), active_session: Some(1) },
        );

        // Recruit 7 companions -> all join party (8/8 total).
        for i in 1..=7u32 {
            let out = cmd_recruit(&world, "player1", &["wudang", "60"]);
            assert!(out.contains(&format!("ok simbot_recruit {i}")), "{out}");
        }
        let (_, others) = caller_team_info(&world, "player1");
        assert_eq!(others, crate::team::MAX_TEAM_MEMBER);

        // Recruiting an 8th saves it as OFF (benched) instead of failing or deleting an old one.
        let out8 = cmd_recruit(&world, "player1", &["emei", "50"]);
        assert!(out8.contains("ok simbot_recruit 8"), "{out8}");
        assert!(out8.contains("OFF"), "{out8}");
        assert!(cmd_toggle(&world, "player1", &["8", "1"]).contains("fail team_full"));

        // Toggle #1 OFF preserves its level and unspent points.
        let off = cmd_toggle(&world, "player1", &["1", "0"]);
        assert!(off.contains("ok simbot_toggle 1 0"), "{off}");
        {
            let accounts = world.accounts.lock().unwrap();
            let r1 = accounts.get(&format!("{BOT_ACCOUNT_PREFIX}1")).unwrap().role.as_ref().unwrap();
            assert_eq!(r1.team_id, 0);
            assert_eq!(r1.stats.level, 60);
            assert_eq!(r1.stats.skill_points, 59);
        }

        // Now #8 can turn ON into the freed slot.
        let on8 = cmd_toggle(&world, "player1", &["8", "1"]);
        assert!(on8.contains("ok simbot_toggle 8 1"), "{on8}");

        // Delete removes #1 from accounts and host snapshot.
        let del = cmd_delete(&world, "player1", &["1"]);
        assert!(del.contains("ok simbot_delete 1"), "{del}");
        assert!(!world.accounts.lock().unwrap().contains_key(&format!("{BOT_ACCOUNT_PREFIX}1")));

        // Leave party and summon: all 7 remaining custom companions should rejoin in one call
        // (no 1-second `team_invite` cooldown blocking companions #2..#7).
        crate::team::leave_party(&world, "player1");
        let sum = cmd_summon(&world, "player1");
        assert!(sum.contains("ok simbot_summon 7"), "{sum}");
        let (_, others_after) = caller_team_info(&world, "player1");
        assert_eq!(others_after, 7);
    }

    #[test]
    #[cfg_attr(no_server_data, ignore = "cần data/server")]
    fn reconcile_online_keeps_and_respawns_custom_companions() {
        let world = test_world();
        let out = cmd_recruit(&world, "player1", &["shaolin", "60"]);
        assert!(out.contains("ok simbot_recruit 1"), "{out}");

        let key = format!("{BOT_ACCOUNT_PREFIX}1");
        let mut guard = lock_host(&world);
        let host = guard.as_mut().unwrap();
        // With desired_online=0, custom companion MUST remain online.
        host.reconcile_online(&world, 0);
        assert!(world.accounts.lock().unwrap().contains_key(&key));

        // Simulate restart: remove from accounts/spawned and reconcile with desired_online=0.
        host.spawned_accounts.remove(&key);
        world.accounts.lock().unwrap().remove(&key);
        host.reconcile_online(&world, 0);
        assert!(world.accounts.lock().unwrap().contains_key(&key));
    }

    #[test]
    #[cfg_attr(no_server_data, ignore = "cần data/server")]
    fn squad_orders_and_lead_level_caps_work() {
        assert_eq!(max_bots_for_lead_level(1), 3);
        assert_eq!(max_bots_for_lead_level(6), 4);
        assert_eq!(max_bots_for_lead_level(12), 5);
        assert_eq!(max_bots_for_lead_level(19), 6);
        assert_eq!(max_bots_for_lead_level(27), 7);
        assert_eq!(required_lead_level_for_bots(6), 19);

        let world = test_world();
        let stay = cmd_order(&world, "player_ord", &["stay"]);
        assert!(stay.contains("companion_order stay attack"), "{stay}");
        assert!(!orders_for_owner("player_ord").follow);
        assert!(orders_for_owner("player_ord").attack);

        let hold = cmd_order(&world, "player_ord", &["hold"]);
        assert!(hold.contains("companion_order stay hold"), "{hold}");
        assert!(!orders_for_owner("player_ord").attack);

        let follow = cmd_order(&world, "player_ord", &["follow"]);
        assert!(follow.contains("companion_order follow hold"), "{follow}");
        assert!(orders_for_owner("player_ord").follow);

        let attack = cmd_order(&world, "player_ord", &["attack"]);
        assert!(attack.contains("companion_order follow attack"), "{attack}");
        assert_eq!(orders_for_owner("player_ord").follow, true);
        assert!(orders_for_owner("player_ord").attack);
        assert!(cmd_order(&world, "player_ord", &["bogus"]).starts_with("fail "));
    }

    #[test]
    #[cfg_attr(no_server_data, ignore = "cần data/server")]
    fn tick_with_active_custom_companion_does_not_deadlock() {
        let world = test_world();
        let starter_data = jx_role::starter_role_data("leader_dl", "Leader", 0, 0, world.spawn_world);
        let mut leader = Role::from_role_data(
            &starter_data,
            &world.player_tables,
            &world.item_catalog,
            &world.obstacles,
            (world.spawn_world, world.spawn_x, world.spawn_y),
        );
        leader.stats.camp = 1;
        leader.stats.cur_camp = 1;
        leader.stats.faction = "wudang".into();
        leader.stats.lead_level = 50;
        world.accounts.lock().unwrap().insert(
            "leader_dl".into(),
            Account { password: String::new(), role: Some(leader), active_session: Some(1) },
        );
        let out = cmd_recruit(&world, "leader_dl", &["wudang", "60"]);
        assert!(out.contains("ok simbot_recruit 1"), "{out}");
        // Previously deadlocked on re-entrant `world.accounts.lock()` inside `orders_for_team`.
        for now in 0..6 {
            super::super::tick(&world, now);
        }
    }

    #[test]
    #[cfg_attr(no_server_data, ignore = "cần data/server")]
    fn set_level_allows_200_and_clamps_above() {
        let world = test_world();
        let rec = cmd_recruit(&world, "player1", &["wudang", "60"]);
        assert!(rec.contains("ok simbot_recruit 1"), "{rec}");

        let ok200 = cmd_set_level(&world, "player1", &["1", "200"]);
        assert!(ok200.contains("ok simbot_set_level 1 200"), "{ok200}");
        let clamped = cmd_set_level(&world, "player1", &["1", "250"]);
        assert!(clamped.contains("ok simbot_set_level 1 200"), "{clamped}");
        let key = format!("{BOT_ACCOUNT_PREFIX}1");
        let accounts = world.accounts.lock().unwrap();
        let role = accounts.get(&key).unwrap().role.as_ref().unwrap();
        assert_eq!(role.stats.level, 200);
        let skills90: Vec<_> = role
            .stats
            .skills
            .iter()
            .filter(|sk| {
                world.player_tables.skill_def(sk.id).is_some_and(|def| {
                    is_default_90_skill(world.player_tables.skill_limits(sk.id).0, def.is_exp_skill)
                })
            })
            .collect();
        assert!(!skills90.is_empty(), "wudang should have level-90/9x skills");
        for sk in skills90 {
            let max_lv = world.player_tables.skill_limits(sk.id).1.max(1);
            assert_eq!(sk.level, max_lv, "skill {} should be maxed after leveling to 200", sk.id);
        }
    }

    #[test]
    #[cfg_attr(no_server_data, ignore = "cần data/server")]
    fn recruit_level_90_maxes_90_skills_without_spending_points() {
        let world = test_world();
        let rec = cmd_recruit(&world, "player1", &["wudang", "90"]);
        assert!(rec.contains("ok simbot_recruit 1"), "{rec}");
        let key = format!("{BOT_ACCOUNT_PREFIX}1");
        let accounts = world.accounts.lock().unwrap();
        let role = accounts.get(&key).unwrap().role.as_ref().unwrap();
        assert_eq!(role.stats.skill_points, 89, "90 skills must not consume skill_points");
        let skills90: Vec<_> = role
            .stats
            .skills
            .iter()
            .filter(|sk| {
                world.player_tables.skill_def(sk.id).is_some_and(|def| {
                    is_default_90_skill(world.player_tables.skill_limits(sk.id).0, def.is_exp_skill)
                })
            })
            .collect();
        assert!(!skills90.is_empty(), "wudang should have level-90/9x skills");
        for sk in skills90 {
            let max_lv = world.player_tables.skill_limits(sk.id).1.max(1);
            assert_eq!(sk.level, max_lv, "skill {} should default to max level {}", sk.id, max_lv);
        }
    }

    #[test]
    #[cfg_attr(no_server_data, ignore = "cần data/server")]
    fn sync_follows_cross_map_far_distance_respects_restrictions_and_heals_in_town() {
        let world = test_world();
        let starter_data = jx_role::starter_role_data("player1", "Leader", 0, 0, world.spawn_world);
        let mut leader = Role::from_role_data(
            &starter_data,
            &world.player_tables,
            &world.item_catalog,
            &world.obstacles,
            (world.spawn_world, world.spawn_x, world.spawn_y),
        );
        leader.stats.camp = 1;
        leader.stats.cur_camp = 1;
        leader.stats.faction = "wudang".into();
        leader.stats.lead_level = 50;
        world.accounts.lock().unwrap().insert(
            "player1".into(),
            Account { password: String::new(), role: Some(leader), active_session: Some(1) },
        );
        let out = cmd_recruit(&world, "player1", &["wudang", "60"]);
        assert!(out.contains("ok simbot_recruit 1"), "{out}");
        let key = format!("{BOT_ACCOUNT_PREFIX}1");

        // 1. Cross-map follow.
        {
            let mut accounts = world.accounts.lock().unwrap();
            let leader = accounts.get_mut("player1").unwrap().role.as_mut().unwrap();
            leader.world = 78;
            leader.x = 50_000;
            leader.y = 100_000;
        }
        sync_custom_companions_to_leader(&world);
        {
            let accounts = world.accounts.lock().unwrap();
            let bot = accounts.get(&key).unwrap().role.as_ref().unwrap();
            assert_eq!(bot.world, 78);
            assert!(crate::combat::scene_dist(bot.x, bot.y, 50_000, 100_000) <= 280.0);
        }

        // 2. Same-map > 1500px teleport.
        {
            let mut accounts = world.accounts.lock().unwrap();
            let leader = accounts.get_mut("player1").unwrap().role.as_mut().unwrap();
            leader.x = 52_000;
        }
        sync_custom_companions_to_leader(&world);
        {
            let accounts = world.accounts.lock().unwrap();
            let bot = accounts.get(&key).unwrap().role.as_ref().unwrap();
            assert!(crate::combat::scene_dist(bot.x, bot.y, 52_000, 100_000) <= 280.0);
        }

        // 3. Respects disabled_team / !allow_create_team on leader's map.
        {
            let mut accounts = world.accounts.lock().unwrap();
            let leader = accounts.get_mut("player1").unwrap().role.as_mut().unwrap();
            leader.world = 99;
            leader.stats.disabled_team = true;
        }
        sync_custom_companions_to_leader(&world);
        {
            let accounts = world.accounts.lock().unwrap();
            let bot = accounts.get(&key).unwrap().role.as_ref().unwrap();
            assert_eq!(bot.world, 78, "bot must wait outside team-disabled map");
        }
        {
            let mut accounts = world.accounts.lock().unwrap();
            let leader = accounts.get_mut("player1").unwrap().role.as_mut().unwrap();
            leader.stats.disabled_team = false;
            leader.stats.allow_create_team = true;
        }

        // 4. Dead bot stays in town until recalled (does not teleport to leader).
        {
            let mut accounts = world.accounts.lock().unwrap();
            let bot = accounts.get_mut(&key).unwrap().role.as_mut().unwrap();
            bot.stats.life = 0;
        }
        sync_custom_companions_to_leader(&world);
        {
            let accounts = world.accounts.lock().unwrap();
            let bot = accounts.get(&key).unwrap().role.as_ref().unwrap();
            assert_eq!(bot.world, 78, "dead bot must not teleport");
        }

        // 5. Full heal & durability repair in town (fight_state == 0).
        {
            let mut accounts = world.accounts.lock().unwrap();
            let leader = accounts.get_mut("player1").unwrap().role.as_mut().unwrap();
            leader.stats.fight_state = 0;
            let bot = accounts.get_mut(&key).unwrap().role.as_mut().unwrap();
            bot.stats.life = 10;
            bot.stats.mana = 5;
            bot.stats.stamina = 1;
            bot.stats.fight_state = 0;
            if let Some(it) = bot.stats.equipped.iter_mut().flatten().find(|i| i.max_durability > 0) {
                it.durability = 1;
            }
        }
        sync_custom_companions_to_leader(&world);
        {
            let accounts = world.accounts.lock().unwrap();
            let bot = accounts.get(&key).unwrap().role.as_ref().unwrap();
            assert_eq!(bot.stats.life, bot.stats.life_max);
            assert_eq!(bot.stats.mana, bot.stats.mana_max);
            assert_eq!(bot.stats.stamina, bot.stats.stamina_max);
            for it in bot.stats.equipped.iter().flatten() {
                if it.max_durability > 0 {
                    assert_eq!(it.durability, it.max_durability);
                }
            }
        }

        // 6. Wilderness/cave map without safe_zones syncs fight_state from leader (avoids stuck "khu vực an toàn").
        {
            let mut accounts = world.accounts.lock().unwrap();
            let leader = accounts.get_mut("player1").unwrap().role.as_mut().unwrap();
            leader.world = 319;
            leader.x = 52_000;
            leader.y = 114_000;
            leader.stats.fight_state = 1;
            let bot = accounts.get_mut(&key).unwrap().role.as_mut().unwrap();
            bot.stats.fight_state = 0;
        }
        sync_custom_companions_to_leader(&world);
        {
            let accounts = world.accounts.lock().unwrap();
            let bot = accounts.get(&key).unwrap().role.as_ref().unwrap();
            assert_eq!(bot.world, 319);
            assert_eq!(bot.stats.fight_state, 1, "wilderness companion must inherit leader fight_state=1");
        }
    }
}
