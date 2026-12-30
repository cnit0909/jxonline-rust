//! Kiểm chứng dữ liệu Tẩy Tủy đảo (242-318), NPC/cọc tập đánh, 12 trap và bản vá SHXT (#843).

use super::*;
use std::collections::HashSet;
use std::path::Path;

const CLEARSKILL_SCRIPTS: [&str; 7] = [
    r"\script\missions\clearskill\head.lua",
    r"\script\missions\clearskill\clearhole.lua",
    r"\script\missions\clearskill\testhole.lua",
    r"\script\missions\clearskill\mission.lua",
    r"\script\missions\clearskill\timer.lua",
    r"\script\missions\clearskill\camperman.lua",
    r"\script\missions\clearskill\playerdeath.lua",
];

const NPC_THICH_MINH: &str =
    r"\script\global\dac_thu_dung_dia\mong_canh\npc\lo_nhan_ban_tang.lua";
const NPC_DUOC_PHIEN: &str =
    r"\script\global\dac_thu_dung_dia\mong_canh\npc\lo_nhan_duoc_phien.lua";

const ISLAND_TRAPS: [&str; 8] = [
    r"\script\global\dac_thu_dung_dia\mong_canh\trap\chien_dau_thiet_hoan_diem_1.lua",
    r"\script\global\dac_thu_dung_dia\mong_canh\trap\chien_dau_thiet_hoan_diem_2.lua",
    r"\script\global\dac_thu_dung_dia\mong_canh\trap\chien_dau_thiet_hoan_diem_3.lua",
    r"\script\global\dac_thu_dung_dia\mong_canh\trap\chien_dau_thiet_hoan_diem_4.lua",
    r"\script\global\dac_thu_dung_dia\mong_canh\trap\mong_canh_to_mong_canh_son_dong_1.lua",
    r"\script\global\dac_thu_dung_dia\mong_canh\trap\mong_canh_to_mong_canh_son_dong_2.lua",
    r"\script\global\dac_thu_dung_dia\mong_canh\trap\mong_canh_to_mong_canh_son_dong_3.lua",
    r"\script\global\dac_thu_dung_dia\mong_canh\trap\mong_canh_to_mong_canh_son_dong_4.lua",
];

const CAVE_TRAPS: [&str; 4] = [
    r"\script\global\dac_thu_dung_dia\mong_canh_son_dong\trap\mong_canh_son_dong_to_mong_canh_1.lua",
    r"\script\global\dac_thu_dung_dia\mong_canh_son_dong\trap\mong_canh_son_dong_to_mong_canh_2.lua",
    r"\script\global\dac_thu_dung_dia\mong_canh_son_dong\trap\mong_canh_son_dong_to_mong_canh_3.lua",
    r"\script\global\dac_thu_dung_dia\mong_canh_son_dong\trap\mong_canh_son_dong_to_mong_canh_4.lua",
];

fn trap_id_of(vpath: &str) -> u32 {
    let gbk = jx_data::encode_gbk(&jx_data::ten_file::to_original(vpath));
    jx_pak::file_name_to_id(&gbk)
}

fn find_tab_script(text: &str, target_id: &str) -> Option<String> {
    text.lines().find_map(|line| {
        let mut cols = line.split('\t');
        let id = cols.next()?.trim().trim_start_matches('\u{feff}');
        let script = cols.next()?.trim();
        (id == target_id).then(|| script.to_ascii_lowercase())
    })
}

