use super::*;

#[test]
#[cfg_attr(no_server_data, ignore = "cần data/server")]
fn scenario_tianwang_shxt_skills_322() {
    let Some(sc) = ScenarioWorld::from_server_data(53) else {
        return;
    };
    let mut report = ScenarioReport::new("Thiên Vương: tăng tiến sát thương/mana và không lọt skill 120 (#322)");
    let root = sc.world.root.lock().unwrap();

    // 1. No post-SHXT skill 708 in sect_skill_list("tianwang").
    let list = crate::player::sect_skill_list("tianwang");
    report.record(
        "Danh sách Thiên Vương không chứa skill 120 (708)",
        "false",
        format!("{}", list.contains(&708)),
        !list.contains(&708),
        String::new(),
    );

    // 2. Monotonic damage & positive mana cost for core attack skills at lv 1/10/20.
    for sid in [29u16, 30, 34, 37, 41, 322, 323, 325] {
        let sdef = sc.world.player_tables.skill_def(sid).expect("tianwang skill");
        let eval_at = |lv: i32| {
            let d = crate::player::SkillDef::evaluate_skill_damage(&root, Some(sdef), sid, 100, lv, 0);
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
