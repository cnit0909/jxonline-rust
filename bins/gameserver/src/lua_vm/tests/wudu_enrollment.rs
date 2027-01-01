use std::collections::HashMap;
use std::path::Path;

use super::*;

const RECRUITER: &str = r"\script\global\cac_phai_tiep_dan_de_tu\ngu_doc_tiep_dan_de_tu.lua";
const MASTER: &str =
    r"\script\giang_nam_khu\ngu_doc_giao\tong_trai\npc\lo_nhan_giao_chu_hac_dien_lang_quan.lua";

fn has_region_files(dir: &Path, suffix: &str) -> bool {
    std::fs::read_dir(dir)
        .into_iter()
        .flatten()
        .flatten()
        .any(|entry| {
            let path = entry.path();
            path.is_dir()
                && std::fs::read_dir(&path)
                    .into_iter()
                    .flatten()
                    .flatten()
                    .any(|f| {
                        f.file_name()
                            .to_string_lossy()
                            .to_ascii_lowercase()
                            .ends_with(suffix)
                    })
        })
}

#[test]
#[cfg_attr(no_server_data, ignore = "cần data/server")]
fn wudu_649_enrollment_levels_and_world_task() {
    let root = server_data().expect("cần data/server");
    let tables = jx_legacy_loader::load_player_tables(&root);
    for level in [10, 60, 90] {
        for world_task in [240, 250] {
            let mut stats = CharacterStats::new_wood(&tables);
            stats.series = 1;
            stats.level = level;
            stats.tasks.insert(1000, world_task);
            let initial: Vec<u16> = stats.skills.iter().map(|s| s.id).collect();
            let mut p = ScriptPlayerView {
                name: "Ngũ Độc".into(),
                team: Default::default(),
                world: 53,
                x: 0,
                y: 0,
                stats,
            };
            let out = run_script(
                &root,
                &tables,
                &HashMap::new(),
                RECRUITER,
                "enroll_select",
                &mut p,
            )
            .unwrap();
            assert!(matches!(out.dialog, Some(LuaDialog::Select { .. })));
            run_script(&root, &tables, &HashMap::new(), RECRUITER, "go", &mut p).unwrap();
            assert_eq!(p.stats.tasks.get(&10), Some(&(10 * 256)));
            assert_eq!(p.stats.tasks.get(&1000), Some(&260));
            assert_eq!(p.stats.faction, "wudu");
            let mut added: Vec<_> = p
                .stats
                .skills
                .iter()
                .map(|s| s.id)
                .filter(|id| !initial.contains(id))
                .collect();
            added.sort();
            assert_eq!(added, [63, 65]);
        }
    }
}

#[test]
#[cfg_attr(no_server_data, ignore = "cần data/server")]
fn wudu_649_master_opens_legacy_dialog_without_later_hooks() {
    let root = server_data().expect("cần data/server");
    let tables = jx_legacy_loader::load_player_tables(&root);
    let mut stats = CharacterStats::new_wood(&tables);
    stats.series = 1;
    stats.level = 50;
    stats.faction = "wudu".into();
    stats.tasks.insert(10, 60 * 256);
    let mut p = ScriptPlayerView {
        name: "Ngũ Độc".into(),
        team: Default::default(),
        world: 189,
        x: 0,
        y: 0,
        stats,
    };
    let out = run_script(&root, &tables, &HashMap::new(), MASTER, "main", &mut p).unwrap();
    assert!(matches!(
        out.dialog,
        Some(LuaDialog::Select { options, .. })
            if options.iter().any(|(_, cb)| cb == "L60_get_yes")
                && options
                    .iter()
                    .all(|(_, cb)| !cb.contains("120") && !cb.contains("daiyitoushi"))
    ));
    let text = root.read_text(MASTER).unwrap();
    for hook in [
        "tbVNG_LY2011",
        "vt06_",
        "teachersday06_v",
        "lvl120skill",
        "daiyitoushi",
        "allbrother_0801",
    ] {
        assert!(!text.contains(hook), "{hook}");
    }
}

