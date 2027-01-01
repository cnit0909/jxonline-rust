//! Social system (`KPlayerChat` `0x081de710..0x081df780`, `CChatFriendTeam` `0x081de7b0`):
//! mutual friends, custom friend groups, sworn brothers, PK enemies (`KPlayer::PkPunish` `0x080cd5f9`
//! -> `KPlayerChat::MakeEnemy` `0x081de8e0`), blacklist, online/offline notifications, and invisible mode.

use std::collections::{HashMap, HashSet, VecDeque};

use jx_role::{FriendEntry, OfflineWhisper, SocialData, MAX_OFFLINE_WHISPERS};

/// Default friend group name (`KPlayerChat::Release` `0x081de8c7`, SHXT `"Hảo hữu"`).
pub const DEFAULT_FRIEND_GROUP: &str = "Hảo hữu";

use crate::listen::{Account, Role};

/// Circular pending invite buffer size (`KPlayer::ChatTransmitApplyAddFriend` `0x080c4450`,
/// `KPlayer::ChatAddFriend` `0x080c2bc0`: 10 slots at `KPlayer + 0x25cf0`, cursor at `+0x25d18`).
pub const MAX_PENDING_FRIEND_INVITES: usize = 10;
/// Maximum number of custom friend groups (`CChatFriendTeam`).
pub const MAX_FRIEND_GROUPS: usize = 10;
/// Maximum group name length in bytes.
pub const MAX_GROUP_NAME_BYTES: usize = 32;
/// Maximum entries per social list.
pub const MAX_SOCIAL_ENTRIES: usize = 200;

/// Session-scoped social runtime state stored on `World`.
#[derive(Default, Debug)]
pub(crate) struct SocialRuntime {
    /// Outgoing pending friend invites keyed by inviter role name.
    /// Each inviter holds a 10-slot FIFO ring buffer of target role names (`0x080c4486..0x080c44b7`).
    pub pending_invites: HashMap<String, VecDeque<String>>,
    /// Offline mutual-delete queue: `target_role_name -> Vec<remover_role_name>`.
    /// Applied when `target_role_name` next logs in.
    pub pending_deletes: HashMap<String, Vec<String>>,
    /// Known non-simbot role names (with their last known blacklist) for in-memory offline whispers
    /// when running without Goddess (`#754`).
    pub known_roles: HashMap<String, Vec<String>>,
    /// In-memory offline whisper queue fallback (`recipient_role_name -> FIFO messages`).
    pub pending_whispers: HashMap<String, VecDeque<OfflineWhisper>>,
}

impl SocialRuntime {
    /// Records an outgoing invite `inviter -> target` in the inviter's 10-slot ring buffer.
    /// Evicts the oldest slot if full (matching `idx = (idx + 1) % 10` at `0x080c448d..0x080c44b7`).
    pub fn record_invite(&mut self, inviter: &str, target: &str) {
        let ring = self.pending_invites.entry(inviter.to_string()).or_default();
        if let Some(pos) = ring.iter().position(|n| n == target) {
            ring.remove(pos);
        }
        while ring.len() >= MAX_PENDING_FRIEND_INVITES {
            ring.pop_front();
        }
        ring.push_back(target.to_string());
    }

    /// Consumes a pending invite `inviter -> target` if present (`KPlayer::ChatAddFriend` `0x080c2bc0`).
    pub fn take_invite(&mut self, inviter: &str, target: &str) -> bool {
        let Some(ring) = self.pending_invites.get_mut(inviter) else {
            return false;
        };
        if let Some(pos) = ring.iter().position(|n| n == target) {
            ring.remove(pos);
            if ring.is_empty() {
                self.pending_invites.remove(inviter);
            }
            true
        } else {
            false
        }
    }

    /// Clears all pending invites sent by or targeting `role_name` on disconnect.
    pub fn clear_for_disconnect(&mut self, role_name: &str) {
        self.pending_invites.remove(role_name);
        self.pending_invites.retain(|_, ring| {
            ring.retain(|t| t != role_name);
            !ring.is_empty()
        });
    }

