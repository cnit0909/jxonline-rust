use super::*;

fn check_monotonic_scaling(
    report: &mut ScenarioReport,
    sc: &ScenarioWorld,
    root: &jx_data::DataRoot,
    series: u64,
    skills: &[u16],
) {
    for &sid in skills {
        let sdef = sc.world.player_tables.skill_def(sid).expect("skill def");
        let eval_at = |lv: i32| {
            let d = crate::player::SkillDef::evaluate_skill_damage(root, Some(sdef), sid, 100, lv, series);
            d.phys_dmg + d.elem_dmg
        };
        let (d1, d10, d20) = (eval_at(1), eval_at(10), eval_at(20));
        let (m1, m10, m20) = (
            sdef.mana_cost_at_level(root, 1),
            sdef.mana_cost_at_level(root, 10),
            sdef.mana_cost_at_level(root, 20),
        );
        let ok = d1 <= d10 && d10 <= d20 && d20 > 0 && m1 > 0 && m1 <= m10 && m10 <= m20;
        report.record(
            format!("Tăng tiến cấp 1/10/20 skill {sid}"),
            "dmg/mana không giảm và > 0",
            format!("dmg={d1}/{d10}/{d20}, mana={m1}/{m10}/{m20}"),
            ok,
            String::new(),
        );
    }
}

#[test]
#[cfg_attr(no_server_data, ignore = "cần data/server")]
fn scenario_1_gaibang_shxt_skills_334() {
    let Some(sc) = ScenarioWorld::from_server_data(53) else { return };
    let mut report = ScenarioReport::new("1. Cái Bang: tăng tiến 1x-9x và không lọt skill 120 (#334)");
    let root = sc.world.root.lock().unwrap();
    let list = crate::player::sect_skill_list("gaibang");
    report.record("Không có skill 714", "false", format!("{}", list.contains(&714)), !list.contains(&714), String::new());
    check_monotonic_scaling(&mut report, &sc, &root, 3, &[119, 122, 125, 128, 357, 359]);
    println!("{}", report.to_markdown());
    report.assert_all_passed();
}

#[test]
#[cfg_attr(no_server_data, ignore = "cần data/server")]
fn scenario_2_tianren_inner_fire_skills_237() {
    let Some(sc) = ScenarioWorld::from_server_data(53) else { return };
    let mut report = ScenarioReport::new("2. Thiên Nhẫn nội công: tăng tiến 1x-9x và không lọt skill 120 (#237)");
    let root = sc.world.root.lock().unwrap();
    let list = crate::player::sect_skill_list("tianren");
    report.record("Không có skill 715", "false", format!("{}", list.contains(&715)), !list.contains(&715), String::new());
    check_monotonic_scaling(&mut report, &sc, &root, 3, &[138, 145, 148, 362]);
    println!("{}", report.to_markdown());
    report.assert_all_passed();
}

#[test]
#[cfg_attr(no_server_data, ignore = "cần data/server")]
fn scenario_3_tangmen_traps_and_events_325() {
    let Some(sc) = ScenarioWorld::from_server_data(53) else { return };
    let mut report = ScenarioReport::new("3. Đường Môn: 6 bẫy và skill con 302->301 / 339->340 (#325)");
    let root = sc.world.root.lock().unwrap();
    for tid in [303u16, 343, 345, 347, 349, 351] {
        let d = sc.world.player_tables.skill_def(tid).expect("trap");
        report.record(
            format!("Bẫy {tid} dùng đạn server"),
            "uses_server_missiles=true",
            format!("uses_server_missiles={}", d.uses_server_missiles()),
            d.uses_server_missiles(),
            String::new(),
        );
    }
    let s302 = sc.world.player_tables.skill_def(302).unwrap().resolved_at_level(&root, 20);
    let s339 = sc.world.player_tables.skill_def(339).unwrap().resolved_at_level(&root, 20);
    let ev302 = s302.event_skill_for(crate::player::MissleEventKind::Collide, 20)
        .or_else(|| s302.event_skill_for(crate::player::MissleEventKind::Fly, 20));
    let ev339 = s339.event_skill_for(crate::player::MissleEventKind::Collide, 20)
        .or_else(|| s339.event_skill_for(crate::player::MissleEventKind::Fly, 20))
        .or_else(|| s339.start_event_skill_for(20));
    report.record("302 cấp 20 gọi skill con 301", "Some((301, _))", format!("{ev302:?}"), ev302.is_some_and(|(id, _)| id == 301), String::new());
    report.record("339 cấp 20 gọi skill con 340", "Some((340, _))", format!("{ev339:?}"), ev339.is_some_and(|(id, _)| id == 340), String::new());
    println!("{}", report.to_markdown());
    report.assert_all_passed();
}

