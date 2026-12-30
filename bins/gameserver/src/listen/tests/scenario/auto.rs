use super::*;
use crate::item::{GroundItem, GroundKind, ITEM_GENRE_TOWNPORTAL};
use jx_auto::{
    AutoAction, AutoConfig, AutoDrop, AutoInput, AutoNotice, AutoNpc, AutoPlayer, AutoState,
    BuffCandidate, CombatCandidate, PickupFilter,
};

fn snapshot_player(sc: &ScenarioWorld, acct: &str) -> AutoPlayer {
    let accounts = sc.world.accounts.lock().unwrap();
    let role = accounts[acct].role.as_ref().unwrap();
    let quick_count = |slot: usize| -> i32 {
        let Some(q) = role.stats.quick_potions[slot] else {
            return 0;
        };
        role.stats
            .bag
            .iter()
            .filter(|it| it.genre == q.genre && it.detail == q.detail && it.particular == q.particular)
            .map(|it| (it.count as i32).max(1))
            .sum()
    };
    AutoPlayer {
        pos: [role.x as f32, role.y as f32],
        hp: role.stats.life,
        hp_max: role.stats.life_max,
        mp: role.stats.mana,
        mp_max: role.stats.mana_max,
        fight_state: role.stats.fight_state.clamp(0, 255) as u8,
        potions: [quick_count(0), quick_count(1), quick_count(2)],
        is_poisoned: false,
        anti_poison_slot: None,
        money: role.stats.cash,
        min_equip_durability: None,
        bag_free_cells: 60,
        is_jumping: false,
        attack_cd: 0.0,
        attack_target: None,
        pickup_target: None,
        has_move_target: false,
    }
}

fn snapshot_npcs(sc: &ScenarioWorld) -> Vec<AutoNpc> {
    sc.world
        .npcs
        .lock()
        .unwrap()
        .iter()
        .filter(|n| n.world == sc.world_id)
        .map(|n| AutoNpc {
            id: n.id,
            pos: [n.x as f32, n.y as f32],
            hp: n.hp,
            hp_max: n.hp_max,
            alive: n.hp > 0,
            is_monster: true,
            is_boss: false,
            is_contested: false,
        })
        .collect()
}

fn snapshot_drops(sc: &ScenarioWorld) -> Vec<AutoDrop> {
    sc.world
        .ground_items
        .lock()
        .unwrap()
        .iter()
        .filter(|d| d.world == sc.world_id)
        .map(|d| {
            let (is_money, quality) = match &d.kind {
                GroundKind::Money(_) => (true, 0),
                GroundKind::Item(it) => (false, it.quality),
            };
            AutoDrop {
                id: d.id,
                pos: [d.x as f32, d.y as f32],
                is_money,
                quality,
                genre: match &d.kind {
                    GroundKind::Money(_) => 0,
                    GroundKind::Item(it) => it.genre,
                },
                detail: match &d.kind {
                    GroundKind::Money(_) => 0,
                    GroundKind::Item(it) => it.detail,
                },
                magics: match &d.kind {
                    GroundKind::Money(_) => Vec::new(),
                    GroundKind::Item(it) => it.magic.iter().map(|m| (m.attr_id, m.val)).collect(),
                },
            }
        })
        .collect()
}

fn add_potion_to_slot(sc: &ScenarioWorld, acct: &str, slot: usize, detail: u8, level: i32, count: u16) {
    let uid = sc.world.next_uid.fetch_add(1, Ordering::Relaxed);
    let item = sc
        .world
        .item_catalog
        .make_potion(uid, detail, level, count)
        .expect("potion template");
    let q = jx_role::QuickPotionRef {
        genre: item.genre,
        detail: item.detail,
        particular: item.particular,
        level: item.level,
    };
    sc.with_role_mut(acct, |r| {
        r.stats.add_to_bag(item).expect("bag space");
        r.stats.quick_potions[slot] = Some(q);
    });
}

