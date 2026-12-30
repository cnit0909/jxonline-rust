use super::*;

#[test]
#[cfg_attr(no_server_data, ignore = "cần data/server")]
fn scenario_wudu_zones_and_orbit_384_331() {
    let Some(mut sc) = ScenarioWorld::from_server_data(53) else {
        return;
    };
    let mut report = ScenarioReport::new("Ngũ Độc: vùng độc 71/353/354 và đạn xoay 384 bám người đánh (#331)");

    sc.spawn_player(PlayerCfg {
        faction: "五毒教",
        series: 1,
        camp: 1,
        fight_state: 1,
        x: 1000,
        y: 1000,
        life: 10_000,
        mana: 10_000,
        skills: vec![(71, 20), (353, 10), (384, 20)],
        ..PlayerCfg::new("wd", "NguDoc")
    });
    let dummy = sc.spawn_dummy(DummyCfg {
        def: 0,
        ..DummyCfg::new(9331, 1000 + 32, 1000, 50_000)
    });

    // 1. Skill 71 (LifeTime=6, DmgInterval=6): single hit on stationary dummy.
    let out_71 = sc.exec("wd", &format!("cast 71 {} 1000", 1000 + 32));
    let mut prev = 50_000;
    let mut hits_71 = 0;
    for _ in 0..30 {
        sc.tick(1);
        let cur = sc.dummy_hp(dummy);
        if cur < prev {
            hits_71 += 1;
        }
        prev = cur;
    }
    report.record(
        "Skill 71 gây sát thương qua vùng đứng yên",
        "hits >= 1",
        format!("hits={hits_71}, hp={prev}"),
        !out_71.contains("fail ") && hits_71 >= 1,
        out_71,
    );

    // 2. Skill 353 lv 10 does NOT trigger 354; lv 11 DOES trigger 354 on vanish.
    {
        let root = sc.world.root.lock().unwrap();
        let s353_10 = sc.world.player_tables.skill_def(353).unwrap().resolved_at_level(&root, 10);
        let s353_11 = sc.world.player_tables.skill_def(353).unwrap().resolved_at_level(&root, 11);
        let ok = s353_10.event_skill_for(crate::player::MissleEventKind::Vanish, 10).is_none()
            && s353_11.event_skill_for(crate::player::MissleEventKind::Vanish, 11) == Some((354, 11));
        report.record(
            "VanishedEvent 353 -> 354 tắt ở cấp 10, bật ở cấp 11",
            "lv10=None, lv11=Some((354,11))",
            format!(
                "lv10={:?}, lv11={:?}",
                s353_10.event_skill_for(crate::player::MissleEventKind::Vanish, 10),
                s353_11.event_skill_for(crate::player::MissleEventKind::Vanish, 11)
            ),
            ok,
            String::new(),
        );
    }

    // 3. Orbit missile 384 (MoveKind=3, RelativePosType=2) tracks caster when caster moves.
    let s384 = sc.world.player_tables.skill_def(384).expect("skill 384");
    assert_eq!(s384.missle_move_kind, 3);
    assert_eq!(s384.missles_form, 7, "384 is AtFirer (MisslesForm=7) -> RelativePosType=2");
    sc.with_role_mut("wd", |r| {
        r.stats.equipped[2] = Some(crate::item::ItemInstance {
            uid: 601,
            detail: 0,
            particular: 1,
            min_dmg: 85,
            max_dmg: 145,
            ..Default::default()
        });
        r.stats.mana = 10_000;
        r.reset_action_timers();
    });
    let out_384 = sc.exec("wd", &format!("cast 384 {} 1000", 1000 + 32));
    sc.tick(12); // past release delay so missile is active
    sc.with_role_mut("wd", |r| {
        r.x = 1240;
        r.y = 1180;
    });
    sc.tick(2);
    let tracked = {
        let ms = sc.world.missiles.lock().unwrap();
        ms.iter()
            .filter(|m| m.skill_id == 384)
            .map(|m| (m.center_x, m.center_y))
            .collect::<Vec<_>>()
    };
    let ok_384 = !out_384.contains("fail ")
        && !tracked.is_empty()
        && tracked.iter().all(|&(cx, cy)| (cx - 1240.0).abs() < 1.0 && (cy - 1180.0).abs() < 1.0);
    report.record(
        "Đạn xoay 384 (RelativePosType=2) bám theo vị trí mới của người đánh",
        "center=(1240, 1180)",
        format!("{tracked:?}"),
        ok_384,
        out_384,
    );

    println!("{}", report.to_markdown());
    report.assert_all_passed();
}
