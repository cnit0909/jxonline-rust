//! Walks the Thúy Yên sect quests with the real scripts, maps and traps.

use crate::quest_walk::{data, QuestMaps, Walk};

const RECRUITER: &str = r"\script\global\cac_phai_tiep_dan_de_tu\thuy_yen_tiep_dan_de_tu.lua";
const MASTER: &str = r"\script\tay_nam_nam_khu\thuy_yen_mon\chu_phong\npc\lo_nhan_doan_ham_yen.lua";
const YAN: &str = r"\script\tay_nam_nam_khu\thuy_yen_mon\thu_ngoc_sanh\npc\lo_nhan_yen_hieu_thien.lua";
const HE: &str = r"\script\tay_nam_nam_khu\thuy_yen_mon\bach_hoa_dinh\npc\lo_nhan_ha_mo_tuyet.lua";
const CHUNXIANG: &str = r"\script\tay_nam_nam_khu\thuy_yen_mon\thuy_yen_mon\npc\lo_nhan_xuan_huong_ba_ba.lua";
const LI: &str = r"\script\tay_nam_nam_khu\thuy_yen_mon\thuy_yen_mon\npc\lo_nhan_ly_thu_thuy.lua";
const FOX: &str = r"\script\tay_nam_nam_khu\thuy_yen_mon\thuy_yen_mon\npc\chien_dau_cyl10_hong_ho.lua";
const FLOWER: &str = r"\script\tay_nam_nam_khu\thuy_yen_mon\thuy_yen_mon\obj\kiem_thap_cyl20_dai_man_da_la_hoa.lua";
const POISON_TIMER: &str = r"\script\tay_nam_nam_khu\thuy_yen_mon\thu_ngoc_sanh\npc\cy20_ontimer.lua";
const GATE_IN: &str = r"\script\tay_nam_nam_khu\thuy_yen_mon\thuy_yen_mon\npc\lo_nhan_thuy_yen_mon_de_tu_01.lua";
const GATE_OUT: &str = r"\script\tay_nam_nam_khu\thuy_yen_mon\thuy_yen_mon\npc\lo_nhan_thuy_yen_mon_de_tu_02.lua";
const GATE_FOE: &str = r"\script\tay_nam_nam_khu\thuy_yen_mon\thuy_yen_mon\npc\chien_dau_cylen_thuy_yen_mon_de_tu.lua";
const FLORIST: &str = r"\script\tay_nam_nam_khu\dai_ly_phu\dai_ly_phu\npc\lo_nhan_doan_hoa_nong.lua";
const BANDIT: &str = r"\script\tay_nam_nam_khu\diem_thuong_son\tho_phi_me_cung\npc\chien_dau_cyl30_tho_phi.lua";
const BOATMAN: &str = r"\script\tay_nam_nam_khu\dai_ly_phu\dai_ly_phu\npc\lo_nhan_thuyen_gia.lua";
const BUTTERFLY: &str = r"\script\tay_nam_nam_khu\dai_ly_phu\dai_ly_phu\obj\kiem_thap_cyl30_bich_thuong_phuong_diep.lua";
const WORM: &str = r"\script\tay_nam_nam_khu\dai_ly_phu\dai_ly_phu\obj\kiem_thap_cyl30_hong_khau_dan.lua";
const TUNNEL_FOE: &str = r"\script\tay_nam_nam_khu\dai_ly_phu\ac_ba_gia_dia_dao\npc\chien_dau_cyl40_ac_ba_da_thu.lua";
const KEY_FOES: [(&str, &str, i32); 3] = [
    (r"\script\tay_nam_nam_khu\diem_thuong_son\diem_thuong_son_dong_tang_1\npc\chien_dau_cyl40_ac_ba_bao_tieu.lua", "197", 171),
    (r"\script\tay_nam_nam_khu\diem_thuong_son\diem_thuong_son_dong_tang_2\npc\chien_dau_cyl40_ac_ba_ho_vien.lua", "196", 172),
    (r"\script\tay_nam_nam_khu\diem_thuong_son\diem_thuong_son_dong_tang_3\npc\chien_dau_cyl40_ac_ba_da_thu.lua", "198", 173),
];
const CELL_SWITCH: &str = r"\script\tay_nam_nam_khu\diem_thuong_son\diem_thuong_son_dong_tang_3\obj\dia_do_cyl40_co_quan.lua";
const ABBOT: &str = r"\script\tay_nam_nam_khu\dai_ly_phu\dai_ly_phu\npc\lo_nhan_sung_thanh_tu_hu_vien_phuong_truong.lua";
const THIEVES: [(&str, i32); 3] = [
    (r"\script\tay_nam_nam_khu\dai_ly_phu\thien_tam_thap_tang_1\npc\chien_dau_cyl50_dao_bao_tac_01.lua", 164),
    (r"\script\tay_nam_nam_khu\dai_ly_phu\thien_tam_thap_tang_2\npc\chien_dau_cyl50_dao_bao_tac_02.lua", 165),
    (r"\script\tay_nam_nam_khu\dai_ly_phu\thien_tam_thap_tang_3\npc\chien_dau_cyl50_dao_bao_tac_03.lua", 166),
];
const VALLEY_FOE: &str = r"\script\tay_nam_nam_khu\thuy_yen_mon\cam_dia_me_cung\npc\chien_dau_cyl60_thao_khau.lua";
const OLD_MAN: &str = r"\script\tay_nam_nam_khu\thuy_yen_mon\cam_dia_me_cung\npc\lo_nhan_cyl60_vo_danh_lao_gia.lua";
const DUAN: &str = r"\script\tay_nam_nam_khu\dai_ly_phu\dai_ly_phu\npc\lo_nhan_doan_tu_thanh.lua";
const ASSASSIN: &str = r"\script\tay_nam_nam_khu\dai_ly_phu\dai_ly_nhai_canh\npc\chien_dau_than_bi_nhan.lua";