    /// Queues an offline friend deletion so `offline_target` removes `remover` on next login.
    pub fn queue_offline_delete(&mut self, offline_target: &str, remover: &str) {
        let list = self
            .pending_deletes
            .entry(offline_target.to_string())
            .or_default();
        if !list.iter().any(|n| n == remover) {
            list.push(remover.to_string());
        }
    }

    /// Applies any queued offline deletions to `social` when `role_name` logs in.
    /// Returns true if `social` was modified.
    pub fn apply_pending_deletes(&mut self, role_name: &str, social: &mut SocialData) -> bool {
        let Some(removers) = self.pending_deletes.remove(role_name) else {
            return false;
        };
        let mut changed = false;
        for rem in removers {
            if remove_friend(social, &rem) {
                changed = true;
            }
        }
        changed
    }

    /// Drops any stale queued delete when two players re-add each other as friends.
    pub fn clear_pending_delete_pair(&mut self, a: &str, b: &str) {
        if let Some(list) = self.pending_deletes.get_mut(a) {
            list.retain(|n| n != b);
            if list.is_empty() {
                self.pending_deletes.remove(a);
            }
        }
        if let Some(list) = self.pending_deletes.get_mut(b) {
            list.retain(|n| n != a);
            if list.is_empty() {
                self.pending_deletes.remove(b);
            }
        }
    }

    /// Remembers a known non-simbot role name and its current blacklist for offline whisper lookup.
    pub fn record_known_role(&mut self, role_name: &str, blacklist: &[String]) {
        if !role_name.is_empty() {
            self.known_roles.insert(role_name.to_string(), blacklist.to_vec());
        }
    }

    /// Resolves a target query (exact or space-decoded) against known offline roles.
    pub fn resolve_known_role(&self, query: &str) -> Option<(String, &[String])> {
        let q = query.trim();
        if let Some(bl) = self.known_roles.get(q) {
            return Some((q.to_string(), bl.as_slice()));
        }
        let decoded = decode_wire_token(q);
        self.known_roles
            .get(&decoded)
            .map(|bl| (decoded, bl.as_slice()))
    }

    /// Queues an offline whisper in memory (FIFO, capped at `MAX_OFFLINE_WHISPERS`).
    pub fn queue_offline_whisper(&mut self, to: &str, from: &str, text: &str) {
        let q = self.pending_whispers.entry(to.to_string()).or_default();
        while q.len() >= MAX_OFFLINE_WHISPERS {
            q.pop_front();
        }
        q.push_back(OfflineWhisper {
            from: from.to_string(),
            text: text.to_string(),
        });
    }

    /// Drains all in-memory queued offline whispers for `role_name`.
    pub fn take_offline_whispers(&mut self, role_name: &str) -> Vec<OfflineWhisper> {
        self.pending_whispers
            .remove(role_name)
            .map(|q| q.into_iter().collect())
            .unwrap_or_default()
    }
}

/// Encodes a display/group name for space-delimited wire protocol lines.
pub fn wire_token(s: &str) -> String {
    s.trim().replace(' ', "_")
}

/// Decodes a wire token back to display text.
pub fn decode_wire_token(s: &str) -> String {
    s.trim().replace('_', " ")
}

/// `KPlayerChat::CheckExist` (`0x081de710`): checks whether `name` is in `social.friends`.
pub fn is_friend(social: &SocialData, name: &str) -> bool {
    social.friends.iter().any(|f| f.name == name)
}

pub fn is_brother(social: &SocialData, name: &str) -> bool {
    social.brothers.iter().any(|n| n == name)
}

pub fn is_enemy(social: &SocialData, name: &str) -> bool {
    social.enemies.iter().any(|n| n == name)
}

pub fn is_blacklisted(social: &SocialData, name: &str) -> bool {
    social.blacklist.iter().any(|n| n == name)
}

/// Returns `true` if `target_social` blocks whispers or friend invites from `sender_name`.
pub fn blocks_communication(target_social: &SocialData, sender_name: &str) -> bool {
    is_blacklisted(target_social, sender_name)
}