#[test]
#[cfg_attr(no_server_data, ignore = "cần data/server")]
fn scenario_jx_auto_end_to_end_674() {
    let Some(mut sc) = ScenarioWorld::from_server_data(53) else {
        return;
    };
    let mut report = ScenarioReport::new("jx-auto end-to-end headless scenario (#674)");
    sc.world
        .revive_positions
        .insert((53, 19), (1622 * 32, 3190 * 32));
    sc.spawn_player(PlayerCfg {
        faction: "wudang",
        series: 4,
        camp: 1,
        level: 50,
        x: 1000,
        y: 1000,
        life: 1000,
        mana: 1000,
        fight_state: 0,
        skills: vec![(157, 10), (53, 1)], // Tọa Vọng Vô Ngã (buff) + cơ bản
        ..PlayerCfg::new("auto1", "AutoBot")
    });
    sc.with_role_mut("auto1", |r| {
        r.stats.rev_pos = (53, 19);
    });
    // Stock HP (slot 0), MP (slot 1), Dual (slot 2) potions and a TownPortal.
    add_potion_to_slot(&sc, "auto1", 0, 0, 1, 2);
    add_potion_to_slot(&sc, "auto1", 1, 1, 1, 2);
    add_potion_to_slot(&sc, "auto1", 2, 2, 1, 1);
    let tp_uid = sc.world.next_uid.fetch_add(1, Ordering::Relaxed);
    let tp_item = sc
        .world
        .item_catalog
        .make_lua_item(ITEM_GENRE_TOWNPORTAL, 0, 0, 1, 0, tp_uid)
        .expect("TownPortal");
    sc.with_role_mut("auto1", |r| {
        r.stats.add_to_bag(tp_item).expect("bag space for portal");
    });

    let mut cfg = AutoConfig {
        auto_portal: true,
        ..AutoConfig::default()
    };
    let mut state = AutoState::default();
    state.toggle([1000.0, 1000.0]);
    let buffs = [BuffCandidate {
        id: 157,
        is_aura: false,
        is_physical: false,
        remaining_secs: 0.0,
    }];
    let combat = [CombatCandidate {
        id: 53,
        usable: true,
    }];

    // 1. Safe-zone warning fires once when fight_state == 0.
    let p = snapshot_player(&sc, "auto1");
    let acts1 = jx_auto::tick(
        &mut state,
        &AutoInput {
            dt: 0.05,
            config: &cfg,
            player: &p,
            buff_skills: &[],
            combat_candidates: &combat,
            basic_skill: 53,
            npcs: &[],
            drops: &[],
            allies: &[],
        },
    );
    let acts1_repeat = jx_auto::tick(
        &mut state,
        &AutoInput {
            dt: 0.05,
            config: &cfg,
            player: &p,
            buff_skills: &[],
            combat_candidates: &combat,
            basic_skill: 53,
            npcs: &[],
            drops: &[],
            allies: &[],
        },
    );
    report.record(
        "Cảnh báo khu an toàn",
        "Báo 1 lần khi fight_state=0",
        format!("lần1={acts1:?}, lần2={acts1_repeat:?}"),
        acts1 == vec![AutoAction::SystemMessage(AutoNotice::SafeZone)] && acts1_repeat.is_empty(),
        "",
    );

    // 2. Enter combat zone, trigger dual potion (slot 3) & buff cast against real server.
    sc.with_role_mut("auto1", |r| {
        r.stats.fight_state = 1;
        r.stats.life = 300; // 30% <= 35% -> dual potion (slot 3)
    });
    let p = snapshot_player(&sc, "auto1");
    let acts2 = jx_auto::tick(
        &mut state,
        &AutoInput {
            dt: 0.05,
            config: &cfg,
            player: &p,
            buff_skills: &buffs,
            combat_candidates: &combat,
            basic_skill: 53,
            npcs: &[],
            drops: &[],
            allies: &[],
        },
    );
    let mut potion_reply = String::new();
    let mut buff_reply = String::new();
    for act in &acts2 {
        match act {
            AutoAction::UsePotion(slot) => potion_reply = sc.exec("auto1", &format!("usepotion {slot}")),
            AutoAction::CastBuff { skill_id, .. } => buff_reply = sc.exec("auto1", &format!("cast {skill_id}")),
            _ => {}
        }
    }
    report.record(
        "Thuốc đôi ô 3 & tự buff",
        "Emit UsePotion(3) + CastBuff(157), server nhận cả 2",
        format!("acts={acts2:?}"),
        acts2.contains(&AutoAction::UsePotion(3))
            && acts2.contains(&AutoAction::CastBuff {
                skill_id: 157,
                is_aura: false,
                is_physical: false,
            })
            && potion_reply.contains("ok usepotion")
            && buff_reply.contains("ok cast"),
        format!("potion={potion_reply} | buff={buff_reply}"),
    );

    // 3. Wait out buff cast frames, then target acquisition prioritizes low-HP mob (<= 20%) and hits real server NPC.
    sc.tick(25);
    sc.spawn_dummy(DummyCfg::new(10, 1040, 1000, 1000)); // closer full HP
    sc.spawn_dummy(DummyCfg::new(11, 1070, 1000, 1000)); // further, inside melee range, set to 15% HP
    sc.world
        .npcs
        .lock()
        .unwrap()
        .iter_mut()
        .find(|n| n.id == 11)
        .unwrap()
        .hp = 150;
    let p = snapshot_player(&sc, "auto1");
    let npcs = snapshot_npcs(&sc);
    let acts3 = jx_auto::tick(
        &mut state,
        &AutoInput {
            dt: 0.05,
            config: &cfg,
            player: &p,
            buff_skills: &buffs,
            combat_candidates: &combat,
            basic_skill: 53,
            npcs: &npcs,
            drops: &[],
            allies: &[],
        },
    );
    let atk_reply = if let Some(AutoAction::Attack { target_id, skill_id }) = acts3.first() {
        sc.exec("auto1", &format!("attack {target_id} {skill_id}"))
    } else {
        String::new()
    };
    report.record(
        "Chọn quái yếu & gửi attack",
        "Ưu tiên NPC #11 (15% HP) và server nhận ok attack",
        format!("acts={acts3:?}"),
        acts3 == vec![AutoAction::Attack { target_id: 11, skill_id: 53 }]
            && atk_reply.contains("ok attack"),
        atk_reply,
    );

    // 4. Anti-stuck blacklists NPC #10 (> 10% HP) after 4.0s exact, then re-targets NPC #11.
    let mut p_stuck = snapshot_player(&sc, "auto1");
    p_stuck.attack_target = Some(10);
    let mut cleared = false;
    for _ in 0..65 {
        let out = jx_auto::tick(
            &mut state,
            &AutoInput {
                dt: 0.0625,
                config: &cfg,
                player: &p_stuck,
                buff_skills: &[],
                combat_candidates: &combat,
                basic_skill: 53,
                npcs: &npcs,
                drops: &[],
                allies: &[],
            },
        );
        if out.contains(&AutoAction::ClearTarget) {
            cleared = true;
            break;
        }
    }
    report.record(
        "Chống kẹt quái (4s -> blacklist 12s)",
        "ClearTarget & blacklist NPC #10",
        format!("cleared={cleared}, blacklisted={}", state.blacklist.contains_key(&10)),
        cleared && state.blacklist.contains_key(&10),
        "",
    );

    // 5. Loot pickup on real ground_items respects GoldAndMoney filter.
    sc.world.ground_items.lock().unwrap().push(GroundItem {
        id: 501,
        world: 53,
        x: 1020,
        y: 1000,
        spawned_tick: 1,
        owner: Some("auto1".into()),
        belong_until: 9999,
        life_ticks: 9999,
        kind: GroundKind::Money(123),
    });
    cfg.pickup = PickupFilter::GoldAndMoney;
    let p = snapshot_player(&sc, "auto1");
    let drops = snapshot_drops(&sc);
    let acts5 = jx_auto::tick(
        &mut state,
        &AutoInput {
            dt: 0.05,
            config: &cfg,
            player: &p,
            buff_skills: &[],
            combat_candidates: &combat,
            basic_skill: 53,
            npcs: &[],
            drops: &drops,
            allies: &[],
        },
    );
    let cash_before = sc.world.accounts.lock().unwrap()["auto1"].role.as_ref().unwrap().stats.cash;
    let pickup_reply = if let Some(AutoAction::PickDrop(did)) = acts5.first() {
        sc.exec("auto1", &format!("pickup {did}"))
    } else {
        String::new()
    };
    let cash_after = sc.world.accounts.lock().unwrap()["auto1"].role.as_ref().unwrap().stats.cash;
    report.record(
        "Nhặt tiền thật từ đất",
        "PickDrop(501), server cộng +123 lượng",
        format!("acts={acts5:?}, delta={}", cash_after - cash_before),
        acts5 == vec![AutoAction::PickDrop(501)]
            && pickup_reply.contains("ok pickup")
            && cash_after - cash_before == 123,
        pickup_reply,
    );

    // 6. Return to anchor when idle beyond 180px.
    sc.with_role_mut("auto1", |r| {
        r.x = 1300;
        r.y = 1000;
    });
    state.pickup_cd = 0.0;
    let p = snapshot_player(&sc, "auto1");
    let acts6 = jx_auto::tick(
        &mut state,
        &AutoInput {
            dt: 0.05,
            config: &cfg,
            player: &p,
            buff_skills: &[],
            combat_candidates: &combat,
            basic_skill: 53,
            npcs: &[],
            drops: &[],
            allies: &[],
        },
    );
    let move_reply = if let Some(AutoAction::MoveToAnchor(pos)) = acts6.first() {
        sc.exec("auto1", &format!("move {} {}", pos[0] as i32, pos[1] as i32))
    } else {
        String::new()
    };
    report.record(
        "Quay về tâm bãi",
        "MoveToAnchor([1000,1000]), server chấp nhận move",
        format!("acts={acts6:?}"),
        acts6 == vec![AutoAction::MoveToAnchor([1000.0, 1000.0])] && move_reply.contains("ok move"),
        move_reply,
    );

    // 7. Emergency TownPortal when HP <= 18% and both HP & dual potions are gone.
    sc.with_role_mut("auto1", |r| {
        r.stats.bag.retain(|it| it.genre != 1); // empty all potions
        r.stats.life = 150; // 15% <= 18%
    });
    let p = snapshot_player(&sc, "auto1");
    let acts7 = jx_auto::tick(
        &mut state,
        &AutoInput {
            dt: 0.05,
            config: &cfg,
            player: &p,
            buff_skills: &[],
            combat_candidates: &combat,
            basic_skill: 53,
            npcs: &[],
            drops: &[],
            allies: &[],
        },
    );
    let tp_reply = if matches!(acts7.first(), Some(AutoAction::UsePortal)) {
        sc.exec("auto1", "use_portal")
    } else {
        String::new()
    };
    report.record(
        "Thổ Địa Phù nguy kịch",
        "Tắt Auto, gửi use_portal, server thực thi ok",
        format!("enabled={}, acts={acts7:?}", state.enabled),
        !state.enabled
            && matches!(acts7.first(), Some(AutoAction::UsePortal))
            && !tp_reply.starts_with("fail"),
        tp_reply,
    );

    report.assert_all_passed();
}
