//! Kiểm thử qua Lua VM cho Côn Lôn (#564): Ký danh đệ tử (`task 31` byte 2),
//! gỡ hook `EventSys` / `G_TASK`, cách ly byte 1 (Võ Đang) / byte 2 (Côn Lôn),
//! và 3 NPC cửa hàng môn phái Côn Lôn.

use super::*;

const TONG_XIYAN: &str = r"\script\tay_bac_bac_khu\con_lon_phai\con_lon_phai\npc\lo_nhan_dong_tich_nhan.lua";
const SHANLIHONG: &str = r"\script\tay_bac_bac_khu\con_lon_phai\khoai_hoat_lam_me_cung\obj\kiem_thap_klen_son_ly_hong.lua";
const MONKEY_KING: &str = r"\script\tay_bac_bac_khu\con_lon_phai\khoai_hoat_lam_me_cung\npc\chien_dau_klen_kim_ti_hau_vuong.lua";
const XUANJIZI: &str = r"\script\tay_bac_bac_khu\con_lon_phai\chinh_dien\npc\lo_nhan_tuyen_co_tu.lua";
const SHOPS: [(&str, i32); 3] = [
    (r"\script\tay_bac_bac_khu\con_lon_phai\con_lon_phai\npc\con_lon_mai_vu_khi.lua", 75),
    (r"\script\tay_bac_bac_khu\con_lon_phai\con_lon_phai\npc\con_lon_mai_trang_bi.lua", 76),
    (r"\script\tay_bac_bac_khu\con_lon_phai\con_lon_phai\npc\con_lon_mai_duoc_pham.lua", 77),
];

fn outsider(tables: &PlayerTables, level: i32, wudang_byte: u8) -> ScriptPlayerView {
    let mut stats = CharacterStats::new_wood(tables);
    stats.series = 4;
    stats.level = level;
    stats.faction = "".into();
    stats.tasks.insert(31, i32::from(wudang_byte)); // byte 1 = ký danh Võ Đang, byte 2 = 0
    ScriptPlayerView {
        name: "DiscipleTester".into(),
        team: Default::default(),
        world: 131,
        x: 0,
        y: 0,
        stats,
    }
}

fn byte1(v: i32) -> u8 {
    (v & 0xff) as u8
}
fn byte2(v: i32) -> u8 {
    ((v >> 8) & 0xff) as u8
}

