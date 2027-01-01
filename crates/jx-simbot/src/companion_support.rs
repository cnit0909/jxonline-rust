//! Companion squad support planner: heal priority, buff refresh, and distinct aura selection (`#719`).

pub const OWNER_HEAL_THRESHOLD_PCT: i32 = 70;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SupportMemberKind {
    Owner,
    RealPlayer,
    Bot,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SupportMember {
    pub id: u32,
    pub kind: SupportMemberKind,
    pub hp: i32,
    pub hp_max: i32,
    pub missing_buffs: Vec<u16>,
}

impl SupportMember {
    pub fn hp_pct(&self) -> i32 {
        (self.hp * 100) / self.hp_max.max(1)
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SupportAction {
    Heal { target_id: u32, skill_id: u16 },
    Buff { target_id: u32, skill_id: u16 },
    Aura { skill_id: u16 },
}

fn kind_rank(kind: SupportMemberKind) -> u8 {
    match kind {
        SupportMemberKind::Owner => 0,
        SupportMemberKind::RealPlayer => 1,
        SupportMemberKind::Bot => 2,
    }
}

/// Picks the highest-priority heal target below `OWNER_HEAL_THRESHOLD_PCT` (70%):
/// owner first, then real players, then bots; ties broken by lowest HP%.
pub fn pick_heal_target<'a>(members: &'a [SupportMember]) -> Option<&'a SupportMember> {
    members
        .iter()
        .filter(|m| m.hp > 0 && m.hp_pct() < OWNER_HEAL_THRESHOLD_PCT)
        .min_by_key(|m| (kind_rank(m.kind), m.hp_pct()))
}

/// Picks the best buff target missing one of `available_buffs` (owner first, then real players, then bots).
pub fn pick_buff_action(
    members: &[SupportMember],
    available_buffs: &[u16],
) -> Option<(u32, u16)> {
    let mut ordered: Vec<&SupportMember> = members.iter().filter(|m| m.hp > 0).collect();
    ordered.sort_by_key(|m| kind_rank(m.kind));
    for m in ordered {
        for &sid in available_buffs {
            if m.missing_buffs.contains(&sid) {
                return Some((m.id, sid));
            }
        }
    }
    None
}

/// Picks the best aura from `available_auras` that is not already active on another bot in the squad.
/// Falls back to the first aura only when all available auras are already taken.
pub fn pick_distinct_aura(available_auras: &[u16], active_other_auras: &[u16]) -> Option<u16> {
    if available_auras.is_empty() {
        return None;
    }
    available_auras
        .iter()
        .copied()
        .find(|id| !active_other_auras.contains(id))
        .or_else(|| available_auras.first().copied())
}

/// Computes the next support action in `#719` priority order: heal -> buff -> aura.
pub fn plan_support_action(
    members: &[SupportMember],
    heal_skill: Option<u16>,
    available_buffs: &[u16],
    available_auras: &[u16],
    active_other_auras: &[u16],
    current_aura: Option<u16>,
) -> Option<SupportAction> {
    if let Some(hskill) = heal_skill {
        if let Some(target) = pick_heal_target(members) {
            return Some(SupportAction::Heal {
                target_id: target.id,
                skill_id: hskill,
            });
        }
    }
    if let Some((target_id, skill_id)) = pick_buff_action(members, available_buffs) {
        return Some(SupportAction::Buff {
            target_id,
            skill_id,
        });
    }
    if let Some(aura_id) = pick_distinct_aura(available_auras, active_other_auras) {
        if current_aura != Some(aura_id) {
            return Some(SupportAction::Aura { skill_id: aura_id });
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn heals_owner_at_50_pct_before_lower_hp_bot() {
        let members = vec![
            SupportMember {
                id: 1,
                kind: SupportMemberKind::Owner,
                hp: 50,
                hp_max: 100,
                missing_buffs: vec![],
            },
            SupportMember {
                id: 2,
                kind: SupportMemberKind::Bot,
                hp: 10,
                hp_max: 100,
                missing_buffs: vec![],
            },
        ];
        assert_eq!(
            plan_support_action(&members, Some(93), &[], &[], &[], None),
            Some(SupportAction::Heal {
                target_id: 1,
                skill_id: 93
            })
        );
    }

    #[test]
    fn refreshes_expired_buff_and_picks_distinct_auras_for_two_bots() {
        let members = vec![
            SupportMember {
                id: 1,
                kind: SupportMemberKind::Owner,
                hp: 100,
                hp_max: 100,
                missing_buffs: vec![15],
            },
            SupportMember {
                id: 2,
                kind: SupportMemberKind::Bot,
                hp: 100,
                hp_max: 100,
                missing_buffs: vec![15, 124],
            },
        ];
        assert_eq!(
            plan_support_action(&members, Some(93), &[15, 124], &[282, 89], &[], None),
            Some(SupportAction::Buff {
                target_id: 1,
                skill_id: 15
            })
        );

        // Two Nga My bots with auras [282, 89] pick distinct auras
        let a1 = pick_distinct_aura(&[282, 89], &[]).unwrap();
        let a2 = pick_distinct_aura(&[282, 89], &[a1]).unwrap();
        assert_ne!(a1, a2);
        assert_eq!((a1, a2), (282, 89));
    }
}
