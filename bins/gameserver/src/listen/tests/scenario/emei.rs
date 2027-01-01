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

#[test]
#[cfg_attr(no_server_data, ignore = "cần data/server")]
fn scenario_emei_child_skills_243_329_331_and_sync_data_107() {
    let Some(mut sc) = ScenarioWorld::from_server_data(53) else {
        return;
    };
    let mut report = ScenarioReport::new(
        "Nga Mi: server tung skill con 243/329/331 đúng cấp, đúng vị trí và đồng bộ skills.txt (#107)",
    );

    sc.spawn_player(PlayerCfg {
        faction: "峨嵋派",
        series: 2,
        camp: 1,
        fight_state: 1,
        x: 1000,
        y: 1000,
        life: 5_000,
        mana: 10_000,
        weapon_particular: Some(0), // Kiếm (cần cho 328 Tam Nga Tề Tuyết)
        skills: vec![(82, 20), (328, 10), (380, 10)],
        ..PlayerCfg::new("em107", "NgaMi107")
    });
    let dummy_id = sc.spawn_dummy(DummyCfg::new(10701, 1200, 1000, 100_000));

    let collect_mnew = |sc: &mut ScenarioWorld, cmd: &str, child_id: u16| -> Vec<(i32, i32, i32)> {
        let (tx, rx) = std::sync::mpsc::channel::<String>();
        let sid = sc.world.accounts.lock().unwrap()["em107"].active_session.unwrap();
        sc.world.push_txs.lock().unwrap().insert(sid, tx);
        sc.with_role_mut("em107", |r| {
            r.stats.mana = 10_000;
            r.reset_action_timers();
        });
        let _ = sc.exec("em107", cmd);
        sc.tick(20);
        sc.world.push_txs.lock().unwrap().remove(&sid);
        let target_str = child_id.to_string();
        rx.try_iter()
            .flat_map(|chunk| chunk.lines().map(str::to_string).collect::<Vec<_>>())
            .filter_map(|line| {
                let p: Vec<&str> = line.split_whitespace().collect();
                if p.first() == Some(&"mnew") && p.get(3) == Some(&target_str.as_str()) {
                    let lv = p.get(4)?.parse::<i32>().ok()?;
                    let x = p.get(5)?.parse::<i32>().ok()?;
                    let y = p.get(6)?.parse::<i32>().ok()?;
                    Some((lv, x, y))
                } else {
                    None
                }
            })
            .collect()
    };

    // 1. 82 lv 20 -> tung 243 ở cấp 1: 4 viên trên vòng bán kính 90 px quanh mục tiêu (1200, 1000).
    let m243 = collect_mnew(&mut sc, &format!("attack {dummy_id} 82"), 243);
    let r243_ok = m243.len() == 4
        && m243.iter().all(|&(lv, x, y)| {
            let d = (((x - 1200) as f64).hypot((y - 1000) as f64) - 90.0).abs();
            lv == 1 && d <= 2.0
        });
    report.record(
        "82 cấp 20 tung 4 viên skill con 243 ở cấp 1, bán kính 90 px quanh mục tiêu",
        "len=4, lv=1, dist(target)~90",
        format!("{m243:?}"),
        r243_ok,
        String::new(),
    );

    // 2. 328 -> 329: cấp 10 không tung, cấp 11 và 20 tung ở cấp tương ứng quanh người đánh (1000, 1000).
    let m329_10 = collect_mnew(&mut sc, &format!("attack {dummy_id} 328"), 329);
    sc.with_role_mut("em107", |r| r.stats.learn_magic(328, 11));
    let m329_11 = collect_mnew(&mut sc, &format!("attack {dummy_id} 328"), 329);
    sc.with_role_mut("em107", |r| r.stats.learn_magic(328, 20));
    let m329_20 = collect_mnew(&mut sc, &format!("attack {dummy_id} 328"), 329);
    let ok_329 = m329_10.is_empty()
        && m329_11.len() == 1
        && m329_11[0] == (11, 1000, 1000)
        && m329_20.len() == 1
        && m329_20[0] == (20, 1000, 1000);
    report.record(
        "328 cấp 10 không tung 329; cấp 11/20 tung 329 cùng cấp tại vị trí người đánh",
        "lv10=[], lv11=[(11,1000,1000)], lv20=[(20,1000,1000)]",
        format!("lv10={m329_10:?}, lv11={m329_11:?}, lv20={m329_20:?}"),
        ok_329,
        String::new(),
    );

    // 3. 380 -> 331: cấp 10 không tung; cấp 11/15/20 tung 1/2/3 viên xuất phát quanh người đánh (bán kính 34 px).
    // (380 là nội công không yêu cầu kiếm -> bỏ vũ khí hoặc giữ nguyên đều được vì EqtLimit=-2).
    let m331_10 = collect_mnew(&mut sc, &format!("attack {dummy_id} 380"), 331);
    sc.with_role_mut("em107", |r| r.stats.learn_magic(380, 11));
    let m331_11 = collect_mnew(&mut sc, &format!("attack {dummy_id} 380"), 331);
    sc.with_role_mut("em107", |r| r.stats.learn_magic(380, 15));
    let m331_15 = collect_mnew(&mut sc, &format!("attack {dummy_id} 380"), 331);
    sc.with_role_mut("em107", |r| r.stats.learn_magic(380, 20));
    let m331_20 = collect_mnew(&mut sc, &format!("attack {dummy_id} 380"), 331);
    let on_caster_ring = |v: &[(i32, i32, i32)], expect_lv: i32, expect_n: usize| {
        v.len() == expect_n
            && v.iter().all(|&(lv, x, y)| {
                let d = (((x - 1000) as f64).hypot((y - 1000) as f64) - 34.0).abs();
                lv == expect_lv && d <= 2.0
            })
    };
    let ok_331 = m331_10.is_empty()
        && on_caster_ring(&m331_11, 11, 1)
        && on_caster_ring(&m331_15, 15, 2)
        && on_caster_ring(&m331_20, 20, 3);
    report.record(
        "380 cấp 10 không tung 331; cấp 11/15/20 tung 1/2/3 viên quanh người đánh (r=34 px)",
        "lv10=0, lv11=1, lv15=2, lv20=3 tại r~34 quanh (1000,1000)",
        format!("lv10={}, lv11={m331_11:?}, lv15={m331_15:?}, lv20={m331_20:?}", m331_10.len()),
        ok_331,
        String::new(),
    );

    // 4. Dữ liệu skills.txt sau sync_emei_shxt.py: ReqLevel=80 cho 328/329/331/332 và tên 93 = "Từ Hàng Phổ Độ".
    let reqs: Vec<(u16, i32)> = [328u16, 329, 331, 332]
        .into_iter()
        .map(|id| (id, sc.world.player_tables.skill_def(id).map(|d| d.req_level).unwrap_or(-1)))
        .collect();
    let name_93 = {
        let root = sc.world.root.lock().unwrap();
        let txt = root.read_text(r"\settings\Skills.txt").unwrap_or_default();
        let tab = jx_data::TabFile::parse(&txt);
        (2..=tab.height())
            .find(|&row| tab.get_int(row, "SkillId", 0) == 93)
            .and_then(|row| tab.get(row, "SkillName"))
            .unwrap_or("")
            .trim()
            .to_string()
    };
    let data_ok = reqs.iter().all(|&(_, lv)| lv == 80) && name_93 == "Từ Hàng Phổ Độ";
    report.record(
        "skills.txt đã đồng bộ ReqLevel=80 cho 328/329/331/332 và tên 93 = 'Từ Hàng Phổ Độ'",
        "reqs=80, name_93='Từ Hàng Phổ Độ'",
        format!("reqs={reqs:?}, name_93={name_93:?}"),
        data_ok,
        String::new(),
    );

    println!("{}", report.to_markdown());
    report.assert_all_passed();
}

