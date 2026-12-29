//! A world with late maps is the same as a world that read all maps at the start.

use super::*;

/// Towns with gates, a wild map and a cave.
const MAPS: [i32; 4] = [53, 1, 21, 22];

fn world(late: bool) -> Arc<World> {
    let data = concat!(env!("CARGO_MANIFEST_DIR"), "/../../data/server");
    let (root, start, ..) = crate::open_data(data, None).unwrap();
    let (slots, tables) = crate::find_maps(&root, Some(&MAPS));
    let maps = if late {
        slots.iter().filter_map(crate::region::closed_map).collect()
    } else {
        crate::load_maps(&root, &slots)
    };
    build_world(root, &maps, late.then_some(slots), start, Modules::of_pack(&[]).unwrap(), tables, None, None)
}

/// What a player can see of the people of a map, and the numbers of their scripts.
fn people(world: &World, map: i32) -> Vec<String> {
    let npcs = world.npcs.lock().unwrap();
    let params = world.npc_script_params.lock().unwrap();
    let of_map = npcs.iter().filter(|npc| npc.world == map);
    let mut people: Vec<_> = of_map
        .map(|n| format!("{} {} {} {} {} {} {:?}", n.name, n.template, n.level, n.x, n.y, n.hp_max, params.get(&n.id)))
        .collect();
    people.sort();
    people
}

#[test]
#[cfg_attr(no_server_data, ignore = "cần data/server")]
fn a_late_map_is_the_same_as_a_map_of_the_start() {
    let (full, late) = (world(false), world(true));
    let maps = late.late_maps.as_ref().unwrap();
    assert!(full.late_maps.is_none());
    assert_eq!(late.loaded_worlds, full.loaded_worlds);
    assert_eq!(late.indoor_worlds, full.indoor_worlds);
    assert_eq!(late.toggle_gate_tids, full.toggle_gate_tids);
    assert_eq!((late.spawn_world, late.spawn_x, late.spawn_y), (full.spawn_world, full.spawn_x, full.spawn_y));
    assert!(late.npcs.lock().unwrap().is_empty());
    assert!(!maps.is_open(53), "nothing is read before a player needs it");

    let mut scenario = ScenarioWorld::from_server_data(53).unwrap();
    scenario.spawn_player(PlayerCfg::new("p1", "Binh"));
    *late.accounts.lock().unwrap() = std::mem::take(&mut *scenario.world.accounts.lock().unwrap());

    for map in MAPS {
        late.accounts.lock().unwrap().get_mut("p1").unwrap().role.as_mut().unwrap().world = map;
        people_late_maps(&late);
        assert!(maps.is_open(map));
        let come = people(&late, map);
        assert!(!come.is_empty(), "map {map}");
        assert_eq!(come, people(&full, map), "map {map}");
        people_late_maps(&late);
        assert_eq!(people(&late, map).len(), come.len(), "the people come only once");
        let objs = |world: &World| world.objs_of(map).map(|o| (o.x, o.y, o.data_id, o.script.clone())).collect::<Vec<_>>();
        assert_eq!(objs(&late), objs(&full), "map {map}");
        assert_eq!(late.safe_zones.get(&map), full.safe_zones.get(&map), "map {map}");
    }
    let ids: HashSet<u32> = late.npcs.lock().unwrap().iter().map(|npc| npc.id).collect();
    assert_eq!(ids.len(), late.npcs.lock().unwrap().len(), "each has its own number");

    assert!(!full.obstacles.ready.is_empty() && !full.traps.ready.is_empty() && !full.safe_zones.ready.is_empty());
    assert!(full.obstacles.ready.iter().all(|(key, cells)| late.obstacles.get(key) == Some(cells)));
    assert!(full.traps.ready.iter().all(|(key, trap)| late.traps.get(key) == Some(trap)));
    assert!(late.obstacles.get(&(53, 0, 0)).is_none() && late.obstacles.get(&(999, 0, 0)).is_none());
}