#[test]
#[cfg_attr(any(no_server_data, no_client_data), ignore = "cần data/client và data/server")]
fn wudu_649_manifest_maps_load() {
    let base = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../data");
    let root = DataRoot::open(base.join("server")).expect("cần data/server");
    let client = DataRoot::open(base.join("client")).expect("cần data/client");
    let manifest: serde_json::Value = serde_json::from_str(include_str!(
        "../../../../../scripts/wudu_data_manifest.json"
    ))
    .unwrap();
    let worlds = crate::world::load_worlds(&root);

    let mut maps = HashMap::new();
    for (id, folder) in manifest["maps"].as_object().unwrap() {
        let id: i32 = id.parse().unwrap();
        let slots: Vec<_> = worlds.iter().filter(|w| w.id == id).collect();
        assert_eq!(slots.len(), 1, "WorldSet map {id} phải đăng ký đúng 1 lần");
        assert_eq!(
            slots[0].folder.replace('\\', "/"),
            jx_data::ten_file::to_new(folder.as_str().unwrap())
        );
        assert!(
            matches!(slots[0].state, crate::world::WorldState::Loaded { .. }),
            "map {id}: {:?}",
            slots[0].state
        );
        let map = crate::region::load_map(&root, slots[0]).unwrap();
        assert!(!map.real_regions.is_empty(), "map {id}: thiếu vùng server");
        let cli_dir = client
            .dir(&format!("maps/{}", slots[0].folder))
            .unwrap_or_default();
        assert!(
            has_region_files(&cli_dir, "_region_c.dat"),
            "map {id}: thiếu vùng client ({})",
            cli_dir.display()
        );
        maps.insert(id, map);
    }

    // Y Dược Phòng Đường Môn (map 32, dùng chung với sync_tangmen.py).
    {
        let slot32 = worlds.iter().find(|w| w.id == 32).expect("thiếu map 32");
        assert!(matches!(slot32.state, crate::world::WorldState::Loaded { .. }));
        let map32 = crate::region::load_map(&root, slot32).unwrap();
        assert!(!map32.real_regions.is_empty(), "map 32: thiếu vùng server");
        let cli32 = client
            .dir(&format!("maps/{}", slot32.folder))
            .unwrap_or_default();
        assert!(has_region_files(&cli32, "_region_c.dat"), "map 32: thiếu vùng client");
        maps.insert(32, map32);
    }

    let mut targets = HashMap::new();
    let mut register_trap = |path: &str| {
        let text = root.read_text(path).unwrap();
        if let Some(target) = crate::region::parse_newworld_target(&text) {
            let vpath = format!("\\{}", path.replace('/', "\\"));
            let id = jx_pak::file_name_to_id(&jx_data::encode_gbk(
                &jx_data::ten_file::to_original(&vpath),
            ));
            targets.insert(id, target);
        }
    };

    for path in manifest["scripts"].as_array().unwrap() {
        let orig = path.as_str().unwrap();
        let new_path = jx_data::ten_file::to_new(orig);
        assert!(root.exists(&new_path), "thiếu {new_path}");
        if new_path.contains("/trap/") {
            register_trap(&new_path);
        }
    }
    // Các trap chiều đi từ Long Tuyền Thôn (174) tới Ngũ Độc / Vũ Di Sơn / Nhạn Đãng Sơn.
    for path in [
        "script/giang_nam_khu/long_tuyen_thon/trap/long_tuyen_thon_to_ngu_doc_giao.lua",
        "script/giang_nam_khu/long_tuyen_thon/trap/long_tuyen_thon_to_vu_di_son.lua",
        "script/giang_nam_khu/long_tuyen_thon/trap/long_tuyen_thon_to_nhan_dang_son.lua",
    ] {
        assert!(root.exists(path), "thiếu {path}");
        register_trap(path);
    }

    // Kiểm tra đi lại hai chiều giữa tất cả các map nối trực tiếp bằng trap trong chuỗi Ngũ Độc.
    for (a, b) in [
        (174, 183),
        (174, 193),
        (174, 195),
        (183, 184),
        (183, 185),
        (183, 186),
        (183, 187),
        (183, 188),
        (183, 189),
        (183, 190),
        (183, 193),
        (193, 194),
        (193, 182),
        (182, 196),
        (195, 196),
    ] {
        for (from, to) in [(a, b), (b, a)] {
            assert!(
                maps[&from].traps.values().any(|tid| targets.get(tid) == Some(&to)),
                "thiếu trap đặt trên map {from} tới {to}"
            );
        }
    }

    // Chiến Đấu Kim Xà Trại (234): vào từ Kim Xà Trại (185) qua Vân Bất Tà, rời về 185 qua trap ly_khai.lua.
    assert!(
        maps[&234].traps.values().any(|tid| targets.get(tid) == Some(&185)),
        "map 234 thiếu trap rời về 185"
    );
    let van_bat_ta = root
        .read_text("script/giang_nam_khu/ngu_doc_giao/kim_xa_trai/npc/lo_nhan_van_bat_ta.lua")
        .unwrap();
    assert!(
        van_bat_ta.contains("NewWorld(234"),
        "lo_nhan_van_bat_ta.lua không gọi NewWorld(234)"
    );

    // Kiểm tra mọi NPC và quái của chuỗi Ngũ Độc đều có mặt trên đúng map và nằm trong vùng đã nạp.
    for (id, suffix) in [
        (183, "ngu_doc_mai_vu_khi.lua"),
        (183, "ngu_doc_mai_duoc_pham.lua"),
        (183, "ngu_doc_mai_trang_bi.lua"),
        (183, "ngu_doc_bang_tro_npc.lua"),
        (183, "chien_dau_wul40_nhan_kinh_vuong_mang_xa.lua"),
        (183, "lo_nhan_ngu_doc_de_tu_1.lua"),
        (184, "lo_nhan_do_di.lua"),
        (185, "lo_nhan_van_bat_ta.lua"),
        (186, "lo_nhan_tang_chau.lua"),
        (187, "lo_nhan_thang_bat.lua"),
        (188, "lo_nhan_bach_oanh_oanh.lua"),
        (189, "lo_nhan_giao_chu_hac_dien_lang_quan.lua"),
        (190, "chien_dau_wuen_01_doc_xa.lua"),
        (190, "chien_dau_wuen_02_doc_hat.lua"),
        (190, "chien_dau_wuen_03_tri_chu.lua"),
        (190, "chien_dau_wuen_04_thiem_thu.lua"),
        (190, "chien_dau_wuen_05_ngo_cong.lua"),
        (190, "lo_nhan_ngu_doc_de_tu_2.lua"),
        (193, "chien_dau_wul30_ban_tac.lua"),
        (193, "chien_dau_wul30_ban_tac_dau_muc.lua"),
        (194, "chien_dau_wul50_luu_khau.lua"),
        (182, "chien_dau_wul50_cuong_dao.lua"),
        (195, "chien_dau_wul10_tri_chu.lua"),
        (196, "chien_dau_wul60_nhan_dang_phai_1_dai_de_tu.lua"),
        (196, "chien_dau_wul60_nhan_dang_phai_chuong_mon.lua"),
        (234, "chien_dau_van_bat_ta.lua"),
        (32, "tmnpc10.lua"),
    ] {
        let map = &maps[&id];
        let matches: Vec<_> = map
            .npcs
            .iter()
            .map(|n| (&n.script, n.x, n.y))
            .chain(map.objs.iter().map(|o| (&o.script, o.x, o.y)))
            .filter(|(s, _, _)| s.ends_with(suffix))
            .collect();
        assert!(!matches.is_empty(), "map {id} thiếu {suffix}");
        for (script, x, y) in matches {
            assert!(root.exists(script), "map {id}: thiếu script {script}");
            assert!(
                map.real_regions
                    .contains(&(x.div_euclid(512), y.div_euclid(1024))),
                "map {id}: {suffix} không nằm trong vùng đã nạp"
            );
        }
    }
}
