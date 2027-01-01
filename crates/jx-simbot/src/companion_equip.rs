//! Safe owner<->companion equipment swap invariants (`#723`).
//!
//! Guarantees:
//! - Free starter gear (tracked by UID) is destroyed on unequip/replace/delete and NEVER
//!   enters the owner's bag.
//! - Owner gear keeps the exact same UID and properties across equip/unequip.
//! - Full owner bag rejects unequip and bot deletion atomically with zero item loss.
//! - Blocked when bot is dead or fought within the last 10 seconds.
//! - Crash-recovery deduplication keeps strictly one copy (the bot copy).

use std::collections::HashSet;

pub const EQUIP_COMBAT_LOCK_SECS: f32 = 10.0;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct EquipTransferItem {
    pub uid: u32,
    pub tradeable: bool,
    pub meets_req: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CompanionEquipError {
    BotDead,
    Fighting,
    Untradeable,
    RequirementsNotMet,
    OwnerBagFull,
    EmptySlot,
}

impl CompanionEquipError {
    pub fn code(self) -> &'static str {
        match self {
            Self::BotDead => "companion_dead",
            Self::Fighting => "companion_fighting",
            Self::Untradeable => "item_untradeable",
            Self::RequirementsNotMet => "item_req_not_met",
            Self::OwnerBagFull => "bag_full",
            Self::EmptySlot => "empty_slot",
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct TransferOutcome {
    pub equipped_uid: Option<u32>,
    pub returned_to_owner: Vec<u32>,
    pub destroyed_free: Vec<u32>,
}

fn check_bot_ready(bot_alive: bool, out_of_combat_secs: f32) -> Result<(), CompanionEquipError> {
    if !bot_alive {
        return Err(CompanionEquipError::BotDead);
    }
    if out_of_combat_secs < EQUIP_COMBAT_LOCK_SECS {
        return Err(CompanionEquipError::Fighting);
    }
    Ok(())
}

/// Validates and computes transferring `item` from owner's bag into a bot slot.
/// If the slot currently holds a free item, it is destroyed; if it holds an owner item,
/// it is returned to owner's bag (requiring `owner_free_slots >= 1`).
pub fn plan_equip_from_owner(
    bot_alive: bool,
    out_of_combat_secs: f32,
    item: &EquipTransferItem,
    current_slot_uid: Option<u32>,
    free_uids: &HashSet<u32>,
    owner_free_slots: usize,
) -> Result<TransferOutcome, CompanionEquipError> {
    check_bot_ready(bot_alive, out_of_combat_secs)?;
    if !item.tradeable {
        return Err(CompanionEquipError::Untradeable);
    }
    if !item.meets_req {
        return Err(CompanionEquipError::RequirementsNotMet);
    }

    let mut out = TransferOutcome {
        equipped_uid: Some(item.uid),
        ..Default::default()
    };

    if let Some(old_uid) = current_slot_uid {
        if free_uids.contains(&old_uid) {
            out.destroyed_free.push(old_uid);
        } else {
            if owner_free_slots < 1 {
                return Err(CompanionEquipError::OwnerBagFull);
            }
            out.returned_to_owner.push(old_uid);
        }
    }
    Ok(out)
}

/// Validates unequipping a bot slot. Free items are destroyed; owner items return to owner bag.
pub fn plan_unequip_to_owner(
    bot_alive: bool,
    out_of_combat_secs: f32,
    current_slot_uid: Option<u32>,
    free_uids: &HashSet<u32>,
    owner_free_slots: usize,
) -> Result<TransferOutcome, CompanionEquipError> {
    check_bot_ready(bot_alive, out_of_combat_secs)?;
    let Some(uid) = current_slot_uid else {
        return Err(CompanionEquipError::EmptySlot);
    };
    let mut out = TransferOutcome::default();
    if free_uids.contains(&uid) {
        out.destroyed_free.push(uid);
    } else {
        if owner_free_slots < 1 {
            return Err(CompanionEquipError::OwnerBagFull);
        }
        out.returned_to_owner.push(uid);
    }
    Ok(out)
}

/// Plans deleting a companion bot: every non-free item must fit in owner's bag, otherwise
/// the entire delete operation is rejected with zero items moved.
pub fn plan_delete_bot_gear(
    equipped_uids: &[u32],
    free_uids: &HashSet<u32>,
    owner_free_slots: usize,
) -> Result<TransferOutcome, CompanionEquipError> {
    let mut out = TransferOutcome::default();
    for &uid in equipped_uids {
        if free_uids.contains(&uid) {
            out.destroyed_free.push(uid);
        } else {
            out.returned_to_owner.push(uid);
        }
    }
    if out.returned_to_owner.len() > owner_free_slots {
        return Err(CompanionEquipError::OwnerBagFull);
    }
    Ok(out)
}

/// Crash-recovery deduplication: if a UID exists on BOTH the bot and the owner's bag after
/// a mid-transfer server crash, drop it from the owner's bag so strictly one copy remains.
pub fn dedup_crash_owner_bag(owner_bag_uids: &mut Vec<u32>, bot_uids: &HashSet<u32>) -> usize {
    let before = owner_bag_uids.len();
    owner_bag_uids.retain(|uid| !bot_uids.contains(uid));
    before - owner_bag_uids.len()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn equip_and_unequip_preserve_uid_and_destroy_free_gear() {
        let free = HashSet::from([100u32]);
        let weapon = EquipTransferItem {
            uid: 500,
            tradeable: true,
            meets_req: true,
        };

        // Replacing free item 100 destroys it, never returns it to owner
        let eq = plan_equip_from_owner(true, 12.0, &weapon, Some(100), &free, 0).unwrap();
        assert_eq!(eq.equipped_uid, Some(500));
        assert_eq!(eq.destroyed_free, vec![100]);
        assert!(eq.returned_to_owner.is_empty());

        // Unequipping owner item 500 with full bag fails atomically
        assert_eq!(
            plan_unequip_to_owner(true, 12.0, Some(500), &free, 0),
            Err(CompanionEquipError::OwnerBagFull)
        );
        // With space, returns exact same UID 500
        let un = plan_unequip_to_owner(true, 12.0, Some(500), &free, 1).unwrap();
        assert_eq!(un.returned_to_owner, vec![500]);
        assert!(un.destroyed_free.is_empty());
    }

    #[test]
    fn delete_rejects_full_bag_and_crash_dedup_keeps_bot_copy() {
        let free = HashSet::from([1u32]);
        let gear = [1u32, 200u32, 201u32];

        // 2 owner items need 2 slots; 1 slot rejects entire delete
        assert_eq!(
            plan_delete_bot_gear(&gear, &free, 1),
            Err(CompanionEquipError::OwnerBagFull)
        );
        let ok = plan_delete_bot_gear(&gear, &free, 2).unwrap();
        assert_eq!(ok.destroyed_free, vec![1]);
        assert_eq!(ok.returned_to_owner, vec![200, 201]);

        // Crash between two writes leaves UID 200 on both bot & owner -> drop owner copy
        let mut owner_bag = vec![10, 200, 30];
        let bot_uids = HashSet::from([200u32]);
        assert_eq!(dedup_crash_owner_bag(&mut owner_bag, &bot_uids), 1);
        assert_eq!(owner_bag, vec![10, 30]);
    }
}
