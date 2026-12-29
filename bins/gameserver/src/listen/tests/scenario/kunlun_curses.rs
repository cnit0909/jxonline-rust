use super::*;

#[test]
#[cfg_attr(no_server_data, ignore = "cần data/server")]
fn scenario_kunlun_curses_replenish_and_181_339() {
    let Some(mut sc) = ScenarioWorld::from_server_data(53) else {
        return;
    };
    let mut report = ScenarioReport::new("Côn Lôn: bùa chú 175/392/393/394 và 181 (#339)");

    sc.spawn_player(PlayerCfg {
        faction: "昆仑派",
        series: 4,
        camp: 1,
        fight_state: 1,
        x: 1000,
        y: 1000,
        life: 500,
        mana: 100,
        ..PlayerCfg::new("kl_target", "MucTieu")
    });

    // Apply negative life_replenish_v and mana_replenish_v curse (like 393/394).
    let now = sc.world.frames.load(Ordering::Relaxed);
    sc.with_role_mut("kl_target", |r| {
        r.stats.life_max = 1_000;
        r.stats.life = 500;
        r.stats.mana_max = 1_000;
        r.stats.mana = 100;
        r.status.apply_curse(
            now,
            &crate::player::EvaluatedCurse {
                skill_id: 393,
                duration_frames: 200,
                life_replenish_v: -200,
                mana_replenish_v: -60,
                ..Default::default()
            },
        );
    });

    // Run 30 real server frames (`game_tick` fires 10-frame regen checks): HP clamps at >= 1, MP clamps at 0.
    let mut fx = crate::listen::NpcFx::default();
    for _ in 0..30 {
        crate::listen::game_tick(&sc.world, &mut fx);
    }
    let (hp_after, mp_after) = (sc.role_snapshot("kl_target").0, sc.role_snapshot("kl_target").1);
    report.record(
        "Bùa trừ hồi máu/mana (393/394) áp mỗi 10 frame và dừng ở biên (HP>=1, MP>=0)",
        "hp < 500 && hp >= 1, mp == 0",
        format!("hp={hp_after}, mp={mp_after}"),
        hp_after >= 1 && hp_after < 500 && mp_after == 0,
        String::new(),
    );

    println!("{}", report.to_markdown());
    report.assert_all_passed();
}

