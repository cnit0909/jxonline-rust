use super::*;

#[test]
#[cfg_attr(no_server_data, ignore = "cần data/server")]
fn scenario_tangmen_shxt_skills_325() {
    let Some(sc) = ScenarioWorld::from_server_data(53) else {
        return;
    };
    let mut report = ScenarioReport::new("Đường Môn: tăng tiến sát thương/mana và không lọt skill 120 (#325)");
    let root = sc.world.root.lock().unwrap();

    // 1. No post-SHXT skill 710 in sect_skill_list("tangmen").
    let list = crate::player::sect_skill_list("tangmen");
    report.record(
        "Danh sách Đường Môn không chứa skill 120 (710)",
        "false",
        format!("{}", list.contains(&710)),
        !list.contains(&710),
        String::new(),
    );

    // 2. Monotonic damage & positive mana cost for core attack skills at lv 1/10/20.
    for sid in [45u16, 47, 50, 54, 58, 249, 302, 339, 341, 342] {
        let sdef = sc.world.player_tables.skill_def(sid).expect("tangmen skill");
        let eval_at = |lv: i32| {
            let d = crate::player::SkillDef::evaluate_skill_damage(&root, Some(sdef), sid, 100, lv, 1);
            d.phys_dmg + d.elem_dmg
        };
        let (d1, d10, d20) = (eval_at(1), eval_at(10), eval_at(20));
        let (m1, m10, m20) = (
            sdef.mana_cost_at_level(&root, 1),
            sdef.mana_cost_at_level(&root, 10),
            sdef.mana_cost_at_level(&root, 20),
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

    println!("{}", report.to_markdown());
    report.assert_all_passed();
}