#[test]
#[cfg_attr(no_server_data, ignore = "cần data/server")]
fn kunlun_disciple_flow_byte_isolation_and_shops() {
    let root = server_data().expect("cần data/server");
    let tables = PlayerTables::load(&root);

    // Chặn người đang là đệ tử Côn Lôn và người cấp < 10.
    let mut low = outsider(&tables, 9, 0x55);
    let out = run_script(&root, &tables, &HashMap::new(), TONG_XIYAN, "main", &mut low).unwrap();
    assert!(matches!(out.dialog, Some(LuaDialog::Talk { .. })));

    let mut member = outsider(&tables, 20, 0x55);
    member.stats.faction = "kunlun".into();
    let out = run_script(&root, &tables, &HashMap::new(), TONG_XIYAN, "main", &mut member).unwrap();
    assert!(matches!(out.dialog, Some(LuaDialog::Talk { .. })));

    // --- Luồng đầy đủ với byte 1 (Võ Đang) = 0x55 ---
    let mut p = outsider(&tables, 20, 0x55);

    // 3 cửa hàng từ chối trước khi ký danh xong.
    for (shop, _) in SHOPS {
        let out = run_script(&root, &tables, &HashMap::new(), shop, "main", &mut p).unwrap();
        assert!(out.open_shop.is_none());
        assert!(matches!(out.dialog, Some(LuaDialog::Talk { .. })), "{shop} phải từ chối người ngoài");
    }

    // 1. Nhận tại Đồng Tịch Nhan qua main() (không còn hook EventSys).
    let out = run_script(&root, &tables, &HashMap::new(), TONG_XIYAN, "main", &mut p).unwrap();
    assert!(matches!(out.dialog, Some(LuaDialog::Select { .. })));
    run_script(&root, &tables, &HashMap::new(), TONG_XIYAN, "enroll_get_yes", &mut p).unwrap();
    let t31 = p.stats.tasks.get(&31).copied().unwrap_or(0);
    assert_eq!(byte2(t31), 10);
    assert_eq!(byte1(t31), 0x55, "ghi byte 2 không được hỏng byte 1 (Võ Đang)");

    // 2. Diệt Kim Tơ Hầu Vương khi CHƯA có item 117 -> không nhận được item 8.
    p.world = 136;
    run_script(&root, &tables, &HashMap::new(), MONKEY_KING, "OnDeath", &mut p).unwrap();
    assert_eq!(p.stats.event_items.get("8").copied().unwrap_or(0), 0);

    // 3. Nhặt Sơn Lý Hồng (117), diệt lại -> đổi 117 thành 8.
    run_script(&root, &tables, &HashMap::new(), SHANLIHONG, "main", &mut p).unwrap();
    assert_eq!(p.stats.event_items.get("117").copied(), Some(1));
    run_script(&root, &tables, &HashMap::new(), MONKEY_KING, "OnDeath", &mut p).unwrap();
    assert_eq!(p.stats.event_items.get("117").copied().unwrap_or(0), 0);
    assert_eq!(p.stats.event_items.get("8").copied(), Some(1));

    // 4. Trả Đồng Tịch Nhan: xóa item 8, byte 2 = 20, byte 1 giữ 0x55.
    p.world = 131;
    let out = run_script(&root, &tables, &HashMap::new(), TONG_XIYAN, "main", &mut p).unwrap();
    assert!(matches!(out.dialog, Some(LuaDialog::Talk { ref callback, .. }) if callback == "Uworld31_get_Monkey"));
    run_script(&root, &tables, &HashMap::new(), TONG_XIYAN, "Uworld31_get_Monkey", &mut p).unwrap();
    let t31 = p.stats.tasks.get(&31).copied().unwrap_or(0);
    assert_eq!(p.stats.event_items.get("8").copied().unwrap_or(0), 0);
    assert_eq!(byte2(t31), 20);
    assert_eq!(byte1(t31), 0x55);

    // 5. Gặp Tuyền Cơ Tử qua main() (đã gỡ G_TASK/lv120skill/daiyitoushi): nhận danh vọng, byte 2 = 127.
    p.world = 138;
    let repute_before = p.stats.repute();
    let out = run_script(&root, &tables, &HashMap::new(), XUANJIZI, "main", &mut p).unwrap();
    assert!(matches!(out.dialog, Some(LuaDialog::Talk { ref callback, .. }) if callback == "enroll_prise"));
    run_script(&root, &tables, &HashMap::new(), XUANJIZI, "enroll_prise", &mut p).unwrap();
    let t31 = p.stats.tasks.get(&31).copied().unwrap_or(0);
    assert_eq!(byte2(t31), 127);
    assert_eq!(byte1(t31), 0x55);
    assert!(p.stats.repute() > repute_before, "phải cộng danh vọng từ ReturnRepute(30,29,3)");

    // 6. Chặn nhận/trả lặp khi byte 2 đã là 127.
    p.world = 131;
    let out = run_script(&root, &tables, &HashMap::new(), TONG_XIYAN, "main", &mut p).unwrap();
    assert!(matches!(out.dialog, Some(LuaDialog::Talk { callback, .. }) if callback.is_empty()));
    p.world = 138;
    let repute_after = p.stats.repute();
    let out = run_script(&root, &tables, &HashMap::new(), XUANJIZI, "main", &mut p).unwrap();
    assert!(matches!(out.dialog, Some(LuaDialog::Talk { callback, .. }) if callback.is_empty()));
    assert_eq!(p.stats.repute(), repute_after);

    // 7. Cách ly ngược: thay đổi byte 1 (Võ Đang) không ảnh hưởng byte 2 (127).
    p.stats.tasks.insert(31, (i32::from(byte2(t31)) << 8) | 127);
    assert_eq!(byte2(p.stats.tasks[&31]), 127);

    // 8. 3 cửa hàng Côn Lôn mở đúng shop ID khi byte 2 == 127.
    for (shop, expected_id) in SHOPS {
        let out = run_script(&root, &tables, &HashMap::new(), shop, "main", &mut p).unwrap();
        assert!(matches!(out.dialog, Some(LuaDialog::Select { .. })), "{shop} phải mở thoại giao dịch");
        let out_yes = run_script(&root, &tables, &HashMap::new(), shop, "yes", &mut p).unwrap();
        assert_eq!(out_yes.open_shop, Some(expected_id), "{shop} sai shop ID");
    }
}