#[test]
#[cfg_attr(no_server_data, ignore = "cần data/server")]
fn scenario_skill_audit_fixes_cast_speed_range_ret_fallback_and_orbit_780() {
    let Some(mut sc) = ScenarioWorld::from_server_data(53) else {
        return;
    };
    let mut report = ScenarioReport::new(
        "Audit kỹ năng (#780): bùa 175 cast_speed, bùa 392 phản đòn tầm xa, bỏ fallback 10% HP/712, mnew MoveKind=3 (384)",
    );

    // 1. Côn Lôn 175 (Khi Hàn Ngạo Tuyết): giảm cast_speed làm tăng action_frames nội công
    // (`KNpc::DoMagic` 0x08096e80 / `KNpcAttribModify::CastSpeedV` 0x080ae680).
    sc.spawn_player(PlayerCfg {
        faction: "峨嵋派",
        series: 2,
        camp: 1,
        pk_mode: 2,
        fight_state: 1,
        x: 1000,
        y: 1000,
        life: 5_000,
        mana: 5_000,
        skills: vec![(80, 20), (85, 20)], // 80 nội công (IsPhysical=0), 85 ngoại công (IsPhysical=1)
        ..PlayerCfg::new("em_caster", "NgaMi")
    });
    sc.spawn_dummy(DummyCfg {
        id: 7801,
        x: 1120,
        y: 1000,
        hp: 100_000,
        ..DummyCfg::new(7801, 1120, 1000, 100_000)
    });

    let now0 = sc.world.frames.load(Ordering::Relaxed);
    let (base_magic_frames, base_phys_frames) = {
        let accounts = sc.world.accounts.lock().unwrap();
        let r = accounts["em_caster"].role.as_ref().unwrap();
        (
            r.action_frames(&sc.world.player_tables, 80, now0),
            r.action_frames(&sc.world.player_tables, 85, now0),
        )
    };
    // Áp bùa 175 cấp 20 (castspeed_v âm) lên NgaMi.
    let curse_175 = {
        let root = sc.world.root.lock().unwrap();
        sc.world.player_tables.skill_def(175).unwrap().evaluate_curse(&root, 175, 20)
    };
    sc.with_role_mut("em_caster", |r| {
        r.status.apply_curse(now0, &curse_175);
    });
    let (cursed_magic_frames, cursed_phys_frames) = {
        let accounts = sc.world.accounts.lock().unwrap();
        let r = accounts["em_caster"].role.as_ref().unwrap();
        (
            r.action_frames(&sc.world.player_tables, 80, now0),
            r.action_frames(&sc.world.player_tables, 85, now0),
        )
    };
    let first_cast = sc.exec("em_caster", "attack 7801 80");
    // Chạy đúng `base_magic_frames` tick: chưa đủ nhịp khi dính bùa 175 -> phải `fail too_fast`.
    sc.tick(base_magic_frames as u64);
    let early_cast = sc.exec("em_caster", "attack 7801 80");
    // Chạy thêm phần chênh lệch: đủ nhịp -> thi triển thành công.
    sc.tick((cursed_magic_frames - base_magic_frames) as u64);
    let ready_cast = sc.exec("em_caster", "attack 7801 80");

    let step1_ok = curse_175.cast_speed_v < 0
        && cursed_magic_frames > base_magic_frames
        && cursed_phys_frames == base_phys_frames
        && first_cast.contains("ok attack 7801")
        && early_cast.contains("fail too_fast")
        && ready_cast.contains("ok attack 7801");
    report.record(
        "Côn Lôn 175 (castspeed_v) kéo dài nhịp ra chiêu nội công, không ảnh hưởng ngoại công",
        "cursed_magic > base_magic, cursed_phys == base_phys, cast sớm bị fail too_fast",
        format!(
            "curse_cs={}, magic={base_magic_frames}->{cursed_magic_frames}, phys={base_phys_frames}->{cursed_phys_frames}, early={}",
            curse_175.cast_speed_v,
            early_cast.trim()
        ),
        step1_ok,
        format!("{early_cast}{ready_cast}"),
    );

    // 2. Côn Lôn 392 (Thúc Phược Chú): giảm phản đòn tầm xa trong PvP
    // (`KNpcAttribModify::RangeDamageReturnP` 0x080adfb0 / `KNpc::CalcDamage` 0x0809e790).
    sc.spawn_player(PlayerCfg {
        faction: "翠烟门",
        series: 2,
        camp: 2,
        pk_mode: 2,
        fight_state: 1,
        x: 1120,
        y: 1000,
        life: 10_000,
        mana: 5_000,
        skills: vec![(100, 20)], // Hộ Thể Hàn Băng: rangedamagereturn_p
        ..PlayerCfg::new("cy_reflect", "ThuyYen")
    });
    sc.spawn_player(PlayerCfg {
        faction: "唐门",
        series: 1,
        camp: 3,
        pk_mode: 2,
        fight_state: 1,
        x: 1000,
        y: 1000,
        life: 10_000,
        mana: 5_000,
        skills: vec![(45, 20)],
        ..PlayerCfg::new("tm_ranged", "DuongMon")
    });
    sc.exec("cy_reflect", "cast 100");
    let now_pvp = sc.world.frames.load(Ordering::Relaxed);
    let eval_ranged = crate::player::EvaluatedSkillDamage {
        phys_dmg: 2_000,
        ..Default::default()
    };
    let blow = crate::pk::Blow {
        eval: &eval_ranged,
        attack_rating: 1_000,
        is_melee: false,
        uses_ar: false,
        now: now_pvp,
        seed: 0x1234,
    };
    let ret_before = {
        let mut accounts = sc.world.accounts.lock().unwrap();
        let mut attacker = accounts.get_mut("tm_ranged").unwrap().role.take().unwrap();
        let mut target = accounts.get_mut("cy_reflect").unwrap().role.take().unwrap();
        let hp0 = attacker.stats.life;
        let _ = crate::pk::strike(
            &sc.world.player_tables,
            &mut attacker,
            "tm_ranged",
            &mut target,
            "cy_reflect",
            &blow,
        );
        let lost = hp0 - attacker.stats.life;
        attacker.stats.life = hp0;
        target.stats.life = target.stats.life_max;
        accounts.get_mut("tm_ranged").unwrap().role = Some(attacker);
        accounts.get_mut("cy_reflect").unwrap().role = Some(target);
        lost
    };
    let curse_392 = {
        let root = sc.world.root.lock().unwrap();
        sc.world.player_tables.skill_def(392).unwrap().evaluate_curse(&root, 392, 20)
    };
    sc.with_role_mut("cy_reflect", |r| {
        r.status.apply_curse(now_pvp, &curse_392);
    });
    let ret_after = {
        let mut accounts = sc.world.accounts.lock().unwrap();
        let mut attacker = accounts.get_mut("tm_ranged").unwrap().role.take().unwrap();
        let mut target = accounts.get_mut("cy_reflect").unwrap().role.take().unwrap();
        let hp0 = attacker.stats.life;
        let _ = crate::pk::strike(
            &sc.world.player_tables,
            &mut attacker,
            "tm_ranged",
            &mut target,
            "cy_reflect",
            &blow,
        );
        let lost = hp0 - attacker.stats.life;
        accounts.get_mut("tm_ranged").unwrap().role = Some(attacker);
        accounts.get_mut("cy_reflect").unwrap().role = Some(target);
        lost
    };
    let step2_ok = curse_392.range_return_p < 0 && ret_before > 0 && ret_after < ret_before;
    report.record(
        "Côn Lôn 392 (rangedamagereturn_p) làm giảm sát thương phản đòn tầm xa trong PvP",
        "ret_before > 0 && ret_after < ret_before",
        format!(
            "curse_ret={}, ret_before={ret_before}, ret_after={ret_after}",
            curse_392.range_return_p
        ),
        step2_ok,
        String::new(),
    );

    // 3. Bỏ fallback hồi 10% máu / đầy thể lực (#306) và bỏ hardcode 712:
    // Buff cấp thấp không ghi đè được buff cấp cao -> không được hồi máu hay hồi thể lực giả.
    sc.spawn_player(PlayerCfg {
        faction: "天王帮",
        series: 0,
        camp: 1,
        fight_state: 1,
        x: 1000,
        y: 1000,
        life: 500,
        mana: 5_000,
        skills: vec![(33, 5)],
        ..PlayerCfg::new("tw_buff", "ThienVuong")
    });
    sc.with_role_mut("tw_buff", |r| {
        r.stats.life_max = 2_000;
        r.stats.life = 500;
        r.stats.stamina_max = 200;
        r.stats.stamina = 40;
        // Đã có trạng thái 33 cấp 20 -> cast 33 cấp 5 bị từ chối ghi đè (`apply_skill_state == false`).
        r.stats.apply_skill_state(33, 20, 1_000);
    });
    let buff_resp = sc.exec("tw_buff", "cast 33");
    let (hp_no_fb, sp_no_fb) = {
        let accounts = sc.world.accounts.lock().unwrap();
        let r = accounts["tw_buff"].role.as_ref().unwrap();
        (r.stats.life, r.stats.stamina)
    };
    let step3_ok = hp_no_fb <= 500 && sp_no_fb == 40;
    report.record(
        "Không hồi 10% máu / đầy thể lực giả khi buff không ghi đè được (#306)",
        "hp <= 500 (trừ phí kỹ năng, không hồi +10%), stamina == 40",
        format!("hp={hp_no_fb}, stamina={sp_no_fb}"),
        step3_ok,
        buff_resp,
    );

    // 4. Ngũ Độc 384 (MoveKind=3): gói `mnew` gửi kèm bán kính quỹ đạo dương (>0) để client quay bám người đánh.
    sc.spawn_player(PlayerCfg {
        faction: "五毒教",
        series: 1,
        camp: 1,
        fight_state: 1,
        x: 1000,
        y: 1000,
        life: 5_000,
        mana: 5_000,
        weapon_particular: Some(1), // Đao bắt buộc cho Bách Độc Xuyên Tâm (384)
        skills: vec![(384, 20)],
        ..PlayerCfg::new("wd_orbit", "NguDoc")
    });
    sc.spawn_player(PlayerCfg {
        faction: "少林派",
        series: 0,
        camp: 1,
        fight_state: 1,
        x: 1080,
        y: 1000,
        life: 5_000,
        mana: 5_000,
        ..PlayerCfg::new("wd_obs", "QuanSat")
    });
    let (obs_tx, obs_rx) = std::sync::mpsc::channel::<String>();
    {
        let obs_sid = sc.world.accounts.lock().unwrap()["wd_obs"].active_session.unwrap();
        sc.world.push_txs.lock().unwrap().insert(obs_sid, obs_tx);
    }
    sc.exec("wd_orbit", "cast 384 1060 1000");
    sc.tick(20);
    let mnew_384 = obs_rx
        .try_iter()
        .flat_map(|chunk| chunk.lines().map(str::to_string).collect::<Vec<_>>())
        .find(|e| e.starts_with("mnew ") && e.split_whitespace().nth(3) == Some("384"));
    let (mk_384, arg_384) = mnew_384
        .as_deref()
        .map(|line| {
            let p: Vec<&str> = line.split_whitespace().collect();
            (
                p.get(9).and_then(|v| v.parse::<i32>().ok()).unwrap_or(-1),
                p.get(12).and_then(|v| v.parse::<i64>().ok()).unwrap_or(0),
            )
        })
        .unwrap_or((-1, 0));
    let step4_ok = mk_384 == 3 && arg_384 >= 50;
    report.record(
        "Ngũ Độc 384 gửi gói mnew với move_kind=3 và arg=speed+50 (bán kính quay bám người đánh)",
        "move_kind == 3 && arg >= 50",
        format!("move_kind={mk_384}, arg={arg_384}, line={mnew_384:?}"),
        step4_ok,
        mnew_384.unwrap_or_default(),
    );

    println!("{}", report.to_markdown());
    report.assert_all_passed();
}