#[test]
#[cfg_attr(no_server_data, ignore = "cần data/server")]
fn scenario_4_kunlun_181_zero_dmg_and_curses_337() {
    let Some(sc) = ScenarioWorld::from_server_data(53) else { return };
    let mut report = ScenarioReport::new("4. Côn Lôn: 181 không gây sát thương và bùa 175/392/393/394 (#337)");
    let root = sc.world.root.lock().unwrap();
    let s181 = sc.world.player_tables.skill_def(181).expect("skill 181");
    let d181 = crate::player::SkillDef::evaluate_skill_damage_with_passives_and_weapon(
        &root,
        Some(&sc.world.player_tables),
        &[
            PlayerSkill { id: 168, level: 20, exp: 0 },
            PlayerSkill { id: 275, level: 20, exp: 0 },
        ],
        Some(s181),
        181,
        100,
        20,
        100,
        None,
        4,
    );
    report.record(
        "Skill 181 (Khí Tâm Phù) không gây sát thương kể cả khi có bị động 168/275",
        "phys=0, elem=0",
        format!("phys={}, elem={}", d181.phys_dmg, d181.elem_dmg),
        d181.phys_dmg == 0 && d181.elem_dmg == 0,
        String::new(),
    );
    for (cid, field_ok) in [
        (175u16, {
            let s = sc.world.player_tables.skill_def(175).unwrap();
            s.evaluate_curse(&root, 175, 20).cast_speed_v < 0
        }),
        (392, {
            let s = sc.world.player_tables.skill_def(392).unwrap();
            s.evaluate_curse(&root, 392, 20).range_return_p < 0
        }),
        (393, {
            let s = sc.world.player_tables.skill_def(393).unwrap();
            let c = s.evaluate_curse(&root, 393, 20);
            c.life_replenish_v < 0 && c.mana_replenish_v < 0
        }),
        (394, {
            let s = sc.world.player_tables.skill_def(394).unwrap();
            let c = s.evaluate_curse(&root, 394, 20);
            c.life_replenish_v < 0 && c.mana_replenish_v < 0
        }),
    ] {
        report.record(format!("Bùa Côn Lôn {cid} có chỉ số âm hợp lệ ở cấp 20"), "true", format!("{field_ok}"), field_ok, String::new());
    }
    println!("{}", report.to_markdown());
    report.assert_all_passed();
}

#[test]
#[cfg_attr(no_server_data, ignore = "cần data/server")]
fn scenario_5_wudu_shxt_scaling_330() {
    let Some(sc) = ScenarioWorld::from_server_data(53) else { return };
    let mut report = ScenarioReport::new("5. Ngũ Độc: tăng tiến 1x-9x và không lọt skill 120 (#330)");
    let root = sc.world.root.lock().unwrap();
    let list = crate::player::sect_skill_list("wudu");
    report.record("Không có skill 711", "false", format!("{}", list.contains(&711)), !list.contains(&711), String::new());
    check_monotonic_scaling(&mut report, &sc, &root, 1, &[63, 65, 68, 71, 74, 353, 355, 384]);
    println!("{}", report.to_markdown());
    report.assert_all_passed();
}
