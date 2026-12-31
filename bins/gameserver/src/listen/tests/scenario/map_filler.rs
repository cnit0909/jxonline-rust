//! End-to-end headless scenario verification for ephemeral map-filler bots (#948, #950).
//!
//! Covers exact-`N` unlimited spawning (including `N > 30`, no `Y` headcount subtraction),
//! Admin Panel `test_tool map_bots <N>` & non-admin guard, 15s anti-stuck terrain recovery,
//! player PT auto-accept, Đồ sát PK retaliation + zero-drop death + revive & `Thần Hành Phù`
//! return, trade refusal, rate-limited Vietnamese `say near` chatter, and immediate `N = 0` wipe.

use super::*;
use crate::module::simbot::map_filler;

#[test]
#[cfg_attr(no_server_data, ignore = "cần data/server")]
fn map_filler_end_to_end_interactions_admin_pk_pt_chat_and_despawn() {
    let Some(mut sc) = ScenarioWorld::from_server_data(70) else {
        return;
    };
    let mut report = ScenarioReport::new(
        "Bot luyện công động: sinh đúng N không giới hạn, chống kẹt 15s, PT, đánh trả PK, không rơi đồ, phù lên lại, chặn trade & chat gần (#948, #950)",
    );

    // Ensure map 70 has >= 6 training mobs and map 53 is available as revive town.
    sc.world.loaded_worlds.insert(53, (1600, 3200));
    sc.world.loaded_worlds.insert(70, (1000, 1000));
    for i in 0..6u32 {
        let mut mob = test_npc(70, 9100 + i, 1200 + (i as i32) * 140, 1000, "Quái Luyện Công");
        mob.kind = 0;
        mob.level = 40;
        mob.hp = 2000;
        mob.hp_max = 2000;
        sc.world.npcs.lock().unwrap().push(mob);
    }

    // Admin player grinding on map 70 + non-admin player.
    crate::module::admin_card::set_admins(&sc.world.modules, &["gm_hero"]);
    sc.spawn_player(PlayerCfg {
        faction: "天王帮",
        series: 0,
        camp: 1,
        pk_mode: 0,
        level: 80,
        x: 1000,
        y: 1000,
        life: 15_000,
        mana: 5_000,
        fight_state: 1,
        skills: vec![(323, 20)],
        ..PlayerCfg::new("gm_hero", "GmHero")
    });
    sc.spawn_player(PlayerCfg {
        faction: "武当派",
        series: 4,
        camp: 1,
        pk_mode: 0,
        level: 50,
        x: 1050,
        y: 1000,
        life: 8_000,
        mana: 4_000,
        fight_state: 1,
        ..PlayerCfg::new("normal_user", "NormalUser")
    });

    // 1. Non-admin rejected; Admin sets N = 5 -> spawns exact 5 bots (not 5 - 2 = 3).
    let denied = sc.exec("normal_user", "test_tool map_bots 5");
    report.record(
        "Chặn non-admin",
        "fail admin_card_denied",
        denied.trim(),
        denied.contains("fail admin_card_denied"),
        &denied,
    );

    let set_5 = sc.exec("gm_hero", "test_tool map_bots 5");
    let (n5, active5) = map_filler::status(&sc.world);
    report.record(
        "Admin đặt N=5 -> sinh đúng 5 bot (không trừ player)",
        "N=5, active=5",
        format!("N={n5}, active={active5}"),
        set_5.contains("ok test_tool map_bots 5") && n5 == 5 && active5 == 5,
        &set_5,
    );

    // 1b. Unlimited N > 30: Admin sets N = 45 -> fast-fill reaches 45 bots without 30 cap.
    let set_45 = sc.exec("gm_hero", "test_tool map_bots 45");
    // Continue from the harness clock: going back in time would stall the reconcile interval.
    let mut t = sc.world.frames.load(std::sync::atomic::Ordering::Relaxed);
    for _ in 0..30 {
        t += 1;
        sc.world.frames.store(t, std::sync::atomic::Ordering::Relaxed);
        map_filler::tick(&sc.world, t);
        if map_filler::status(&sc.world).1 == 45 {
            break;
        }
    }
    let (n45, active45) = map_filler::status(&sc.world);
    report.record(
        "Admin đặt N=45 (vượt trần 30 cũ) -> đủ 45 bot",
        "N=45, active=45",
        format!("N={n45}, active={active45}"),
        set_45.contains("ok test_tool map_bots 45") && n45 == 45 && active45 == 45,
        &set_45,
    );

    // Trim back down to N = 5 for focused interaction & anti-stuck checks.
    let _ = sc.exec("gm_hero", "test_tool map_bots 5");
    assert_eq!(map_filler::status(&sc.world), (5, 5));

    // 1c. Anti-stuck 15s watchdog: wedge a bot far from all monsters with 0 progress -> auto-relocates.
    let bot_acct = {
        // Same-camp players cannot attack each other, so the PK step needs a bot of another camp.
        let accts: Vec<String> = {
            let st = crate::module::simbot::lock_map_filler(&sc.world);
            st.bots.iter().map(|b| b.account.clone()).collect()
        };
        let acc = sc.world.accounts.lock().unwrap();
        let gm_camp = acc["gm_hero"].role.as_ref().unwrap().stats.camp;
        accts
            .into_iter()
            .find(|a| acc[a].role.as_ref().unwrap().stats.camp != gm_camp)
            .expect("a filler bot of another camp")
    };
    let wedged_pos = (-50_000, -50_000);
    {
        let mut st = crate::module::simbot::lock_map_filler(&sc.world);
        let bot = st.bots.iter_mut().find(|b| b.account == bot_acct).unwrap();
        bot.home_spot = wedged_pos;
        bot.stuck.reset(wedged_pos, t);
    }
    sc.with_role_mut(&bot_acct, |r| {
        r.world = 70;
        r.x = wedged_pos.0;
        r.y = wedged_pos.1;
        r.stats.set_fight_state(1);
    });
    for _ in 0..(16 * 18) {
        t += 1;
        sc.world.frames.store(t, std::sync::atomic::Ordering::Relaxed);
        map_filler::tick(&sc.world, t);
        let escaped = sc
            .world
            .accounts
            .lock()
            .unwrap()
            .get(&bot_acct)
            .and_then(|a| a.role.as_ref())
            .is_some_and(|r| (r.x, r.y) != wedged_pos && r.x > 0 && r.y > 0);
        if escaped {
            break;
        }
    }
    let after_wedge = {
        let acc = sc.world.accounts.lock().unwrap();
        let r = acc[&bot_acct].role.as_ref().unwrap();
        (r.x, r.y)
    };
    report.record(
        "Bot bị kẹt địa hình -> tự thoát kẹt trong <= 15s",
        "tọa độ > (0, 0) gần bãi quái",
        format!("{after_wedge:?}"),
        after_wedge != wedged_pos && after_wedge.0 > 0 && after_wedge.1 > 0,
        "",
    );

    // Place bot near gm_hero for interaction tests.
    let bot_hash = crate::team::fnv1a(&bot_acct);
    sc.with_role_mut(&bot_acct, |r| {
        r.world = 70;
        r.x = 1040;
        r.y = 1000;
        r.stats.set_fight_state(1);
    });

    // 2. Trade request targeting map-filler bot must be refused.
    let trade_rep = sc.exec("gm_hero", &format!("trade {bot_hash}"));
    report.record(
        "Chặn giao dịch với bot động",
        "fail trade_refused",
        trade_rep.trim(),
        trade_rep.contains("fail trade_refused"),
        &trade_rep,
    );

    // 3. Player invites map-filler bot to PT -> bot accepts via `team_reply` and joins party.
    let inv_rep = sc.exec("gm_hero", &format!("team_invite {bot_hash}"));
    let mut saw_near_chat = false;
    let mut sample_chat = String::new();
    for _ in 0..20 {
        t += 1;
        sc.world.frames.store(t, std::sync::atomic::Ordering::Relaxed);
        map_filler::tick(&sc.world, t);
        let acc = sc.world.accounts.lock().unwrap();
        let gm = acc["gm_hero"].role.as_ref().unwrap();
        if let Some(line) = gm.pending_events.iter().find(|e| e.starts_with("chat near ")) {
            saw_near_chat = true;
            if sample_chat.is_empty() {
                sample_chat = line.clone();
            }
        }
    }
    let (gm_team, bot_team) = {
        let acc = sc.world.accounts.lock().unwrap();
        (
            acc["gm_hero"].role.as_ref().unwrap().team_id,
            acc[&bot_acct].role.as_ref().unwrap().team_id,
        )
    };
    report.record(
        "Người chơi mời PT -> bot tự nhận",
        "gm_team == bot_team != 0",
        format!("gm={gm_team}, bot={bot_team}"),
        inv_rep.contains("ok team_invite") && gm_team != 0 && gm_team == bot_team,
        &inv_rep,
    );

    // Leave party before PK test so they are not teammates, and place bot in melee range.
    let _ = sc.exec("gm_hero", "team_dismiss");
    sc.with_role_mut(&bot_acct, |r| {
        r.world = 70;
        r.x = 1028;
        r.y = 1000;
        r.stats.set_fight_state(1);
    });

    // 4. Player switches to Đồ sát (`pk 2`) and attacks the bot -> bot retaliates & emits near-chat.
    let _ = sc.exec("gm_hero", "pk 2");
    let gm_hp_before = sc.world.accounts.lock().unwrap()["gm_hero"]
        .role
        .as_ref()
        .unwrap()
        .stats
        .life;
    let atk_rep = sc.exec("gm_hero", &format!("attack {bot_hash} 53"));

    let mut saw_retaliation = false;
    for _ in 0..60 {
        t += 1;
        sc.world.frames.store(t, std::sync::atomic::Ordering::Relaxed);
        map_filler::tick(&sc.world, t);
        let acc = sc.world.accounts.lock().unwrap();
        let gm = acc["gm_hero"].role.as_ref().unwrap();
        let bot = acc[&bot_acct].role.as_ref().unwrap();
        if gm.stats.life < gm_hp_before || bot.stats.pk_mode == 2 {
            saw_retaliation = true;
        }
        if let Some(line) = gm.pending_events.iter().find(|e| e.starts_with("chat near ")) {
            saw_near_chat = true;
            if sample_chat.is_empty() {
                sample_chat = line.clone();
            }
        }
    }
    report.record(
        "Người chơi Đồ sát -> bot đánh trả",
        "bot bật phản đòn (pk 2 / gây sát thương)",
        format!("retaliated={saw_retaliation}"),
        saw_retaliation,
        &atk_rep,
    );
    report.record(
        "Chat gần tiếng Việt SHXT",
        "nhận sự kiện chat near",
        if saw_near_chat { sample_chat.clone() } else { "none".into() },
        saw_near_chat,
        &sample_chat,
    );

    // 5. Kill the bot -> zero drops -> revives in town -> uses `Thần Hành Phù` -> returns to map 70.
    let ground_before = sc.world.ground_items.lock().unwrap().len();
    {
        let mut acc = sc.world.accounts.lock().unwrap();
        acc.get_mut(&bot_acct).unwrap().role.as_mut().unwrap().stats.life = 0;
        crate::pk::settle_death(&sc.world, &mut acc, &bot_acct, "gm_hero", t);
    }
    let ground_after = sc.world.ground_items.lock().unwrap().len();
    report.record(
        "Hạ gục bot không rơi đồ/tiền",
        format!("ground={ground_before}"),
        format!("ground={ground_after}"),
        ground_after == ground_before,
        "",
    );

    let start_dead_t = t;
    for _ in 0..320 {
        t += 1;
        sc.world.frames.store(t, std::sync::atomic::Ordering::Relaxed);
        map_filler::tick(&sc.world, t);
        let back = sc
            .world
            .accounts
            .lock()
            .unwrap()
            .get(&bot_acct)
            .and_then(|a| a.role.as_ref())
            .is_some_and(|r| !r.stats.is_dead() && r.world == 70 && r.stats.fight_state != 0);
        if back && t > start_dead_t + 9 * 18 {
            break;
        }
    }
    let returned = sc
        .world
        .accounts
        .lock()
        .unwrap()
        .get(&bot_acct)
        .and_then(|a| a.role.as_ref())
        .is_some_and(|r| !r.stats.is_dead() && r.world == 70 && r.stats.fight_state != 0);
    report.record(
        "Chết -> hồi sinh -> dùng phù lên lại map 70",
        "alive on map 70, fight=1",
        format!("returned={returned}"),
        returned,
        "",
    );

    // 6. Admin sets N = 0 -> immediate clean wipe.
    let zero_rep = sc.exec("gm_hero", "test_tool map_bots 0");
    let wiped = zero_rep.contains("ok test_tool map_bots 0 active=0")
        && map_filler::status(&sc.world) == (0, 0);
    report.record(
        "Admin đặt N=0 -> tắt sạch ngay",
        "N=0, active=0",
        format!("{:?}", map_filler::status(&sc.world)),
        wiped,
        &zero_rep,
    );

    report.assert_all_passed();
}
