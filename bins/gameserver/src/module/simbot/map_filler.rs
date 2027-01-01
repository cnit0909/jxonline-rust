//! Dynamic ephemeral per-map training filler bots (#948).
//!
//! Automatically populates eligible active training maps with exact `N` filler bots
//! (no upper limit, no `Y - players` headcount subtraction), runs combat/potions/revive + phù
//! return via normal server commands, and shuts down cleanly after a grace period once
//! no real players remain on the map.

use std::collections::{HashMap, HashSet};

use jx_item::ITEM_GENRE_MEDICINE;
use jx_simbot::companion_paths::companion_paths;
use jx_simbot::{
    pick_map_filler_line, ActivityKind, BotProfile, MapFillerChatKind, MapFillerConfig,
    SimbotConfig,
};

use crate::combat::{scene_dist, NpcInstance};
use crate::listen::{Account, Role, World};

use super::bot_card::{THAN_HANH_PHU_DETAIL, THAN_HANH_PHU_PARTICULAR};
use super::client::{read_pending, BotClient, Reply, ServerLine};
use super::life::{Act, Life, Me, Scene};
use super::map_filler_build::{
    archetype_for_path, build_map_filler_role, compute_map_level, filler_account_key,
    is_map_filler_account, mix64, pick_unique_name, roll_bot_level, top_up_potions, GearTier,
    MAP_BOT_ID_START,
};
use super::pk_ai::PkTarget;
use super::travel::{is_open, TravelStep};

const SECOND: u64 = 18;
/// Reconcile map headcounts once per second when steady.
const RECONCILE_INTERVAL_TICKS: u64 = SECOND;
/// Fast reconcile cadence (every 6 ticks = 0.33s) while filling large `N` toward target.
const FAST_RECONCILE_INTERVAL_TICKS: u64 = 6;
/// Maximum new filler bots spawned per eligible map per reconcile sweep (~48 bots/sec during fast fill).
const MAX_SPAWN_PER_SWEEP: usize = 16;
/// Minimum hostile combat NPCs required for a map to count as a training map.
const MIN_TRAINING_MOBS: usize = 5;
/// Wait 5 seconds dead before sending `revive`.
const DEAD_WAIT_TICKS: u64 = 5 * SECOND;
/// Wait 4 seconds in town after reviving before using `Thần Hành Phù`.
const TOWN_REST_TICKS: u64 = 4 * SECOND;
/// Defensive PvP retaliation window (30 seconds).
const PVP_RETALIATE_TICKS: u64 = 30 * SECOND;
/// Maximum range (scene units) for PvP retaliation.
const PVP_RETALIATE_RANGE: f64 = 600.0;
/// Preferred minimum distance from real players / other fillers when picking a spawn cluster.
const PREFERRED_SPREAD_DIST: f64 = 350.0;
/// Decision cadence for active map-filler bots (every 2 ticks).
const DECISION_PACE: u64 = 2;
/// Relocate a hunting filler bot after 15 seconds without >= 48 px displacement or combat action.
pub const STUCK_TIMEOUT_TICKS: u64 = 15 * SECOND;
/// Minimum displacement (scene units) required to count as physical movement progress.
pub const STUCK_MIN_PROGRESS_DIST: f64 = 48.0;
/// Consecutive refused `move` commands before immediate relocation.
pub const STUCK_MAX_MOVE_FAILS: u8 = 4;

/// Pure watchdog tracking whether a map-filler bot is wedged on terrain or trapped in an empty pocket.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct StuckTracker {
    pub anchor_pos: (i32, i32),
    pub last_progress_tick: u64,
    pub consecutive_move_fails: u8,
}

impl StuckTracker {
    pub fn new(pos: (i32, i32), now: u64) -> Self {
        Self {
            anchor_pos: pos,
            last_progress_tick: now,
            consecutive_move_fails: 0,
        }
    }

    pub fn reset(&mut self, pos: (i32, i32), now: u64) {
        self.anchor_pos = pos;
        self.last_progress_tick = now;
        self.consecutive_move_fails = 0;
    }

    /// Observe current position and state; returns `true` when the bot is stuck and should relocate.
    pub fn observe(
        &mut self,
        pos: (i32, i32),
        active_combat: bool,
        exempt: bool,
        now: u64,
    ) -> bool {
        let moved = scene_dist(pos.0, pos.1, self.anchor_pos.0, self.anchor_pos.1)
            >= STUCK_MIN_PROGRESS_DIST;
        if exempt || active_combat || moved {
            self.reset(pos, now);
            return false;
        }
        self.consecutive_move_fails >= STUCK_MAX_MOVE_FAILS
            || now.saturating_sub(self.last_progress_tick) >= STUCK_TIMEOUT_TICKS
    }

    /// Record execution outcome of a planned command.
    pub fn record_cmd_result(&mut self, cmd: &str, failed: bool, now: u64) {
        if cmd.starts_with("move ") {
            if failed {
                self.consecutive_move_fails = self.consecutive_move_fails.saturating_add(1);
            }
        } else if !failed && (cmd.starts_with("attack ") || cmd.starts_with("cast ")) {
            self.last_progress_tick = now;
            self.consecutive_move_fails = 0;
        }
    }
}

/// Exact number of ephemeral map-filler bots wanted on one active training map.
/// No upper cap and no `Y - (players + other_bots)` headcount subtraction.
pub fn desired_fillers(bots_per_map: usize, real_players: usize) -> usize {
    if bots_per_map == 0 || real_players == 0 {
        0
    } else {
        bots_per_map
    }
}

/// Update the empty-map grace timer for `world_id`.
/// Returns `true` when the map has no real players, still has fillers, and the grace period expired.
pub fn update_grace_timer(
    grace: &mut HashMap<i32, u64>,
    world_id: i32,
    real_players: usize,
    has_fillers: bool,
    now: u64,
    grace_ticks: u64,
) -> bool {
    if real_players > 0 || !has_fillers {
        grace.remove(&world_id);
        return false;
    }
    let expiry = *grace.entry(world_id).or_insert(now.saturating_add(grace_ticks));
    if now >= expiry {
        grace.remove(&world_id);
        true
    } else {
        false
    }
}

pub(crate) struct MapFillerBot {
    pub bot_id: u32,
    pub account: String,
    pub home_world: i32,
    pub home_spot: (i32, i32),
    pub home_pk_mode: u8,
    pub path_id: String,
    pub gear_tier: GearTier,
    pub profile: BotProfile,
    pub dead_since: Option<u64>,
    pub town_since: Option<u64>,
    pub talisman_fallback_armed: bool,
    pub next_drink: u64,
    pub last_pvp_attacker: Option<(String, u64)>,
    pub last_idle_chat: Option<u64>,
    pub last_event_chat: Option<u64>,
    pub pending_event_chat: Option<MapFillerChatKind>,
    pub stuck: StuckTracker,
}

/// Check & record rate-limited near-chat eligibility.
/// Returns `true` when the bot is allowed to speak now (and updates cooldown timestamps).
pub fn allow_filler_chat(
    kind: MapFillerChatKind,
    map_id: i32,
    now: u64,
    cfg: &MapFillerConfig,
    map_last_idle: &mut HashMap<i32, u64>,
    bot_last_idle: &mut Option<u64>,
    bot_last_event: &mut Option<u64>,
) -> bool {
    match kind {
        MapFillerChatKind::Idle => {
            let map_cd = cfg.map_chat_cooldown_secs.saturating_mul(SECOND);
            let bot_cd = cfg.bot_chat_cooldown_secs.saturating_mul(SECOND);
            if map_last_idle
                .get(&map_id)
                .is_some_and(|&last| now < last.saturating_add(map_cd))
            {
                return false;
            }
            if bot_last_idle.is_some_and(|last| now < last.saturating_add(bot_cd)) {
                return false;
            }
            map_last_idle.insert(map_id, now);
            *bot_last_idle = Some(now);
            true
        }
        MapFillerChatKind::PtAccept
        | MapFillerChatKind::PkHit
        | MapFillerChatKind::ReturnMap => {
            let ev_cd = cfg.event_chat_cooldown_secs.saturating_mul(SECOND);
            if bot_last_event.is_some_and(|last| now < last.saturating_add(ev_cd)) {
                return false;
            }
            *bot_last_event = Some(now);
            true
        }
    }
}

