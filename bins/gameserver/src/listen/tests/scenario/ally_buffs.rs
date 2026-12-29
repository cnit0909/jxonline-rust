//! Scenario test for ally-around-caster timed buffs 15 (Bất Động Minh Vương) and 124 (Đả Cẩu Trận) (#717).

use super::*;

#[test]
#[cfg_attr(no_server_data, ignore = "cần data/server")]
fn scenario_ally_buffs_15_and_124_reach_in_range_allies_only_717() {
    let Some(mut sc) = ScenarioWorld::from_server_data(53) else {
        return;
    };
    let mut rep = ScenarioReport::new("Ally Buffs 15 & 124 (#717)");

    for (skill_id, faction, range_px, in_dist, out_dist, label) in [
        (15u16, "shaolin", 400, 300, 500, "Bất Động Minh Vương"),
        (124u16, "gaibang", 180, 120, 260, "Đả Cẩu Trận"),
    ] {
        let caster = Box::leak(format!("c{skill_id}").into_boxed_str());
        let ally_in = Box::leak(format!("ai{skill_id}").into_boxed_str());
        let ally_out = Box::leak(format!("ao{skill_id}").into_boxed_str());
        let enemy_in = Box::leak(format!("ei{skill_id}").into_boxed_str());

        let mut p_caster = PlayerCfg::new(caster, caster);
        p_caster.faction = faction;
        p_caster.camp = 1;
        p_caster.team_id = 77;
        p_caster.x = 1000;
        p_caster.y = 1000;
        p_caster.skills = vec![(skill_id, 10)];
        sc.spawn_player(p_caster);

        let mut p_in = PlayerCfg::new(ally_in, ally_in);
        p_in.camp = 1;
        p_in.team_id = 77;
        p_in.x = 1000 + in_dist;
        p_in.y = 1000;
        sc.spawn_player(p_in);

        let mut p_out = PlayerCfg::new(ally_out, ally_out);
        p_out.camp = 1;
        p_out.team_id = 77;
        p_out.x = 1000 + out_dist;
        p_out.y = 1000;
        sc.spawn_player(p_out);

        let mut p_enemy = PlayerCfg::new(enemy_in, enemy_in);
        p_enemy.camp = 2;
        p_enemy.pk_mode = 1;
        p_enemy.x = 1000 + in_dist / 2;
        p_enemy.y = 1000;
        sc.spawn_player(p_enemy);

        let out = sc.exec(caster, &format!("cast {skill_id}"));
        let cast_ok = out.contains(&format!("ok cast {skill_id}"));

        let has_state = |acct: &str| {
            let accounts = sc.world.accounts.lock().unwrap();
            accounts[acct]
                .role
                .as_ref()
                .unwrap()
                .stats
                .skill_states
                .iter()
                .any(|s| s.skill_id == skill_id && s.remaining_frames > 0)
        };
        let (s_self, s_in, s_out, s_en) = (
            has_state(caster),
            has_state(ally_in),
            has_state(ally_out),
            has_state(enemy_in),
        );
        let ok = cast_ok && s_self && s_in && !s_out && !s_en;
        rep.record(
            format!("{skill_id} {label} (range={range_px}px)"),
            "self=true, ally_in=true, ally_out=false, enemy_in=false",
            format!("self={s_self}, ally_in={s_in}, ally_out={s_out}, enemy_in={s_en}"),
            ok,
            out,
        );
    }

    rep.assert_all_passed();
}
