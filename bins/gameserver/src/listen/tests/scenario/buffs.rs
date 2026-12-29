use super::*;

#[test]
#[cfg_attr(no_server_data, ignore = "cần data/server")]
fn scenario_active_buffs_shaolin_gaibang_kunlun_306_320_335_338() {
    let Some(mut sc) = ScenarioWorld::from_server_data(53) else {
        return;
    };
    let mut report = ScenarioReport::new(
        "Buff chủ động Lua (#306): Thiếu Lâm 15/16/273 (#320), Cái Bang 124/130/277 (#335), Côn Lôn 171/173/178 (#338)",
    );

    sc.spawn_player(PlayerCfg {
        faction: "少林派",
        series: 0,
        camp: 1,
        fight_state: 1,
        x: 1000,
        y: 1000,
        life: 1_000,
        mana: 10_000,
        skills: vec![(15, 20), (16, 20), (273, 20), (124, 20), (130, 20), (277, 20), (171, 20), (173, 20), (178, 20)],
        ..PlayerCfg::new("buff", "TestBuff")
    });
    sc.with_role_mut("buff", |r| {
        r.stats.life_max = 10_000;
        r.stats.life = 1_000;
        r.stats.stamina_max = 1_000;
        r.stats.stamina = 200;
    });

    // 1. SkillStyle=0 buffs (15, 277, 171, 173) must NOT fall through to the 10% HP / full stamina fallback!
    for (sid, label) in [
        (15u16, "Thiếu Lâm 15 (Bất Động Minh Vương)"),
        (277, "Cái Bang 277 (Hoạt Bất Lưu Thủ)"),
        (171, "Côn Lôn 171 (Thanh Phong Phù)"),
        (173, "Côn Lôn 173 (Thiên Thanh Địa Trọc)"),
    ] {
        sc.with_role_mut("buff", |r| {
            r.stats.life = 1_000;
            r.stats.stamina = 200;
            r.stats.mana = 10_000;
            r.stats.skill_states.clear();
            r.stats.aura_bonuses.clear();
            r.reset_action_timers();
        });
        let out = sc.exec("buff", &format!("cast {sid}"));
        let (hp, _, _, _, states) = sc.role_snapshot("buff");
        let stamina = sc.world.accounts.lock().unwrap()["buff"].role.as_ref().unwrap().stats.stamina;
        let ok = !out.contains("fail ") && hp == 1_000 && stamina == 200 && states >= 1;
        report.record(
            format!("{label} áp buff Lua, không hồi HP/stamina fallback"),
            "hp=1000, stamina=200, states>=1",
            format!("hp={hp}, stamina={stamina}, states={states}"),
            ok,
            out,
        );
    }

    // 2. Timed damage/crit attributes extracted from Lua for 16, 273, 124, 130, 178.
    let extract = |sid: u16, lv: i32| {
        let sdef = sc.world.player_tables.skill_def(sid).expect("skill");
        let attrs = skill_attribs(&sc.world, sdef, lv);
        crate::aura::extract_timed_bonus_from_attrs(&attrs).0
    };
    let b16 = extract(16, 20);
    let b273 = extract(273, 20);
    let b124 = extract(124, 20);
    let b130 = extract(130, 20);
    let b178 = extract(178, 20);
    report.record(
        "Skill 16 & 273 có addphysicsdamage_p/addcolddamage_v/deadlystrikeenhance_p",
        "16 phys>0 (w=6); 273 phys>0, cold>0, deadly>0",
        format!(
            "16=({}, w={}) 273=({}, cold={}, deadly={})",
            b16.add_physics_dmg_p,
            b16.add_physics_dmg_weapon,
            b273.add_physics_dmg_p,
            b273.add_cold_dmg_v,
            b273.deadly_strike_p
        ),
        b16.add_physics_dmg_p > 0
            && b273.add_physics_dmg_p > 0
            && b273.add_cold_dmg_v > 0
            && b273.deadly_strike_p > 0,
        String::new(),
    );
    report.record(
        "Skill 124 (bổng w=2), 130 (deadly), 178 (đao w=1, deadly)",
        "124 phys>0 w=2; 130 deadly>0; 178 phys>0 w=1 deadly>0",
        format!(
            "124=({}, w={}) 130=(deadly={}) 178=({}, w={}, deadly={})",
            b124.add_physics_dmg_p,
            b124.add_physics_dmg_weapon,
            b130.deadly_strike_p,
            b178.add_physics_dmg_p,
            b178.add_physics_dmg_weapon,
            b178.deadly_strike_p
        ),
        b124.add_physics_dmg_p > 0
            && b124.add_physics_dmg_weapon == 2
            && b130.deadly_strike_p > 0
            && b178.add_physics_dmg_p > 0
            && b178.add_physics_dmg_weapon == 1
            && b178.deadly_strike_p > 0,
        String::new(),
    );

    println!("{}", report.to_markdown());
    report.assert_all_passed();
}

#[test]
#[cfg_attr(no_server_data, ignore = "cần data/server")]
fn scenario_special_skills_phi_toc_phao_hoa_rose() {
    let Some(sc) = ScenarioWorld::from_server_data(53) else {
        return;
    };
    let mut report = ScenarioReport::new("Kỹ năng đặc biệt: Phi Tốc hoàn (261), Pháo Hoa (251), Vòng tròn hoa hồng (688)");

    // 1. Phi Tốc hoàn (261, feisu-wan.lua) yields attackspeed_v = 50 for 5400 frames.
    let s261 = sc.world.player_tables.skill_def(261).expect("skill 261");
    let a261 = skill_attribs(&sc.world, s261, 1);
    let (b261, f261) = crate::aura::extract_timed_bonus_from_attrs(&a261);
    report.record(
        "Phi Tốc hoàn (261) trả attackspeed_v=50 trong 5400 frame",
        "attack_speed=50, frames=5400",
        format!("attack_speed={}, frames={f261}", b261.attack_speed),
        b261.attack_speed == 50 && f261 == 5400,
        String::new(),
    );

    // 2. Pháo Hoa (251) and Vòng tròn hoa hồng (688) exist in skills.txt with expected MoveKind.
    let s251 = sc.world.player_tables.skill_def(251).expect("skill 251");
    let s688 = sc.world.player_tables.skill_def(688).expect("skill 688");
    report.record(
        "Pháo Hoa (251) MoveKind=0 và Vòng tròn hoa hồng (688) MoveKind=4",
        "251.mk=0, 688.mk=4",
        format!("251.mk={}, 688.mk={}", s251.missle_move_kind, s688.missle_move_kind),
        s251.missle_move_kind == 0 && s688.missle_move_kind == 4,
        String::new(),
    );

    println!("{}", report.to_markdown());
    report.assert_all_passed();
}
