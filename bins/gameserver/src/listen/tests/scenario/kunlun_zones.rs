use super::*;

#[test]
#[cfg_attr(no_server_data, ignore = "cần data/server")]
fn scenario_kunlun_zones_179_182_375_387_340() {
    let Some(mut sc) = ScenarioWorld::from_server_data(53) else {
        return;
    };
    let mut report = ScenarioReport::new("Côn Lôn: đạn đứng yên 179/182/375 và skill con 387 (#340)");

    sc.spawn_player(PlayerCfg {
        faction: "昆仑派",
        series: 4,
        camp: 1,
        fight_state: 1,
        x: 1000,
        y: 1000,
        life: 10_000,
        mana: 10_000,
        skills: vec![(179, 20), (182, 20), (375, 20)],
        ..PlayerCfg::new("kl", "ConLon")
    });
    let dummy = sc.spawn_dummy(DummyCfg {
        def: 0,
        ..DummyCfg::new(9340, 1000 + 32, 1000, 50_000)
    });

    // 1. CollideEvent 375 -> 387 off at lv 10, on at lv 11.
    {
        let root = sc.world.root.lock().unwrap();
        let s375_10 = sc.world.player_tables.skill_def(375).unwrap().resolved_at_level(&root, 10);
        let s375_11 = sc.world.player_tables.skill_def(375).unwrap().resolved_at_level(&root, 11);
        let ok = s375_10.event_skill_for(crate::player::MissleEventKind::Collide, 10).is_none()
            && s375_11.event_skill_for(crate::player::MissleEventKind::Collide, 11) == Some((387, 11));
        report.record(
            "CollideEvent 375 -> 387 tắt ở cấp 10, bật ở cấp 11",
            "lv10=None, lv11=Some((387,11))",
            format!(
                "lv10={:?}, lv11={:?}",
                s375_10.event_skill_for(crate::player::MissleEventKind::Collide, 10),
                s375_11.event_skill_for(crate::player::MissleEventKind::Collide, 11)
            ),
            ok,
            String::new(),
        );
    }

    // 2. Stationary zone hits for 179, 182, 375 on a single dummy.
    for sid in [179u16, 182, 375] {
        {
            let mut npcs = sc.world.npcs.lock().unwrap();
            if let Some(n) = npcs.iter_mut().find(|n| n.id == dummy) {
                n.hp = 50_000;
            }
        }
        sc.with_role_mut("kl", |r| {
            r.stats.mana = 10_000;
            r.reset_action_timers();
        });
        let out = sc.exec("kl", &format!("cast {sid} {} 1000", 1000 + 32));
        let mut prev = 50_000;
        let mut hits = 0;
        for _ in 0..40 {
            sc.tick(1);
            let cur = sc.dummy_hp(dummy);
            if cur < prev {
                hits += 1;
            }
            prev = cur;
        }
        report.record(
            format!("Skill {sid} gây sát thương qua đạn đứng yên"),
            "hits >= 1",
            format!("hits={hits}, hp={prev}"),
            !out.contains("fail ") && hits >= 1,
            out,
        );
    }

    println!("{}", report.to_markdown());
    report.assert_all_passed();
}
