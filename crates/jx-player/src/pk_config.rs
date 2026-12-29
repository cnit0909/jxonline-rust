//! `PKRate.ini` and `PKPunish.txt` configuration types.

use jx_data::{DataRoot, IniFile, TabFile};

/// `NPCCAMP` in `GameDataDef.h`.
pub const CAMP_BEGIN: i32 = 0;
pub const CAMP_FREE: i32 = 4;
pub const CAMP_EVENT: i32 = 6;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Relation {
    None,
    Ally,
    Enemy,
}

pub fn camp_relation(a: i32, b: i32) -> Relation {
    if a == CAMP_EVENT || b == CAMP_EVENT {
        Relation::None
    } else if a == CAMP_BEGIN || b == CAMP_BEGIN {
        Relation::Ally
    } else if a == CAMP_FREE || b == CAMP_FREE || a != b {
        Relation::Enemy
    } else {
        Relation::Ally
    }
}

/// `MAX_DEATH_PUNISH_PK_VALUE`.
pub const MAX_PK_VALUE: i32 = 10;

/// One row of `PKPunish.txt`. All columns are in 1/1000.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Punish {
    pub exp: i32,
    pub money: i32,
    /// Chance of each bag item.
    pub item: i32,
    /// Chance that one worn item falls.
    pub equip: i32,
    /// `死亡掉落经验上限` (`0` = no cap).
    pub max_exp_loss: i32,
}

/// `PKRate.ini` and `PKPunish.txt`.
#[derive(Clone, Debug)]
pub struct PkConfig {
    /// `rate`: damage between players, in percent.
    pub rate: i32,
    pub faction_add: i32,
    pub killer_add: i32,
    pub enmity_add: i32,
    pub be_killed_add: i32,
    pub butcher_pk_exercise: i32,
    pub not_sub_pk_exp_pct: i32,
    pub not_enmity_exp_pct: i32,
    pub not_fight_exp_pct: i32,
    pub punish: [Punish; MAX_PK_VALUE as usize + 1],
}

impl PkConfig {
    pub fn load(root: &DataRoot) -> Self {
        let ini = IniFile::parse(&root.read_text(r"\settings\npc\PKRate.ini").unwrap_or_default());
        let mut punish = [Punish::default(); MAX_PK_VALUE as usize + 1];
        match root.read_text(r"\settings\npc\player\PKPunish.txt") {
            Ok(txt) => {
                let tab = TabFile::parse(&txt);
                for (i, p) in punish.iter_mut().enumerate() {
                    let col = |name| tab.get_int(i + 2, name, 0).clamp(0, 1000);
                    *p = Punish {
                        exp: col("升级经验"),
                        money: col("携带金钱"),
                        item: col("道具物品"),
                        equip: col("身上装备"),
                        max_exp_loss: tab.get_int(i + 2, "死亡掉落经验上限", 0).max(0),
                    };
                }
            }
            Err(err) => eprintln!("PKPunish.txt: {err}"),
        }
        Self {
            rate: ini.get_int("PK", "rate", 20).max(0),
            faction_add: ini.get_int("PK", "FactionPKFaction", 1),
            killer_add: ini.get_int("PK", "KillerPKFaction", 1),
            enmity_add: ini.get_int("PK", "EnmityPK", 2),
            be_killed_add: ini.get_int("PK", "BeKilled", -1),
            butcher_pk_exercise: ini.get_int("PK", "ButcherPKExercise", 1),
            not_sub_pk_exp_pct: ini.get_int("PK", "NotSubPKExpPercent", -50),
            not_enmity_exp_pct: ini.get_int("PK", "NotEnmityExpPercent", -50),
            not_fight_exp_pct: ini.get_int("PK", "NotFightExpPercent", -80),
            punish,
        }
    }

    /// `KNpc::CalcDamage`: damage between players times `rate`. A hit takes at least 1.
    pub fn scale(&self, dmg: i32) -> i32 {
        ((dmg as i64 * self.rate as i64 / 100) as i32).max(1)
    }
}