const SKILLS: [u16; 17] = [99, 102, 95, 97, 269, 105, 113, 100, 109, 108, 114, 111, 336, 337, 713, 1063, 1065];

fn walk(level: i32) -> Option<Walk> {
    Some(Walk::new(data(&[MASTER, BANDIT])?, 154, 2, 1, level))
}

/// A disciple at the start of the quest that `step` names.
fn disciple(level: i32, step: i32) -> Option<Walk> {
    let mut w = walk(level)?;
    w.pv.stats.faction = "cuiyan".into();
    w.pv.stats.camp = 3;
    w.pv.stats.cur_camp = 3;
    w.pv.stats.tasks.insert(6, step);
    Some(w)
}

#[test]
#[cfg_attr(no_server_data, ignore = "cần data/server")]
fn joining_gives_only_the_two_entry_skills_at_each_level() {
    for level in [10, 60, 90] {
        let Some(mut w) = walk(level) else { return };
        w.call(RECRUITER, "go");
        assert_eq!(w.pv.stats.faction, "cuiyan");
        assert_eq!(w.task(6), 10 * 256);
        assert_eq!(w.owned(&SKILLS), [99, 102], "level {level}");
    }
}

#[test]
#[cfg_attr(no_server_data, ignore = "cần data/server")]
fn registered_disciple_brings_one_or_more_flowers() {
    let Some(mut w) = walk(10) else { return };
    w.talk(GATE_IN, &["enroll_yes"]);
    assert_eq!((w.task(36) >> 8) & 0xff, 10);
    // The maze keeps giving flowers, and `HaveItem(106) == 1` must still accept them.
    w.hunt(GATE_FOE, |w| w.item("106") >= 2);
    w.talk(GATE_OUT, &[]);
    assert_eq!((w.task(36) >> 8) & 0xff, 127);
    assert!(w.pv.stats.repute() > 0);
}