struct PlannedFillerCmd {
    bot_id: u32,
    account: String,
    cmd: String,
}

/// In-memory manager for all ephemeral map-filler bots (never persisted to disk).
pub(crate) struct MapFillerState {
    pub config: MapFillerConfig,
    next_id: u32,
    pub bots: Vec<MapFillerBot>,
    pub map_grace: HashMap<i32, u64>,
    map_last_idle_chat: HashMap<i32, u64>,
    map_level_cache: HashMap<i32, i32>,
    life: Life,
    last_reconcile_tick: u64,
    needs_fast_fill: bool,
    seed_counter: u64,
    archetypes_built: bool,
    runtime_cfg: SimbotConfig,
}

impl Default for MapFillerState {
    fn default() -> Self {
        Self::new(MapFillerConfig::default())
    }
}

impl MapFillerState {
    pub fn new(config: MapFillerConfig) -> Self {
        Self {
            config,
            next_id: MAP_BOT_ID_START,
            bots: Vec::new(),
            map_grace: HashMap::new(),
            map_last_idle_chat: HashMap::new(),
            map_level_cache: HashMap::new(),
            life: Life::default(),
            last_reconcile_tick: 0,
            needs_fast_fill: false,
            seed_counter: 1,
            archetypes_built: false,
            runtime_cfg: SimbotConfig::default(),
        }
    }

    fn ensure_prepared(&mut self, world: &World) {
        if !self.archetypes_built {
            self.archetypes_built = true;
            self.runtime_cfg.archetypes = companion_paths()
                .iter()
                .map(|p| archetype_for_path(p, &world.player_tables))
                .collect();
        }
        self.life.prepare(world, &[]);
    }

    pub fn active_count(&self) -> usize {
        self.bots.len()
    }

    pub fn active_on_map(&self, world_id: i32) -> usize {
        self.bots.iter().filter(|b| b.home_world == world_id).count()
    }

    fn map_level(&mut self, world_id: i32, npcs: &[NpcInstance]) -> Option<i32> {
        if let Some(&cached) = self.map_level_cache.get(&world_id) {
            return Some(cached);
        }
        let levels: Vec<i16> = npcs
            .iter()
            .filter(|n| n.world == world_id && n.kind == 0 && n.level > 0 && n.hp_max > 0)
            .map(|n| n.level)
            .collect();
        if levels.len() < MIN_TRAINING_MOBS {
            return None;
        }
        let lv = compute_map_level(&levels)?;
        self.map_level_cache.insert(world_id, lv);
        Some(lv)
    }

    /// Reconcile per-map exact-`N` filler counts and grace timers.
    pub fn reconcile(&mut self, world: &World, now: u64) {
        let target_n = self.config.target_per_map;
        self.needs_fast_fill = false;
        if target_n == 0 {
            if !self.bots.is_empty() {
                let all_ids: Vec<u32> = self.bots.iter().map(|b| b.bot_id).collect();
                self.despawn_ids(world, &all_ids);
            }
            self.map_grace.clear();
            return;
        }

        // Snapshot real-player counts, active grinding maps, and occupied names.
        let mut real_by_map: HashMap<i32, usize> = HashMap::new();
        let mut grinding_maps: HashSet<i32> = HashSet::new();
        let mut avoid_points: HashMap<i32, Vec<(i32, i32)>> = HashMap::new();
        let mut used_names: HashSet<String> = HashSet::new();
        let mut team_of_filler: HashMap<u32, u32> = HashMap::new();
        {
            let accounts = world.accounts.lock().expect("accounts");
            for (acct, acc) in accounts.iter() {
                let Some(role) = acc.role.as_ref() else { continue };
                used_names.insert(role.name.clone());
                if !role.is_simbot && acc.active_session.is_some() {
                    *real_by_map.entry(role.world).or_default() += 1;
                    avoid_points.entry(role.world).or_default().push((role.x, role.y));
                    if !role.stats.is_dead() && role.stats.fight_state != 0 {
                        grinding_maps.insert(role.world);
                    }
                } else if role.is_simbot && is_map_filler_account(acct) {
                    avoid_points.entry(role.world).or_default().push((role.x, role.y));
                    if let Some(id) = super::map_filler_build::parse_bot_id(acct) {
                        team_of_filler.insert(id, role.team_id);
                    }
                }
            }
        }

        // Filter grinding maps to eligible training maps and compute spawn/trim deltas.
        let npcs_snapshot: Vec<NpcInstance> = world.npcs.lock().expect("npcs").clone();
        let mut to_despawn: Vec<u32> = Vec::new();
        let mut spawn_jobs: Vec<(i32, i32, (i32, i32))> = Vec::new();

        let mut sorted_maps: Vec<i32> = grinding_maps.into_iter().collect();
        sorted_maps.sort_unstable();
        for &map_id in &sorted_maps {
            let _ = world.playable_mask(map_id);
        }
        for map_id in sorted_maps {
            if world.map_rules.is_restricted_for_filler(map_id) {
                continue;
            }
            let Some(map_lv) = self.map_level(map_id, &npcs_snapshot) else {
                continue;
            };
            let real_count = real_by_map.get(&map_id).copied().unwrap_or(0);
            let desired = desired_fillers(target_n, real_count);
            self.map_grace.remove(&map_id);

            let current_ids: Vec<u32> = self
                .bots
                .iter()
                .filter(|b| b.home_world == map_id)
                .map(|b| b.bot_id)
                .collect();
            if current_ids.len() < desired {
                let deficit = desired - current_ids.len();
                let add = deficit.min(MAX_SPAWN_PER_SWEEP);
                if add < deficit {
                    self.needs_fast_fill = true;
                }
                let avoid = avoid_points.entry(map_id).or_default();
                for _ in 0..add {
                    self.seed_counter = self.seed_counter.wrapping_add(1);
                    let spot = pick_spawn_spot(world, map_id, &npcs_snapshot, avoid, self.seed_counter);
                    avoid.push(spot);
                    spawn_jobs.push((map_id, map_lv, spot));
                }
            } else if current_ids.len() > desired {
                let excess = current_ids.len() - desired;
                // Prefer despawning solo fillers first (keep party members with real players).
                let mut candidates = current_ids;
                candidates.sort_by_key(|id| {
                    let in_team = team_of_filler.get(id).copied().unwrap_or(0) != 0;
                    (in_team, std::cmp::Reverse(*id))
                });
                to_despawn.extend(candidates.into_iter().take(excess));
            }
        }

        // Check grace timers for maps that still have fillers but zero real players.
        let filler_maps: HashSet<i32> = self.bots.iter().map(|b| b.home_world).collect();
        let grace_ticks = self.config.grace_secs.saturating_mul(SECOND);
        for map_id in filler_maps {
            let real_count = real_by_map.get(&map_id).copied().unwrap_or(0);
            if update_grace_timer(&mut self.map_grace, map_id, real_count, true, now, grace_ticks) {
                for b in self.bots.iter().filter(|b| b.home_world == map_id) {
                    to_despawn.push(b.bot_id);
                }
            }
        }

        if !to_despawn.is_empty() {
            to_despawn.sort_unstable();
            to_despawn.dedup();
            self.despawn_ids(world, &to_despawn);
        }

        if !spawn_jobs.is_empty() {
            self.spawn_batch(world, spawn_jobs, &mut used_names);
        }
    }