#[test]
#[cfg_attr(no_server_data, ignore = "cần data/server")]
fn tay_tuy_dao_maps_242_318_configs_npcs_dummies_and_traps_load_cleanly_843() {
    let data = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../data/server");
    let (root, start, ..) = crate::open_data(data.to_str().unwrap(), None).expect("data/server");

    // 1. WorldSet.ini + MapList.ini có đủ 77 map 242..=318.
    let all_ids: Vec<i32> = (242..=318).collect();
    let (all_slots, _) = crate::find_maps(&root, Some(&all_ids));
    assert_eq!(all_slots.len(), 77, "thiếu map 242..=318 trong WorldSet.ini/MapList.ini");
    let slot_ids: HashSet<i32> = all_slots.iter().map(|s| s.id).collect();
    for wid in 242..=318 {
        assert!(slot_ids.contains(&wid), "thiếu map {wid} trong WorldSet.ini");
    }

    // 2. RevivePos.ini có điểm hồi sinh [242]..[248] -> 1 = (51680, 102400).
    let (rev_pos, _) = load_revive_positions(&root);
    for wid in 242..=248 {
        assert_eq!(
            rev_pos.get(&(wid, 1)),
            Some(&(51680, 102400)),
            "RevivePos.ini thiếu/lệch [{wid}] mục 1"
        );
    }

    // 3. missions.txt (ID 10) và timertask.txt (ID 20) khớp clearskill.
    let missions_txt = root
        .read_text(r"\settings\task\missions.txt")
        .expect("missions.txt");
    assert_eq!(
        find_tab_script(&missions_txt, "10").as_deref(),
        Some(r"\script\missions\clearskill\mission.lua"),
        "missions.txt thiếu/lệch Mission ID 10"
    );

    let timer_txt = root
        .read_text(r"\settings\timertask.txt")
        .expect("timertask.txt");
    assert_eq!(
        find_tab_script(&timer_txt, "20").as_deref(),
        Some(r"\script\missions\clearskill\timer.lua"),
        "timertask.txt thiếu/lệch Timer ID 20"
    );

    // 4. Nạp 7 map đảo (242..=248) + 8 map sơn động đại diện cho đủ 7 thành (249..318).
    let sample_maps = [242, 243, 244, 245, 246, 247, 248, 249, 259, 269, 279, 289, 299, 309, 318];
    let (slots, tables) = crate::find_maps(&root, Some(&sample_maps));
    assert_eq!(slots.len(), sample_maps.len());
    let maps = crate::load_maps(&root, &slots);
    assert_eq!(maps.len(), sample_maps.len());
    let world = build_world(
        root,
        &maps,
        None,
        start,
        Modules::of_pack(&[]).unwrap(),
        tables,
        None,
        None,
    );

    // Kiểm tra tên map và tọa độ hồi sinh không bị chặn vật cản trên 7 đảo.
    for wid in 242..=248 {
        assert_eq!(world.map_names.label(wid), "Tẩy Tủy Đảo", "tên map {wid}");
        let (reg, cell) = jx_data::locate(51680, 102400);
        let grid = world
            .obstacles
            .get(&(wid, reg.0, reg.1))
            .unwrap_or_else(|| panic!("map {wid} thiếu vùng hồi sinh {reg:?}"));
        assert!(
            !jx_data::is_blocked(grid, cell),
            "map {wid} điểm hồi sinh (51680, 102400) bị chặn"
        );
    }
    for wid in [249, 259, 269, 279, 289, 299, 309, 318] {
        let label = world.map_names.label(wid);
        assert!(
            label.contains("Tẩy Tủy đảo sơn động"),
            "map {wid} tên không phải tiếng Việt: {label}"
        );
    }

    // 5. Kiểm tra NPC Thích Minh, Dược sư và 3 loại cọc tập đánh (3000 / 10000 / 30000 máu) trên đảo 242.
    let npcs = world.npcs.lock().unwrap();
    let island_npcs: Vec<_> = npcs.iter().filter(|n| n.world == 242).collect();
    assert!(!island_npcs.is_empty(), "map 242 không có NPC nào");

    let has_thich_minh = island_npcs.iter().any(|n| {
        n.script
            .to_ascii_lowercase()
            .ends_with(r"lo_nhan_ban_tang.lua")
    });
    assert!(has_thich_minh, "map 242 thiếu NPC lo_nhan_ban_tang.lua (Thích Minh)");

    let has_duoc_phien = island_npcs.iter().any(|n| {
        n.script
            .to_ascii_lowercase()
            .ends_with(r"lo_nhan_duoc_phien.lua")
    });
    assert!(has_duoc_phien, "map 242 thiếu NPC lo_nhan_duoc_phien.lua");

    let dummies: HashSet<(i32, i32)> = island_npcs
        .iter()
        .filter(|n| n.kind == 0)
        .map(|n| (n.template, n.hp_max))
        .collect();
    for (tpl, expected_hp, label) in [
        (585, 3000, "Cọc gỗ"),
        (587, 10000, "Bao cát"),
        (586, 30000, "Mộc nhân"),
    ] {
        assert!(
            dummies.contains(&(tpl, expected_hp)),
            "map 242 thiếu {label} (template={tpl}, hp_max={expected_hp}); thấy: {dummies:?}"
        );
    }

    // 6. Kiểm tra đủ 12 trap khớp bảng băm ten_file.tsv và gắn thực tế vào map 242 / 249.
    let island_trap_ids: HashSet<u32> = maps
        .iter()
        .find(|m| m.id == 242)
        .unwrap()
        .traps
        .values()
        .copied()
        .collect();
    for vpath in ISLAND_TRAPS {
        let tid = trap_id_of(vpath);
        assert!(
            world.trap_scripts.contains_key(&tid),
            "world.trap_scripts thiếu trap đảo {vpath} (0x{tid:08x})"
        );
        assert!(
            island_trap_ids.contains(&tid),
            "Region_S map 242 thiếu trap {vpath} (0x{tid:08x})"
        );
    }

    let cave_trap_ids: HashSet<u32> = maps
        .iter()
        .find(|m| m.id == 249)
        .unwrap()
        .traps
        .values()
        .copied()
        .collect();
    for vpath in CAVE_TRAPS {
        let tid = trap_id_of(vpath);
        assert!(
            world.trap_scripts.contains_key(&tid),
            "world.trap_scripts thiếu trap động {vpath} (0x{tid:08x})"
        );
        assert!(
            cave_trap_ids.contains(&tid),
            "Region_S map 249 thiếu trap {vpath} (0x{tid:08x})"
        );
    }
}

