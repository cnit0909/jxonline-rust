//! What a pack can do with its own scripts and with people that it places.

use super::*;
use jx_data::Layer;

const KILL_LEVEL: &str = r"\script\task\tollgate\killer\kill_level.lua";

/// The original data with these files on top of it.
struct PackFiles(std::path::PathBuf);

impl PackFiles {
    fn new(test: &str, files: &[(&str, &str)]) -> Self {
        let dir = std::env::temp_dir().join(format!("jx-pack-scripts-{test}-{}", std::process::id()));
        for (path, text) in files {
            let path = dir.join(path);
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            std::fs::write(path, text).unwrap();
        }
        Self(dir)
    }

    fn world(&self) -> ScenarioWorld {
        let world = ScenarioWorld::from_server_data(53).expect("data/server");
        let data = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../data/server");
        let layers = [self.0.clone(), data].map(|dir| Layer { dir, ..Default::default() });
        *world.world.root.lock().unwrap() = DataRoot::open_layers(layers.into()).unwrap();
        world
    }
}

impl Drop for PackFiles {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn death(script: &str) -> NpcDeathEvent {
    NpcDeathEvent {
        acct: "p1".into(),
        npc_id: 77,
        exp: 0,
        hp_max: 1000,
        npc_level: 25,
        npc_elite: 0,
        npc_name: "Trác Lãnh Cầm".into(),
        npc_world: 53,
        npc_x: 1000,
        npc_y: 1000,
        has_drops: false,
        drop_rate_file: String::new(),
        treasure: 0,
        series: 2,
        script: script.into(),
        prev_temps: [0; 3],
        damage_records: Vec::new(),
    }
}

fn with_role<T>(world: &World, look: impl FnOnce(&mut Role) -> T) -> T {
    look(world.accounts.lock().unwrap().get_mut("p1").unwrap().role.as_mut().unwrap())
}

#[test]
#[cfg_attr(no_server_data, ignore = "cần data/server")]
fn an_item_from_a_death_script_goes_into_the_bag() {
    let give = "function OnDeath(npc)\n\tSetTask(9100, npc)\n\tAddItem(6, 1, 399, 20, 0, 0)\n\tMsg2Player(\"xong\")\nend\n";
    let files = PackFiles::new("death", &[("script/give.lua", give)]);
    let mut scenario = files.world();
    scenario.spawn_player(PlayerCfg::new("p1", "Binh"));

    let (messages, _) = run_ondeath_script(&scenario.world, &death(r"\script\give.lua"));
    assert_eq!(messages, ["xong"]);
    with_role(&scenario.world, |role| {
        assert_eq!(role.stats.tasks.get(&9100), Some(&77), "the script knows which NPC died");
        assert!(role.stats.bag.iter().any(|item| (item.genre, item.detail, item.particular) == (6, 1, 399)));
        let mut out = String::new();
        flush_pending(role, &scenario.world.player_tables, &mut out);
        assert!(out.contains("inv_end\n"), "the player sees the item: {out}");
    });
}

/// The original script compares the number of the boss with the number of the hunt.
#[test]
#[cfg_attr(no_server_data, ignore = "cần data/server")]
fn the_original_script_of_a_hunted_boss_gets_its_number() {
    let files = PackFiles::new("boss", &[("script/none.lua", "")]);
    for (number, counted) in [(1, 1), (2, 0)] {
        let mut scenario = files.world();
        scenario.spawn_player(PlayerCfg::new("p1", "Binh"));
        with_role(&scenario.world, |role| role.stats.tasks.insert(1082, 1));
        let mut params = [0; 11];
        params[1] = number;
        scenario.world.npc_script_params.lock().unwrap().insert(77, params);
        run_ondeath_script(&scenario.world, &death(KILL_LEVEL));
        let kills = with_role(&scenario.world, |role| role.stats.tasks.get(&1217).copied().unwrap_or(0));
        assert_eq!(kills, counted, "boss {number} in hunt 1");
    }
}

#[test]
fn a_placed_person_brings_its_number() {
    let spawn = |param| crate::region::NpcSpawn {
        template: 0,
        x: 0,
        y: 0,
        special: false,
        name: String::new(),
        level: 1,
        cur_frame: 0,
        kind: 0,
        script: String::new(),
        param,
    };
    let map = |id, npcs| LoadedMap {
        id,
        folder: String::new(),
        indoor: false,
        cells: 0,
        npcs,
        objs: Vec::new(),
        spawn_x: 0,
        spawn_y: 0,
        obstacles: Default::default(),
        real_regions: Default::default(),
        traps: Default::default(),
    };
    let maps = [map(1, vec![spawn(0), spawn(141)]), map(2, vec![spawn(7)])];
    let root = DataRoot::open(env!("CARGO_MANIFEST_DIR")).unwrap();
    let npcs = build_npcs(&root, &maps, &NpcTemplateTable::default());
    let params = placed_params(&maps, &npcs);
    assert_eq!(npcs.iter().map(|npc| params.get(&npc.id).map(|p| p[1])).collect::<Vec<_>>(), [None, Some(141), Some(7)]);
}

#[test]
#[cfg_attr(no_server_data, ignore = "cần data/server")]
fn the_script_of_a_pack_runs_each_time_a_character_comes_in() {
    let enter = "function main()\n\tif GetTask(9100) == 0 then\n\t\tAddItem(6, 1, 399, 20, 0, 0)\n\tend\n\
                 \tSetTask(9100, GetTask(9100) + 1)\n\tMsg2Player(\"chào\")\nend\n";
    let files = PackFiles::new("enter", &[("script/enter_game.lua", enter)]);
    let scenario = files.world();
    for (session, times) in [(1, 1), (2, 2)] {
        let reply = enter_role(&scenario.world, "p1", "Binh", session);
        assert!(reply.starts_with("ok Binh "), "{reply}");
        with_role(&scenario.world, |role| {
            assert_eq!(role.stats.tasks.get(&9100), Some(&times));
            let gifts = role.stats.bag.iter().filter(|item| (item.genre, item.particular) == (6, 399)).count();
            assert_eq!(gifts, 1, "the script gives it only the first time");
            assert!(role.pending_events.iter().any(|line| line == "msg chào"), "{:?}", role.pending_events);
            role.pending_events.clear();
        });
    }
}
