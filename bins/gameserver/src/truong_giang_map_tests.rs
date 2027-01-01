//! Kiểm tra dữ liệu và trap của map 9, 12, 23 (#112).
use std::collections::HashMap;
use std::path::Path;

use jx_data::DataRoot;

use crate::region::{load_map, parse_newworld_target};
use crate::world::{load_worlds, WorldState};

fn trap(root: &DataRoot, path: &str, target: i32) -> u32 {
    let vpath = format!(r"\script\{}", path.replace('/', "\\"));
    let text = root.read_text(&vpath).expect("đọc Lua trap");
    assert_eq!(parse_newworld_target(&text), Some(target), "{vpath}");
    jx_pak::file_name_to_id(&jx_data::encode_gbk(&jx_data::ten_file::to_original(
        &vpath,
    )))
}

#[test]
#[cfg_attr(
    any(no_server_data, no_client_data),
    ignore = "cần data/client và data/server"
)]
fn truong_giang_maps_load_and_connect() {
    let base = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../data");
    let server = DataRoot::open(base.join("server")).expect("data/server");
    let client = DataRoot::open(base.join("client")).expect("data/client");
    let worlds = load_worlds(&server);
    let mut maps = HashMap::new();
    for id in [9, 12, 23, 11, 13, 21] {
        let slot = worlds
            .iter()
            .find(|w| w.id == id)
            .expect("WorldSet thiếu map");
        assert!(
            matches!(slot.state, WorldState::Loaded { .. }),
            "map {id}: {:?}",
            slot.state
        );
        let map = load_map(&server, slot).expect("load_map");
        assert!(!map.real_regions.is_empty(), "map {id}: thiếu vùng server");
        let dir = client
            .dir(&format!("maps/{}", slot.folder))
            .expect("thư mục client");
        assert!(
            std::fs::read_dir(dir).unwrap().flatten().any(|e| {
                e.path().is_dir()
                    && std::fs::read_dir(e.path()).is_ok_and(|files| {
                        files.flatten().any(|f| {
                            f.file_name()
                                .to_string_lossy()
                                .to_ascii_lowercase()
                                .ends_with("_region_c.dat")
                        })
                    })
            }),
            "map {id}: thiếu vùng client"
        );
        maps.insert(id, map);
    }
    let links = [
        (9, 11, "tay_nam_bac_khu/truong_giang_nguyen_dau/truong_giang_nguyen_dau/trap/truong_giang_nguyen_dau_to_thanh_do.lua"),
        (11, 9, "tay_nam_bac_khu/thanh_do/thanh_do/lien_tiep_trap/thanh_do_to_truong_giang_nguyen_dau.lua"),
        (9, 13, "tay_nam_bac_khu/truong_giang_nguyen_dau/truong_giang_nguyen_dau/trap/truong_giang_nguyen_dau_to_nga_my_phai.lua"),
        (13, 9, "tay_nam_bac_khu/nga_my_phai/nga_my_phai/trap/nga_my_phai_to_truong_giang_nguyen_dau.lua"),
        (12, 11, "tay_nam_bac_khu/thanh_do/tin_tuong_tu_hau_vien_dia_dao/trap/tin_tuong_tu_hau_vien_dia_dao_to_thanh_do.lua"),
        (11, 12, "tay_nam_bac_khu/thanh_do/thanh_do/lien_tiep_trap/thanh_do_to_tin_tuong_tu_hau_vien_dia_dao_me_cung.lua"),
        (21, 23, "tay_nam_bac_khu/thanh_thanh_son/thanh_thanh_son/trap/thanh_thanh_son_to_than_tien_dong_tiep_khau_6.lua"),
        (23, 21, "tay_nam_bac_khu/thanh_thanh_son/than_tien_dong_me_cung/trap/than_tien_dong_tiep_khau_6_to_thanh_thanh_son.lua"),
        (21, 23, "tay_nam_bac_khu/thanh_thanh_son/thanh_thanh_son/trap/thanh_thanh_son_to_than_tien_dong_tiep_khau_8.lua"),
        (23, 21, "tay_nam_bac_khu/thanh_thanh_son/than_tien_dong_me_cung/trap/than_tien_dong_tiep_khau_8_to_thanh_thanh_son.lua"),
        (21, 23, "tay_nam_bac_khu/thanh_thanh_son/thanh_thanh_son/trap/thanh_thanh_son_to_than_tien_dong_tiep_khau_9.lua"),
        (23, 21, "tay_nam_bac_khu/thanh_thanh_son/than_tien_dong_me_cung/trap/than_tien_dong_tiep_khau_9_to_thanh_thanh_son.lua"),
    ];
    for (from, to, path) in links {
        let id = trap(&server, path, to);
        assert!(
            maps[&from].traps.values().any(|&t| t == id),
            "map {from} thiếu trap tới {to}"
        );
    }
    let closed = trap(
        &server,
        "tay_nam_bac_khu/truong_giang_nguyen_dau/truong_giang_nguyen_dau/trap/truong_giang_nguyen_dau_to_nhan_thach_dong.lua",
        10,
    );
    assert!(maps[&9].traps.values().any(|&t| t == closed));
    // NewWorld chỉ nhận đích có trong loaded_worlds. Kiểm tra Lua thật khi map 10 đóng.
    let tables = jx_legacy_loader::load_player_tables(&server);
    let mut view = crate::lua_vm::ScriptPlayerView {
        name: "Kiểm tra".into(),
        team: Default::default(),
        world: 9,
        x: 32,
        y: 32,
        stats: crate::player::CharacterStats::new_wood(&tables),
    };
    let loaded = HashMap::from([(9, (32, 32))]);
    let outcome = crate::lua_vm::run_script(
        &server,
        &tables,
        &loaded,
        r"\script\tay_nam_bac_khu\truong_giang_nguyen_dau\truong_giang_nguyen_dau\trap\truong_giang_nguyen_dau_to_nhan_thach_dong.lua",
        "main",
        &mut view,
    )
    .unwrap();
    assert!(outcome.warped.is_none());
    assert_eq!(view.world, 9);
}