    fn spawn_batch(
        &mut self,
        world: &World,
        jobs: Vec<(i32, i32, (i32, i32))>,
        used_names: &mut HashSet<String>,
    ) {
        let paths = companion_paths();
        if paths.is_empty() {
            return;
        }
        let mut built: Vec<(MapFillerBot, Role)> = Vec::with_capacity(jobs.len());
        for (map_id, map_lv, spot) in jobs {
            let bot_id = self.next_id;
            self.next_id = self.next_id.saturating_add(1).max(MAP_BOT_ID_START);
            self.seed_counter = self.seed_counter.wrapping_add(1);
            let seed = mix64(
                self.seed_counter
                    .wrapping_mul(0x9E37_79B9_7F4A_7C15)
                    ^ u64::from(bot_id)
                    ^ ((map_id as u64) << 32),
            );
            let path = &paths[(seed as usize) % paths.len()];
            let bot_level = roll_bot_level(map_lv, seed);
            let name = pick_unique_name(used_names, seed);
            used_names.insert(name.clone());
            let (role, gear_tier) = build_map_filler_role(
                world,
                bot_id,
                name.clone(),
                path,
                bot_level,
                (map_id, spot.0, spot.1),
                seed,
                None,
            );
            let mut profile = BotProfile::new(bot_id, name, path.id.clone(), path.faction.clone());
            profile.level = bot_level as u16;
            profile.world = map_id;
            profile.x = spot.0;
            profile.y = spot.1;
            profile.state = ActivityKind::Training;
            let home_pk_mode = role.stats.pk_mode;
            built.push((
                MapFillerBot {
                    bot_id,
                    account: filler_account_key(bot_id),
                    home_world: map_id,
                    home_spot: spot,
                    home_pk_mode,
                    path_id: path.id.clone(),
                    gear_tier,
                    profile,
                    dead_since: None,
                    town_since: None,
                    talisman_fallback_armed: false,
                    next_drink: 0,
                    last_pvp_attacker: None,
                    last_idle_chat: None,
                    last_event_chat: None,
                    pending_event_chat: None,
                    stuck: StuckTracker::new(spot, world.frames.load(std::sync::atomic::Ordering::Relaxed)),
                },
                role,
            ));
        }

        let mut accounts = world.accounts.lock().expect("accounts");
        for (bot, role) in built {
            if accounts.contains_key(&bot.account) {
                continue;
            }
            accounts.insert(
                bot.account.clone(),
                Account {
                    password: String::new(),
                    role: Some(role),
                    active_session: None,
                },
            );
            self.bots.push(bot);
        }
    }

    pub fn despawn_ids(&mut self, world: &World, ids: &[u32]) {
        if ids.is_empty() {
            return;
        }
        let id_set: HashSet<u32> = ids.iter().copied().collect();
        let removed: Vec<MapFillerBot> = {
            let mut out = Vec::new();
            let mut i = 0;
            while i < self.bots.len() {
                if id_set.contains(&self.bots[i].bot_id) {
                    out.push(self.bots.swap_remove(i));
                } else {
                    i += 1;
                }
            }
            out
        };
        if removed.is_empty() {
            return;
        }

        // Leave any party cleanly before dropping accounts.
        for bot in &removed {
            let in_team = world
                .accounts
                .lock()
                .expect("accounts")
                .get(&bot.account)
                .and_then(|a| a.role.as_ref())
                .is_some_and(|r| r.team_id != 0);
            if in_team {
                let mut empty = "".split_whitespace();
                let _ = crate::team::command(world, &bot.account, "team_leave", &mut empty);
            }
        }

        let mut leave_broadcasts = Vec::new();
        {
            let mut accounts = world.accounts.lock().expect("accounts");
            for bot in &removed {
                self.life.forget(bot.bot_id);
                if let Some(w) = accounts
                    .get(&bot.account)
                    .and_then(|a| a.role.as_ref())
                    .filter(|r| r.is_simbot)
                    .map(|r| r.world)
                {
                    accounts.remove(&bot.account);
                    leave_broadcasts.push((bot.account.clone(), w));
                }
            }
        }
        for (acct, w) in leave_broadcasts {
            let hash = crate::team::fnv1a(&acct);
            crate::listen::push_to_world_others(world, &acct, w, &format!("pleave {hash}\n"));
        }
    }

