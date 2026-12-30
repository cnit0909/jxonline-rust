//! Headless scenario test for skill area and aura cell ranges (#103 / `85l6`).

use super::*;
use crate::aura::{resolve_aura_spec, tick_auras, AURA_PULSE_INTERVAL_TICKS};
use crate::combat::{in_missile_damage_cells, in_skill_cells, SKILL_CELL_SIZE};
use std::collections::{HashMap, HashSet};

#[test]
#[cfg_attr(no_server_data, ignore = "cần data/server")]
fn scenario_skill_and_aura_cell_range_103() {
    let Some(mut sc) = ScenarioWorld::from_server_data(53) else {
        return;
    };
    let mut report = ScenarioReport::new("Phạm vi skill vùng và vòng sáng theo ô (#103)");

    // 1. CheckCollision square cells (`KRegionSearcher::GetNextNpc`, 0x08109fe0):
    //    R = 2, 3, 4 -> 3x3 (9), 5x5 (25), 7x7 (49) cells; corner (R-1, R-1) hits, (R, 0) misses.
    let origin = (1000 * SKILL_CELL_SIZE + 16, 1000 * SKILL_CELL_SIZE + 16);
    for (range, expected_count) in [(2, 9), (3, 25), (4, 49)] {
        let mut hits = 0;
        for dx in -6..=6 {
            for dy in -6..=6 {
                let target = (origin.0 + dx * SKILL_CELL_SIZE, origin.1 + dy * SKILL_CELL_SIZE);
                hits += i32::from(in_skill_cells(origin, target, range));
            }
        }
        let corner = (
            origin.0 + (range - 1) * SKILL_CELL_SIZE,
            origin.1 + (range - 1) * SKILL_CELL_SIZE,
        );
        let outside = (origin.0 + range * SKILL_CELL_SIZE, origin.1);
        let corner_ok = in_skill_cells(origin, corner, range);
        let outside_ok = !in_skill_cells(origin, outside, range);
        report.record(
            format!("GetNextNpc (vùng vuông va chạm) R={range}"),
            format!("{expected_count} ô, góc ({0},{0}) trúng, ({range},0) trượt", range - 1),
            format!("hits={hits}, corner={corner_ok}, outside_miss={outside_ok}"),
            hits == expected_count && corner_ok && outside_ok,
            String::new(),
        );
    }

    // 2. ProcessCollision round cells (`KRegionSearcher::GetNextNpcRound`, 0x0810a4c0):
    //    dx² + dy² <= R²; direct hit with DmgRange=1 only hits struck cell; DmgRange=0 deals no AoE.
    for (range, out_corner) in [(2, (2, 1)), (3, (3, 1)), (4, (3, 3))] {
        let axis_edge = (origin.0 + range * SKILL_CELL_SIZE, origin.1);
        let axis_out = (origin.0 + (range + 1) * SKILL_CELL_SIZE, origin.1);
        let corner_pt = (
            origin.0 + out_corner.0 * SKILL_CELL_SIZE,
            origin.1 + out_corner.1 * SKILL_CELL_SIZE,
        );
        let edge_ok = in_missile_damage_cells(origin, axis_edge, range, false);
        let out_ok = !in_missile_damage_cells(origin, axis_out, range, false);
        let corner_miss = !in_missile_damage_cells(origin, corner_pt, range, false);
        report.record(
            format!("GetNextNpcRound (vùng tròn sát thương) R={range}"),
            format!("({range},0) trúng, ({},0) và {out_corner:?} trượt", range + 1),
            format!("axis_edge={edge_ok}, axis_out_miss={out_ok}, corner_miss={corner_miss}"),
            edge_ok && out_ok && corner_miss,
            String::new(),
        );
    }

    let direct_ok = in_missile_damage_cells(origin, origin, 1, true)
        && !in_missile_damage_cells(origin, (origin.0 + SKILL_CELL_SIZE, origin.1), 1, true)
        && !in_missile_damage_cells(origin, origin, 0, false);
    report.record(
        "DmgRange=1 trực tiếp chỉ xét ô chạm; DmgRange=0 không nổ lan",
        "same_cell=true, adj=false, r0=false",
        format!("ok={direct_ok}"),
        direct_ok,
        String::new(),
    );

    // 3. Emei aura specs from real `data/server`: 86, 89, 92, 282 -> 10 cells; 332 -> 14 cells.
    {
        let root = sc.world.root.lock().unwrap();
        let dummy_stats = CharacterStats::new_wood(&sc.world.player_tables);
        for (aura_id, expected_cells) in [(86u16, 10), (89, 10), (92, 10), (282, 10), (332, 14)] {
            let got = resolve_aura_spec(&sc.world.player_tables, &root, &dummy_stats, aura_id, 1)
                .map(|s| s.cells)
                .unwrap_or(-1);
            report.record(
                format!("Cấu hình phạm vi vòng sáng Nga My {aura_id}"),
                format!("{expected_cells} ô"),
                format!("{got} ô"),
                got == expected_cells,
                String::new(),
            );
        }
    }

    // Helper: run a single `tick_auras` pulse on a multiple of `AURA_PULSE_INTERVAL_TICKS`.
    let pulse_aura = |sc: &ScenarioWorld, now: u64| {
        let root = sc.world.root.lock().unwrap();
        let mut accounts = sc.world.accounts.lock().unwrap();
        let mut npcs = sc.world.npcs.lock().unwrap();
        let safe_zones: HashMap<i32, HashSet<(i32, i32)>> = HashMap::new();
        let mut pk_kills = Vec::new();
        let team_leaders = HashMap::new();
        let _ = tick_auras(
            now,
            &root,
            &sc.world.player_tables,
            &safe_zones,
            &mut accounts,
            &mut npcs,
            &mut pk_kills,
            &team_leaders,
        );
    };
    let has_state = |sc: &ScenarioWorld, acct: &str, sid: u16| -> bool {
        let accounts = sc.world.accounts.lock().unwrap();
        accounts[acct]
            .role
            .as_ref()
            .unwrap()
            .stats
            .skill_states
            .iter()
            .any(|s| s.skill_id == sid && s.remaining_frames > 0)
    };

    // 4. Live `tick_auras` round-cell check for Emei auras 86 (R=10) and 332 (R=14).
    for (aura_id, radius, label) in [
        (86u16, 10i32, "Lưu Thủy"),
        (332u16, 14i32, "Phổ Độ Chúng Sinh"),
    ] {
        let cx = origin.0 + (aura_id as i32) * 100 * SKILL_CELL_SIZE;
        let cy = origin.1;
        let caster = Box::leak(format!("em_{aura_id}").into_boxed_str());
        let ally_edge = Box::leak(format!("ae_{aura_id}").into_boxed_str());
        let ally_out = Box::leak(format!("ao_{aura_id}").into_boxed_str());
        let ally_corner = Box::leak(format!("ac_{aura_id}").into_boxed_str());

        sc.spawn_player(PlayerCfg {
            faction: "峨嵋派",
            series: 2,
            camp: 1,
            team_id: 100 + aura_id as u32,
            x: cx,
            y: cy,
            skills: vec![(aura_id, 10)],
            ..PlayerCfg::new(caster, caster)
        });
        sc.with_role_mut(caster, |r| {
            r.active_aura = Some((aura_id, 10));
        });
        sc.spawn_player(PlayerCfg {
            camp: 1,
            team_id: 100 + aura_id as u32,
            x: cx + radius * SKILL_CELL_SIZE,
            y: cy,
            ..PlayerCfg::new(ally_edge, ally_edge)
        });
        sc.spawn_player(PlayerCfg {
            camp: 1,
            team_id: 100 + aura_id as u32,
            x: cx + (radius + 1) * SKILL_CELL_SIZE,
            y: cy,
            ..PlayerCfg::new(ally_out, ally_out)
        });
        sc.spawn_player(PlayerCfg {
            camp: 1,
            team_id: 100 + aura_id as u32,
            x: cx + (radius - 1) * SKILL_CELL_SIZE,
            y: cy + (radius - 1) * SKILL_CELL_SIZE,
            ..PlayerCfg::new(ally_corner, ally_corner)
        });

        pulse_aura(&sc, AURA_PULSE_INTERVAL_TICKS);

        let e_hit = has_state(&sc, ally_edge, aura_id);
        let o_hit = has_state(&sc, ally_out, aura_id);
        let c_hit = has_state(&sc, ally_corner, aura_id);
        report.record(
            format!("Vòng sáng {aura_id} {label} (R={radius}) theo hình tròn"),
            format!("biên ({radius},0)=true, ({},0)=false, góc ({},{})=false", radius + 1, radius - 1, radius - 1),
            format!("edge={e_hit}, out={o_hit}, corner={c_hit}"),
            e_hit && !o_hit && !c_hit,
            String::new(),
        );
    }

    // 5. Other sect aura: Five Poison 69 (Vô Hình Độc, child 203 -> missle 94, DmgRange=4).
    let wx = origin.0;
    let wy = origin.1 + 50 * SKILL_CELL_SIZE;
    sc.spawn_player(PlayerCfg {
        faction: "五毒教",
        series: 1,
        camp: 1,
        fight_state: 1,
        x: wx,
        y: wy,
        skills: vec![(69, 10)],
        ..PlayerCfg::new("wd69", "NguDoc69")
    });
    sc.with_role_mut("wd69", |r| {
        r.active_aura = Some((69, 10));
    });
    let wd_edge = sc.spawn_dummy(DummyCfg::new(10301, wx + 4 * SKILL_CELL_SIZE, wy, 50_000));
    let wd_out = sc.spawn_dummy(DummyCfg::new(10302, wx + 5 * SKILL_CELL_SIZE, wy, 50_000));
    let wd_corner = sc.spawn_dummy(DummyCfg::new(10303, wx + 3 * SKILL_CELL_SIZE, wy + 3 * SKILL_CELL_SIZE, 50_000));
    pulse_aura(&sc, AURA_PULSE_INTERVAL_TICKS * 2);
    let wd_edge_hit = sc.dummy_hp(wd_edge) < 50_000;
    let wd_out_miss = sc.dummy_hp(wd_out) == 50_000;
    let wd_corner_miss = sc.dummy_hp(wd_corner) == 50_000;
    report.record(
        "Vòng sáng phái khác: Ngũ Độc 69 (Vô Hình Độc, R=4)",
        "biên (4,0) trúng, (5,0) và (3,3) trượt",
        format!("edge_hit={wd_edge_hit}, out_miss={wd_out_miss}, corner_miss={wd_corner_miss}"),
        wd_edge_hit && wd_out_miss && wd_corner_miss,
        String::new(),
    );

    // 6. Other sect active AoE skill: Cuiyan 113 (Phù Vân Tán Tuyết, child 12, DmgRange=3, no child events).
    let tx = origin.0;
    let ty = origin.1 + 100 * SKILL_CELL_SIZE;
    sc.spawn_player(PlayerCfg {
        faction: "翠烟门",
        series: 2,
        camp: 1,
        fight_state: 1,
        x: tx,
        y: ty,
        mana: 10_000,
        skills: vec![(113, 10)],
        ..PlayerCfg::new("cy113", "ThuyYen113")
    });
    let cy_center = sc.spawn_dummy(DummyCfg::new(10310, tx + 3 * SKILL_CELL_SIZE, ty, 50_000));
    let cy_edge = sc.spawn_dummy(DummyCfg::new(10311, tx + (3 + 3) * SKILL_CELL_SIZE, ty, 50_000));
    let cy_out = sc.spawn_dummy(DummyCfg::new(10312, tx + (3 + 4) * SKILL_CELL_SIZE, ty, 50_000));
    let cy_corner = sc.spawn_dummy(DummyCfg::new(10313, tx + (3 + 3) * SKILL_CELL_SIZE, ty + SKILL_CELL_SIZE, 50_000));
    let cast_out = sc.exec("cy113", &format!("cast 113 {} {}", tx + 3 * SKILL_CELL_SIZE, ty));
    sc.tick(60);
    let cy_center_hit = sc.dummy_hp(cy_center) < 50_000;
    let cy_edge_hit = sc.dummy_hp(cy_edge) < 50_000;
    let cy_out_miss = sc.dummy_hp(cy_out) == 50_000;
    let cy_corner_miss = sc.dummy_hp(cy_corner) == 50_000;
    report.record(
        "Skill vùng phái khác: Thúy Yên 113 (Phù Vân Tán Tuyết, R=3)",
        "tâm và (3,0) trúng; (4,0) và (3,1) trượt",
        format!(
            "center_hit={cy_center_hit}, edge_hit={cy_edge_hit}, out_miss={cy_out_miss}, corner_miss={cy_corner_miss}"
        ),
        !cast_out.contains("fail ") && cy_center_hit && cy_edge_hit && cy_out_miss && cy_corner_miss,
        cast_out,
    );

    println!("{}", report.to_markdown());
    report.assert_all_passed();
}
