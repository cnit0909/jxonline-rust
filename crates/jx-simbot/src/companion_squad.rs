//! Companion squad call/dismiss planning logic (`#714`).
//!
//! Enforces `level_lead_exp.txt` team caps, `KTeam::CheckAddCondition` faction rules,
//! real-player slot preservation, and out-of-combat heal/restock timing.

pub const INVITE_INTERVAL_SECS: f32 = 1.0;
pub const RESTOCK_OUT_OF_COMBAT_SECS: f32 = 10.0;
pub const STAY_ORDER_RADIUS: f32 = 280.0;
pub const PK_RETALIATE_WINDOW_SECS: f32 = 10.0;

/// Tracks defensive PK retaliation for companion bots (`#721`).
/// Bots NEVER initiate PK; they only switch to PK mode 1 for 10s after a party member is hit.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct PkRetaliationState {
    pub attacker_id: Option<u32>,
    pub last_hit_secs: f32,
    pub desired_pk_mode: u8,
}

impl PkRetaliationState {
    /// Record an attack from `attacker_id` on a party member. Ignored under `Hold`.
    pub fn on_party_hit(&mut self, attacker_id: u32, now_secs: f32, orders: &SquadOrders) -> Option<u8> {
        if !orders.allows_attack() {
            return None;
        }
        self.attacker_id = Some(attacker_id);
        self.last_hit_secs = now_secs;
        if self.desired_pk_mode != 1 {
            self.desired_pk_mode = 1;
            return Some(1);
        }
        None
    }

