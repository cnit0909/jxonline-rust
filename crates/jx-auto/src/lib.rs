//! Framework-independent Auto-Play configuration, runtime state, and decision logic.
//!
//! Zero Bevy dependency so both the Bevy client and headless bots (`#635`) share the exact
//! same configuration schema (`serde`) and per-tick decision rules. Every emitted [`AutoAction`]
//! maps onto an existing player command — Auto grants no extra privileges.

use std::collections::HashMap;

use serde::{Deserialize, Serialize};

pub mod datau;
pub mod storage;

pub const MSG_EMERGENCY_PORTAL: &str =
    "Auto: Sinh lực nguy kịch & hết thuốc — tự dùng Thổ Địa Phù hồi thành!";
pub const MSG_PORTAL_LIFE_LESS: &str =
    "Auto: Sinh lực dưới ngưỡng cài đặt — tự dùng Thổ Địa Phù hồi thành!";
pub const MSG_PORTAL_MANA_LESS: &str =
    "Auto: Nội lực dưới ngưỡng cài đặt — tự dùng Thổ Địa Phù hồi thành!";
pub const MSG_PORTAL_NO_BLOOD: &str =
    "Auto: Hết bình sinh lực — tự dùng Thổ Địa Phù hồi thành!";
pub const MSG_PORTAL_NO_MANA: &str =
    "Auto: Hết bình nội lực — tự dùng Thổ Địa Phù hồi thành!";
pub const MSG_PORTAL_HIGH_MONEY: &str =
    "Auto: Ngân lượng vượt ngưỡng — tự dùng Thổ Địa Phù hồi thành!";
pub const MSG_PORTAL_DAMAGED_EQUIP: &str =
    "Auto: Trang bị sắp hỏng — tự dùng Thổ Địa Phù hồi thành!";
pub const MSG_PORTAL_BAG_FULL: &str =
    "Auto: Hành trang sắp đầy — tự dùng Thổ Địa Phù hồi thành!";
pub const MSG_RETURN_FROM_PORTAL: &str =
    "Auto: Quay lại bãi luyện công qua Thổ Địa Phù!";
pub const MSG_SAFE_ZONE: &str =
    "Auto: Bạn đang trong khu an toàn — hãy ra ngoài thành hoặc đi Xa Phu tới bản đồ luyện công.";

pub const POTION_COOLDOWN_SECS: f32 = 0.85;
pub const ANTI_POISON_COOLDOWN_SECS: f32 = 1.0;
pub const BUFF_COOLDOWN_SECS: f32 = 24.0;
pub const PICKUP_COOLDOWN_SECS: f32 = 0.6;
pub const STUCK_TIMEOUT_SECS: f32 = 4.0;
pub const BLACKLIST_TTL_SECS: f32 = 12.0;
pub const ANCHOR_RETURN_DIST: f32 = 180.0;
pub const PICKUP_MAX_PLAYER_DIST: f32 = 520.0;
pub const PICKUP_MIN_ANCHOR_RADIUS: f32 = 550.0;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum PickupFilter {
    #[default]
    All,
    GoldAndMoney,
    Off,
}

impl PickupFilter {
    pub fn next(self) -> Self {
        match self {
            Self::All => Self::GoldAndMoney,
            Self::GoldAndMoney => Self::Off,
            Self::Off => Self::All,
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::All => "Tất cả",
            Self::GoldAndMoney => "Hoàng Kim & Tiền",
            Self::Off => "Tắt",
        }
    }
}

/// Serializable Auto-Play settings shared between client and simbot (`#635`).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct AutoConfig {
    pub radius: f32,
    // --- Combat (Tab 3: Chiến đấu, VLOFFLINE `UiAutoPlay.ini`) ---
    /// `KillNpcCK`: automatically acquire and attack monsters.
    pub kill_npc: bool,
    /// `FightNearCK`: prioritize monsters within `fight_near_dist` of player.
    pub fight_near: bool,
    /// `FightNearEdit`: close-range priority radius (px).
    pub fight_near_dist: f32,
    /// `DistanceEdit`: desired keep-distance (kiting) from target (0 = disabled).
    pub keep_distance: f32,
    /// `FollowTargetCK`: chase targets beyond immediate proximity.
    pub follow_target: bool,
    /// `QuanhDiemCK` / `AnchorRadius`: center target search on `anchor` instead of player position.
    pub anchor_radius_enabled: bool,
    /// `OverTargetCK`: skip monsters already being attacked by another player.
    pub over_target: bool,
    /// `VTCombat`: up to 5 combat skill IDs tried in rotation order (`0` = unused).
    pub combat_skills: [u16; 5],
    /// Opening skill cast once per fresh target (`0` = unused).
    pub opener_skill: u16,
    /// Preferred skill when attacking a boss (`0` = unused).
    pub boss_skill: u16,
    // --- Recovery (Tab 1: Phục hồi, VLOFFLINE `UiAutoPlay.ini`) ---
    /// `LifeChecker`: enable HP potion drinking.
    pub life_enabled: bool,
    /// `LifeEdit1`: flat HP threshold (0 = disabled).
    pub life_val: i32,
    /// `LifeEdit2`: HP percent threshold.
    pub hp_pct: i32,
    /// `LifeEdit3`: cooldown between HP potions (ms).
    pub life_cd_ms: u32,
    /// `ManaChecker`: enable MP potion drinking.
    pub mana_enabled: bool,
    /// `ManaEdit1`: flat MP threshold (0 = disabled).
    pub mana_val: i32,
    /// `ManaEdit2`: MP percent threshold.
    pub mp_pct: i32,
    /// `ManaEdit3`: cooldown between MP potions (ms).
    pub mana_cd_ms: u32,
    /// `ComboLife`: drink up to 3 quickbar potion slots in order until HP reaches `combo_life_stop_pct`.
    pub combo_life_enabled: bool,
    /// `ComboLife.StopPercent`.
    pub combo_life_stop_pct: i32,
    /// `ComboLife.GapMs`.
    pub combo_life_gap_ms: u32,
    /// Quickbar slots (1-based) used sequentially by ComboLife.
    pub combo_life_slots: [u8; 3],
    /// `OtherAntiPoisonCK` / `UsePoisonCK`: automatically use antidote when poisoned.
    pub anti_poison: bool,
    // --- Town Portal conditions (`TP*`) ---
    /// Emergency Town Portal when HP <= 18% and both HP & dual potions are empty.
    pub auto_portal: bool,
    /// `TPLifeLessCK` / `TPLifeEdit`.
    pub tp_life_less: bool,
    pub tp_life_val: i32,
    /// `TPManaLessCK` / `TPManaEdit`.
    pub tp_mana_less: bool,
    pub tp_mana_val: i32,
    /// `TPNotMedicineBloodCK`.
    pub tp_no_blood: bool,
    /// `TPNotMedicineManaCK`.
    pub tp_no_mana: bool,
    /// `TPHightMoneyCK` / `TPHightMoneyEdit` (in vạn = 10,000 lượng).
    pub tp_high_money: bool,
    pub tp_high_money_van: i32,
    /// `TPDamageEquipCK` / `TPDamageEquipEdit`.
    pub tp_damage_equip: bool,
    pub tp_damage_dur: i32,
    /// `TPNotEquipmentChecker`: portal when bag free cells <= `tp_bag_free_min`.
    pub tp_bag_full: bool,
    pub tp_bag_free_min: i32,
    /// `OtherReturnFromPortalCK` / `OtherReturnFromPortalEdit`.
    pub return_from_portal: bool,
    pub return_from_portal_secs: u32,
    // --- Other tabs ---
    pub auto_buff: bool,
    pub pickup: PickupFilter,
    pub return_to_anchor: bool,
}

