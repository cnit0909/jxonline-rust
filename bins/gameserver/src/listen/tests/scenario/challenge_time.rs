//! Headless verification of the SHXT Challenge of Time mission (#540).
use super::*;
use crate::listen::commands;
use std::path::Path;

const NPC: &str = r"\script\missions\challengeoftime\npc\dragonboat_main.lua";
const MATCH: &str = r"\script\missions\challengeoftime\mission_match.lua";
const CLOSE: &str = r"\script\missions\challengeoftime\timer_close.lua";

fn run(sc: &ScenarioWorld, acct: &str, script: &str, func: &str) {
    let now = sc.world.frames.load(Ordering::Relaxed);
    let (out, snap) = commands::run_role_script_arg_at(&sc.world, acct, script, func, 0, now)
        .unwrap_or_else(|e| panic!("{script}::{func}: {e}"));
    let deliveries = {
        let mut accounts = sc.world.accounts.lock().unwrap();
        let role = accounts.get_mut(acct).unwrap().role.as_mut().unwrap();
        role.world = snap.world;
        role.x = snap.x;
        role.y = snap.y;
        role.stats = snap.stats;
        commands::apply_other_script_players_locked(&sc.world, &mut accounts, script, snap.others)
    };
    commands::deliver_other_script_players(&sc.world, deliveries);
    assert!(out.warped.is_none() || out.warped.unwrap().0 > 0);
}

fn setup(level: i32) -> ScenarioWorld {
    let mut sc = ScenarioWorld::from_server_data(53).expect("cần data/server");
    sc.world.loaded_worlds.insert(53, (1000, 1000));
    for id in [464, 480] {
        sc.world.loaded_worlds.insert(id, (1559 * 32, 3226 * 32));
        sc.world.missions.lock().unwrap().open(id, 22);
        commands::run_mission_script_hook(&sc.world, id, MATCH, "InitMission", 0, 0);
    }
    for (i, acct) in ["leader", "mate1", "mate2", "mate3"]
        .into_iter()
        .enumerate()
    {
        sc.spawn_player(PlayerCfg {
            level,
            ..PlayerCfg::new(acct, acct)
        });
        sc.with_role_mut(acct, |r| {
            r.stats.cash = 100_000;
            r.stats.next_exp = 1_000_000_000;
            r.stats.exp = 0;
            r.x = 1024;
            r.y = 1024;
            let mut token = crate::pk::tests::item(100 + i as u32, 6);
            token.detail = 1;
            token.particular = 400;
            token.level = if level >= 90 { 90 } else { 50 };
            r.stats.bag.push(token);
        });
    }
    sc.world
        .teams
        .lock()
        .unwrap()
        .make_for_test("leader", &["mate1", "mate2", "mate3"]);
    sc
}

#[test]
#[cfg_attr(no_server_data, ignore = "cần data/server")]
fn challenge_time_signup_consumes_tokens_and_returns_on_timeout_540() {
    let root =
        jx_data::DataRoot::open(Path::new(env!("CARGO_MANIFEST_DIR")).join("../../data/server"))
            .expect("cần data/server");
    let config = root
        .read_text("script/missions/challengeoftime/include.lua")
        .unwrap();
    let signup_minutes: u64 = config
        .lines()
        .find_map(|line| {
            let (key, value) = line.split_once('=')?;
            (key.trim() == "TIME_SIGNUP")
                .then(|| value.split("--").next().unwrap().trim().parse().ok())
                .flatten()
        })
        .expect("thiếu TIME_SIGNUP");
    assert!(signup_minutes > 0);
    for (level, map) in [(50, 464), (90, 480)] {
        let sc = setup(level);
        run(&sc, "leader", NPC, "dragon_join");
        {
            let accounts = sc.world.accounts.lock().unwrap();
            for acct in ["leader", "mate1", "mate2", "mate3"] {
                let r = accounts[acct].role.as_ref().unwrap();
                assert_eq!(r.world, map, "{acct}, level {level}");
                assert!(!r
                    .stats
                    .bag
                    .iter()
                    .any(|it| (it.genre, it.detail, it.particular) == (6, 1, 400)));
                assert!(
                    !r.stats.death_punish && r.stats.forbid_change_pk && !r.stats.allow_create_team
                );
                assert_eq!(
                    r.stats.cash,
                    if acct == "leader" { 90_000 } else { 100_000 }
                );
            }
        }
        assert_eq!(
            sc.world
                .missions
                .lock()
                .unwrap()
                .get(map, 22)
                .unwrap()
                .count_members(1),
            4
        );
        let close_timer = r"\script\missions\challengeoftime\timer_match.lua";
        assert_eq!(
            sc.world
                .missions
                .lock()
                .unwrap()
                .get(map, 22)
                .unwrap()
                .rest_time(41),
            signup_minutes * 60 * 18
        );
        commands::run_mission_script_hook(&sc.world, map, close_timer, "OnTimer", 0, 0);
        assert_eq!(
            sc.world
                .missions
                .lock()
                .unwrap()
                .get(map, 22)
                .unwrap()
                .rest_time(43),
            1800 * 18
        );
        assert_eq!(
            sc.world
                .missions
                .lock()
                .unwrap()
                .get(map, 22)
                .unwrap()
                .get_value(4),
            2
        );
        commands::run_mission_script_hook(&sc.world, map, CLOSE, "OnTimer", 0, 0);
        assert_eq!(
            sc.world
                .missions
                .lock()
                .unwrap()
                .get(map, 22)
                .unwrap()
                .count_members(1),
            0
        );
        assert!(!sc.world.npcs.lock().unwrap().iter().any(|n| n.world == map));
        let accounts = sc.world.accounts.lock().unwrap();
        for acct in ["leader", "mate1", "mate2", "mate3"] {
            let r = accounts[acct].role.as_ref().unwrap();
            assert_eq!((r.world, r.x, r.y), (53, 1024, 1024), "{acct}");
            assert!(
                !r.stats.forbid_change_pk && r.stats.death_punish && r.stats.allow_create_team,
                "{acct}"
            );
        }
    }
}