    /// Advance retaliation window; returns `Some(0)` when returning to peaceful PK mode 0.
    pub fn tick(&mut self, now_secs: f32, orders: &SquadOrders) -> Option<u8> {
        let expired = self
            .attacker_id
            .is_some_and(|_| now_secs - self.last_hit_secs >= PK_RETALIATE_WINDOW_SECS);
        if (!orders.allows_attack() || expired) && self.attacker_id.is_some() {
            self.attacker_id = None;
            if self.desired_pk_mode != 0 {
                self.desired_pk_mode = 0;
                return Some(0);
            }
        }
        None
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum MoveOrder {
    #[default]
    Follow,
    Stay,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum CombatOrder {
    #[default]
    Attack,
    Hold,
}

/// Runtime squad orders (`companion order <follow|stay|attack|hold>`, `#720`).
/// Always resets to `(Follow, Attack)` when a companion is freshly called.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct SquadOrders {
    pub move_order: MoveOrder,
    pub combat_order: CombatOrder,
    pub stay_anchor: Option<(i32, [f32; 2])>,
}

impl SquadOrders {
    pub fn apply(&mut self, cmd: &str, current_world: i32, current_pos: [f32; 2]) -> Result<(), &'static str> {
        match cmd.trim().to_ascii_lowercase().as_str() {
            "follow" => {
                self.move_order = MoveOrder::Follow;
                self.stay_anchor = None;
                Ok(())
            }
            "stay" => {
                self.move_order = MoveOrder::Stay;
                self.stay_anchor = Some((current_world, current_pos));
                Ok(())
            }
            "attack" => {
                self.combat_order = CombatOrder::Attack;
                Ok(())
            }
            "hold" => {
                self.combat_order = CombatOrder::Hold;
                Ok(())
            }
            _ => Err("Lệnh không hợp lệ (chỉ nhận follow|stay|attack|hold)."),
        }
    }

    /// Returns `true` when bots should follow the owner (including across map changes).
    pub fn follows_owner(&self) -> bool {
        self.move_order == MoveOrder::Follow
    }

    /// Returns `true` when bots are allowed to initiate attacks against enemies.
    pub fn allows_attack(&self) -> bool {
        self.combat_order == CombatOrder::Attack
    }

    /// Healing, buffs, and potions stay active even under `Hold` / `Stay`.
    pub fn allows_support(&self) -> bool {
        true
    }

    /// Returns `Some(anchor)` if the bot has drifted outside `STAY_ORDER_RADIUS` (280px).
    pub fn stay_return_target(&self, bot_world: i32, bot_pos: [f32; 2]) -> Option<[f32; 2]> {
        if self.move_order != MoveOrder::Stay {
            return None;
        }
        let (aw, apos) = self.stay_anchor?;
        if aw != bot_world {
            return Some(apos);
        }
        let dx = bot_pos[0] - apos[0];
        let dy = bot_pos[1] - apos[1];
        if (dx * dx + dy * dy).sqrt() > STAY_ORDER_RADIUS {
            Some(apos)
        } else {
            None
        }
    }
}

/// Maximum companion bots allowed by `lead_level` (`level_lead_exp.txt`).
pub fn max_bots_for_lead_level(lead_level: i32) -> usize {
    match lead_level {
        27.. => 7,
        19..=26 => 6,
        12..=18 => 5,
        6..=11 => 4,
        1..=5 => 3,
        _ => 0,
    }
}

/// Minimum leadership level required to invite `desired_bots` companions.
pub fn required_lead_level_for_bots(desired_bots: usize) -> i32 {
    match desired_bots {
        0..=3 => 1,
        4 => 6,
        5 => 12,
        6 => 19,
        _ => 27,
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct OwnerCallState {
    pub alive: bool,
    pub has_faction: bool,
    pub disabled_team: bool,
    pub allow_create_team: bool,
    pub in_team: bool,
    pub is_team_leader: bool,
    pub lead_level: i32,
    pub real_team_members: usize,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CompanionCallError {
    OwnerDead,
    OwnerNoFaction,
    TeamDisabled,
    NotTeamLeader,
    NoSlotsAvailable,
}

impl CompanionCallError {
    pub fn message(self) -> &'static str {
        match self {
            Self::OwnerDead => "Không thể gọi đội bot khi đang trọng thương.",
            Self::OwnerNoFaction => {
                "Bạn chưa vào môn phái nên không thể nhận thành viên có phái vào tổ đội."
            }
            Self::TeamDisabled => "Khu vực này không cho phép lập tổ đội.",
            Self::NotTeamLeader => "Chỉ đội trưởng mới có thể gọi đội bot.",
            Self::NoSlotsAvailable => "Đội hình đã đầy chỗ.",
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct CallSquadBot {
    pub bot_id: u32,
    pub already_online: bool,
    pub heal_and_restock: bool,
    pub invite_delay_secs: f32,
}

#[derive(Clone, Debug, PartialEq)]
pub struct CallSquadPlan {
    pub to_call: Vec<CallSquadBot>,
    pub skipped_due_to_cap: usize,
    pub required_lead_level: Option<i32>,
    pub notice: Option<String>,
}

/// Computes which companion bots to spawn/relocate and invite while honoring leadership caps
/// and preserving slots occupied by real players.
pub fn plan_call_squad(
    owner: &OwnerCallState,
    ordered_candidates: &[(u32, bool, f32)], // (bot_id, already_online, out_of_combat_secs)
) -> Result<CallSquadPlan, CompanionCallError> {
    if !owner.alive {
        return Err(CompanionCallError::OwnerDead);
    }
    if !owner.has_faction {
        return Err(CompanionCallError::OwnerNoFaction);
    }
    if owner.disabled_team || !owner.allow_create_team {
        return Err(CompanionCallError::TeamDisabled);
    }
    if owner.in_team && !owner.is_team_leader {
        return Err(CompanionCallError::NotTeamLeader);
    }

    let max_bots = max_bots_for_lead_level(owner.lead_level);
    let free_slots = max_bots.saturating_sub(owner.real_team_members);
    if free_slots == 0 && !ordered_candidates.is_empty() {
        return Err(CompanionCallError::NoSlotsAvailable);
    }

    let mut to_call = Vec::new();
    for (idx, &(bot_id, already_online, out_of_combat_secs)) in
        ordered_candidates.iter().take(free_slots).enumerate()
    {
        to_call.push(CallSquadBot {
            bot_id,
            already_online,
            heal_and_restock: !already_online || out_of_combat_secs >= RESTOCK_OUT_OF_COMBAT_SECS,
            invite_delay_secs: idx as f32 * INVITE_INTERVAL_SECS,
        });
    }

    let skipped = ordered_candidates.len().saturating_sub(to_call.len());
    let (required_lead_level, notice) = if skipped > 0 {
        let total_needed = ordered_candidates.len() + owner.real_team_members;
        let req = required_lead_level_for_bots(total_needed);
        (
            Some(req),
            Some(format!(
                "Cấp lãnh đạo {} chỉ gọi được {} bot; cần cấp lãnh đạo {} để gọi {} bot.",
                owner.lead_level,
                to_call.len(),
                req,
                total_needed.min(7)
            )),
        )
    } else {
        (None, None)
    };

    Ok(CallSquadPlan {
        to_call,
        skipped_due_to_cap: skipped,
        required_lead_level,
        notice,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn owner(lead_level: i32) -> OwnerCallState {
        OwnerCallState {
            alive: true,
            has_faction: true,
            disabled_team: false,
            allow_create_team: true,
            in_team: false,
            is_team_leader: true,
            lead_level,
            real_team_members: 0,
        }
    }

    #[test]
    fn lead_level_19_calls_all_6_bots_within_8_secs() {
        let cands: Vec<(u32, bool, f32)> = (1..=6).map(|i| (1_000_000 + i, false, 0.0)).collect();
        let plan = plan_call_squad(&owner(19), &cands).unwrap();
        assert_eq!(plan.to_call.len(), 6);
        assert_eq!(plan.skipped_due_to_cap, 0);
        assert!(plan.notice.is_none());
        let last_delay = plan.to_call.last().unwrap().invite_delay_secs;
        assert!(last_delay <= 8.0, "last invite delay was {last_delay}s");
    }

    #[test]
    fn lead_level_1_caps_at_3_and_reports_level_19_for_6_bots() {
        let cands: Vec<(u32, bool, f32)> = (1..=6).map(|i| (1_000_000 + i, false, 0.0)).collect();
        let plan = plan_call_squad(&owner(1), &cands).unwrap();
        assert_eq!(plan.to_call.len(), 3);
        assert_eq!(plan.skipped_due_to_cap, 3);
        assert_eq!(plan.required_lead_level, Some(19));
        let msg = plan.notice.unwrap();
        assert!(msg.contains("19") && msg.contains("6"), "msg={msg}");
    }

    #[test]
    fn owner_without_faction_is_rejected_and_online_restock_waits_10s() {
        let mut o = owner(19);
        o.has_faction = false;
        assert_eq!(
            plan_call_squad(&o, &[(1_000_001, false, 0.0)]),
            Err(CompanionCallError::OwnerNoFaction)
        );

        let plan = plan_call_squad(
            &owner(19),
            &[(1_000_001, true, 5.0), (1_000_002, true, 10.0)],
        )
        .unwrap();
        assert!(!plan.to_call[0].heal_and_restock);
        assert!(plan.to_call[1].heal_and_restock);
    }

    #[test]
    fn real_players_keep_their_slots() {
        let mut o = owner(1); // cap 3
        o.real_team_members = 2;
        let plan = plan_call_squad(
            &o,
            &[(1_000_001, false, 0.0), (1_000_002, false, 0.0)],
        )
        .unwrap();
        assert_eq!(plan.to_call.len(), 1);
        assert_eq!(plan.skipped_due_to_cap, 1);
    }

    #[test]
    fn squad_orders_stay_within_280px_and_hold_blocks_only_attacks() {
        let mut ord = SquadOrders::default();
        assert!(ord.follows_owner());
        assert!(ord.allows_attack());
        assert!(ord.allows_support());

        // Stay anchors at (53, [1000, 1000])
        ord.apply("stay", 53, [1000.0, 1000.0]).unwrap();
        assert!(!ord.follows_owner());
        assert_eq!(ord.stay_return_target(53, [1200.0, 1000.0]), None);
        assert_eq!(ord.stay_return_target(53, [1300.0, 1000.0]), Some([1000.0, 1000.0]));
        assert_eq!(ord.stay_return_target(78, [1000.0, 1000.0]), Some([1000.0, 1000.0]));

        // Hold stops attacks while keeping heal/buff/potions active
        ord.apply("hold", 53, [1000.0, 1000.0]).unwrap();
        assert!(!ord.allows_attack());
        assert!(ord.allows_support());

        // Follow & Attack restore defaults
        ord.apply("follow", 53, [1000.0, 1000.0]).unwrap();
        ord.apply("attack", 53, [1000.0, 1000.0]).unwrap();
        assert!(ord.follows_owner());
        assert!(ord.allows_attack());
        assert!(ord.stay_anchor.is_none());
        assert!(ord.apply("invalid", 53, [0.0, 0.0]).is_err());
    }

    #[test]
    fn pk_retaliation_never_initiates_expires_after_10s_and_respects_hold() {
        let mut pk = PkRetaliationState::default();
        let mut ord = SquadOrders::default();
        assert_eq!(pk.attacker_id, None);
        assert_eq!(pk.desired_pk_mode, 0);

        // Hit at t=10s -> switch to PK mode 1
        assert_eq!(pk.on_party_hit(77, 10.0, &ord), Some(1));
        assert_eq!(pk.attacker_id, Some(77));
        // Still active at t=19.9s
        assert_eq!(pk.tick(19.9, &ord), None);
        assert_eq!(pk.attacker_id, Some(77));
        // Expires at t=20.0s -> back to PK mode 0
        assert_eq!(pk.tick(20.0, &ord), Some(0));
        assert_eq!(pk.attacker_id, None);
        assert_eq!(pk.desired_pk_mode, 0);

        // Hold disables retaliation completely
        ord.apply("hold", 53, [0.0, 0.0]).unwrap();
        assert_eq!(pk.on_party_hit(88, 25.0, &ord), None);
        assert_eq!(pk.attacker_id, None);
    }
}