#[test]
#[cfg_attr(no_server_data, ignore = "cần data/server")]
fn sect_quests_run_from_the_entry_to_the_level_90_reward() {
    let Some(mut w) = walk(10) else { return };
    w.talk(GATE_IN, &["enroll_yes"]);
    w.hunt(GATE_FOE, |w| w.item("106") == 1);
    w.talk(GATE_OUT, &[]);
    w.call(RECRUITER, "go");

    // Level 10: the hairpin.
    w.talk(MASTER, &["common_talk", "L10_get_yes"]);
    w.hunt(FOX, |w| w.item("0") == 1);
    w.talk(MASTER, &["common_talk"]);
    assert_eq!(w.task(6), 20 * 256);
    assert_eq!(w.owned(&SKILLS), [99, 102, 95, 97]);

    // Level 20: ten poisonous flowers.
    w.pv.stats.level = 20;
    w.talk(YAN, &["L20_get_yes"]);
    for _ in 0..10 {
        w.call(FLOWER, "main");
    }
    assert_eq!(w.pv.stats.timer_task_id, 8);
    w.talk(YAN, &[]);
    assert_eq!((w.task(6), w.item("1"), w.pv.stats.timer_task_id), (30 * 256, 0, 0));
    assert!(w.owned(&SKILLS).contains(&269));

    // Level 30: the florist's granddaughter, then three things for the flower.
    w.pv.stats.level = 30;
    w.pv.stats.cash = 100_000;
    w.talk(HE, &["L30_get_yes"]);
    w.talk(FLORIST, &[]);
    w.hunt(BANDIT, |w| w.task(6) == 30 * 256 + 30);
    w.talk(FLORIST, &[]);
    w.talk(BOATMAN, &[]);
    assert_eq!(w.pv.stats.cash, 99_000);
    for obj in [BUTTERFLY, BUTTERFLY, WORM, WORM] {
        w.call(obj, "main");
    }
    w.talk(HE, &[]);
    assert_eq!(w.task(6), 40 * 256);
    assert!(w.owned(&SKILLS).contains(&105) && w.owned(&SKILLS).contains(&113));

    // Level 40: the tunnel, three keys, the switch.
    w.pv.stats.level = 40;
    w.talk(YAN, &["L40_get_yes"]);
    w.hunt(TUNNEL_FOE, |w| w.task(6) == 40 * 256 + 20);
    w.call(CELL_SWITCH, "main");
    assert_eq!(w.task(6), 40 * 256 + 20, "the switch needs the keys");
    for (foe, key, _) in KEY_FOES {
        w.hunt(foe, |w| w.item(key) == 1);
    }
    w.call(CELL_SWITCH, "main");
    assert_eq!(w.task(6), 40 * 256 + 30);
    w.talk(YAN, &[]);
    assert_eq!(w.task(6), 50 * 256);
    assert!(w.owned(&SKILLS).contains(&100));

    // Level 50: one thief on each floor of the tower.
    w.pv.stats.level = 50;
    w.talk(MASTER, &["common_talk", "L50_get_yes"]);
    w.talk(ABBOT, &[]);
    for (thief, _) in THIEVES {
        assert_eq!(w.item("5"), 0);
        w.call(thief, "OnDeath");
    }
    assert_eq!(w.item("5"), 1);
    w.talk(ABBOT, &[]);
    w.talk(MASTER, &["common_talk"]);
    assert_eq!(w.task(6), 60 * 256);
    assert!(w.owned(&SKILLS).contains(&109));

    // Graduation.
    w.talk(CHUNXIANG, &["L60_get_yes"]);
    w.hunt(VALLEY_FOE, |w| w.item("237") == 1);
    w.talk(OLD_MAN, &[]);
    assert_eq!((w.task(6), w.item("235")), (60 * 256 + 20, 1));
    w.talk(CHUNXIANG, &[]);
    w.talk(MASTER, &["common_talk"]);
    assert_eq!((w.task(6), w.pv.stats.camp), (70 * 256, 4));
    assert_eq!(w.pv.stats.faction, "");

    // Return for 50,000.
    w.pv.stats.level = 60;
    w.pv.stats.cash = 50_000;
    w.talk(MASTER, &["common_talk", "return_yes"]);
    w.talk(MASTER, &["common_talk", "return_complete"]);
    assert_eq!((w.task(6), w.pv.stats.cash), (80 * 256, 0));
    assert!([108, 111, 114].iter().all(|id| w.owned(&SKILLS).contains(id)));

    // Leave again. The level 90 quest is not for a present disciple.
    w.talk(MASTER, &["common_talk", "goff_yes"]);
    w.pv.stats.level = 90;
    w.pv.stats.add_repute(240);
    w.talk(DUAN, &["Uworld126_yes"]);
    w.talk(LI, &["tasknpc_nity"]);
    assert_eq!(w.task(126), 20);
    w.talk(MASTER, &["common_talk"]);
    w.talk(LI, &["tasknpc_nity"]);
    w.talk(DUAN, &[]);
    assert_eq!((w.task(126), w.pv.world), (45, 230));
    w.call(ASSASSIN, "OnDeath");
    w.call(ASSASSIN, "Uworld126_kill");
    assert_eq!((w.task(126), w.pv.world), (50, 162));
    w.talk(DUAN, &[]);
    w.talk(LI, &["tasknpc_nity"]);
    w.talk(DUAN, &[]);
    assert_eq!(w.task(126), 80);
    w.talk(MASTER, &["common_talk"]);
    assert_eq!(w.task(126), 255);
    assert_eq!(w.pv.stats.have_magic(336), 1);
    assert_eq!(w.pv.stats.have_magic(337), 1);
    assert!([713, 1063, 1065].iter().all(|id| !w.owned(&SKILLS).contains(id)));
}

