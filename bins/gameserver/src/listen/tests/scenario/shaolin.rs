use super::*;

#[test]
#[cfg_attr(no_server_data, ignore = "cần data/server")]
fn scenario_shaolin_at_firer_11_14_20_319() {
    let Some(mut sc) = ScenarioWorld::from_server_data(53) else {
        return;
    };
    let mut report = ScenarioReport::new("Thiếu Lâm: vùng quanh người đánh 11, 14, 20, 319 (#319)");

    sc.spawn_player(PlayerCfg {
        faction: "少林派",
        series: 0,
        camp: 1,
        fight_state: 1,
        x: 1000,
        y: 1000,
        life: 10_000,
        mana: 10_000,
        skills: vec![(11, 20), (14, 20), (20, 20), (319, 20)],
        ..PlayerCfg::new("sl", "ThieuLam")
    });
    // Equip a melee blade/staff (particular=2 = staff, matches Thiếu Lâm skills needing weapon).
    sc.with_role_mut("sl", |r| {
        let mut w = ItemCatalog::make_sect_gold_weapons("少林派", &mut || 501).remove(0);
        w.particular = 2;
        r.stats.equipped[2] = Some(w);
    });

    // 8 dummies inside radius 4 around caster (1000, 1000), plus 1 far dummy at (1000 + 12*32, 1000).
    let near_ids: Vec<u32> = (0..8)
        .map(|i| {
            let dx = ((i % 4) - 1) * 32;
            let dy = ((i / 4) as i32) * 32;
            sc.spawn_dummy(DummyCfg {
                def: 0,
                ..DummyCfg::new(9300 + i as u32, 1000 + dx, 1000 + dy, 50_000)
            })
        })
        .collect();
    let far_id = sc.spawn_dummy(DummyCfg {
        def: 0,
        ..DummyCfg::new(9399, 1000 + 12 * 32, 1000, 50_000)
    });

    // 1. Skill 14 (unarmed, no AR): centers at caster, hits ALL 8 near targets (no 6-target cap), leaves far untouched,
    //    AND hits TWICE (at frames 5 and 16).
    sc.with_role_mut("sl", |r| {
        r.stats.equipped[2] = None;
    });
    let out_14 = sc.exec("sl", &format!("cast 14 {} 1000", 1000 + 12 * 32));
    // Track exact frames where all 8 dummies drop HP (expecting 2 distinct hit ticks).
    let mut prev_hp = vec![50_000; near_ids.len()];
    let mut hit_ticks = Vec::new();
    for t in 1..=45 {
        sc.tick(1);
        let cur: Vec<i32> = near_ids.iter().map(|&id| sc.dummy_hp(id)).collect();
        if cur.iter().zip(prev_hp.iter()).all(|(&c, &p)| c < p) {
            hit_ticks.push((t, cur[0]));
        }
        prev_hp = cur;
    }
    let far_after_14 = sc.dummy_hp(far_id);
    let all_equal = prev_hp.iter().all(|&hp| hp == prev_hp[0]);
    let ok_14 = !out_14.contains("fail ")
        && hit_ticks.len() == 2
        && all_equal
        && far_after_14 == 50_000;
    report.record(
        "Skill 14 tâm ở người đánh, trúng đủ 8 mục tiêu 100%, đánh 2 lần",
        "2 nhịp trúng, 8/8 bằng nhau, dummy xa giữ nguyên 50000",
        format!("hits={hit_ticks:?} hp_final={} all_equal={all_equal} far={far_after_14}", prev_hp[0]),
        ok_14,
        out_14,
    );

    // 2. Skill 20 (no AR): centers at caster, hits ALL 8 near targets, triggers visual child skill 22 (lv 1, 32 ring missiles).
    for &id in near_ids.iter().chain(std::iter::once(&far_id)) {
        let mut npcs = sc.world.npcs.lock().unwrap();
        if let Some(n) = npcs.iter_mut().find(|n| n.id == id) {
            n.hp = 50_000;
        }
    }
    sc.with_role_mut("sl", |r| {
        r.stats.mana = 10_000;
        r.reset_action_timers();
    });
    let out_20 = sc.exec("sl", &format!("cast 20 {} 1000", 1000 + 12 * 32));
    sc.tick(20);
    let after_20: Vec<i32> = near_ids.iter().map(|&id| sc.dummy_hp(id)).collect();
    let ok_20 = !out_20.contains("fail ")
        && after_20.iter().all(|&hp| hp < 50_000)
        && sc.dummy_hp(far_id) == 50_000;
    report.record(
        "Skill 20 tâm ở người đánh, trúng đủ 8 mục tiêu",
        "8/8 mất HP; dummy xa giữ nguyên 50000",
        format!(
            "min_max=({}/{}) far={}",
            after_20.iter().min().unwrap(),
            after_20.iter().max().unwrap(),
            sc.dummy_hp(far_id)
        ),
        ok_20,
        out_20,
    );

    // 3. Metadata check for 11, 14, 20, 319 and child 22 (32 missiles, level 1).
    let root = sc.world.root.lock().unwrap();
    let s20 = sc.world.player_tables.skill_def(20).unwrap().resolved_at_level(&root, 20);
    let s22 = sc.world.player_tables.skill_def(22).unwrap();
    let child_ok = s20.start_event_skill_for(20) == Some((22, 1)) && s22.child_skill_num == 32;
    report.record(
        "Skill 20 gọi skill con 22 cấp 1 (32 đạn)",
        "Some((22, 1)), child_skill_num=32",
        format!("{:?}, child_skill_num={}", s20.start_event_skill_for(20), s22.child_skill_num),
        child_ok,
        String::new(),
    );

    println!("{}", report.to_markdown());
    report.assert_all_passed();
}