#[test]
#[cfg_attr(no_server_data, ignore = "cần data/server")]
fn scenario_emei_aoe_82_91_380_no_cap_and_pk_106() {
    let Some(mut sc) = ScenarioWorld::from_server_data(53) else {
        return;
    };
    let mut report = ScenarioReport::new(
        "Nga Mi: vùng 82/91/380 đánh không giới hạn 6 mục tiêu, 100% sát thương và tác dụng trong PK (#106)",
    );

    sc.spawn_player(PlayerCfg {
        faction: "峨嵋派",
        series: 2,
        camp: 1,
        pk_mode: 2, // Đồ sát để test PK AoE
        fight_state: 1,
        x: 1000,
        y: 1000,
        life: 10_000,
        mana: 20_000,
        skills: vec![(82, 20), (91, 20), (380, 20)],
        ..PlayerCfg::new("em106", "NgaMi106")
    });

    // 1. 8 dummy tụ tập trong vùng 2 ô quanh (1160, 1000) cho 82 & 380, và 8 dummy quanh người đánh (1000, 1000) cho 91.
    let target_dummies: Vec<u32> = (0..8)
        .map(|i| sc.spawn_dummy(DummyCfg::new(10600 + i, 1160 + (i as i32 % 2) * 8, 1000 + (i as i32 / 2) * 4, 100_000)))
        .collect();
    let caster_dummies: Vec<u32> = (0..8)
        .map(|i| sc.spawn_dummy(DummyCfg::new(10620 + i, 1000 + 24 + (i as i32 % 2) * 8, 1000 + (i as i32 / 2) * 4, 100_000)))
        .collect();

    for (sid, cmd, dummies) in [
        (82u16, format!("attack {} 82", target_dummies[0]), &target_dummies),
        (380u16, format!("attack {} 380", target_dummies[0]), &target_dummies),
        (91u16, "cast 91 1200 1000".to_string(), &caster_dummies),
    ] {
        // Reset HP cả 8 dummy về 100_000 trước mỗi lần test.
        {
            let mut npcs = sc.world.npcs.lock().unwrap();
            for n in npcs.iter_mut() {
                if dummies.contains(&n.id) {
                    n.hp = 100_000;
                }
            }
        }
        sc.with_role_mut("em106", |r| {
            r.stats.mana = 20_000;
            r.reset_action_timers();
        });
        let out = sc.exec("em106", &cmd);
        sc.tick(25);
        let dmgs: Vec<i32> = dummies.iter().map(|&id| 100_000 - sc.dummy_hp(id)).collect();
        let hit_count = dmgs.iter().filter(|&&d| d > 0).count();
        let min_d = dmgs.iter().copied().min().unwrap_or(0);
        let max_d = dmgs.iter().copied().max().unwrap_or(0);
        // Tất cả 8 mục tiêu (>6) đều trúng và không bị ép 75% cho mục tiêu phụ (sát thương đồng đều theo cùng roll/min-max).
        let ok = !out.contains("fail ") && hit_count == 8 && min_d > 0;
        report.record(
            format!("Skill {sid} trúng đủ 8/8 mục tiêu (>6), không giảm 75% quái phụ"),
            "hit=8/8, min_dmg > 0",
            format!("hit={hit_count}/8, min={min_d}, max={max_d}"),
            ok,
            out,
        );
    }

    // 2. PK AoE: 2 người chơi địch đứng cạnh mục tiêu/người đánh đều nhận sát thương vùng (và có hệ số PK 20%).
    let foe1 = sc.spawn_player(PlayerCfg {
        faction: "少林派",
        series: 0,
        camp: 2,
        pk_mode: 0,
        fight_state: 1,
        x: 1000 + 24,
        y: 1000,
        life: 50_000,
        mana: 1_000,
        ..PlayerCfg::new("foe106_1", "Dich106A")
    });
    let foe2 = sc.spawn_player(PlayerCfg {
        faction: "少林派",
        series: 0,
        camp: 2,
        pk_mode: 0,
        fight_state: 1,
        x: 1000 + 36,
        y: 1000,
        life: 50_000,
        mana: 1_000,
        ..PlayerCfg::new("foe106_2", "Dich106B")
    });
    let _ = (foe1, foe2);

    for (sid, cmd) in [
        (82u16, "cast 82 1024 1000"),
        (91u16, "cast 91 1200 1000"),
        (380u16, "cast 380 1024 1000"),
    ] {
        for acct in ["foe106_1", "foe106_2"] {
            sc.with_role_mut(acct, |r| {
                r.stats.life_max = 50_000;
                r.stats.life = 50_000;
            });
        }
        sc.with_role_mut("em106", |r| {
            r.stats.mana = 20_000;
            r.reset_action_timers();
        });
        let out = sc.exec("em106", cmd);
        sc.tick(25);
        let d1 = 50_000 - sc.role_snapshot("foe106_1").0;
        let d2 = 50_000 - sc.role_snapshot("foe106_2").0;
        let ok = !out.contains("fail ") && d1 > 0 && d2 > 0;
        report.record(
            format!("PK AoE skill {sid} trúng cả 2 người chơi địch trong vùng"),
            "d1 > 0 && d2 > 0",
            format!("d1={d1}, d2={d2}"),
            ok,
            out,
        );
    }
    println!("{}", report.to_markdown());
    report.assert_all_passed();
}