/// `KPlayerRelationMgr::RelationTransform` (`s3relay_y`, `0x080efb06`):
/// Friend (`1`), Brother (`2`), and Mate (`3`) cannot transition to Enemy (`4`).
pub fn is_close_relation(stats: &crate::player::CharacterStats, name: &str) -> bool {
    is_friend(&stats.social, name)
        || is_brother(&stats.social, name)
        || (!stats.mate_name.is_empty() && stats.mate_name == name)
}

/// Adds `name` to `social.friends` in `group` (`KPlayerChat::AddFriendData` `0x081deee0`).
/// Returns `Ok(true)` if inserted, `Ok(false)` if already present, `Err("friends_full")` if at cap.
/// Matches `KPlayerRelationMgr::RelationTransform` (`0x080efb06`): becoming friends overwrites any
/// prior Enemy relation (`remove_enemy`).
pub fn add_friend(social: &mut SocialData, name: &str, group: &str) -> Result<bool, &'static str> {
    if is_friend(social, name) {
        return Ok(false);
    }
    if social.friends.len() >= MAX_SOCIAL_ENTRIES {
        return Err("friends_full");
    }
    let grp = if group.is_empty() || (group != DEFAULT_FRIEND_GROUP && !social.groups.iter().any(|g| g == group)) {
        DEFAULT_FRIEND_GROUP
    } else {
        group
    };
    remove_enemy(social, name);
    social.friends.push(FriendEntry {
        name: name.to_string(),
        group: grp.to_string(),
    });
    Ok(true)
}

/// Removes `name` from `social.friends` (`KPlayerChat::DeleteFriendData` `0x081df2a0`).
pub fn remove_friend(social: &mut SocialData, name: &str) -> bool {
    let before = social.friends.len();
    social.friends.retain(|f| f.name != name);
    social.friends.len() != before
}

fn valid_group_name(name: &str) -> Result<String, &'static str> {
    let trimmed = name.trim();
    if trimmed.is_empty() || trimmed.len() > MAX_GROUP_NAME_BYTES || trimmed.contains('\n') || trimmed.contains('\r') {
        return Err("bad_group_name");
    }
    if trimmed == DEFAULT_FRIEND_GROUP {
        return Err("default_group");
    }
    Ok(trimmed.to_string())
}

/// Creates a custom friend group (`CChatFriendTeam`).
pub fn add_group(social: &mut SocialData, group: &str) -> Result<(), &'static str> {
    let grp = valid_group_name(group)?;
    if social.groups.iter().any(|g| g == &grp) {
        return Err("group_exists");
    }
    if social.groups.len() >= MAX_FRIEND_GROUPS {
        return Err("groups_full");
    }
    social.groups.push(grp);
    Ok(())
}

/// Renames an existing custom friend group and updates member entries in that group.
pub fn rename_group(social: &mut SocialData, old_group: &str, new_group: &str) -> Result<(), &'static str> {
    let old = old_group.trim();
    if old == DEFAULT_FRIEND_GROUP {
        return Err("default_group");
    }
    let new = valid_group_name(new_group)?;
    if social.groups.iter().any(|g| g == &new) {
        return Err("group_exists");
    }
    let Some(slot) = social.groups.iter_mut().find(|g| g.as_str() == old) else {
        return Err("group_not_found");
    };
    *slot = new.clone();
    for f in &mut social.friends {
        if f.group == old {
            f.group = new.clone();
        }
    }
    Ok(())
}

/// Deletes a custom friend group and moves its members back to `"Hảo hữu"`.
pub fn delete_group(social: &mut SocialData, group: &str) -> Result<(), &'static str> {
    let grp = group.trim();
    if grp == DEFAULT_FRIEND_GROUP {
        return Err("default_group");
    }
    let before = social.groups.len();
    social.groups.retain(|g| g != grp);
    if social.groups.len() == before {
        return Err("group_not_found");
    }
    for f in &mut social.friends {
        if f.group == grp {
            f.group = DEFAULT_FRIEND_GROUP.to_string();
        }
    }
    Ok(())
}