    fn plan_tick(&mut self, world: &World, now: u64) -> (Vec<PlannedFillerCmd>, Vec<(String, i32)>) {
        let interval = if self.needs_fast_fill {
            FAST_RECONCILE_INTERVAL_TICKS
        } else {
            RECONCILE_INTERVAL_TICKS
        };
        if now == 0 || now.saturating_sub(self.last_reconcile_tick) >= interval {
            self.last_reconcile_tick = now;
            self.reconcile(world, now);
        }
        if self.bots.is_empty() {
            return (Vec::new(), Vec::new());
        }
        self.ensure_prepared(world);

        let active_maps: Vec<i32> = self
            .bots
            .iter()
            .map(|b| b.home_world)
            .collect::<HashSet<_>>()
            .into_iter()
            .collect();
        for map_id in active_maps {
            let _ = world.playable_mask(map_id);
        }

        let mut cmds = Vec::new();
        let mut fallback_warps: Vec<(String, i32)> = Vec::new();
        let mut expired_ids: Vec<u32> = Vec::new();

        {
            let leaders = world.teams.lock().expect("teams").leader_map();
            let mut accounts = world.accounts.lock().expect("accounts");
            let npcs = world.npcs.lock().expect("npcs");
            let ground = world.ground_items.lock().expect("ground_items");

            let real_worlds: HashSet<i32> = accounts
                .values()
                .filter(|a| a.active_session.is_some())
                .filter_map(|a| a.role.as_ref())
                .filter(|r| !r.is_simbot)
                .map(|r| r.world)
                .collect();

            let positions: HashMap<String, (i32, i32, i32)> = accounts
                .iter()
                .filter_map(|(k, a)| {
                    let r = a.role.as_ref()?;
                    (!r.stats.is_dead()).then(|| (k.clone(), (r.world, r.x, r.y)))
                })
                .collect();
            let teams: HashMap<String, u32> = accounts
                .iter()
                .filter_map(|(k, a)| Some((k.clone(), a.role.as_ref()?.team_id)))
                .filter(|t| t.1 != 0)
                .collect();
            let heal_targets: HashMap<String, String> = accounts
                .iter()
                .filter_map(|(k, a)| {
                    let r = a.role.as_ref()?;
                    if !r.is_simbot || r.team_id == 0 {
                        return None;
                    }
                    super::social::pick_heal_target_in(&accounts, k, r.team_id)
                        .map(|t| (k.clone(), t))
                })
                .collect();
            // Build defensive-only PvP target snapshot for bots currently retaliating against a real attacker.
            let mut pk_targets: HashMap<String, PkTarget> = HashMap::new();
            let mut pk_need_mode: HashMap<u32, u8> = HashMap::new();
            for bot in &mut self.bots {
                let Some(bot_role) = accounts.get(&bot.account).and_then(|a| a.role.as_ref()) else {
                    continue;
                };
                if bot_role.stats.is_dead() || bot_role.stats.fight_state == 0 {
                    continue;
                }
                if let Some((ref attacker_acct, hit_at)) = bot.last_pvp_attacker {
                    if now > hit_at.saturating_add(PVP_RETALIATE_TICKS) {
                        bot.last_pvp_attacker = None;
                    } else if let Some(att_role) = accounts.get(attacker_acct).and_then(|a| a.role.as_ref()) {
                        let same_map = att_role.world == bot_role.world;
                        let in_range = same_map
                            && !att_role.stats.is_dead()
                            && att_role.stats.fight_state != 0
                            && scene_dist(bot_role.x, bot_role.y, att_role.x, att_role.y) <= PVP_RETALIATE_RANGE;
                        if in_range {
                            if crate::pk::relation(bot_role, att_role, attacker_acct) == crate::pk::Relation::Enemy {
                                pk_targets.insert(
                                    bot.account.clone(),
                                    PkTarget {
                                        hash: crate::team::fnv1a(attacker_acct),
                                        x: att_role.x,
                                        y: att_role.y,
                                    },
                                );
                            } else if !bot_role.stats.forbid_change_pk {
                                // Switch to Đồ sát (2) purely to retaliate against the active attacker.
                                pk_need_mode.insert(bot.bot_id, 2);
                            }
                        } else if att_role.stats.is_dead() || !same_map {
                            bot.last_pvp_attacker = None;
                        }
                    } else {
                        bot.last_pvp_attacker = None;
                    }
                }
            }

            let squad_orders = HashMap::new();
            let party_allies = super::social::collect_party_allies(&accounts);
            let bands: Vec<jx_simbot::TrainMapBand> = Vec::new();
            self.runtime_cfg.pk_ai_enabled = true;
            let scene = Scene {
                world,
                now,
                cfg: &self.runtime_cfg,
                bands: &bands,
                teams: &teams,
                leaders: &leaders,
                positions: &positions,
                heal_targets: &heal_targets,
                npcs: &npcs,
                ground: &ground,
                pk_targets: &pk_targets,
                squad_orders: &squad_orders,
                party_allies: &party_allies,
            };
            self.life.start_tick(&scene);

            let mut rank = 0usize;
            for bot in &mut self.bots {
                let this_rank = rank;
                rank += 1;
                if (now + u64::from(bot.bot_id)) % DECISION_PACE != 0 {
                    continue;
                }
                let Some(role) = accounts
                    .get_mut(&bot.account)
                    .and_then(|a| a.active_session.is_none().then_some(a))
                    .and_then(|a| a.role.as_mut())
                    .filter(|r| r.is_simbot)
                else {
                    continue;
                };
                let lines = read_pending(role, &world.player_tables);
                let mut accept_invite: Option<u32> = None;
                for line in &lines {
                    if let ServerLine::Other(text) = line {
                        if let Some(rest) = text.strip_prefix("bot_pvp_hit ") {
                            let mut parts = rest.split_whitespace();
                            if let Some(attacker) = parts.next() {
                                let hit_tick = parts.next().and_then(|v| v.parse::<u64>().ok()).unwrap_or(now);
                                bot.last_pvp_attacker = Some((attacker.to_string(), hit_tick));
                                bot.pending_event_chat = Some(MapFillerChatKind::PkHit);
                            }
                        } else if let Some(rest) = text.strip_prefix("team_invited ") {
                            if role.team_id == 0 {
                                if let Some(inviter_id) = rest.split_whitespace().next().and_then(|v| v.parse::<u32>().ok()) {
                                    accept_invite = Some(inviter_id);
                                }
                            }
                        }
                    }
                }
                if let Some(inviter_id) = accept_invite {
                    bot.pending_event_chat = Some(MapFillerChatKind::PtAccept);
                    cmds.push(PlannedFillerCmd {
                        bot_id: bot.bot_id,
                        account: bot.account.clone(),
                        cmd: format!("team_reply {inviter_id} 1"),
                    });
                    continue;
                }

                // 1. Dead: wait briefly then send `revive`.
                if role.stats.is_dead() {
                    let since = *bot.dead_since.get_or_insert(now);
                    bot.town_since = None;
                    bot.talisman_fallback_armed = false;
                    bot.last_pvp_attacker = None;
                    bot.stuck.reset((role.x, role.y), now);
                    self.life.travel.stop(bot.bot_id);
                    if now >= since + DEAD_WAIT_TICKS {
                        cmds.push(PlannedFillerCmd {
                            bot_id: bot.bot_id,
                            account: bot.account.clone(),
                            cmd: "revive".to_string(),
                        });
                    }
                    continue;
                }

                // 2. Just revived or displaced off `home_world` (or in safe zone after revive):
                // refill potions in town, verify home map is still needed, then use `Thần Hành Phù`.
                if role.world == bot.home_world
                    && role.stats.fight_state == 0
                    && !is_in_safe_zone(world, role.world, role.x, role.y)
                {
                    role.stats.set_fight_state(1);
                }
                let off_home = role.world != bot.home_world || role.stats.fight_state == 0;
                if off_home {
                    bot.stuck.reset((role.x, role.y), now);
                    if bot.dead_since.take().is_some() {
                        top_up_potions(role, world);
                        bot.town_since = Some(now);
                        bot.talisman_fallback_armed = false;
                    }
                    let still_needed = self.config.target_per_map > 0
                        && (real_worlds.contains(&bot.home_world)
                            || self.map_grace.contains_key(&bot.home_world));
                    if !still_needed {
                        expired_ids.push(bot.bot_id);
                        continue;
                    }
                    let town_since = *bot.town_since.get_or_insert(now);
                    if now < town_since + TOWN_REST_TICKS {
                        continue;
                    }

                    // If we already fired `useitem <talisman>` for fallback return, warp to home spot now.
                    if bot.talisman_fallback_armed {
                        bot.talisman_fallback_armed = false;
                        bot.town_since = None;
                        bot.pending_event_chat = Some(MapFillerChatKind::ReturnMap);
                        let old_world = role.world;
                        let spot = pick_spawn_spot(world, bot.home_world, &npcs, &[], now ^ u64::from(bot.bot_id));
                        bot.home_spot = spot;
                        super::map_filler_build::relocate_after_talisman(
                            world,
                            role,
                            (bot.home_world, spot.0, spot.1),
                        );
                        if old_world != bot.home_world {
                            fallback_warps.push((bot.account.clone(), old_world));
                        }
                        continue;
                    }

                    // Try primary `Travel` (`shenxingfu.lua` talisman route) first.
                    let reach = (role.stats.run_speed.max(1) * DECISION_PACE as i32).max(10);
                    let target = (bot.home_world, bot.home_spot.0, bot.home_spot.1);
                    match self.life.travel.step(
                        world,
                        &mut self.life.walker,
                        bot.bot_id,
                        role,
                        reach,
                        target,
                        now,
                    ) {
                        TravelStep::Cmd(cmd) => {
                            cmds.push(PlannedFillerCmd {
                                bot_id: bot.bot_id,
                                account: bot.account.clone(),
                                cmd,
                            });
                            continue;
                        }
                        TravelStep::Wait => continue,
                        TravelStep::Arrived | TravelStep::NoRoute => {
                            // Map/cave has no `shenxingfu.lua` route (or arrived in safe zone):
                            // fire real `useitem <talisman>` then complete return on next tick.
                            if let Some(uid) = find_talisman_uid(role) {
                                bot.talisman_fallback_armed = true;
                                cmds.push(PlannedFillerCmd {
                                    bot_id: bot.bot_id,
                                    account: bot.account.clone(),
                                    cmd: format!("useitem {uid}"),
                                });
                                continue;
                            }
                            // No talisman in bag (defensive): top up talismans and warp next tick.
                            role.stats.bag.extend(super::bot_card::make_bot_talismans(world));
                            role.stats.ensure_grids_placed();
                            bot.talisman_fallback_armed = true;
                            continue;
                        }
                    }
                }

                // Back on `home_world` in fight state: stop any active travel and clear return timers.
                if bot.town_since.is_some() {
                    self.life.travel.stop(bot.bot_id);
                    bot.home_spot = (role.x, role.y);
                    bot.stuck.reset((role.x, role.y), now);
                    bot.pending_event_chat = Some(MapFillerChatKind::ReturnMap);
                }
                bot.dead_since = None;
                bot.town_since = None;
                bot.talisman_fallback_armed = false;

                // 2b. Anti-stuck 15s watchdog: relocate wedged bots to a verified walkable spot.
                let near_party_leader = role.team_id != 0
                    && leaders
                        .get(&bot.account)
                        .and_then(|lk| positions.get(lk))
                        .is_some_and(|&(lw, lx, ly)| {
                            lw == role.world && scene_dist(role.x, role.y, lx, ly) <= 280.0
                        });
                if bot.stuck.observe((role.x, role.y), false, near_party_leader, now) {
                    self.life.forget(bot.bot_id);
                    let leader_spot = (role.team_id != 0)
                        .then(|| leaders.get(&bot.account).and_then(|lk| positions.get(lk)).copied())
                        .flatten()
                        .filter(|&(lw, lx, ly)| {
                            lw == bot.home_world && is_roomy_open(world, bot.home_world, lx, ly)
                        })
                        .map(|(_, lx, ly)| (lx, ly));
                    let spot = leader_spot.unwrap_or_else(|| {
                        pick_spawn_spot(
                            world,
                            bot.home_world,
                            &npcs,
                            &[(role.x, role.y)],
                            mix64(now ^ u64::from(bot.bot_id) ^ 0x5354_5543),
                        )
                    });
                    super::map_filler_build::relocate_after_talisman(
                        world,
                        role,
                        (bot.home_world, spot.0, spot.1),
                    );
                    bot.home_spot = spot;
                    bot.stuck.reset(spot, now);
                    continue;
                }

                // 3. Conservative auto-potions (HP < 65%, MP < 30%) so mobs rarely kill fillers.
                if now >= bot.next_drink {
                    if let Some(pot_uid) = pick_potion_to_drink(role) {
                        bot.next_drink = now + 3 * SECOND;
                        cmds.push(PlannedFillerCmd {
                            bot_id: bot.bot_id,
                            account: bot.account.clone(),
                            cmd: format!("useitem {pot_uid}"),
                        });
                        continue;
                    }
                }

                // 4. Rate-limited event reaction near-chat (PT accept / PK hit / return).
                if let Some(kind) = bot.pending_event_chat.take() {
                    if allow_filler_chat(
                        kind,
                        role.world,
                        now,
                        &self.config,
                        &mut self.map_last_idle_chat,
                        &mut bot.last_idle_chat,
                        &mut bot.last_event_chat,
                    ) {
                        let line = pick_map_filler_line(kind, now ^ u64::from(bot.bot_id));
                        cmds.push(PlannedFillerCmd {
                            bot_id: bot.bot_id,
                            account: bot.account.clone(),
                            cmd: format!("say near {line}"),
                        });
                        continue;
                    }
                }

                // 5. Defensive PK retaliation (never initiates unprovoked attacks).
                if let Some(&mode) = pk_need_mode.get(&bot.bot_id) {
                    cmds.push(PlannedFillerCmd {
                        bot_id: bot.bot_id,
                        account: bot.account.clone(),
                        cmd: format!("pk {mode}"),
                    });
                    continue;
                }
                if bot.last_pvp_attacker.is_none()
                    && role.stats.pk_mode != bot.home_pk_mode
                    && !role.stats.forbid_change_pk
                {
                    cmds.push(PlannedFillerCmd {
                        bot_id: bot.bot_id,
                        account: bot.account.clone(),
                        cmd: format!("pk {}", bot.home_pk_mode),
                    });
                    continue;
                }

                bot.profile.world = role.world;
                bot.profile.x = role.x;
                bot.profile.y = role.y;
                let mut me = Me {
                    rank: this_rank,
                    key: &bot.account,
                    bot: &mut bot.profile,
                    role,
                    pace: DECISION_PACE,
                };
                if pk_targets.contains_key(&bot.account) {
                    let act = self.life.pk_fight(&scene, &mut me);
                    if let Act::Cmd(cmd) = act {
                        cmds.push(PlannedFillerCmd {
                            bot_id: bot.bot_id,
                            account: bot.account.clone(),
                            cmd,
                        });
                        continue;
                    }
                }

                // 6. Party follow and ally heal/buff/aura support when in a player's party.
                if me.role.team_id != 0 {
                    let act = self.life.party(&scene, &mut me);
                    if let Act::Cmd(cmd) = act {
                        cmds.push(PlannedFillerCmd {
                            bot_id: bot.bot_id,
                            account: bot.account.clone(),
                            cmd,
                        });
                        continue;
                    }
                }

                // 7. Occasional idle Vietnamese SHXT near-chat when a real player is on the map.
                if real_worlds.contains(&me.role.world)
                    && (now + u64::from(bot.bot_id) * 7) % (30 * SECOND) < DECISION_PACE
                    && allow_filler_chat(
                        MapFillerChatKind::Idle,
                        me.role.world,
                        now,
                        &self.config,
                        &mut self.map_last_idle_chat,
                        &mut bot.last_idle_chat,
                        &mut bot.last_event_chat,
                    )
                {
                    let line = pick_map_filler_line(
                        MapFillerChatKind::Idle,
                        mix64(now ^ u64::from(bot.bot_id)),
                    );
                    cmds.push(PlannedFillerCmd {
                        bot_id: bot.bot_id,
                        account: bot.account.clone(),
                        cmd: format!("say near {line}"),
                    });
                    continue;
                }

                // 8. Grinding combat + buffs/auras + roaming across monster clusters.
                if let Act::Cmd(cmd) =
                    self.life.hunt_map_filler(&scene, &mut me, &mut bot.home_spot)
                {
                    cmds.push(PlannedFillerCmd {
                        bot_id: bot.bot_id,
                        account: bot.account.clone(),
                        cmd,
                    });
                }
            }
        }

        if !expired_ids.is_empty() {
            self.despawn_ids(world, &expired_ids);
        }

        (cmds, fallback_warps)
    }