#[test]
#[cfg_attr(no_server_data, ignore = "cần data/server")]
fn tay_tuy_dao_scripts_are_shxt_clean_and_compile_in_lua_vm_843() {
    let data = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../data/server");
    let root = DataRoot::open(&data).expect("data/server");

    // 1. Kiểm tra bản vá SHXT trong lo_nhan_ban_tang.lua, clearhole.lua và head.lua.
    let ban_tang = root.read_text(NPC_THICH_MINH).expect("lo_nhan_ban_tang.lua");
    assert!(
        !ban_tang.contains("OnCanCel"),
        "lo_nhan_ban_tang.lua vẫn còn lỗi gõ nhầm OnCanCel"
    );
    assert!(
        ban_tang.contains("function OnCancel()"),
        "lo_nhan_ban_tang.lua thiếu hàm OnCancel()"
    );

    let clearhole = root
        .read_text(r"\script\missions\clearskill\clearhole.lua")
        .expect("clearhole.lua");
    for forbidden in [
        "CSP_JEnterClearMap_Skill2",
        "CSP_JEnterClearMap_Prop2",
        "CSP_JEnterClearMap_All2",
        "2390",
        "2391",
        "Bạch Ngọc",
        "Tử Ngọc",
    ] {
        assert!(
            !clearhole.contains(forbidden),
            "clearhole.lua vẫn còn phần hậu SHXT: {forbidden}"
        );
    }

    // 2. Biên dịch và nạp toàn bộ 21 script Tẩy Tủy đảo qua Lua VM để đảm bảo không lỗi cú pháp/Include.
    let tables = PlayerTables::load(&root);
    let worlds = HashMap::new();
    let mut player = crate::lua_vm::ScriptPlayerView {
        name: "TayTuyCheck".into(),
        team: Default::default(),
        world: 242,
        x: 51680,
        y: 102400,
        stats: CharacterStats::new_wood(&tables),
    };

    let all_scripts = CLEARSKILL_SCRIPTS
        .iter()
        .chain([NPC_THICH_MINH, NPC_DUOC_PHIEN].iter())
        .chain(ISLAND_TRAPS.iter())
        .chain(CAVE_TRAPS.iter());
    for script in all_scripts {
        let res = crate::lua_vm::run_script(&root, &tables, &worlds, script, "__nonexistent_syntax_check__", &mut player);
        assert!(
            res.is_ok(),
            "script {script} lỗi nạp/biên dịch Lua: {:?}",
            res.err()
        );
    }
}