/// Moves an existing friend into `group` (either `"Hảo hữu"` or a custom group in `social.groups`).
pub fn move_friend_to_group(social: &mut SocialData, friend_name: &str, group: &str) -> Result<(), &'static str> {
    let grp = group.trim();
    if grp != DEFAULT_FRIEND_GROUP && !social.groups.iter().any(|g| g == grp) {
        return Err("group_not_found");
    }
    let Some(entry) = social.friends.iter_mut().find(|f| f.name == friend_name) else {
        return Err("friend_not_found");
    };
    entry.group = grp.to_string();
    Ok(())
}

/// Adds `target` to `social.blacklist`. Returns `Ok(true)` if added, `Ok(false)` if already present.
pub fn add_blacklist(social: &mut SocialData, target: &str) -> Result<bool, &'static str> {
    if is_blacklisted(social, target) {
        return Ok(false);
    }
    if social.blacklist.len() >= MAX_SOCIAL_ENTRIES {
        return Err("blacklist_full");
    }
    social.blacklist.push(target.to_string());
    Ok(true)
}

/// Removes `target` from `social.blacklist`.
pub fn remove_blacklist(social: &mut SocialData, target: &str) -> bool {
    let before = social.blacklist.len();
    social.blacklist.retain(|n| n != target);
    social.blacklist.len() != before
}

/// Adds `target` to `social.enemies` (`KPlayerChat::MakeEnemy` `0x081de8e0`).
/// Matches `KPlayerRelationMgr::RelationTransform` (`s3relay_y`, `0x080efb06`): refuses to
/// downgrade an existing Friend or Brother into an Enemy.
pub fn add_enemy(social: &mut SocialData, target: &str) -> bool {
    if target.is_empty() || is_enemy(social, target) || is_friend(social, target) || is_brother(social, target) {
        return false;
    }
    if social.enemies.len() >= MAX_SOCIAL_ENTRIES {
        social.enemies.remove(0);
    }
    social.enemies.push(target.to_string());
    true
}

/// Removes `target` from `social.enemies`.
pub fn remove_enemy(social: &mut SocialData, target: &str) -> bool {
    let before = social.enemies.len();
    social.enemies.retain(|n| n != target);
    social.enemies.len() != before
}

/// `KPlayer::PkPunish` (`0x080cd5f9`) -> `KPlayerChat::MakeEnemy(victim, killer)` (`0x081de8e0`):
/// when `victim` is killed in PK by player `killer`, adds `killer` to `victim`'s enemy list
/// unless `killer` is already a Friend, Brother, or Mate (`KPlayerRelationMgr::RelationTransform`
/// `0x080efb06` in `s3relay_y`).
pub(crate) fn make_enemy_on_pk_death(
    accounts: &mut HashMap<String, Account>,
    victim_acct: &str,
    killer_acct: &str,
) {
    if victim_acct == killer_acct {
        return;
    }
    let Some(killer_name) = accounts
        .get(killer_acct)
        .and_then(|a| a.role.as_ref())
        .filter(|r| !r.is_simbot)
        .map(|r| r.name.clone())
    else {
        return;
    };
    let Some(victim) = accounts
        .get_mut(victim_acct)
        .and_then(|a| a.role.as_mut())
        .filter(|r| !r.is_simbot)
    else {
        return;
    };
    if victim.name == killer_name || is_close_relation(&victim.stats, &killer_name) {
        return;
    }
    if add_enemy(&mut victim.stats.social, &killer_name) {
        victim.stat_dirty = true;
        victim
            .pending_events
            .push(format!("enemy_added {}", wire_token(&killer_name)));
        victim
            .pending_msgs
            .push(format!("{killer_name} đã bị ghi vào danh sách cừu nhân của bạn!"));
    }
}

/// Collects the set of visible online non-simbot role names (`!role.stats.social.invisible`).
pub(crate) fn visible_online_names(accounts: &HashMap<String, Account>) -> HashSet<String> {
    accounts
        .values()
        .filter_map(|a| a.role.as_ref())
        .filter(|r| !r.is_simbot && !r.stats.social.invisible)
        .map(|r| r.name.clone())
        .collect()
}