    fn apply_replies(&mut self, done: &[(PlannedFillerCmd, Reply)], now: u64) {
        for (cmd, reply) in done {
            let failed = reply.failure().is_some();
            if let Some(failure) = reply.failure() {
                self.life.refused(cmd.bot_id, &cmd.cmd, failure, now);
            }
            if let Some(bot) = self.bots.iter_mut().find(|b| b.bot_id == cmd.bot_id) {
                bot.stuck.record_cmd_result(&cmd.cmd, failed, now);
            }
        }
    }
}

fn find_talisman_uid(role: &Role) -> Option<u32> {
    role.stats
        .bag
        .iter()
        .find(|i| {
            i.genre == crate::item::ITEM_GENRE_MAGIC
                && i.detail == THAN_HANH_PHU_DETAIL
                && i.particular == THAN_HANH_PHU_PARTICULAR
        })
        .map(|i| i.uid)
}

fn pick_potion_to_drink(role: &Role) -> Option<u32> {
    let s = &role.stats;
    let hp_pct = if s.life_max > 0 {
        i64::from(s.life) * 100 / i64::from(s.life_max)
    } else {
        100
    };
    let mp_pct = if s.mana_max > 0 {
        i64::from(s.mana) * 100 / i64::from(s.mana_max)
    } else {
        100
    };
    let find_med = |detail: u16| {
        s.bag
            .iter()
            .find(|i| i.genre == ITEM_GENRE_MEDICINE && (i.detail == detail || i.detail == 2))
            .map(|i| i.uid)
    };
    if hp_pct < 65 && s.life_potion.remaining_frames <= SECOND as i32 {
        if let Some(uid) = find_med(0) {
            return Some(uid);
        }
    }
    if mp_pct < 30 && s.mana_potion.remaining_frames <= SECOND as i32 {
        if let Some(uid) = find_med(1) {
            return Some(uid);
        }
    }
    None
}

fn is_in_safe_zone(world: &World, map_id: i32, x: i32, y: i32) -> bool {
    use crate::late_maps::Lookup;
    let Some(safe) = world.safe_zones.get(&map_id) else {
        return false;
    };
    safe.contains(&(x.div_euclid(32), y.div_euclid(32)))
}