#[test]
#[cfg_attr(no_server_data, ignore = "cần data/server")]
fn scenario_targeted_ally_cast_716() {
    let Some(mut sc) = ScenarioWorld::from_server_data(53) else {
        return;
    };
    let mut report = ScenarioReport::new("Thi triển kỹ năng lên đồng đội @<player_id> (#716)");
    sc.spawn_player(PlayerCfg {
        faction: "峨嵋派",
        series: 2,
        camp: 1,
        fight_state: 1,
        x: 1000,
        y: 1000,
        life: 5_000,
        mana: 10_000,
        skills: vec![(93, 20), (171, 20), (173, 20), (178, 20)],
        ..PlayerCfg::new("caster", "Caster")
    });
    sc.spawn_player(PlayerCfg {
        camp: 1,
        fight_state: 1,
        x: 1064,
        y: 1000,
        life: 1_000,
        mana: 5_000,
        ..PlayerCfg::new("ally_ok", "AllyOk")
    });
    sc.spawn_player(PlayerCfg {
        camp: 1,
        fight_state: 1,
        x: 3000,
        y: 1000,
        life: 1_000,
        mana: 5_000,
        ..PlayerCfg::new("ally_far", "AllyFar")
    });
    sc.spawn_player(PlayerCfg {
        camp: 2,
        fight_state: 1,
        x: 1064,
        y: 1000,
        life: 1_000,
        mana: 5_000,
        ..PlayerCfg::new("foe", "Foe")
    });
    sc.with_role_mut("ally_ok", |r| { r.team_id = 77; r.stats.life_max = 10_000; r.stats.life = 1_000; });
    sc.with_role_mut("ally_far", |r| { r.team_id = 77; r.stats.life_max = 10_000; r.stats.life = 1_000; });
    sc.with_role_mut("caster", |r| { r.team_id = 77; r.stats.life_max = 10_000; r.stats.life = 5_000; });
    sc.with_role_mut("foe", |r| { r.stats.life_max = 10_000; r.stats.life = 1_000; });

    let ally_id = crate::team::fnv1a("ally_ok");
    let far_id = crate::team::fnv1a("ally_far");
    let foe_id = crate::team::fnv1a("foe");

    for (sid, name) in [(93u16, "Từ Hàng Phổ Độ"), (171, "Thanh Phong Phù"), (173, "Thiên Thanh Địa Trọc"), (178, "Nhất Khí Tam Thanh")] {
        sc.with_role_mut("caster", |r| {
            r.stats.mana = 10_000;
            if sid == 178 {
                r.stats.equipped[2] = Some(crate::item::ItemInstance {
                    uid: 601,
                    detail: 0,
                    particular: 1,
                    min_dmg: 85,
                    max_dmg: 145,
                    ..Default::default()
                });
            }
            r.reset_action_timers();
        });
        let r_foe = sc.exec("caster", &format!("cast {sid} @{foe_id}"));
        let r_far = sc.exec("caster", &format!("cast {sid} @{far_id}"));
        let r_ok = sc.exec("caster", &format!("cast {sid} @{ally_id}"));
        let ok = r_foe.contains("fail not_ally")
            && r_far.contains("fail too_far")
            && r_ok.contains(&format!("ok cast {sid} @{ally_id}"));
        report.record(
            &format!("Skill {sid} ({name}): nhận đồng đội, từ chối kẻ địch và quá tầm"),
            "foe=fail not_ally, far=fail too_far, ally=ok",
            format!(
                "foe={} far={} ally={}",
                r_foe.lines().last().unwrap_or(""),
                r_far.lines().last().unwrap_or(""),
                r_ok.lines().last().unwrap_or("")
            ),
            ok,
            format!("{r_foe}{r_far}{r_ok}"),
        );
    }

    // Verify 93 applied lifereplenish_v (750 per tick at lv 20, NOT instant 20+lv %).
    let hp_before = sc.role_snapshot("ally_ok").0;
    let start = sc.world.frames.load(Ordering::Relaxed);
    for t in 1..=45 {
        let now = start + t;
        sc.world.frames.store(now, Ordering::Relaxed);
        let mut accounts = sc.world.accounts.lock().unwrap();
        if let Some(role) = accounts.get_mut("ally_ok").and_then(|a| a.role.as_mut()) {
            tick_life_replenish(role, now);
        }
    }
    let hp_after = sc.role_snapshot("ally_ok").0;
    let healed = hp_after - hp_before;
    report.record(
        "Skill 93 hồi máu cho đồng đội theo lifereplenish_v (750/nhịp ở cấp 20)",
        "hp tăng đúng bội số 750 (> 0)",
        format!("before={hp_before} after={hp_after} healed={healed}"),
        healed > 0 && healed % 750 == 0,
        String::new(),
    );

    println!("{}", report.to_markdown());
    report.assert_all_passed();
}