/// Formats `KPlayerChat::SyncFriendData` (`0x081df3f0`) snapshot lines for `me`.
pub(crate) fn format_sync_lines(me: &Role, accounts: &HashMap<String, Account>) -> Vec<String> {
    let online = visible_online_names(accounts);
    let social = &me.stats.social;
    let mut lines = Vec::new();
    lines.push(format!("friend_sync_begin {}", if social.invisible { 1 } else { 0 }));
    for g in &social.groups {
        lines.push(format!("friend_group {}", wire_token(g)));
    }
    for f in &social.friends {
        let on = if online.contains(&f.name) { 1 } else { 0 };
        lines.push(format!(
            "friend_entry friend {} {} {}",
            wire_token(&f.name),
            wire_token(&f.group),
            on
        ));
    }
    for b in &social.brothers {
        let on = if online.contains(b) { 1 } else { 0 };
        lines.push(format!("friend_entry brother {} - {}", wire_token(b), on));
    }
    if !me.stats.mate_name.is_empty() {
        let on = if online.contains(&me.stats.mate_name) { 1 } else { 0 };
        lines.push(format!(
            "friend_entry mate {} - {}",
            wire_token(&me.stats.mate_name),
            on
        ));
    }
    for e in &social.enemies {
        let on = if online.contains(e) { 1 } else { 0 };
        lines.push(format!("friend_entry enemy {} - {}", wire_token(e), on));
    }
    for bl in &social.blacklist {
        lines.push(format!("friend_entry blacklist {} - 0", wire_token(bl)));
    }
    lines.push("friend_sync_end".to_string());
    lines
}

/// `KPlayer::ChatFriendOnLine` (`0x080c5aa0`) / `KPlayerChat::OffLine` (`0x081df540`):
/// notifies all online players who have `my_name` in their friends/brothers/enemies/mate list.
pub(crate) fn notify_presence_change(
    accounts: &mut HashMap<String, Account>,
    my_acct: &str,
    my_name: &str,
    online: bool,
) {
    let token = wire_token(my_name);
    let ev = if online {
        format!("friend_online {token}")
    } else {
        format!("friend_offline {token}")
    };
    let msg = if online {
        format!("{my_name} lên mạng rồi!")
    } else {
        format!("{my_name} rời mạng rồi!")
    };
    for (acct_name, acct) in accounts.iter_mut() {
        if acct_name == my_acct {
            continue;
        }
        let Some(other) = acct.role.as_mut().filter(|r| !r.is_simbot) else {
            continue;
        };
        let s = &other.stats.social;
        let tracks_me = is_friend(s, my_name)
            || is_brother(s, my_name)
            || is_enemy(s, my_name)
            || other.stats.mate_name == my_name;
        if tracks_me {
            other.pending_events.push(ev.clone());
            other.pending_msgs.push(msg.clone());
        }
    }
}

