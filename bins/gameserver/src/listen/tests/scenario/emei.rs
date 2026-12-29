use super::*;

#[test]
#[cfg_attr(no_server_data, ignore = "cần data/server")]
fn scenario_emei_heal_93_aura_282_and_shxt_values_105_106() {
    let Some(mut sc) = ScenarioWorld::from_server_data(53) else {
        return;
    };
    let mut report = ScenarioReport::new("Nga Mi: hồi máu 93, vòng sáng 89/282/332 và bộ skill công (#105/#106)");

    // Caster + nearby ally (within 5 cells = 160 px) + far ally (beyond 5 cells) + butcher enemy.
    sc.spawn_player(PlayerCfg {
        faction: "峨嵋派",
        series: 2,
        camp: 1,
        pk_mode: 0,
        fight_state: 1,
        x: 1000,
        y: 1000,
        life: 1_000,
        mana: 5_000,
        skills: vec![(93, 20), (89, 20), (282, 20), (332, 20), (91, 20)],
        ..PlayerCfg::new("em", "NgaMi")
    });
    sc.spawn_player(PlayerCfg {
        faction: "峨嵋派",
        series: 2,
        camp: 1,
        pk_mode: 0,
        fight_state: 1,
        x: 1000 + 3 * 32,
        y: 1000,
        life: 1_000,
        mana: 5_000,
        ..PlayerCfg::new("ally_near", "DongMinhGan")
    });
    sc.spawn_player(PlayerCfg {
        faction: "峨嵋派",
        series: 2,
        camp: 1,
        pk_mode: 0,
        fight_state: 1,
        x: 1000 + 8 * 32,
        y: 1000,
        life: 1_000,
        mana: 5_000,
        ..PlayerCfg::new("ally_far", "DongMinhXa")
    });
    sc.spawn_player(PlayerCfg {
        faction: "天忍教",
        series: 3,
        camp: 2,
        pk_mode: 2,
        fight_state: 1,
        x: 1000 + 32,
        y: 1000,
        life: 1_000,
        mana: 5_000,
        ..PlayerCfg::new("enemy", "DoSat")
    });

    // Ensure max HP is high enough so 2000+ regen isn't capped prematurely.
    for acct in ["em", "ally_near", "ally_far", "enemy"] {
        sc.with_role_mut(acct, |r| {
            r.stats.life_max = 10_000;
            r.stats.life = 1_000;
            r.stats.mana_max = 5_000;
            r.stats.mana = 5_000;
        });
    }

    // 1. Cast skill 93 (Từ Hàng Phổ Độ) lv 20 -> heals self + nearby ally via lifereplenish_v (750 per 10 frames for 36 frames).
    let out_93 = sc.exec("em", "cast 93");
    let (em_now, near_now, far_now, foe_now) = (
        sc.role_snapshot("em").0,
        sc.role_snapshot("ally_near").0,
        sc.role_snapshot("ally_far").0,
        sc.role_snapshot("enemy").0,
    );
    let instant_ok = !out_93.contains("fail ")
        && em_now == 1_000
        && near_now == 1_000
        && far_now == 1_000
        && foe_now == 1_000;
    report.record(
        "Skill 93 không hồi ngay phần trăm HP tối đa",
        "tất cả vẫn 1000 HP ngay sau khi cast",
        format!("em={em_now}, near={near_now}, far={far_now}, foe={foe_now}"),
        instant_ok,
        out_93.clone(),
    );

    // Tick 60 frames through life_replenish.
    let start = sc.world.frames.load(Ordering::Relaxed);
    {
        let mut accounts = sc.world.accounts.lock().unwrap();
        for acct in ["em", "ally_near", "ally_far", "enemy"] {
            if let Some(role) = accounts.get_mut(acct).and_then(|a| a.role.as_mut()) {
                for now in start + 1..=start + 60 {
                    tick_life_replenish(role, now);
                }
            }
        }
    }
    sc.world.frames.store(start + 60, Ordering::Relaxed);

    let (em_after, near_after, far_after, foe_after) = (
        sc.role_snapshot("em").0,
        sc.role_snapshot("ally_near").0,
        sc.role_snapshot("ally_far").0,
        sc.role_snapshot("enemy").0,
    );
    let heal_ok = em_after > 1_000 && em_after == near_after && far_after == 1_000 && foe_after == 1_000;
    report.record(
        "Skill 93 hồi theo nhịp cho bản thân và đồng minh trong phạm vi 5 ô",
        "em == near > 1000, far == 1000, foe == 1000",
        format!("em={em_after}, near={near_after}, far={far_after}, foe={foe_after}"),
        heal_ok,
        String::new(),
    );

    // 2. Skill 93 lifereplenish_v values at level 1 / 10 / 20 match Lua/epic #100 (275/500/750, dur 36, cost 100).
    {
        let s93 = sc.world.player_tables.skills.get(&93).expect("skill 93");
        let vals: Vec<(i32, i32)> = [1, 10, 20]
            .into_iter()
            .map(|lv| {
                let attrs = skill_attribs(&sc.world, s93, lv);
                let v = attrs.get("lifereplenish_v").copied().unwrap_or_default();
                (v.0, v.1)
            })
            .collect();
        let ok_93 = vals == vec![(275, 36), (500, 36), (750, 36)];
        report.record(
            "Giá trị lifereplenish_v của skill 93 (cấp 1/10/20)",
            "[(275,36), (500,36), (750,36)]",
            format!("{vals:?}"),
            ok_93,
            String::new(),
        );
    }

    // 3. Skill 282 (Thanh Âm Phạn Xướng) timed bonus includes fatallystrikeres_p (1/10/20).
    {
        let s282 = sc.world.player_tables.skills.get(&282).expect("skill 282");
        let res_vals: Vec<i32> = [1, 10, 20]
            .into_iter()
            .map(|lv| {
                let attrs = skill_attribs(&sc.world, s282, lv);
                crate::aura::extract_timed_bonus_from_attrs(&attrs).0.fatally_strike_res
            })
            .collect();
        let ok_282 = res_vals == vec![1, 10, 20];
        report.record(
            "Skill 282 (Thanh Âm Phạn Xướng) có fatallystrikeres_p (cấp 1/10/20)",
            "[1, 10, 20]",
            format!("{res_vals:?}"),
            ok_282,
            String::new(),
        );
    }

    // 4. Skills 89 and 332 are auras and do NOT grant instant hardcoded HP/MP.
    for (sid, label) in [(89u16, "Mộng Điệp"), (332, "Phổ Độ Chúng Sinh")] {
        sc.with_role_mut("em", |r| {
            r.stats.life = 1_000;
            r.stats.mana = 2_000;
            r.active_aura = None;
            r.reset_action_timers();
        });
        let out = sc.exec("em", &format!("cast {sid}"));
        let (hp, mp) = (sc.role_snapshot("em").0, sc.role_snapshot("em").1);
        let ok = hp == 1_000 && mp <= 2_000;
        report.record(
            format!("Skill {sid} ({label}) không hồi % HP/MP viết cứng"),
            "hp=1000, mp<=2000",
            format!("hp={hp}, mp={mp}"),
            ok,
            out,
        );
    }

    // 5. All 7 attack skills (85, 80, 385, 82, 88, 91, 380) scale monotonically lv 1/10/20 with valid cost/radius.
    {
        let root = sc.world.root.lock().unwrap();
        for sid in [85u16, 80, 385, 82, 88, 91, 380] {
            let sdef = sc.world.player_tables.skills.get(&sid).expect("emei attack skill");
            let dmg_at = |lv: i32| {
                let d = crate::player::SkillDef::evaluate_skill_damage(&root, Some(sdef), sid, 100, lv, 2);
                d.phys_dmg + d.elem_dmg
            };
            let (d1, d10, d20) = (dmg_at(1), dmg_at(10), dmg_at(20));
            let (m1, m10, m20) = (
                sdef.mana_cost_at_level(&root, 1),
                sdef.mana_cost_at_level(&root, 10),
                sdef.mana_cost_at_level(&root, 20),
            );
            let ok = d1 <= d10 && d10 <= d20 && d20 > 0 && m1 > 0 && m1 <= m10 && m10 <= m20;
            report.record(
                format!("Tăng tiến cấp 1/10/20 skill {sid}"),
                "dmg/mana không giảm và > 0",
                format!("dmg={d1}/{d10}/{d20}, mana={m1}/{m10}/{m20}, rad={}", sdef.attack_radius),
                ok,
                String::new(),
            );
        }
    }

    // 6. Skill 91 (Phật Quang Phổ Chiếu) centers its AoE on the caster.
    let dummy_near = sc.spawn_dummy(DummyCfg::new(9101, 1000 + 32, 1000, 50_000));
    let dummy_far = sc.spawn_dummy(DummyCfg::new(9102, 1000 + 12 * 32, 1000, 50_000));
    sc.with_role_mut("em", |r| {
        r.stats.mana = 5_000;
        r.reset_action_timers();
    });
    let out_91 = sc.exec("em", &format!("cast 91 {} 1000", 1000 + 12 * 32));
    sc.tick(20);
    let (hp_near, hp_far) = (sc.dummy_hp(dummy_near), sc.dummy_hp(dummy_far));
    let ok_91 = !out_91.contains("fail ") && hp_near < 50_000 && hp_far == 50_000;
    report.record(
        "Skill 91 lấy tâm vùng ở người đánh",
        "dummy cạnh người đánh mất HP, dummy xa giữ nguyên 50000",
        format!("near={hp_near}, far={hp_far}"),
        ok_91,
        out_91,
    );

    println!("{}", report.to_markdown());
    report.assert_all_passed();
}