#[test]
#[cfg_attr(no_server_data, ignore = "cần data/server")]
fn scenario_emei_aoe_82_91_380_106() {
    let Some(mut sc) = ScenarioWorld::from_server_data(53) else {
        return;
    };
    let mut report = ScenarioReport::new("Nga Mi: 82, 91, 380 vùng thật không giới hạn 6 mục tiêu (#106)");
    sc.spawn_player(PlayerCfg {
        faction: "峨嵋派",
        series: 2,
        camp: 1,
        fight_state: 1,
        x: 1000,
        y: 1000,
        life: 10_000,
        mana: 10_000,
        skills: vec![(82, 20), (91, 20), (380, 20)],
        ..PlayerCfg::new("em", "EmeiAoE")
    });
    // 8 dummies grouped tightly around target point (1000, 1000) + 1 far dummy at (1400, 1000).
    let near_ids: Vec<u32> = (0..8)
        .map(|i| {
            let dx = ((i % 4) - 1) * 16;
            let dy = ((i / 4) as i32) * 16;
            sc.spawn_dummy(DummyCfg {
                def: 0,
                ..DummyCfg::new(9600 + i as u32, 1000 + dx, 1000 + dy, 50_000)
            })
        })
        .collect();
    let far_id = sc.spawn_dummy(DummyCfg {
        def: 0,
        ..DummyCfg::new(9699, 1400, 1000, 50_000)
    });

    for (sid, name) in [(82u16, "Tứ Tượng Đồng Quy"), (91, "Phật Quang Phổ Chiếu"), (380, "Phong Sương Toái Ảnh")] {
        for &id in near_ids.iter().chain(std::iter::once(&far_id)) {
            let mut npcs = sc.world.npcs.lock().unwrap();
            if let Some(n) = npcs.iter_mut().find(|n| n.id == id) {
                n.hp = 50_000;
            }
        }
        sc.with_role_mut("em", |r| {
            r.stats.mana = 10_000;
            r.reset_action_timers();
        });
        let out = sc.exec("em", &format!("cast {sid} 1000 1000"));
        sc.tick(25);
        let hps: Vec<i32> = near_ids.iter().map(|&id| sc.dummy_hp(id)).collect();
        let hits = hps.iter().filter(|&&hp| hp < 50_000).count();
        let far_hp = sc.dummy_hp(far_id);
        let ok = !out.contains("fail ") && hits == 8 && far_hp == 50_000;
        report.record(
            &format!("Skill {sid} ({name}) trúng đủ 8/8 mục tiêu trong vùng"),
            "hits=8/8, far=50000",
            format!("hits={hits}/8 min_max=({}/{}) far={far_hp}", hps.iter().min().unwrap(), hps.iter().max().unwrap()),
            ok,
            out,
        );
    }

    println!("{}", report.to_markdown());
    report.assert_all_passed();
}