impl AutoConfig {
    /// Safe default configuration used on first launch and Reset Auto (#675):
    /// all silver-spending, item-selling, or risky auto-exit toggles are OFF.
    pub fn safe_default() -> Self {
        Self::default()
    }
}

impl Default for AutoConfig {
    fn default() -> Self {
        Self {
            radius: 750.0,
            kill_npc: true,
            fight_near: false,
            fight_near_dist: 220.0,
            keep_distance: 0.0,
            follow_target: true,
            anchor_radius_enabled: true,
            over_target: false,
            combat_skills: [0; 5],
            opener_skill: 0,
            boss_skill: 0,
            life_enabled: true,
            life_val: 0,
            hp_pct: 65,
            life_cd_ms: 850,
            mana_enabled: true,
            mana_val: 0,
            mp_pct: 40,
            mana_cd_ms: 850,
            combo_life_enabled: false,
            combo_life_stop_pct: 85,
            combo_life_gap_ms: 300,
            combo_life_slots: [1, 3, 2],
            anti_poison: false,
            auto_portal: false,
            tp_life_less: false,
            tp_life_val: 0,
            tp_mana_less: false,
            tp_mana_val: 0,
            tp_no_blood: false,
            tp_no_mana: false,
            tp_high_money: false,
            tp_high_money_van: 100,
            tp_damage_equip: false,
            tp_damage_dur: 5,
            tp_bag_full: false,
            tp_bag_free_min: 0,
            return_from_portal: false,
            return_from_portal_secs: 5,
            auto_buff: true,
            pickup: PickupFilter::All,
            return_to_anchor: true,
        }
    }
}

/// Reason a Town Portal was triggered by Auto.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PortalTrigger {
    EmergencyLowHp,
    LifeLess,
    ManaLess,
    NoBloodPotion,
    NoManaPotion,
    HighMoney,
    DamagedEquip,
    BagFull,
}

impl PortalTrigger {
    pub fn message(self) -> &'static str {
        match self {
            Self::EmergencyLowHp => MSG_EMERGENCY_PORTAL,
            Self::LifeLess => MSG_PORTAL_LIFE_LESS,
            Self::ManaLess => MSG_PORTAL_MANA_LESS,
            Self::NoBloodPotion => MSG_PORTAL_NO_BLOOD,
            Self::NoManaPotion => MSG_PORTAL_NO_MANA,
            Self::HighMoney => MSG_PORTAL_HIGH_MONEY,
            Self::DamagedEquip => MSG_PORTAL_DAMAGED_EQUIP,
            Self::BagFull => MSG_PORTAL_BAG_FULL,
        }
    }
}

/// Evaluate all enabled Town Portal (`TP*`) conditions in priority order.
pub fn check_town_portal(cfg: &AutoConfig, p: &AutoPlayer) -> Option<PortalTrigger> {
    if p.hp <= 0 || p.fight_state == 0 {
        return None;
    }
    let hp_pct = (p.hp * 100) / p.hp_max.max(1);
    if cfg.auto_portal && hp_pct <= 18 && p.potions[0] == 0 && p.potions[2] == 0 {
        return Some(PortalTrigger::EmergencyLowHp);
    }
    if cfg.tp_life_less && cfg.tp_life_val > 0 && p.hp < cfg.tp_life_val {
        return Some(PortalTrigger::LifeLess);
    }
    if cfg.tp_mana_less && cfg.tp_mana_val > 0 && p.mp < cfg.tp_mana_val {
        return Some(PortalTrigger::ManaLess);
    }
    if cfg.tp_no_blood && p.potions[0] <= 0 && p.potions[2] <= 0 {
        return Some(PortalTrigger::NoBloodPotion);
    }
    if cfg.tp_no_mana && p.potions[1] <= 0 && p.potions[2] <= 0 {
        return Some(PortalTrigger::NoManaPotion);
    }
    if cfg.tp_high_money && cfg.tp_high_money_van > 0 {
        let threshold = (cfg.tp_high_money_van as i64).saturating_mul(10_000);
        if (p.money as i64) > threshold {
            return Some(PortalTrigger::HighMoney);
        }
    }
    if cfg.tp_damage_equip {
        if let Some(dur) = p.min_equip_durability {
            if dur < cfg.tp_damage_dur {
                return Some(PortalTrigger::DamagedEquip);
            }
        }
    }
    if cfg.tp_bag_full && p.bag_free_cells <= cfg.tp_bag_free_min {
        return Some(PortalTrigger::BagFull);
    }
    None
}

/// Ephemeral runtime state of Auto-Play (not persisted).
#[derive(Clone, Debug, Default)]
pub struct AutoState {
    pub enabled: bool,
    pub anchor: Option<[f32; 2]>,
    /// Legacy combined cooldown (kept in sync with `hp_potion_cd.max(mp_potion_cd)`).
    pub potion_cd: f32,
    pub hp_potion_cd: f32,
    pub mp_potion_cd: f32,
    pub anti_poison_cd: f32,
    pub combo_active: bool,
    pub combo_step: u8,
    pub combo_gap_cd: f32,
    pub waiting_portal_return: bool,
    pub portal_return_timer: f32,
    pub saved_anchor: Option<[f32; 2]>,
    pub buff_cd: f32,
    pub pickup_cd: f32,
    pub stuck_target: Option<u32>,
    pub stuck_hp: i32,
    pub stuck_t: f32,
    pub blacklist: HashMap<u32, f32>,
    pub warned_safe_zone: bool,
    pub combat_step: u8,
    pub opener_used_for: Option<u32>,
}

impl AutoState {
    /// Reset transient tracking when toggling Auto or changing maps.
    pub fn reset_tracking(&mut self) {
        self.warned_safe_zone = false;
        self.stuck_target = None;
        self.stuck_t = 0.0;
        self.blacklist.clear();
        self.combat_step = 0;
        self.opener_used_for = None;
        self.combo_active = false;
        self.combo_step = 0;
        self.combo_gap_cd = 0.0;
    }