/// True when `(x, y)` on `map_id` is outside safe zones, walkable on eager or late-loaded
/// obstacle maps, inside the main connected playable mask (when available), and has at least
/// 3 walkable cardinal neighbor cells so bots never spawn in 1-cell pockets.
pub fn is_roomy_open(world: &World, map_id: i32, x: i32, y: i32) -> bool {
    use crate::late_maps::Lookup;
    if is_in_safe_zone(world, map_id, x, y) {
        return false;
    }
    if world.obstacles.is_empty() {
        return true;
    }
    if !is_open(world, map_id, x, y) {
        return false;
    }
    if let Some(Some(mask)) = world.playable_cache.lock().expect("playable_cache").get(&map_id) {
        if !mask.is_empty() && !mask.contains(x.div_euclid(32), y.div_euclid(32)) {
            return false;
        }
    }
    let open_neighbors = [(32, 0), (-32, 0), (0, 32), (0, -32)]
        .into_iter()
        .filter(|&(dx, dy)| is_open(world, map_id, x + dx, y + dy))
        .count();
    open_neighbors >= 3
}

/// Choose a walkable monster-adjacent tile on `map_id` outside safe zones, preferring spots spread away from `avoid`.
fn pick_spawn_spot(
    world: &World,
    map_id: i32,
    npcs: &[NpcInstance],
    avoid: &[(i32, i32)],
    seed: u64,
) -> (i32, i32) {
    use crate::late_maps::Lookup;
    let has_obstacles = !world.obstacles.is_empty();
    let mut mobs: Vec<(i32, i32)> = npcs
        .iter()
        .filter(|n| n.world == map_id && n.kind == 0 && n.level > 0 && n.hp_max > 0)
        .filter(|n| !is_in_safe_zone(world, map_id, n.spawn_x, n.spawn_y))
        .map(|n| (n.spawn_x, n.spawn_y))
        .collect();

    let min_dist = |p: (i32, i32)| -> f64 {
        avoid
            .iter()
            .map(|&(ax, ay)| scene_dist(p.0, p.1, ax, ay))
            .fold(f64::INFINITY, f64::min)
    };
    let target_spread = (PREFERRED_SPREAD_DIST / (1.0 + (avoid.len() as f64) * 0.12)).max(64.0);

    // Deterministic shuffle of candidate monster positions.
    mobs.sort_by_key(|&(x, y)| mix64(seed ^ ((x as u64) << 32) ^ (y as u32 as u64)));
    let offsets = [
        (0, 0),
        (48, 0),
        (-48, 0),
        (0, 48),
        (0, -48),
        (64, 64),
        (-64, -64),
        (64, -64),
        (-64, 64),
        (96, 0),
        (-96, 0),
        (0, 96),
        (0, -96),
        (128, 64),
        (-128, -64),
        (64, 128),
        (-64, -128),
        (160, 0),
        (-160, 0),
        (0, 160),
        (0, -160),
    ];

    let mut best_open: Option<(bool, f64, (i32, i32))> = None;
    for (idx, &(mx, my)) in mobs.iter().enumerate() {
        let spot = if has_obstacles {
            offsets
                .iter()
                .map(|&(dx, dy)| (mx + dx, my + dy))
                .find(|&(x, y)| is_roomy_open(world, map_id, x, y))
        } else {
            Some((mx, my))
        };
        let Some(p) = spot else { continue };
        let d = min_dist(p);
        let spread_ok = d >= target_spread;
        let better = match best_open {
            None => true,
            Some((prev_ok, prev_d, _)) => (spread_ok, d) > (prev_ok, prev_d),
        };
        if better {
            best_open = Some((spread_ok, d, p));
            if spread_ok {
                break;
            }
        }
        if idx >= 31 && best_open.is_some() {
            break;
        }
    }
    if let Some((_, _, p)) = best_open {
        return p;
    }

    // Fallback: spiral around real-player `avoid` positions or map spawn to guarantee an open tile.
    let anchors: Vec<(i32, i32)> = avoid
        .iter()
        .copied()
        .chain(world.loaded_worlds.get(&map_id).copied())
        .chain(std::iter::once((world.spawn_x, world.spawn_y)))
        .collect();
    for (ax, ay) in anchors {
        if !has_obstacles || is_roomy_open(world, map_id, ax, ay) {
            return (ax, ay);
        }
        for r in 1..=12 {
            let step = r * 32;
            for (dx, dy) in [
                (step, 0),
                (-step, 0),
                (0, step),
                (0, -step),
                (step, step),
                (-step, -step),
                (step, -step),
                (-step, step),
            ] {
                let (cx, cy) = (ax + dx, ay + dy);
                if is_roomy_open(world, map_id, cx, cy) {
                    return (cx, cy);
                }
            }
        }
    }
    if let Some(Some(mask)) = world.playable_cache.lock().expect("playable_cache").get(&map_id) {
        if let Some(p) = mask.nearest_cell(
            world.spawn_x.div_euclid(32),
            world.spawn_y.div_euclid(32),
            &world.traps,
            map_id,
        ) {
            return p;
        }
    }
    world
        .loaded_worlds
        .get(&map_id)
        .copied()
        .unwrap_or((world.spawn_x, world.spawn_y))
}

/// Update live exact per-map bot count `N` (unbounded, `0` disables), reconcile immediately, and return `(N, active)`.
pub fn set_target_per_map(world: &World, target: usize) -> (usize, usize) {
    let now = world.frames.load(std::sync::atomic::Ordering::Relaxed);
    let mut state = super::lock_map_filler(world);
    state.config.target_per_map = target;
    state.last_reconcile_tick = now;
    state.reconcile(world, now);
    (state.config.target_per_map, state.active_count())
}

/// Return current `(target_per_map, active_count)`.
pub fn status(world: &World) -> (usize, usize) {
    let state = super::lock_map_filler(world);
    (state.config.target_per_map, state.active_count())
}

/// Per-tick driver called from `SimbotModule::after_tick` independently of `SimbotHost.config.enabled`.
pub fn tick(world: &World, now: u64) {
    let (cmds, fallback_warps) = {
        let mut state = super::lock_map_filler(world);
        if state.config.target_per_map == 0 && state.bots.is_empty() {
            return;
        }
        state.plan_tick(world, now)
    };
    for (acct, old_world) in fallback_warps {
        let hash = crate::team::fnv1a(&acct);
        crate::listen::push_to_world_others(world, &acct, old_world, &format!("pleave {hash}\n"));
    }
    // Auto-accept any pending team invites targeting map-filler bots even if `SimbotHost` is disabled.
    if now % 4 == 0 {
        let pending: Vec<(String, String)> = world
            .teams
            .lock()
            .expect("teams")
            .pending_simbot_invites()
            .into_iter()
            .filter(|(bot_key, _)| is_map_filler_account(bot_key))
            .collect();
        for (bot_key, inviter) in pending {
            let reply = format!("team_reply {} 1", crate::team::fnv1a(&inviter));
            let res = BotClient::new(world, &bot_key).act(&reply);
            if res.is_ok() {
                let mut st = super::lock_map_filler(world);
                if let Some(bot) = st.bots.iter_mut().find(|b| b.account == bot_key) {
                    bot.pending_event_chat = Some(MapFillerChatKind::PtAccept);
                }
            }
        }
    }
    if cmds.is_empty() {
        return;
    }
    let done: Vec<(PlannedFillerCmd, Reply)> = cmds
        .into_iter()
        .map(|c| {
            let reply = BotClient::new(world, &c.account).act(&c.cmd);
            (c, reply)
        })
        .collect();
    let mut state = super::lock_map_filler(world);
    state.apply_replies(&done, now);
}

#[cfg(test)]
mod tests {
    use super::*;
    use jx_role::starter_role_data;

    #[test]
    fn desired_fillers_returns_exact_unlimited_n_without_y_subtraction() {
        assert_eq!(desired_fillers(0, 1), 0);
        assert_eq!(desired_fillers(6, 0), 0);
        assert_eq!(desired_fillers(6, 1), 6);
        assert_eq!(desired_fillers(6, 6), 6);
        assert_eq!(desired_fillers(150, 4), 150);
    }

