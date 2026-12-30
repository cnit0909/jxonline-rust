use super::*;

#[test]
#[cfg_attr(no_server_data, ignore = "cần data/server")]
fn tong_wire_protocol_chat_and_lua_e2e_534() {
    let Some(mut sc) = ScenarioWorld::from_server_data(53) else {
        return;
    };
    let mut report = ScenarioReport::new(
        "Bang hội: giao thức mạng, kênh chat bang và Lua API SHXT (#534)",
    );

    // Spawn 4 players: master (lv60, lead 25, free camp), member1, member2, outsider.
    for (acct, name, level, lead, camp) in [
        ("t_master", "BangChu", 60, 25, crate::tong::CAMP_FREE),
        ("t_mem1", "ThanhVien1", 55, 10, crate::tong::CAMP_FREE),
        ("t_mem2", "ThanhVien2", 55, 10, crate::tong::CAMP_FREE),
        ("t_out", "NguoiNgoai", 55, 10, crate::tong::CAMP_FREE),
    ] {
        sc.spawn_player(PlayerCfg {
            level,
            camp,
            ..PlayerCfg::new(acct, name)
        });
        sc.with_role_mut(acct, |r| {
            r.stats.lead_level = lead;
            r.stats.camp = camp;
            r.stats.cur_camp = camp;
        });
    }

    // 1. tong_open before joining -> tong_none; say tong -> fail no_tong.
    let open0 = sc.exec("t_master", "tong_open");
    let chat_no_tong = sc.exec("t_master", "say tong Xin chao");
    report.record(
        "Chưa có bang: tong_open trả tong_none, say tong bị từ chối no_tong",
        "tong_none + fail no_tong",
        format!(
            "tong_none={}, no_tong={}",
            open0.contains("tong_none"),
            chat_no_tong.contains("fail no_tong")
        ),
        open0.contains("tong_none") && chat_no_tong.contains("fail no_tong"),
        format!("{open0} | {chat_no_tong}"),
    );

    // 2. tong_create <camp> <name> -> creates guild, emits tong_state + stat_line + ok tong_create.
    let created = sc.exec("t_master", "tong_create 1 Hắc_Hổ");
    let created_ok = created.contains("tong_state Hắc_Hổ BangChu 1 0 1")
        && created.contains("tong_member 3 BangChu")
        && created.contains("tong_end")
        && created.contains("camp=1")
        && created.contains("ok tong_create");
    report.record(
        "tong_create 1 Hắc_Hổ lập bang phe Chính và đồng bộ tong_state + camp=1",
        "tong_state + tong_member 3 + camp=1 + ok",
        format!("ok={created_ok}"),
        created_ok,
        created,
    );

    // 3. Apply, reject, re-apply, approve + server-side permission checks.
    let apply1 = sc.exec("t_mem1", "tong_apply Hắc_Hổ");
    let apply2 = sc.exec("t_mem2", "tong_apply Hắc_Hổ");
    // Outsider cannot approve or reject.
    let unauth_approve = sc.exec("t_out", "tong_approve ThanhVien1");
    let reject2 = sc.exec("t_master", "tong_reject ThanhVien2");
    let approve1 = sc.exec("t_master", "tong_approve ThanhVien1");
    let _ = sc.exec("t_mem2", "tong_apply Hắc_Hổ");
    let approve2 = sc.exec("t_master", "tong_approve ThanhVien2");
    let flow_ok = apply1.contains("ok tong_apply")
        && apply2.contains("ok tong_apply")
        && unauth_approve.contains("fail tong_approve")
        && reject2.contains("ok tong_reject")
        && !reject2.contains("tong_applicant ThanhVien2")
        && approve1.contains("ok tong_approve")
        && approve1.contains("tong_member 0 ThanhVien1")
        && approve2.contains("ok tong_approve")
        && approve2.contains("tong_member 0 ThanhVien2");
    report.record(
        "Xin vào, từ chối, duyệt và chặn người ngoài duyệt (tong_apply/reject/approve)",
        "flow_ok=true",
        format!("flow_ok={flow_ok}"),
        flow_ok,
        format!("{unauth_approve} | {reject2} | {approve2}"),
    );

    // 4. Guild chat `say tong`: reaches all online members of Hắc Hổ, NOT outsider.
    // Clear pending events first so we assert exact delivery.
    for acct in ["t_master", "t_mem1", "t_mem2", "t_out"] {
        sc.with_role_mut(acct, |r| r.pending_events.clear());
    }
    let chat_out = sc.exec("t_master", "say tong Tap trung thanh do!");
    let (m1_got, m2_got, out_got) = {
        let accounts = sc.world.accounts.lock().unwrap();
        let has = |a: &str| {
            accounts[a]
                .role
                .as_ref()
                .unwrap()
                .pending_events
                .iter()
                .any(|e| e == "chat tong BangChu Tap trung thanh do!")
        };
        (has("t_mem1"), has("t_mem2"), has("t_out"))
    };
    report.record(
        "Kênh chat bang `say tong`: gửi tới mọi thành viên trực tuyến cùng bang, không gửi người ngoài",
        "ok=true, mem1=true, mem2=true, outsider=false",
        format!(
            "ok={}, mem1={m1_got}, mem2={m2_got}, outsider={out_got}",
            chat_out.contains("ok say")
        ),
        chat_out.contains("ok say") && m1_got && m2_got && !out_got,
        chat_out,
    );

    // 5. Appoint (Master -> Director, Director -> Manager), recruit toggle, kick, transfer, leave.
    let unauth_recruit = sc.exec("t_mem1", "tong_recruit 0");
    let appoint_dir = sc.exec("t_master", "tong_appoint ThanhVien1 2"); // Director
    let dir_promote_dir = sc.exec("t_mem1", "tong_appoint ThanhVien2 2"); // denied for Director
    let dir_promote_mgr = sc.exec("t_mem1", "tong_appoint ThanhVien2 1"); // allowed for Director
    let dir_recruit_off = sc.exec("t_mem1", "tong_recruit 0");
    let apply_closed = sc.exec("t_out", "tong_apply Hắc_Hổ");
    let dir_recruit_on = sc.exec("t_mem1", "tong_recruit 1");
    let master_leave_fail = sc.exec("t_master", "tong_leave");
    let transfer_ok = sc.exec("t_master", "tong_transfer ThanhVien1");
    let old_master_leave = sc.exec("t_master", "tong_leave");
    let kick_mem2 = sc.exec("t_mem1", "tong_kick ThanhVien2");
    let mgmt_ok = unauth_recruit.contains("fail tong_recruit")
        && appoint_dir.contains("ok tong_appoint")
        && dir_promote_dir.contains("fail tong_appoint")
        && dir_promote_mgr.contains("ok tong_appoint")
        && dir_recruit_off.contains("tong_state Hắc_Hổ BangChu 1 0 0")
        && apply_closed.contains("fail tong_apply")
        && dir_recruit_on.contains("tong_state Hắc_Hổ BangChu 1 0 1")
        && master_leave_fail.contains("fail tong_leave")
        && transfer_ok.contains("tong_state Hắc_Hổ ThanhVien1 1 0 1")
        && old_master_leave.contains("tong_none")
        && old_master_leave.contains("ok tong_leave")
        && kick_mem2.contains("ok tong_kick");
    report.record(
        "Phong chức, bật/tắt chiêu mộ, truyền vị, rời bang, đuổi thành viên đúng quyền server",
        "mgmt_ok=true",
        format!("mgmt_ok={mgmt_ok}"),
        mgmt_ok,
        format!("{dir_promote_dir} | {transfer_ok} | {old_master_leave} | {kick_mem2}"),
    );

    // 6. Live Lua API integration through World.tongs (`with_tong_snapshot` + side effects):
    // Re-add ThanhVien2 as Member so guild has Master(ThanhVien1) + Member(ThanhVien2).
    let _ = sc.exec("t_mem2", "tong_apply Hắc_Hổ");
    let _ = sc.exec("t_mem1", "tong_approve ThanhVien2");
    sc.with_role_mut("t_mem1", |r| r.pending_events.clear());
    sc.with_role_mut("t_mem2", |r| r.pending_events.clear());

    let (tong_snap, counts_ok, msg2tong_delivered, force_left_ok) = {
        let snap = crate::lua_vm::api::tong::ScriptTongInfo::from_tong_data(
            sc.world.tongs.lock().unwrap().get("Hắc Hổ").unwrap(),
        );
        // Check `ScriptTongInfo::count_by_mask`: 1 member + 1 master = 2 total.
        let counts_ok = snap.count_by_mask(0x0f) == 2
            && snap.count_by_mask(1) == 1
            && snap.count_by_mask(8) == 1
            && snap.camp == 1
            && snap.master == "ThanhVien1";
        let mut fake_out = crate::lua_vm::ScriptOutcome::default();
        fake_out
            .tong_messages
            .push(("Hắc Hổ".into(), "Lua thong bao bang!".into()));
        fake_out.force_leave_tong = Some("Hắc Hổ".into());
        crate::listen::commands::apply_script_tong_side_effects(
            &sc.world,
            "t_mem2",
            "ThanhVien2",
            &fake_out,
        );
        let msg_ok = sc.world.accounts.lock().unwrap()["t_mem1"]
            .role
            .as_ref()
            .unwrap()
            .pending_events
            .iter()
            .any(|e| e == "chat tong Bang_hội Lua thong bao bang!");
        let removed_ok = sc
            .world
            .tongs
            .lock()
            .unwrap()
            .get_member("Hắc Hổ", "ThanhVien2")
            .is_none();
        (snap, counts_ok, msg_ok, removed_ok)
    };
    let open_after = sc.exec("t_mem1", "tong_open");
    let lua_ok = counts_ok
        && msg2tong_delivered
        && force_left_ok
        && tong_snap.name_id == crate::tong::tong_name_id("Hắc Hổ")
        && open_after.contains("tong_member 3 ThanhVien1")
        && !open_after.contains("ThanhVien2");
    report.record(
        "Lua bang hội kết nối World.tongs: snapshot bitmask, Msg2Tong gửi tới thành viên, ForceLeaveTong xóa khỏi bang",
        "counts_ok=true, msg2tong=true, force_left=true",
        format!(
            "counts_ok={counts_ok}, msg2tong={msg2tong_delivered}, force_left={force_left_ok}"
        ),
        lua_ok,
        open_after,
    );

    report.assert_all_passed();
}