#[test]
#[cfg_attr(no_server_data, ignore = "cần data/server")]
fn level_90_grant_has_no_skill_after_shxt() {
    let Some(mut w) = walk(90) else { return };
    let script = r"\script\global\skills_table.lua";
    w.call_with(script, "add_cy", 90);
    assert_eq!(w.owned(&SKILLS).len(), 14);
    assert_eq!(w.pv.stats.have_magic(336), 1);
    assert_eq!(w.pv.stats.have_magic(337), 1);
}

#[test]
#[cfg_attr(no_server_data, ignore = "cần data/server")]
fn lost_quest_items_can_be_found_again() {
    let Some(mut w) = disciple(60, 60 * 256 + 20) else { return };
    w.talk(OLD_MAN, &[]);
    assert_eq!(w.item("235"), 1);

    let Some(mut w) = walk(90) else { return };
    w.pv.stats.tasks.insert(126, 10);
    w.talk(DUAN, &[]);
    assert_eq!(w.item("391"), 1);
}

#[test]
#[cfg_attr(no_server_data, ignore = "cần data/server")]
fn flower_poison_kills_after_four_stages() {
    let Some(mut w) = disciple(20, 20 * 256 + 10) else { return };
    w.call(FLOWER, "main");
    for stage in [30, 40, 50] {
        w.call(POISON_TIMER, "OnTimer");
        assert_eq!(w.task(6), 20 * 256 + stage);
    }
    w.call(POISON_TIMER, "OnTimer");
    assert_eq!((w.task(6), w.item("1")), (20 * 256 + 10, 0));
}

#[test]
#[cfg_attr(no_server_data, ignore = "cần data/server")]
fn quest_maps_place_each_target_and_connect_both_ways() {
    let Some(root) = data(&[MASTER, BANDIT]) else { return };
    let ids: Vec<i32> = [154, 155, 158, 230].into_iter().chain(160..=173).collect();
    let maps = QuestMaps::load(root, &ids);

    let mut targets = vec![
        (MASTER, 161), (YAN, 160), (HE, 155), (CHUNXIANG, 154), (LI, 154), (FOX, 154), (FLOWER, 154),
        (GATE_IN, 154), (GATE_OUT, 154), (GATE_FOE, 154), (FLORIST, 162), (BANDIT, 170), (BOATMAN, 162),
        (BUTTERFLY, 162), (WORM, 162), (TUNNEL_FOE, 163), (CELL_SWITCH, 173), (ABBOT, 162),
        (VALLEY_FOE, 158), (OLD_MAN, 158), (DUAN, 162), (ASSASSIN, 230),
    ];
    targets.extend(KEY_FOES.map(|(s, _, w)| (s, w)));
    targets.extend(THIEVES);
    for (script, world) in targets {
        maps.assert_placed(script, world);
    }

    for (a, b) in [
        (154, 155), (154, 158), (154, 160), (154, 161), (154, 162), (162, 163), (162, 164), (164, 165),
        (165, 166), (162, 167), (167, 170), (167, 171), (171, 172), (172, 173),
    ] {
        maps.assert_two_way(a, b);
    }
    assert!(maps.exits(230).contains(&162));
}