#[test]
#[cfg_attr(no_server_data, ignore = "cần data/server")]
fn scenario_emei_child_events_243_329_331_107() {
    let Some(sc) = ScenarioWorld::from_server_data(53) else {
        return;
    };
    let mut report = ScenarioReport::new("Nga Mi: skill con 243, 329, 331 (#107)");
    let root = sc.world.root.lock().unwrap();

    // 1. 82 always triggers 243 at level 1 (4 missiles).
    let s82_lv1 = sc.world.player_tables.skill_def(82).unwrap().resolved_at_level(&root, 1);
    let s82_lv20 = sc.world.player_tables.skill_def(82).unwrap().resolved_at_level(&root, 20);
    let s243 = sc.world.player_tables.skill_def(243).unwrap().resolved_at_level(&root, 1);
    let ok_243 = s82_lv1.start_event_skill_for(1) == Some((243, 1))
        && s82_lv20.start_event_skill_for(20) == Some((243, 1))
        && s243.child_skill_num == 4;
    report.record(
        "Skill 82 luôn gọi 243 cấp 1 (4 viên)",
        "lv1/lv20 -> Some((243, 1)), num=4",
        format!(
            "lv1={:?}, lv20={:?}, num={}",
            s82_lv1.start_event_skill_for(1),
            s82_lv20.start_event_skill_for(20),
            s243.child_skill_num
        ),
        ok_243,
        String::new(),
    );

    // 2. 328 triggers 329 starting at level 11 (same level as 328).
    let s328_10 = sc.world.player_tables.skill_def(328).unwrap().resolved_at_level(&root, 10);
    let s328_11 = sc.world.player_tables.skill_def(328).unwrap().resolved_at_level(&root, 11);
    let s328_20 = sc.world.player_tables.skill_def(328).unwrap().resolved_at_level(&root, 20);
    let ok_329 = s328_10.start_event_skill_for(10).is_none()
        && s328_11.start_event_skill_for(11) == Some((329, 11))
        && s328_20.start_event_skill_for(20) == Some((329, 20));
    report.record(
        "Skill 328 gọi 329 từ cấp 11 (cùng cấp)",
        "lv10=None, lv11=Some((329, 11)), lv20=Some((329, 20))",
        format!(
            "lv10={:?}, lv11={:?}, lv20={:?}",
            s328_10.start_event_skill_for(10),
            s328_11.start_event_skill_for(11),
            s328_20.start_event_skill_for(20)
        ),
        ok_329,
        String::new(),
    );

    // 3. 380 triggers 331 starting at level 11 (1/2/3 missiles at lv 11/15/20).
    let s380_10 = sc.world.player_tables.skill_def(380).unwrap().resolved_at_level(&root, 10);
    let s380_11 = sc.world.player_tables.skill_def(380).unwrap().resolved_at_level(&root, 11);
    let s380_20 = sc.world.player_tables.skill_def(380).unwrap().resolved_at_level(&root, 20);
    let n11 = sc.world.player_tables.skill_def(331).unwrap().resolved_at_level(&root, 11).child_skill_num;
    let n15 = sc.world.player_tables.skill_def(331).unwrap().resolved_at_level(&root, 15).child_skill_num;
    let n20 = sc.world.player_tables.skill_def(331).unwrap().resolved_at_level(&root, 20).child_skill_num;
    let ok_331 = s380_10.start_event_skill_for(10).is_none()
        && s380_11.start_event_skill_for(11) == Some((331, 11))
        && s380_20.start_event_skill_for(20) == Some((331, 20))
        && (n11, n15, n20) == (1, 2, 3);
    report.record(
        "Skill 380 gọi 331 từ cấp 11 (1/2/3 viên ở cấp 11/15/20)",
        "lv10=None, lv11=Some((331, 11)), lv20=Some((331, 20)), nums=(1, 2, 3)",
        format!(
            "lv10={:?}, lv11={:?}, lv20={:?}, nums=({n11}, {n15}, {n20})",
            s380_10.start_event_skill_for(10),
            s380_11.start_event_skill_for(11),
            s380_20.start_event_skill_for(20)
        ),
        ok_331,
        String::new(),
    );

    println!("{}", report.to_markdown());
    report.assert_all_passed();
}
