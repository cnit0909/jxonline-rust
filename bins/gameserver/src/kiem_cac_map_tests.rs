//! Kiểm tra dữ liệu Kiếm Các (#364). Không thay đổi logic gameplay.
use crate::{
    region::{load_map, parse_newworld_target},
    world::{load_worlds, WorldState},
};
use jx_data::DataRoot;
use std::{collections::HashMap, path::Path};

#[test]
#[cfg_attr(
    any(no_server_data, no_client_data),
    ignore = "cần data/client và data/server"
)]
fn kiem_cac_maps_load_and_levels() {
    let base = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../data");
    let server = DataRoot::open(base.join("server")).unwrap();
    let client = DataRoot::open(base.join("client")).unwrap();
    let worlds = load_worlds(&server);
    let list = server.read_text(r"\settings\MapList.ini").unwrap();
    let values: HashMap<_, _> = list
        .lines()
        .filter_map(|line| line.split_once('='))
        .map(|(k, v)| (k.trim(), v.trim()))
        .collect();
    for (id, level) in [(5, 45), (6, 45), (19, 25), (43, 25)] {
        let world = worlds.iter().find(|w| w.id == id).expect("thiếu WorldSet");
        assert!(
            matches!(world.state, WorldState::Loaded { .. }),
            "map {id}: chưa nạp"
        );
        let map = load_map(&server, world).expect("load_map");
        assert!(!map.real_regions.is_empty(), "map {id}: thiếu vùng server");
        let dir = client.dir(&format!("maps/{}", world.folder)).unwrap();
        assert!(
            std::fs::read_dir(dir)
                .unwrap()
                .flatten()
                .any(
                    |row| std::fs::read_dir(row.path()).is_ok_and(|files| files.flatten().any(
                        |f| f
                            .file_name()
                            .to_string_lossy()
                            .to_ascii_lowercase()
                            .ends_with("_region_c.dat")
                    ))
                ),
            "map {id}: thiếu vùng client"
        );
        for (suffix, expected) in [("Flag", 1), ("Min", level), ("Max", level)] {
            let key = format!("{id}_NpcAutoLevel{suffix}");
            assert_eq!(
                values.get(key.as_str()).copied(),
                Some(expected.to_string().as_str())
            );
        }
    }
}

#[test]
#[cfg_attr(any(no_server_data, no_client_data), ignore = "cần data/server")]
fn kiem_cac_known_incoming_traps() {
    let base = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../data");
    let root = DataRoot::open(base.join("server")).unwrap();
    let worlds = load_worlds(&root);
    let mut loaded_maps = HashMap::new();
    for (from, to, path) in [
        // 11 <-> 19 (Thành Đô <-> Kiếm Các Tây Nam)
        (11, 19, "script/tay_nam_bac_khu/thanh_do/thanh_do/lien_tiep_trap/thanh_do_to_kiem_cac_tay_nam.lua"),
        (19, 11, "script/tay_nam_bac_khu/kiem_cac_tay_nam/trap/kiem_cac_tay_nam_to_thanh_do.lua"),
        // 42 <-> 43 (Thiên Tâm động 4 <-> Kiếm Các Trung Nguyên)
        (42, 43, "script/trung_nguyen_bac_khu/phuc_nguu_son/thien_tam_dong_me_cung/trap/thien_tam_dong_4_to_kiem_cac_trung_nguyen.lua"),
        (43, 42, "script/trung_nguyen_bac_khu/kiem_cac_trung_nguyen/trap/kiem_cac_trung_nguyen_to_thien_tam_dong_4.lua"),
        // 19 <-> 5 (Kiếm Các Tây Nam <-> Kinh Hoàng động)
        (19, 5, "script/tay_nam_bac_khu/kiem_cac_tay_nam/trap/kiem_cac_tay_nam_to_kinh_hoang_dong.lua"),
        (5, 19, "script/tay_bac_nam_khu/kiem_cac_tay_bac/kinh_hoang_dong_me_cung/kinh_hoang_dong_to_kiem_cac_tay_nam.lua"),
        // 43 <-> 6 (Kiếm Các Trung Nguyên <-> Tỏa Vân động)
        (43, 6, "script/trung_nguyen_bac_khu/kiem_cac_trung_nguyen/trap/kiem_cac_trung_nguyen_to_toa_van_dong.lua"),
        (6, 43, "script/tay_bac_nam_khu/kiem_cac_tay_bac/toa_van_dong_me_cung/toa_van_dong_to_kiem_cac_trung_nguyen.lua"),
        // 5 <-> 6 (Kinh Hoàng động <-> Tỏa Vân động) & 6 <-> 6 nội bộ
        (5, 6, "script/tay_bac_nam_khu/kiem_cac_tay_bac/kinh_hoang_dong_me_cung/kinh_hoang_dong_to_toa_van_dong.lua"),
        (6, 5, "script/tay_bac_nam_khu/kiem_cac_tay_bac/toa_van_dong_me_cung/toa_van_dong_to_kinh_hoang_dong.lua"),
        (6, 6, "script/tay_bac_nam_khu/kiem_cac_tay_bac/toa_van_dong_me_cung/toa_van_dong_1_to_toa_van_dong_2.lua"),
        (6, 6, "script/tay_bac_nam_khu/kiem_cac_tay_bac/toa_van_dong_me_cung/toa_van_dong_2_to_toa_van_dong_1.lua"),
        // Các lối nối sang Kim Quang động (map 4, ngoài phạm vi #364 / thuộc #240)
        (5, 4, "script/tay_bac_nam_khu/kiem_cac_tay_bac/kinh_hoang_dong_me_cung/kinh_hoang_dong_1_to_kim_quang_dong_1.lua"),
        (5, 4, "script/tay_bac_nam_khu/kiem_cac_tay_bac/kinh_hoang_dong_me_cung/kinh_hoang_dong_2_to_kim_quang_dong_2.lua"),
        (5, 4, "script/tay_bac_nam_khu/kiem_cac_tay_bac/kinh_hoang_dong_me_cung/kinh_hoang_dong_3_to_kim_quang_dong_3.lua"),
        (6, 4, "script/tay_bac_nam_khu/kiem_cac_tay_bac/toa_van_dong_me_cung/toa_van_dong_to_kim_quang_dong.lua"),
    ] {
        let script = root
            .read_text(path)
            .unwrap_or_else(|e| panic!("thiếu script trap {path}: {e}"));
        assert_eq!(parse_newworld_target(&script), Some(to), "đích sai ở {path}");
        let vp = format!("\\{}", path.replace('/', "\\"));
        let tid =
            jx_pak::file_name_to_id(&jx_data::encode_gbk(&jx_data::ten_file::to_original(&vp)));
        let map = loaded_maps.entry(from).or_insert_with(|| {
            let world = worlds.iter().find(|w| w.id == from).unwrap();
            load_map(&root, world).unwrap()
        });
        assert!(
            map.traps.values().any(|id| *id == tid),
            "map {from}: thiếu trap {path} (hash {tid:#010x})"
        );
    }
}