    #[test]
    fn stuck_tracker_triggers_after_15s_or_move_failures_and_respects_exemptions() {
        let mut st = StuckTracker::new((1000, 1000), 10);
        // Exempt (e.g. next to party leader or resting in town) never triggers even after 30s.
        assert!(!st.observe((1000, 1000), false, true, 10 + 30 * SECOND));

        // Before 15s without movement (< 48 px): not stuck yet.
        assert!(!st.observe((1020, 1010), false, false, 10 + 30 * SECOND + 14 * SECOND));
        // At 15s without >= 48 px displacement or combat: triggers relocation!
        assert!(st.observe((1020, 1010), false, false, 10 + 30 * SECOND + 15 * SECOND));

        // Reset after relocation; moving >= 48 px refreshes progress timer.
        st.reset((2000, 2000), 1000);
        assert!(!st.observe((2060, 2000), false, false, 1000 + 14 * SECOND));
        assert!(!st.observe((2060, 2000), false, false, 1000 + 20 * SECOND));

        // 4 consecutive refused `move` commands trigger immediate relocation without waiting 15s.
        for _ in 0..3 {
            st.record_cmd_result("move 2100 2000 run 0", true, 1400);
            assert!(!st.observe((2060, 2000), false, false, 1401));
        }
        st.record_cmd_result("move 2100 2000 run 0", true, 1402);
        assert!(st.observe((2060, 2000), false, false, 1403));
    }

    #[test]
    fn grace_timer_starts_cancels_and_expires() {
        let mut grace = HashMap::new();
        let grace_ticks = 60 * SECOND;
        // Player leaves at tick 100 -> starts countdown to 100 + 1080 = 1180.
        assert!(!update_grace_timer(&mut grace, 70, 0, true, 100, grace_ticks));
        assert_eq!(grace.get(&70), Some(&(100 + grace_ticks)));
        // Before expiry: still active.
        assert!(!update_grace_timer(&mut grace, 70, 0, true, 1179, grace_ticks));
        // Player returns -> cancels timer.
        assert!(!update_grace_timer(&mut grace, 70, 1, true, 500, grace_ticks));
        assert!(!grace.contains_key(&70));
        // Player leaves again at tick 600 -> expires at 1680.
        assert!(!update_grace_timer(&mut grace, 70, 0, true, 600, grace_ticks));
        assert!(update_grace_timer(&mut grace, 70, 0, true, 600 + grace_ticks, grace_ticks));
        assert!(!grace.contains_key(&70));
    }

    #[test]
    fn chat_cooldown_enforces_map_bot_and_event_limits() {
        let cfg = MapFillerConfig::default();
        let mut map_last = HashMap::new();
        let mut bot1_idle = None;
        let mut bot2_idle = None;
        let mut bot1_ev = None;

        // First idle line on map 70 succeeds at tick 100.
        assert!(allow_filler_chat(MapFillerChatKind::Idle, 70, 100, &cfg, &mut map_last, &mut bot1_idle, &mut bot1_ev));
        // Second bot on same map within 60s (1080 ticks) is blocked by per-map cooldown.
        assert!(!allow_filler_chat(MapFillerChatKind::Idle, 70, 100 + 59 * SECOND, &cfg, &mut map_last, &mut bot2_idle, &mut bot1_ev));
        // After 60s, bot 2 can speak, while bot 1 is still blocked by its 120s per-bot cooldown.
        assert!(!allow_filler_chat(MapFillerChatKind::Idle, 70, 100 + 60 * SECOND, &cfg, &mut map_last, &mut bot1_idle, &mut bot1_ev));
        assert!(allow_filler_chat(MapFillerChatKind::Idle, 70, 100 + 60 * SECOND, &cfg, &mut map_last, &mut bot2_idle, &mut bot1_ev));
        // After 120s from bot1's last chat (and >= 60s from bot2's), bot 1 can speak again.
        assert!(allow_filler_chat(MapFillerChatKind::Idle, 70, 100 + 120 * SECOND, &cfg, &mut map_last, &mut bot1_idle, &mut bot1_ev));

        // Event reactions use 30s per-bot cooldown independent of idle map cooldown.
        assert!(allow_filler_chat(MapFillerChatKind::PtAccept, 70, 200, &cfg, &mut map_last, &mut bot1_idle, &mut bot1_ev));
        assert!(!allow_filler_chat(MapFillerChatKind::PkHit, 70, 200 + 29 * SECOND, &cfg, &mut map_last, &mut bot1_idle, &mut bot1_ev));
        assert!(allow_filler_chat(MapFillerChatKind::PkHit, 70, 200 + 30 * SECOND, &cfg, &mut map_last, &mut bot1_idle, &mut bot1_ev));
    }

    #[test]
    #[cfg_attr(no_server_data, ignore = "cần data/server")]
    fn lifecycle_spawns_revives_via_talisman_and_despawns_cleanly() {
        let host = super::super::SimbotHost::from_config_path(
            std::env::temp_dir().join("jx-map-filler-lifecycle-no-config.json"),
        );
        // Load real maps 53 (Ba Lăng Huyện town/revive) and 70 (Vũ Lăng Sơn training map).
        let world = crate::listen::new_real_test_world(host, &[53, 70]);
        let (train_x, train_y) = {
            let npcs = world.npcs.lock().unwrap();
            let mob = npcs
                .iter()
                .find(|n| n.world == 70 && n.kind == 0 && n.level > 0 && n.hp_max > 0)
                .expect("map 70 must have training mobs");
            (mob.spawn_x, mob.spawn_y)
        };

        // Put a real player actively grinding on map 70 (fight_state = 1).
        {
            let data = starter_role_data("real_hero", "RealHero", 0, 0, 70);
            let mut role = Role::from_role_data(
                &data,
                &world.player_tables,
                &world.item_catalog,
                &world.obstacles,
                (70, train_x, train_y),
            );
            role.stats.set_fight_state(1);
            world.accounts.lock().unwrap().insert(
                "real_hero".into(),
                Account {
                    password: String::new(),
                    role: Some(role),
                    active_session: Some(1),
                },
            );
        }

        // Exact N = 4 -> spawns all 4 map-filler bots immediately (no Y - 1 subtraction).
        let (n, count1) = set_target_per_map(&world, 4);
        assert_eq!(n, 4);
        assert_eq!(count1, 4);
        assert_eq!(status(&world), (4, 4));

        // Verify bots are isolated from persistent `SimbotHost.snapshot.bots`.
        assert!(super::super::lock_host(&world).as_ref().unwrap().snapshot.bots.is_empty());

        // Kill one map-filler bot -> verify zero drops & revive + talisman return to map 70.
        let bot_acct = {
            let st = super::super::lock_map_filler(&world);
            st.bots[0].account.clone()
        };
        {
            let mut accounts = world.accounts.lock().unwrap();
            let b = accounts.get_mut(&bot_acct).unwrap().role.as_mut().unwrap();
            b.stats.life = 0;
        }
        let ground_before = world.ground_items.lock().unwrap().len();
        {
            let mut accounts = world.accounts.lock().unwrap();
            crate::pk::settle_death(&world, &mut accounts, &bot_acct, "real_hero", 20);
        }
        assert_eq!(
            world.ground_items.lock().unwrap().len(),
            ground_before,
            "killing map-filler bot must drop zero gear or silver"
        );

        // Advance ticks so dead wait (5s) -> revive -> town rest (4s) -> talisman return completes.
        let mut t = 20u64;
        for _ in 0..320 {
            t += 1;
            tick(&world, t);
            let back = world
                .accounts
                .lock()
                .unwrap()
                .get(&bot_acct)
                .and_then(|a| a.role.as_ref())
                .is_some_and(|r| !r.stats.is_dead() && r.world == 70 && r.stats.fight_state != 0);
            if back && t > 20 + DEAD_WAIT_TICKS + TOWN_REST_TICKS {
                break;
            }
        }
        {
            let accounts = world.accounts.lock().unwrap();
            let b = accounts.get(&bot_acct).unwrap().role.as_ref().unwrap();
            assert!(!b.stats.is_dead(), "bot must revive");
            assert_eq!(b.world, 70, "bot must return to training map via talisman");
            assert_eq!(b.stats.fight_state, 1);
        }

        // Real player returns to town safe zone -> bots stay during 60s grace window, then despawn cleanly.
        {
            let mut accounts = world.accounts.lock().unwrap();
            let hero = accounts.get_mut("real_hero").unwrap().role.as_mut().unwrap();
            hero.world = 53;
            hero.stats.set_fight_state(0);
        }
        let leave_tick = t + RECONCILE_INTERVAL_TICKS;
        tick(&world, leave_tick);
        assert_eq!(
            super::super::lock_map_filler(&world).active_on_map(70),
            4,
            "bots remain during grace window"
        );

        let expire_tick = leave_tick + 60 * SECOND + RECONCILE_INTERVAL_TICKS;
        tick(&world, expire_tick);
        assert_eq!(status(&world).1, 0, "bots despawn cleanly after grace expiry");
        assert!(
            !world.accounts.lock().unwrap().contains_key(&bot_acct),
            "despawned filler account must be removed from world.accounts"
        );

        // Unlimited N > 30 (e.g. 38) fills cleanly across fast-fill sweeps, and N = 0 wipes immediately.
        {
            let mut accounts = world.accounts.lock().unwrap();
            let hero = accounts.get_mut("real_hero").unwrap().role.as_mut().unwrap();
            hero.world = 70;
            hero.stats.set_fight_state(1);
        }
        let mut fill_tick = expire_tick + 1;
        world.frames.store(fill_tick, std::sync::atomic::Ordering::Relaxed);
        let (n38, first_batch) = set_target_per_map(&world, 38);
        assert_eq!(n38, 38);
        assert_eq!(first_batch, MAX_SPAWN_PER_SWEEP);
        for _ in 0..18 {
            fill_tick += 1;
            world.frames.store(fill_tick, std::sync::atomic::Ordering::Relaxed);
            tick(&world, fill_tick);
        }
        assert_eq!(status(&world), (38, 38), "unlimited N > 30 must fill all 38 bots");
        let (n0, after_zero) = set_target_per_map(&world, 0);
        assert_eq!((n0, after_zero), (0, 0));
    }