/// Resolves an online non-simbot account key by exact role name, wire name, or numeric `fnv1a(acct)` id.
pub(crate) fn find_online_player_acct(
    accounts: &HashMap<String, Account>,
    query: &str,
    exclude_acct: &str,
) -> Option<(String, String)> {
    let q = query.trim();
    if q.is_empty() {
        return None;
    }
    if let Ok(uid) = q.parse::<u32>() {
        for (acct_name, acct) in accounts {
            if acct_name == exclude_acct {
                continue;
            }
            let Some(r) = acct.role.as_ref().filter(|r| !r.is_simbot) else {
                continue;
            };
            if crate::team::fnv1a(acct_name) == uid {
                return Some((acct_name.clone(), r.name.clone()));
            }
        }
    }
    let decoded = decode_wire_token(q);
    for (acct_name, acct) in accounts {
        if acct_name == exclude_acct {
            continue;
        }
        let Some(r) = acct.role.as_ref().filter(|r| !r.is_simbot) else {
            continue;
        };
        if r.name == q || r.name == decoded {
            return Some((acct_name.clone(), r.name.clone()));
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pending_invite_ring_evicts_oldest_after_ten_slots_727() {
        let mut rt = SocialRuntime::default();
        for i in 1..=10 {
            rt.record_invite("Alice", &format!("P{i}"));
        }
        // 11th invite evicts P1 (`KPlayer::ChatTransmitApplyAddFriend` 0x080c448d..0x080c44b7).
        rt.record_invite("Alice", "P11");
        assert!(!rt.take_invite("Alice", "P1"), "oldest slot must be evicted after 10");
        assert!(rt.take_invite("Alice", "P2"));
        assert!(rt.take_invite("Alice", "P11"));
        // Consumed invite cannot be accepted twice.
        assert!(!rt.take_invite("Alice", "P11"));
    }

    #[test]
    fn custom_groups_rename_delete_and_move_friend_727() {
        let mut s = SocialData::default();
        assert_eq!(add_group(&mut s, DEFAULT_FRIEND_GROUP), Err("default_group"));
        assert!(add_group(&mut s, "HuynhDe").is_ok());
        assert_eq!(add_group(&mut s, "HuynhDe"), Err("group_exists"));

        assert_eq!(add_friend(&mut s, "Bob", DEFAULT_FRIEND_GROUP), Ok(true));
        assert_eq!(add_friend(&mut s, "Bob", "HuynhDe"), Ok(false)); // CheckExist dedup
        assert!(move_friend_to_group(&mut s, "Bob", "HuynhDe").is_ok());
        assert_eq!(s.friends[0].group, "HuynhDe");

        assert!(rename_group(&mut s, "HuynhDe", "ChiCot").is_ok());
        assert_eq!(s.groups, vec!["ChiCot"]);
        assert_eq!(s.friends[0].group, "ChiCot");

        // Deleting a group moves its friends back to default `"Hảo hữu"`.
        assert!(delete_group(&mut s, "ChiCot").is_ok());
        assert!(s.groups.is_empty());
        assert_eq!(s.friends[0].group, DEFAULT_FRIEND_GROUP);
    }

    #[test]
    fn blacklist_and_enemy_helpers_work_727() {
        let mut s = SocialData::default();
        assert!(!blocks_communication(&s, "Troll"));
        assert_eq!(add_blacklist(&mut s, "Troll"), Ok(true));
        assert_eq!(add_blacklist(&mut s, "Troll"), Ok(false));
        assert!(blocks_communication(&s, "Troll"));
        assert!(remove_blacklist(&mut s, "Troll"));
        assert!(!blocks_communication(&s, "Troll"));

        assert!(add_enemy(&mut s, "Killer"));
        assert!(!add_enemy(&mut s, "Killer"));
        assert!(is_enemy(&s, "Killer"));
        assert!(remove_enemy(&mut s, "Killer"));
        assert!(!is_enemy(&s, "Killer"));
    }

    #[test]
    fn relation_transform_preserves_close_relations_and_upgrades_enemy_806() {
        let mut s = SocialData::default();
        assert_eq!(add_friend(&mut s, "BanBe", DEFAULT_FRIEND_GROUP), Ok(true));
        s.brothers.push("HuynhDe".into());

        // `KPlayerRelationMgr::RelationTransform` (`0x080efb06`): Friend/Brother cannot become Enemy.
        assert!(!add_enemy(&mut s, "BanBe"));
        assert!(!add_enemy(&mut s, "HuynhDe"));
        assert!(is_friend(&s, "BanBe"));
        assert!(is_brother(&s, "HuynhDe"));
        assert!(!is_enemy(&s, "BanBe"));
        assert!(!is_enemy(&s, "HuynhDe"));

        // Stranger becomes Enemy; becoming friends later replaces Enemy with Friend.
        assert!(add_enemy(&mut s, "NguoiLa"));
        assert!(is_enemy(&s, "NguoiLa"));
        assert_eq!(add_friend(&mut s, "NguoiLa", DEFAULT_FRIEND_GROUP), Ok(true));
        assert!(is_friend(&s, "NguoiLa"));
        assert!(!is_enemy(&s, "NguoiLa"));
    }
}