#[test]
#[cfg_attr(no_server_data, ignore = "cần data/server")]
fn challenge_time_all_waves_award_and_finish_540() {
    const DEATH: &str = r"\script\missions\challengeoftime\npc_death.lua";
    for (level, map) in [(50, 464), (90, 480)] {
        let sc = setup(level);
        run(&sc, "leader", NPC, "dragon_join");
        commands::run_mission_script_hook(
            &sc.world,
            map,
            r"\script\missions\challengeoftime\timer_match.lua",
            "OnTimer",
            0,
            0,
        );
        let mut first_exp = None;
        for wave in 1..=28 {
            let count = {
                let mgr = sc.world.missions.lock().unwrap();
                let mission = mgr.get(map, 22).unwrap();
                assert_eq!(mission.get_value(1), wave);
                mission.get_value(2)
            };
            assert!(count > 0, "đợt {wave}, cấp {level} phải sinh quái");
            // Simulate the last surviving NPC dying after the rest of this wave.
            let old_npcs = {
                let npcs = sc.world.npcs.lock().unwrap();
                npcs.iter()
                    .filter(|n| n.world == map)
                    .map(|n| n.id)
                    .collect::<std::collections::HashSet<_>>()
            };
            let last_npc = *old_npcs.iter().next().expect("quái của đợt");
            {
                let mut mgr = sc.world.missions.lock().unwrap();
                mgr.get_mut(map, 22).unwrap().set_value(2, 1);
                mgr.set_world_value(map, 2, 1);
            }
            let before = {
                let accounts = sc.world.accounts.lock().unwrap();
                ["leader", "mate1"].map(|a| accounts[a].role.as_ref().unwrap().stats.exp)
            };
            commands::run_mission_player_hook(
                &sc.world,
                map,
                DEATH,
                "OnDeath",
                "leader",
                crate::team::fnv1a("leader"),
                &[last_npc as i64],
                0,
                0,
            );
            sc.world
                .npcs
                .lock()
                .unwrap()
                .retain(|n| !old_npcs.contains(&n.id));
            if wave == 1 {
                let accounts = sc.world.accounts.lock().unwrap();
                let after =
                    ["leader", "mate1"].map(|a| accounts[a].role.as_ref().unwrap().stats.exp);
                first_exp = Some((after[0] - before[0], after[1] - before[1]));
            }
        }
        let (leader, member) = first_exp.unwrap();
        assert!(member > 0, "exp đợt đầu: {leader}, {member}");
        assert_eq!(leader * 5, member * 6, "đội trưởng +20%");
        assert_eq!(
            member,
            if level >= 90 { 40_000 } else { 15_000 },
            "hệ số cao cấp"
        );
        let accounts = sc.world.accounts.lock().unwrap();
        for acct in ["leader", "mate1", "mate2", "mate3"] {
            assert_eq!(accounts[acct].role.as_ref().unwrap().world, 53, "{acct}");
        }
    }
}

#[test]
#[cfg_attr(no_server_data, ignore = "cần data/server")]
fn challenge_time_death_and_leave_restore_flags_540() {
    let mut sc = setup(50);
    sc.world.loaded_worlds.insert(11, (3207 * 32, 4978 * 32));
    run(&sc, "leader", NPC, "dragon_join");
    commands::run_mission_player_hook(
        &sc.world,
        464,
        r"\script\missions\challengeoftime\player_death.lua",
        "OnDeath",
        "mate1",
        crate::team::fnv1a("mate1"),
        &[0],
        0,
        0,
    );
    commands::trigger_mission_on_leave_world(&sc.world, "mate2", 464, 0);
    let accounts = sc.world.accounts.lock().unwrap();
    for acct in ["mate1", "mate2"] {
        let r = accounts[acct].role.as_ref().unwrap();
        assert!(
            !r.stats.forbid_change_pk && r.stats.death_punish && r.stats.allow_create_team,
            "{acct}"
        );
        assert_eq!(r.stats.tasks.get(&1505).copied().unwrap_or(0), 0);
    }
    assert_eq!(accounts["mate1"].role.as_ref().unwrap().world, 11);
    assert_eq!(
        sc.world
            .missions
            .lock()
            .unwrap()
            .get(464, 22)
            .unwrap()
            .count_members(1),
        2
    );
}