    #[test]
    #[cfg_attr(no_server_data, ignore = "cần data/server")]
    fn late_maps_spawn_55_walkable_bots_and_relocate_wedged_bot() {
        use std::sync::Arc;
        use crate::late_maps::{ByMap, LateMaps};
        use crate::listen::world_data::GateSeeds;

        let host = super::super::SimbotHost::from_config_path(
            std::env::temp_dir().join("jx-map-filler-latemaps-no-config.json"),
        );
        let mut world = crate::listen::new_real_test_world(host, &[53, 70]);

        // Replace eager `obstacles.ready` with pure `LateMaps` (simulating `solo` mode!).
        let late_root = jx_data::DataRoot::open(
            std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../data/server"),
        )
        .expect("data/server");
        let slots = crate::world::load_worlds(&late_root);
        let late = Arc::new(LateMaps::new(
            late_root,
            slots,
            GateSeeds::default(),
            world.map_rules.clone(),
        ));
        world.obstacles = ByMap::new(HashMap::new(), Some(&late), LateMaps::obstacles);
        world.late_maps = Some(Arc::clone(&late));
        world.playable_cache.lock().unwrap().clear();
        assert!(world.obstacles.ready.is_empty(), "must test pure LateMaps path");

        // Find one genuinely walkable spot for the real player and one blocked spot on map 70.
        let (open_x, open_y, blocked_x, blocked_y) = {
            let npcs = world.npcs.lock().unwrap();
            let (mx, my) = npcs
                .iter()
                .find(|n| n.world == 70 && n.kind == 0 && n.level > 0 && n.hp_max > 0)
                .map(|n| (n.spawn_x, n.spawn_y))
                .expect("map 70 mob");
            drop(npcs);
            let _ = world.playable_mask(70);
            let mut found_open = (mx, my);
            for r in 0..20 {
                let (cx, cy) = (mx + r * 32, my);
                if is_roomy_open(&world, 70, cx, cy) {
                    found_open = (cx, cy);
                    break;
                }
            }
            let mut found_blocked = None;
            'scan: for dx in -80..=80 {
                for dy in -80..=80 {
                    let (bx, by) = (found_open.0 + dx * 32, found_open.1 + dy * 32);
                    if !is_open(&world, 70, bx, by) {
                        found_blocked = Some((bx, by));
                        break 'scan;
                    }
                }
            }
            let (bx, by) = found_blocked.expect("map 70 must contain blocked obstacle cells");
            (found_open.0, found_open.1, bx, by)
        };

        // Add a real player on map 70.
        {
            let data = starter_role_data("late_hero", "LateHero", 0, 0, 70);
            let mut role = Role::from_role_data(
                &data,
                &world.player_tables,
                &world.item_catalog,
                &world.obstacles,
                (70, open_x, open_y),
            );
            role.stats.set_fight_state(1);
            world.accounts.lock().unwrap().insert(
                "late_hero".into(),
                Account {
                    password: String::new(),
                    role: Some(role),
                    active_session: Some(1),
                },
            );
        }

        // Fill N = 55 bots on pure LateMaps -> every bot must land on `is_roomy_open`.
        let mut t = 1u64;
        world.frames.store(t, std::sync::atomic::Ordering::Relaxed);
        let _ = set_target_per_map(&world, 55);
        for _ in 0..30 {
            t += 1;
            world.frames.store(t, std::sync::atomic::Ordering::Relaxed);
            tick(&world, t);
            if status(&world).1 == 55 {
                break;
            }
        }
        assert_eq!(status(&world), (55, 55));
        let bot_accts: Vec<String> = super::super::lock_map_filler(&world)
            .bots
            .iter()
            .map(|b| b.account.clone())
            .collect();
        {
            let accounts = world.accounts.lock().unwrap();
            for acct in &bot_accts {
                let r = accounts[acct].role.as_ref().unwrap();
                assert!(
                    is_roomy_open(&world, 70, r.x, r.y),
                    "bot {acct} spawned on non-roomy/blocked LateMaps tile ({}, {})",
                    r.x,
                    r.y
                );
            }
        }

        // Wedge one bot at a blocked coordinate far from all monsters so it can neither move nor fight.
        let wedged_acct = bot_accts[0].clone();
        let far_blocked = (blocked_x, blocked_y);
        {
            let mut st = super::super::lock_map_filler(&world);
            st.bots[0].stuck.reset(far_blocked, t);
        }
        {
            let mut accounts = world.accounts.lock().unwrap();
            let r = accounts.get_mut(&wedged_acct).unwrap().role.as_mut().unwrap();
            r.x = far_blocked.0;
            r.y = far_blocked.1;
        }
        // Advance up to 16 seconds -> watchdog must relocate the wedged bot onto an open walkable tile!
        for _ in 0..(16 * SECOND) {
            t += 1;
            world.frames.store(t, std::sync::atomic::Ordering::Relaxed);
            tick(&world, t);
            let escaped = world
                .accounts
                .lock()
                .unwrap()
                .get(&wedged_acct)
                .and_then(|a| a.role.as_ref())
                .is_some_and(|r| (r.x, r.y) != far_blocked && is_roomy_open(&world, 70, r.x, r.y));
            if escaped {
                break;
            }
        }
        let (rx, ry) = {
            let accounts = world.accounts.lock().unwrap();
            let r = accounts[&wedged_acct].role.as_ref().unwrap();
            (r.x, r.y)
        };
        assert_ne!((rx, ry), far_blocked, "wedged bot must relocate within 15s");
        assert!(
            is_roomy_open(&world, 70, rx, ry),
            "relocated bot must land on roomy open tile, got ({rx}, {ry})"
        );
    }
}