    /// Toggle Auto on/off, anchoring at `pos` when enabling.
    pub fn toggle(&mut self, pos: [f32; 2]) -> bool {
        self.enabled = !self.enabled;
        self.reset_tracking();
        self.waiting_portal_return = false;
        self.portal_return_timer = 0.0;
        self.saved_anchor = None;
        if self.enabled {
            self.anchor = Some(pos);
        }
        self.enabled
    }

    /// Set a new anchor (e.g. after map warp) and clear stale stuck/blacklist entries.
    pub fn set_anchor(&mut self, pos: [f32; 2]) {
        self.anchor = Some(pos);
        self.blacklist.clear();
        self.stuck_target = None;
        self.stuck_t = 0.0;
    }
}

/// Pre-filtered skill candidate eligible for periodic auto-buffing.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct BuffCandidate {
    pub id: u16,
    pub is_aura: bool,
    pub is_physical: bool,
}

/// Combat skill candidate evaluated in priority order (right-click, quickbar, left-click).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CombatCandidate {
    pub id: u16,
    pub usable: bool,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct AutoPlayer {
    pub pos: [f32; 2],
    pub hp: i32,
    pub hp_max: i32,
    pub mp: i32,
    pub mp_max: i32,
    pub fight_state: u8,
    /// `[hp, mp, dual]` quick potion counts.
    pub potions: [i32; 3],
    pub is_poisoned: bool,
    /// 1-based quickbar slot containing an available antidote potion, if any.
    pub anti_poison_slot: Option<u8>,
    /// Current money in lượng.
    pub money: i32,
    /// Lowest current durability across equipped repairable items.
    pub min_equip_durability: Option<i32>,
    /// Number of free cells in the player's main bag.
    pub bag_free_cells: i32,
    pub is_jumping: bool,
    pub attack_cd: f32,
    pub attack_target: Option<u32>,
    pub pickup_target: Option<u32>,
    pub has_move_target: bool,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct AutoNpc {
    pub id: u32,
    pub pos: [f32; 2],
    pub hp: i32,
    pub hp_max: i32,
    pub alive: bool,
    pub is_monster: bool,
    pub is_boss: bool,
    pub is_contested: bool,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct AutoDrop {
    pub id: u32,
    pub pos: [f32; 2],
    pub is_money: bool,
    pub quality: u8,
}

pub struct AutoInput<'a> {
    pub dt: f32,
    pub config: &'a AutoConfig,
    pub player: &'a AutoPlayer,
    pub buff_skills: &'a [BuffCandidate],
    pub combat_candidates: &'a [CombatCandidate],
    pub basic_skill: u16,
    pub npcs: &'a [AutoNpc],
    pub drops: &'a [AutoDrop],
}

/// One decision step emitted by [`tick`]. Callers translate these into existing player commands.
#[derive(Clone, Debug, PartialEq)]
pub enum AutoAction {
    UsePortal,
    ReturnFromPortal,
    /// `1`-`9` quickbar potion slot (`1` = HP, `2` = MP, `3` = dual by default).
    UsePotion(u8),
    CastBuff {
        skill_id: u16,
        is_aura: bool,
        is_physical: bool,
    },
    PickDrop(u32),
    ClearTarget,
    Attack {
        target_id: u32,
        skill_id: u16,
    },
    MoveAway([f32; 2]),
    MoveToAnchor([f32; 2]),
    SystemMessage(&'static str),
}

fn dist(a: [f32; 2], b: [f32; 2]) -> f32 {
    let dx = a[0] - b[0];
    let dy = a[1] - b[1];
    (dx * dx + dy * dy).sqrt()
}

/// Pick the first usable combat skill in priority order, falling back to `basic_skill`.
pub fn pick_combat_skill(candidates: &[CombatCandidate], basic_skill: u16) -> u16 {
    for c in candidates {
        if c.usable {
            return c.id;
        }
    }
    basic_skill
}

/// Select the combat skill for `target` respecting boss skill, opener skill,
/// 5-slot rotation (`VTCombat`), weapon/horse usability, and basic-skill fallback.
pub fn pick_combat_skill_for_target(
    state: &mut AutoState,
    cfg: &AutoConfig,
    target: &AutoNpc,
    candidates: &[CombatCandidate],
    basic_skill: u16,
) -> u16 {
    let is_usable = |sid: u16| -> bool {
        if sid == 0 {
            return false;
        }
        candidates
            .iter()
            .find(|c| c.id == sid)
            .map(|c| c.usable)
            .unwrap_or(false)
    };

    if target.is_boss && is_usable(cfg.boss_skill) {
        return cfg.boss_skill;
    }
    if cfg.opener_skill != 0
        && state.opener_used_for != Some(target.id)
        && is_usable(cfg.opener_skill)
    {
        state.opener_used_for = Some(target.id);
        return cfg.opener_skill;
    }
    for offset in 0..5 {
        let idx = (state.combat_step as usize + offset) % 5;
        let sid = cfg.combat_skills[idx];
        if is_usable(sid) {
            state.combat_step = ((idx + 1) % 5) as u8;
            return sid;
        }
    }
    pick_combat_skill(candidates, basic_skill)
}

fn step_away_from(player_pos: [f32; 2], mob_pos: [f32; 2], step: f32) -> [f32; 2] {
    let dx = player_pos[0] - mob_pos[0];
    let dy = player_pos[1] - mob_pos[1];
    let len = (dx * dx + dy * dy).sqrt();
    if len < 1.0 {
        [player_pos[0] - step, player_pos[1]]
    } else {
        [player_pos[0] + dx / len * step, player_pos[1] + dy / len * step]
    }
}

/// Advance Auto-Play timers and return the ordered list of actions to execute this tick.
///
/// Mirrors the exact decision sequence previously inside `bins/client/src/p0_ui.rs::tick_auto_play`.
pub fn tick(state: &mut AutoState, input: &AutoInput<'_>) -> Vec<AutoAction> {
    if !state.enabled {
        return Vec::new();
    }
    let dt = input.dt.min(0.1).max(0.0);
    state.hp_potion_cd = (state.hp_potion_cd - dt).max(0.0);
    state.mp_potion_cd = (state.mp_potion_cd - dt).max(0.0);
    state.potion_cd = state.hp_potion_cd.max(state.mp_potion_cd);
    state.anti_poison_cd = (state.anti_poison_cd - dt).max(0.0);
    state.combo_gap_cd = (state.combo_gap_cd - dt).max(0.0);
    state.buff_cd = (state.buff_cd - dt).max(0.0);
    state.pickup_cd = (state.pickup_cd - dt).max(0.0);
    state.blacklist.retain(|_, ttl| {
        *ttl -= dt;
        *ttl > 0.0
    });

    let cfg = input.config;
    let p = input.player;
    let mut actions = Vec::new();

    // 0. Waiting in town to return via Town Portal (`ReturnFromPortal`)
    if state.waiting_portal_return {
        state.portal_return_timer -= dt;
        if state.portal_return_timer <= 0.0 {
            state.waiting_portal_return = false;
            state.portal_return_timer = 0.0;
            if let Some(saved) = state.saved_anchor.take() {
                state.anchor = Some(saved);
            }
            state.warned_safe_zone = false;
            actions.push(AutoAction::ReturnFromPortal);
            actions.push(AutoAction::SystemMessage(MSG_RETURN_FROM_PORTAL));
        }
        return actions;
    }

    // 1. Town Portal conditions (`TP*`) + Emergency TownPortal
    let hp_pct = (p.hp * 100) / p.hp_max.max(1);
    let mp_pct = (p.mp * 100) / p.mp_max.max(1);
    if let Some(trigger) = check_town_portal(cfg, p) {
        if cfg.return_from_portal {
            state.waiting_portal_return = true;
            state.portal_return_timer = cfg.return_from_portal_secs as f32;
            state.saved_anchor = state.anchor;
        } else {
            state.enabled = false;
        }
        actions.push(AutoAction::UsePortal);
        actions.push(AutoAction::SystemMessage(trigger.message()));
        return actions;
    }

    // 1b. Anti-poison (`UsePoisonCK` / `OtherAntiPoisonCK`)
    if cfg.anti_poison && p.is_poisoned && state.anti_poison_cd <= 0.0 {
        if let Some(slot) = p.anti_poison_slot {
            actions.push(AutoAction::UsePotion(slot));
            state.anti_poison_cd = ANTI_POISON_COOLDOWN_SECS;
        }
    }

    // 1c. ComboLife 3-slot sequential potion drinker or independent Life/Mana timers
    let hp_low = (cfg.life_val > 0 && p.hp <= cfg.life_val) || hp_pct <= cfg.hp_pct;
    let mp_low = (cfg.mana_val > 0 && p.mp <= cfg.mana_val) || mp_pct <= cfg.mp_pct;
    if cfg.combo_life_enabled && cfg.life_enabled {
        if hp_pct >= cfg.combo_life_stop_pct {
            state.combo_active = false;
            state.combo_step = 0;
        } else if hp_low {
            state.combo_active = true;
        }
        if state.combo_active && state.combo_gap_cd <= 0.0 {
            let mut drank = false;
            for offset in 0..3 {
                let idx = (state.combo_step as usize + offset) % 3;
                let slot = cfg.combo_life_slots[idx];
                if (1..=3).contains(&slot) && p.potions[(slot - 1) as usize] > 0 {
                    actions.push(AutoAction::UsePotion(slot));
                    state.combo_step = ((idx + 1) % 3) as u8;
                    state.combo_gap_cd = cfg.combo_life_gap_ms.max(50) as f32 / 1000.0;
                    state.hp_potion_cd = state.combo_gap_cd;
                    state.potion_cd = state.hp_potion_cd.max(state.mp_potion_cd);
                    drank = true;
                    break;
                }
            }
            if !drank {
                state.combo_active = false;
            }
        }
    } else if cfg.life_enabled && state.hp_potion_cd <= 0.0 && hp_low {
        if hp_pct <= 35 && p.potions[2] > 0 {
            actions.push(AutoAction::UsePotion(3));
            state.hp_potion_cd = cfg.life_cd_ms.max(100) as f32 / 1000.0;
            state.potion_cd = state.hp_potion_cd.max(state.mp_potion_cd);
        } else if p.potions[0] > 0 {
            actions.push(AutoAction::UsePotion(1));
            state.hp_potion_cd = cfg.life_cd_ms.max(100) as f32 / 1000.0;
            state.potion_cd = state.hp_potion_cd.max(state.mp_potion_cd);
        }
    }

    if cfg.mana_enabled && state.mp_potion_cd <= 0.0 && mp_low && p.potions[1] > 0 {
        actions.push(AutoAction::UsePotion(2));
        state.mp_potion_cd = cfg.mana_cd_ms.max(100) as f32 / 1000.0;
        state.potion_cd = state.hp_potion_cd.max(state.mp_potion_cd);
    }

    // 2. Periodic Auto-Buff (caller filters by HorseLimit & EqtLimit)
    if cfg.auto_buff && state.buff_cd <= 0.0 && !p.is_jumping && p.attack_cd <= 0.0 {
        if let Some(buff) = input.buff_skills.first() {
            actions.push(AutoAction::CastBuff {
                skill_id: buff.id,
                is_aura: buff.is_aura,
                is_physical: buff.is_physical,
            });
            state.buff_cd = BUFF_COOLDOWN_SECS;
        }
    }

    // 3. Auto-Pickup nearby drops (All / GoldAndMoney)
    if cfg.pickup != PickupFilter::Off && p.pickup_target.is_none() && state.pickup_cd <= 0.0 {
        let anchor = state.anchor.unwrap_or(p.pos);
        let max_anchor_dist = cfg.radius.max(PICKUP_MIN_ANCHOR_RADIUS);
        let best_drop = input
            .drops
            .iter()
            .filter_map(|drop| {
                if dist(drop.pos, anchor) > max_anchor_dist {
                    return None;
                }
                let ok = match cfg.pickup {
                    PickupFilter::All => true,
                    PickupFilter::GoldAndMoney => drop.is_money || drop.quality >= 1,
                    PickupFilter::Off => false,
                };
                ok.then_some((drop.id, dist(drop.pos, p.pos)))
            })
            .min_by(|a, b| a.1.total_cmp(&b.1));
        if let Some((did, d_player)) = best_drop {
            if d_player <= PICKUP_MAX_PLAYER_DIST {
                actions.push(AutoAction::PickDrop(did));
                state.pickup_cd = PICKUP_COOLDOWN_SECS;
                return actions;
            }
        }
    }
    if p.pickup_target.is_some() {
        return actions;
    }

    // 4. Safe-zone check
    if p.fight_state == 0 {
        if !state.warned_safe_zone {
            state.warned_safe_zone = true;
            actions.push(AutoAction::SystemMessage(MSG_SAFE_ZONE));
        }
        return actions;
    }
    state.warned_safe_zone = false;

    // 5. Anti-stuck monitor (QuaiKet: step away & blacklist for 12s if HP unchanged for 4.0s and > 10% HP)
    let mut cur_target = p.attack_target;
    if let Some(cur_id) = cur_target {
        if let Some(npc) = input
            .npcs
            .iter()
            .find(|n| n.id == cur_id && n.is_monster && n.alive)
        {
            if state.stuck_target == Some(cur_id) && npc.hp == state.stuck_hp {
                state.stuck_t += dt;
                let mob_hp_pct = (npc.hp * 100) / npc.hp_max.max(1);
                if state.stuck_t >= STUCK_TIMEOUT_SECS && mob_hp_pct > 10 {
                    state.blacklist.insert(cur_id, BLACKLIST_TTL_SECS);
                    actions.push(AutoAction::ClearTarget);
                    actions.push(AutoAction::MoveAway(step_away_from(p.pos, npc.pos, 120.0)));
                    cur_target = None;
                    state.stuck_target = None;
                    state.stuck_t = 0.0;
                    state.opener_used_for = None;
                }
            } else {
                state.stuck_target = Some(cur_id);
                state.stuck_hp = npc.hp;
                state.stuck_t = 0.0;
            }
            // Optional keep-distance spacing (kiting) for ranged sects
            if cur_target.is_some()
                && cfg.keep_distance > 0.0
                && !p.has_move_target
                && dist(p.pos, npc.pos) < cfg.keep_distance
            {
                let target_dist = (cfg.keep_distance - dist(p.pos, npc.pos)).max(60.0);
                actions.push(AutoAction::MoveAway(step_away_from(p.pos, npc.pos, target_dist)));
            }
        } else {
            actions.push(AutoAction::ClearTarget);
            cur_target = None;
            state.stuck_target = None;
            state.stuck_t = 0.0;
            state.opener_used_for = None;
        }
    }

    // 6 & 7. Acquire best alive monster within search radius, or return to anchor
    let anchor = *state.anchor.get_or_insert(p.pos);
    let search_center = if cfg.anchor_radius_enabled { anchor } else { p.pos };
    if cur_target.is_none() {
        let next_mob = if cfg.kill_npc {
            input
                .npcs
                .iter()
                .filter(|n| {
                    n.is_monster
                        && n.alive
                        && !state.blacklist.contains_key(&n.id)
                        && !(cfg.over_target && n.is_contested)
                        && dist(n.pos, search_center) <= cfg.radius
                        && (cfg.follow_target || dist(n.pos, p.pos) <= cfg.radius)
                })
                .min_by(|a, b| {
                    let a_low = (a.hp * 100) / a.hp_max.max(1) <= 20;
                    let b_low = (b.hp * 100) / b.hp_max.max(1) <= 20;
                    let a_near = cfg.fight_near && dist(a.pos, p.pos) <= cfg.fight_near_dist;
                    let b_near = cfg.fight_near && dist(b.pos, p.pos) <= cfg.fight_near_dist;
                    b_low
                        .cmp(&a_low)
                        .then_with(|| b_near.cmp(&a_near))
                        .then_with(|| dist(a.pos, p.pos).total_cmp(&dist(b.pos, p.pos)))
                })
        } else {
            None
        };

        if let Some(mob) = next_mob {
            let skill_id = pick_combat_skill_for_target(
                state,
                cfg,
                mob,
                input.combat_candidates,
                input.basic_skill,
            );
            actions.push(AutoAction::Attack {
                target_id: mob.id,
                skill_id,
            });
        } else if cfg.return_to_anchor && dist(p.pos, anchor) > ANCHOR_RETURN_DIST && !p.has_move_target {
            actions.push(AutoAction::MoveToAnchor(anchor));
        }
    }

    actions
}

#[cfg(test)]
mod tests {
    use super::*;

    fn player() -> AutoPlayer {
        AutoPlayer {
            pos: [0.0, 0.0],
            hp: 100,
            hp_max: 100,
            mp: 100,
            mp_max: 100,
            fight_state: 1,
            potions: [5, 5, 5],
            is_poisoned: false,
            anti_poison_slot: None,
            money: 0,
            min_equip_durability: None,
            bag_free_cells: 60,
            is_jumping: false,
            attack_cd: 0.0,
            attack_target: None,
            pickup_target: None,
            has_move_target: false,
        }
    }

    fn state_on() -> AutoState {
        let mut s = AutoState::default();
        s.toggle([0.0, 0.0]);
        s
    }

    fn input<'a>(
        cfg: &'a AutoConfig,
        p: &'a AutoPlayer,
        npcs: &'a [AutoNpc],
        drops: &'a [AutoDrop],
        buffs: &'a [BuffCandidate],
    ) -> AutoInput<'a> {
        AutoInput {
            dt: 0.05,
            config: cfg,
            player: p,
            buff_skills: buffs,
            combat_candidates: &[],
            basic_skill: 53,
            npcs,
            drops,
        }
    }

    #[test]
    fn config_serde_round_trips_and_defaults_missing_fields() {
        let cfg = AutoConfig {
            radius: 900.0,
            kill_npc: true,
            fight_near: true,
            fight_near_dist: 260.0,
            keep_distance: 180.0,
            follow_target: false,
            anchor_radius_enabled: false,
            over_target: true,
            combat_skills: [101, 102, 103, 0, 0],
            opener_skill: 201,
            boss_skill: 301,
            hp_pct: 55,
            mp_pct: 30,
            life_val: 1200,
            life_cd_ms: 600,
            mana_val: 400,
            mana_cd_ms: 1200,
            combo_life_enabled: true,
            combo_life_stop_pct: 90,
            combo_life_gap_ms: 250,
            anti_poison: true,
            tp_life_less: true,
            tp_life_val: 300,
            tp_high_money: true,
            tp_high_money_van: 50,
            tp_damage_equip: true,
            tp_damage_dur: 3,
            tp_bag_full: true,
            tp_bag_free_min: 2,
            return_from_portal: true,
            return_from_portal_secs: 8,
            auto_buff: false,
            pickup: PickupFilter::GoldAndMoney,
            return_to_anchor: false,
            auto_portal: true,
            ..AutoConfig::default()
        };
        let json = serde_json::to_string(&cfg).unwrap();
        let back: AutoConfig = serde_json::from_str(&json).unwrap();
        assert_eq!(back, cfg);

        let partial: AutoConfig = serde_json::from_str(r#"{"hp_pct": 80}"#).unwrap();
        assert_eq!(partial.hp_pct, 80);
        assert_eq!(partial.radius, AutoConfig::default().radius);
        assert_eq!(partial.pickup, PickupFilter::All);
        assert!(partial.kill_npc);
        assert!(!partial.over_target);
        assert_eq!(partial.combat_skills, [0; 5]);
        assert!(partial.life_enabled);
        assert!(partial.mana_enabled);
        assert!(!partial.tp_no_blood);
        assert!(!partial.return_from_portal);
    }

    #[test]
    fn drinks_potions_with_dual_priority_cooldown_and_emergency_portal() {
        let mut cfg = AutoConfig::default();
        cfg.auto_portal = true;
        let mut st = state_on();

        // Emergency portal when HP <= 18% and both HP & dual potions are empty
        let mut p = player();
        p.hp = 15;
        p.potions = [0, 5, 0];
        let acts = tick(&mut st, &input(&cfg, &p, &[], &[], &[]));
        assert!(!st.enabled);
        assert_eq!(
            acts,
            vec![
                AutoAction::UsePortal,
                AutoAction::SystemMessage(MSG_EMERGENCY_PORTAL)
            ]
        );

        // Dual potion (3) takes priority when HP <= 35%
        let mut st = state_on();
        p.hp = 30;
        p.potions = [5, 5, 2];
        assert_eq!(tick(&mut st, &input(&cfg, &p, &[], &[], &[])), vec![AutoAction::UsePotion(3)]);
        assert!(st.potion_cd > 0.0);
        // Cooldown blocks drinking again immediately
        assert!(tick(&mut st, &input(&cfg, &p, &[], &[], &[])).is_empty());

        // HP potion (1) when dual is empty and HP <= hp_pct
        let mut st = state_on();
        p.hp = 60;
        p.potions = [5, 5, 0];
        assert_eq!(tick(&mut st, &input(&cfg, &p, &[], &[], &[])), vec![AutoAction::UsePotion(1)]);

        // MP potion (2) when HP is fine and MP <= mp_pct
        let mut st = state_on();
        p.hp = 100;
        p.mp = 35;
        assert_eq!(tick(&mut st, &input(&cfg, &p, &[], &[], &[])), vec![AutoAction::UsePotion(2)]);
    }

    #[test]
    fn casts_first_buff_and_respects_cooldown_and_jumping() {
        let cfg = AutoConfig::default();
        let buffs = [
            BuffCandidate { id: 100, is_aura: false, is_physical: true },
            BuffCandidate { id: 101, is_aura: true, is_physical: false },
        ];
        let mut p = player();
        let mut st = state_on();

        // Jumping blocks buffing
        p.is_jumping = true;
        assert!(tick(&mut st, &input(&cfg, &p, &[], &[], &buffs)).is_empty());

        // Attack cooldown blocks buffing
        p.is_jumping = false;
        p.attack_cd = 0.2;
        assert!(tick(&mut st, &input(&cfg, &p, &[], &[], &buffs)).is_empty());

        // Casts first eligible buff and starts 24s cooldown
        p.attack_cd = 0.0;
        assert_eq!(
            tick(&mut st, &input(&cfg, &p, &[], &[], &buffs)),
            vec![AutoAction::CastBuff { skill_id: 100, is_aura: false, is_physical: true }]
        );
        assert_eq!(st.buff_cd, BUFF_COOLDOWN_SECS);
        assert!(tick(&mut st, &input(&cfg, &p, &[], &[], &buffs)).is_empty());
    }

    #[test]
    fn picks_nearest_allowed_drop_and_respects_filter_and_range() {
        let mut cfg = AutoConfig::default();
        let p = player();
        let drops = [
            AutoDrop { id: 1, pos: [100.0, 0.0], is_money: false, quality: 0 }, // white trash, nearest
            AutoDrop { id: 2, pos: [200.0, 0.0], is_money: true, quality: 0 },  // money
            AutoDrop { id: 3, pos: [600.0, 0.0], is_money: true, quality: 2 },  // too far (> 520)
        ];

        // All picks white trash (closest)
        let mut st = state_on();
        assert_eq!(tick(&mut st, &input(&cfg, &p, &[], &drops, &[])), vec![AutoAction::PickDrop(1)]);
        assert_eq!(st.pickup_cd, PICKUP_COOLDOWN_SECS);

        // GoldAndMoney skips white item and picks money
        cfg.pickup = PickupFilter::GoldAndMoney;
        let mut st = state_on();
        assert_eq!(tick(&mut st, &input(&cfg, &p, &[], &drops, &[])), vec![AutoAction::PickDrop(2)]);

        // Off ignores all drops
        cfg.pickup = PickupFilter::Off;
        let mut st = state_on();
        assert!(tick(&mut st, &input(&cfg, &p, &[], &drops, &[])).is_empty());
    }

    #[test]
    fn blacklists_stuck_monster_after_4s_unless_hp_le_10_pct() {
        let cfg = AutoConfig::default();
        let mut st = state_on();
        let mut p = player();
        p.attack_target = Some(42);
        let healthy_mob = [AutoNpc {
            id: 42,
            pos: [100.0, 0.0],
            hp: 50,
            hp_max: 100,
            alive: true,
            is_monster: true,
            is_boss: false,
            is_contested: false,
        }];
        let mut inp = input(&cfg, &p, &healthy_mob, &[], &[]);
        inp.dt = 0.0625;

        // First tick records stuck_target/stuck_hp
        assert!(tick(&mut st, &inp).is_empty());
        assert_eq!(st.stuck_target, Some(42));
        // 63 more ticks = 3.9375s (not yet blacklisted)
        for _ in 0..63 {
            assert!(tick(&mut st, &inp).is_empty());
        }
        // 64th tick = 4.0s exact -> clears target, steps away, and blacklists for 12s
        let acts = tick(&mut st, &inp);
        assert_eq!(acts[0], AutoAction::ClearTarget);
        assert!(matches!(acts.get(1), Some(AutoAction::MoveAway(pos)) if pos[0] < 0.0));
        assert!(st.blacklist.contains_key(&42));
        assert!((st.blacklist[&42] - BLACKLIST_TTL_SECS).abs() < 0.01);

        // Monster at <= 10% HP is never blacklisted even after 5s
        let mut st2 = state_on();
        let dying_mob = [AutoNpc {
            id: 99,
            pos: [100.0, 0.0],
            hp: 10,
            hp_max: 100,
            alive: true,
            is_monster: true,
            is_boss: false,
            is_contested: false,
        }];
        p.attack_target = Some(99);
        let mut inp2 = input(&cfg, &p, &dying_mob, &[], &[]);
        inp2.dt = 0.1;
        for _ in 0..60 {
            assert!(tick(&mut st2, &inp2).is_empty());
        }
        assert!(!st2.blacklist.contains_key(&99));
    }

    #[test]
    fn selects_low_hp_monster_first_ignores_blacklist_and_uses_combat_skill_priority() {
        let cfg = AutoConfig::default();
        let mut st = state_on();
        st.blacklist.insert(1, 10.0);
        let p = player();
        let npcs = [
            AutoNpc { id: 1, pos: [10.0, 0.0], hp: 10, hp_max: 100, alive: true, is_monster: true, is_boss: false, is_contested: false },  // blacklisted
            AutoNpc { id: 2, pos: [100.0, 0.0], hp: 100, hp_max: 100, alive: true, is_monster: true, is_boss: false, is_contested: false }, // nearer but full HP
            AutoNpc { id: 3, pos: [250.0, 0.0], hp: 20, hp_max: 100, alive: true, is_monster: true, is_boss: false, is_contested: false },  // <= 20% HP priority
            AutoNpc { id: 4, pos: [900.0, 0.0], hp: 5, hp_max: 100, alive: true, is_monster: true, is_boss: false, is_contested: false },   // outside radius
            AutoNpc { id: 5, pos: [50.0, 0.0], hp: 10, hp_max: 100, alive: true, is_monster: false, is_boss: false, is_contested: false },  // non-monster
        ];
        let inp = AutoInput {
            dt: 0.05,
            config: &cfg,
            player: &p,
            buff_skills: &[],
            combat_candidates: &[
                CombatCandidate { id: 300, usable: false },
                CombatCandidate { id: 301, usable: true },
            ],
            basic_skill: 53,
            npcs: &npcs,
            drops: &[],
        };
        assert_eq!(
            tick(&mut st, &inp),
            vec![AutoAction::Attack { target_id: 3, skill_id: 301 }]
        );
    }

    #[test]
    fn returns_to_anchor_when_no_monster_and_warns_once_in_safe_zone() {
        let mut cfg = AutoConfig::default();
        let mut st = state_on(); // anchored at [0, 0]
        let mut p = player();
        p.pos = [250.0, 0.0]; // > 180 from anchor

        // Returns to anchor when enabled and idle
        assert_eq!(tick(&mut st, &input(&cfg, &p, &[], &[], &[])), vec![AutoAction::MoveToAnchor([0.0, 0.0])]);

        // Does not override an existing move target
        p.has_move_target = true;
        assert!(tick(&mut st, &input(&cfg, &p, &[], &[], &[])).is_empty());

        // Disabled flag skips returning
        p.has_move_target = false;
        cfg.return_to_anchor = false;
        assert!(tick(&mut st, &input(&cfg, &p, &[], &[], &[])).is_empty());

        // Safe zone warns once and resets after leaving safe zone
        p.fight_state = 0;
        assert_eq!(tick(&mut st, &input(&cfg, &p, &[], &[], &[])), vec![AutoAction::SystemMessage(MSG_SAFE_ZONE)]);
        assert!(tick(&mut st, &input(&cfg, &p, &[], &[], &[])).is_empty());
        p.fight_state = 1;
        let _ = tick(&mut st, &input(&cfg, &p, &[], &[], &[]));
        assert!(!st.warned_safe_zone);
    }

    #[test]
    fn over_target_skips_contested_and_skill_rotation_supports_opener_and_boss() {
        let mut cfg = AutoConfig::default();
        cfg.over_target = true;
        cfg.opener_skill = 200;
        cfg.boss_skill = 300;
        cfg.combat_skills = [101, 102, 0, 104, 0];

        let mut st = state_on();
        let p = player();
        let contested = AutoNpc {
            id: 1,
            pos: [50.0, 0.0],
            hp: 10,
            hp_max: 100,
            alive: true,
            is_monster: true,
            is_boss: false,
            is_contested: true,
        };
        let free_mob = AutoNpc {
            id: 2,
            pos: [150.0, 0.0],
            hp: 100,
            hp_max: 100,
            alive: true,
            is_monster: true,
            is_boss: false,
            is_contested: false,
        };
        let boss_mob = AutoNpc {
            id: 3,
            pos: [200.0, 0.0],
            hp: 1000,
            hp_max: 1000,
            alive: true,
            is_monster: true,
            is_boss: true,
            is_contested: false,
        };
        let candidates = [
            CombatCandidate { id: 200, usable: true },
            CombatCandidate { id: 300, usable: true },
            CombatCandidate { id: 101, usable: true },
            CombatCandidate { id: 102, usable: false }, // unusable (weapon/horse) -> skipped
            CombatCandidate { id: 104, usable: true },
        ];

        // OverTargetCK skips contested low-HP mob #1 and hits #2 with opener skill 200
        let inp = AutoInput {
            dt: 0.05,
            config: &cfg,
            player: &p,
            buff_skills: &[],
            combat_candidates: &candidates,
            basic_skill: 53,
            npcs: &[contested, free_mob],
            drops: &[],
        };
        assert_eq!(
            tick(&mut st, &inp),
            vec![AutoAction::Attack { target_id: 2, skill_id: 200 }]
        );

        // Next attacks on same target #2 cycle usable combat_skills: 101 -> 104 (skipping unusable 102)
        assert_eq!(pick_combat_skill_for_target(&mut st, &cfg, &free_mob, &candidates, 53), 101);
        assert_eq!(pick_combat_skill_for_target(&mut st, &cfg, &free_mob, &candidates, 53), 104);

        // Boss target uses boss_skill 300 directly
        assert_eq!(pick_combat_skill_for_target(&mut st, &cfg, &boss_mob, &candidates, 53), 300);
    }

    #[test]
    fn keep_distance_moves_away_and_anchor_radius_flag_switches_center() {
        let mut cfg = AutoConfig::default();
        cfg.keep_distance = 200.0;
        let mut st = state_on(); // anchor at [0, 0]
        let mut p = player();
        p.attack_target = Some(10);
        let close_mob = AutoNpc {
            id: 10,
            pos: [50.0, 0.0],
            hp: 100,
            hp_max: 100,
            alive: true,
            is_monster: true,
            is_boss: false,
            is_contested: false,
        };
        let acts = tick(&mut st, &input(&cfg, &p, &[close_mob], &[], &[]));
        assert!(matches!(acts.as_slice(), [AutoAction::MoveAway(pos)] if pos[0] < 0.0));

        // Disabling anchor_radius centers search on player position instead of anchor [0, 0]
        cfg.anchor_radius_enabled = false;
        cfg.radius = 200.0;
        p.attack_target = None;
        p.pos = [1000.0, 0.0];
        let far_mob = AutoNpc {
            id: 20,
            pos: [1100.0, 0.0],
            hp: 100,
            hp_max: 100,
            alive: true,
            is_monster: true,
            is_boss: false,
            is_contested: false,
        };
        assert_eq!(
            tick(&mut st, &input(&cfg, &p, &[far_mob], &[], &[])),
            vec![AutoAction::Attack { target_id: 20, skill_id: 53 }]
        );
    }

    #[test]
    fn independent_life_and_mana_thresholds_and_cooldowns() {
        let mut cfg = AutoConfig::default();
        cfg.life_val = 40;
        cfg.hp_pct = 20;
        cfg.life_cd_ms = 500;
        cfg.mana_val = 30;
        cfg.mp_pct = 10;
        cfg.mana_cd_ms = 1200;
        let mut st = state_on();
        let mut p = player();
        p.hp = 38; // above 20% but <= flat life_val 40
        p.mp = 28; // above 10% but <= flat mana_val 30

        // Both HP and MP trigger on the first tick with independent timers
        assert_eq!(
            tick(&mut st, &input(&cfg, &p, &[], &[], &[])),
            vec![AutoAction::UsePotion(1), AutoAction::UsePotion(2)]
        );
        assert!((st.hp_potion_cd - 0.5).abs() < 0.01);
        assert!((st.mp_potion_cd - 1.2).abs() < 0.01);

        // After 0.6s, only HP potion can fire again; MP is still on cooldown
        let mut inp = input(&cfg, &p, &[], &[], &[]);
        inp.dt = 0.1;
        for _ in 0..5 {
            assert!(tick(&mut st, &inp).is_empty());
        }
        assert_eq!(tick(&mut st, &inp), vec![AutoAction::UsePotion(1)]);
    }

    #[test]
    fn combo_life_cycles_three_slots_and_stops_at_threshold() {
        let mut cfg = AutoConfig::default();
        cfg.combo_life_enabled = true;
        cfg.hp_pct = 60;
        cfg.combo_life_stop_pct = 85;
        cfg.combo_life_gap_ms = 200;
        cfg.combo_life_slots = [1, 3, 2];
        let mut st = state_on();
        let mut p = player();
        p.hp = 50;
        p.potions = [5, 5, 5];

        // 1st -> slot 1
        assert_eq!(
            tick(&mut st, &input(&cfg, &p, &[], &[], &[])),
            vec![AutoAction::UsePotion(1)]
        );
        let mut inp = input(&cfg, &p, &[], &[], &[]);
        inp.dt = 0.1;
        assert!(tick(&mut st, &inp).is_empty()); // gap = 0.2s
        // 2nd -> slot 3
        assert_eq!(tick(&mut st, &inp), vec![AutoAction::UsePotion(3)]);

        // Wait 0.2s, slot 3 empty check -> skip to slot 2
        p.hp = 70; // still below stop_pct (85%) -> combo stays active!
        let mut inp2 = input(&cfg, &p, &[], &[], &[]);
        inp2.dt = 0.1;
        assert!(tick(&mut st, &inp2).is_empty());
        assert_eq!(tick(&mut st, &inp2), vec![AutoAction::UsePotion(2)]);

        // Once HP reaches stop_pct (85%), combo stops and resets to step 0
        p.hp = 85;
        let mut inp3 = input(&cfg, &p, &[], &[], &[]);
        inp3.dt = 0.1;
        for _ in 0..3 {
            assert!(tick(&mut st, &inp3).is_empty());
        }
        assert!(!st.combo_active);
        assert_eq!(st.combo_step, 0);
    }

    #[test]
    fn anti_poison_uses_antidote_slot_when_poisoned() {
        let mut cfg = AutoConfig::default();
        cfg.anti_poison = true;
        let mut st = state_on();
        let mut p = player();
        p.is_poisoned = true;
        p.anti_poison_slot = Some(4);

        assert_eq!(
            tick(&mut st, &input(&cfg, &p, &[], &[], &[])),
            vec![AutoAction::UsePotion(4)]
        );
        // Cooldown prevents spamming antidote
        assert!(tick(&mut st, &input(&cfg, &p, &[], &[], &[])).is_empty());
    }

    #[test]
    fn town_portal_triggers_every_condition_individually() {
        let mut p = player();
        p.potions = [5, 5, 5];

        // 1. Safe zone never triggers
        let mut cfg = AutoConfig::default();
        cfg.tp_no_blood = true;
        p.fight_state = 0;
        p.potions = [0, 0, 0];
        assert_eq!(check_town_portal(&cfg, &p), None);
        p.fight_state = 1;
        p.potions = [5, 5, 5];

        // 2. LifeLess
        let mut cfg = AutoConfig::default();
        cfg.tp_life_less = true;
        cfg.tp_life_val = 500;
        p.hp = 450;
        p.hp_max = 1000;
        assert_eq!(check_town_portal(&cfg, &p), Some(PortalTrigger::LifeLess));

        // 3. ManaLess
        let mut cfg = AutoConfig::default();
        cfg.tp_mana_less = true;
        cfg.tp_mana_val = 200;
        p.mp = 150;
        p.mp_max = 500;
        assert_eq!(check_town_portal(&cfg, &p), Some(PortalTrigger::ManaLess));

        // 4. NoBloodPotion
        let mut cfg = AutoConfig::default();
        cfg.tp_no_blood = true;
        p.potions = [0, 5, 0];
        assert_eq!(check_town_portal(&cfg, &p), Some(PortalTrigger::NoBloodPotion));

        // 5. NoManaPotion
        let mut cfg = AutoConfig::default();
        cfg.tp_no_mana = true;
        p.potions = [5, 0, 0];
        assert_eq!(check_town_portal(&cfg, &p), Some(PortalTrigger::NoManaPotion));

        // 6. HighMoney (in vạn = 10,000 lượng)
        let mut cfg = AutoConfig::default();
        cfg.tp_high_money = true;
        cfg.tp_high_money_van = 50;
        p.money = 500_001;
        assert_eq!(check_town_portal(&cfg, &p), Some(PortalTrigger::HighMoney));
        p.money = 500_000;
        assert_eq!(check_town_portal(&cfg, &p), None);

        // 7. DamagedEquip
        let mut cfg = AutoConfig::default();
        cfg.tp_damage_equip = true;
        cfg.tp_damage_dur = 5;
        p.min_equip_durability = Some(4);
        assert_eq!(check_town_portal(&cfg, &p), Some(PortalTrigger::DamagedEquip));
        p.min_equip_durability = Some(5);
        assert_eq!(check_town_portal(&cfg, &p), None);

        // 8. BagFull
        let mut cfg = AutoConfig::default();
        cfg.tp_bag_full = true;
        cfg.tp_bag_free_min = 2;
        p.bag_free_cells = 2;
        assert_eq!(check_town_portal(&cfg, &p), Some(PortalTrigger::BagFull));
        p.bag_free_cells = 3;
        assert_eq!(check_town_portal(&cfg, &p), None);
    }

    #[test]
    fn return_from_portal_keeps_auto_enabled_and_restores_anchor() {
        let mut cfg = AutoConfig::default();
        cfg.tp_no_blood = true;
        cfg.return_from_portal = true;
        cfg.return_from_portal_secs = 1;
        let mut st = AutoState::default();
        st.toggle([123.0, 456.0]);

        let mut p = player();
        p.potions = [0, 5, 0];
        let acts = tick(&mut st, &input(&cfg, &p, &[], &[], &[]));
        assert!(st.enabled);
        assert!(st.waiting_portal_return);
        assert_eq!(st.saved_anchor, Some([123.0, 456.0]));
        assert_eq!(
            acts,
            vec![
                AutoAction::UsePortal,
                AutoAction::SystemMessage(MSG_PORTAL_NO_BLOOD)
            ]
        );

        // Simulate arriving in town and waiting 1.0s
        p.fight_state = 0;
        let mut inp = input(&cfg, &p, &[], &[], &[]);
        inp.dt = 0.1;
        for _ in 0..9 {
            assert!(tick(&mut st, &inp).is_empty());
        }
        assert_eq!(
            tick(&mut st, &inp),
            vec![
                AutoAction::ReturnFromPortal,
                AutoAction::SystemMessage(MSG_RETURN_FROM_PORTAL)
            ]
        );
        assert!(!st.waiting_portal_return);
        assert_eq!(st.anchor, Some([123.0, 456.0]));
        assert!(st.enabled);
    }
}
