//! Snapshot legal PvP targets while the account lock is held. Actions go through normal commands.
use std::collections::HashMap;

use jx_simbot::brain::target_score;

use crate::combat::scene_dist;
use crate::listen::Account;
use crate::player::faction_id;

#[derive(Clone, Copy)]
pub struct PkTarget {
    pub hash: u32,
    pub x: i32,
    pub y: i32,
}

pub fn targets(accounts: &HashMap<String, Account>) -> HashMap<String, PkTarget> {
    let mut out = HashMap::new();
    for (key, bot) in accounts
        .iter()
        .filter_map(|(k, a)| Some((k, a.role.as_ref()?)))
        .filter(|(_, r)| {
            r.is_simbot && r.stats.fight_state != 0 && r.stats.pk_mode != 0 && !r.stats.is_dead()
        })
    {
        let best = accounts
            .iter()
            .filter_map(|(k, a)| Some((k, a.role.as_ref()?)))
            .filter(|(k, r)| {
                *k != key
                    && r.world == bot.world
                    && r.stats.fight_state != 0
                    && !r.stats.is_dead()
                    && crate::pk::relation(bot, r, k) == crate::pk::Relation::Enemy
            })
            .filter_map(|(k, r)| {
                let distance = scene_dist(bot.x, bot.y, r.x, r.y);
                if distance > 600.0 {
                    return None;
                }
                let hp = i64::from(r.stats.life) * 100 / i64::from(r.stats.life_max.max(1));
                let score = target_score(hp, faction_id(&r.stats.faction) == 4, distance);
                Some((score, k, r))
            })
            .min_by(|a, b| a.0.total_cmp(&b.0).then_with(|| a.1.cmp(b.1)));
        if let Some((_, k, r)) = best {
            out.insert(
                key.clone(),
                PkTarget {
                    hash: crate::team::fnv1a(k),
                    x: r.x,
                    y: r.y,
                },
            );
        }
    }
    out
}
