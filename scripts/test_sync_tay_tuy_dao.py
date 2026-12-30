"""Unit test (không cần data/) cho scripts/sync_tay_tuy_dao.py (#843)."""

from pathlib import Path
import sys
import tempfile
import unittest

sys.path.insert(0, str(Path(__file__).resolve().parent))
import sync_tay_tuy_dao as ttd


SAMPLE_LO_NHAN_BAN_TANG = (
    '-- 梦境 路人_叛僧.lua\r\n'
    'function OnCancel()\r\n'
    'end;\r\n'
    'function LeaveHere()\r\n'
    '\tSay("Hỏi rời?", 2, "Rời/LeaveHere2", "Nghĩ lại/OnCanCel")\r\n'
    'end\r\n'
    'function LeaveHere2()\r\n'
    '\tSay("Chắc chắn?", 2, "Đúng/LeaveHere_yes", "Ở lại/OnCanCel")\r\n'
    'end\r\n'
)

SAMPLE_CLEARHOLE = (
    'Include("\\\\script\\\\missions\\\\clearskill\\\\head.lua");\r\n'
    'function CSP_EnterClearMap(nCityIndex)\r\n'
    '\tstrNoFree = {\r\n'
    '\t\t"Xa phu: hết miễn phí",\r\n'
    '--\t\t"Thủy Tinh (hoặc Bạch Ngọc) / Tinh Hồng Bảo Thạch (hoặc Tử Ngọc)",\r\n'
    '\t\t"Chỉ tẩy kỹ năng/CSP_JEnterClearMap_Skill",\r\n'
    '\t\t--"Bạch Ngọc/CSP_JEnterClearMap_Skill2",\r\n'
    '\t\t"Chỉ tẩy tiềm năng/CSP_JEnterClearMap_Prop",\r\n'
    '\t\t--"Tử Ngọc/CSP_JEnterClearMap_Prop2",\r\n'
    '\t\t"Tẩy cả hai/CSP_JEnterClearMap_All",\r\n'
    '\t\t--"Bạch Ngọc + Tử Ngọc/CSP_JEnterClearMap_All2",\r\n'
    '\t\t"Để ta nghĩ lại/CSP_Cancel"\r\n'
    '\t};\r\n'
    'end;\r\n'
    'function CSP_LeaveClearMap(nClearMapID)\r\n'
    'end;\r\n'
    '\r\n'
    'function CSP_JEnterClearMap_Skill2()\r\n'
    '\tif (CalcItemCount(3, 6, 1, 2390,-1) < CSP_NEEDJEWEL_SKILL2) then return -1; end\r\n'
    'end;\r\n'
    '\r\n'
    '-- 使用宝石换取进岛洗点的机会 - 潜能点\r\n'
    '-- JEnter - JewelEnter\r\n'
    'function CSP_JEnterClearMap_Prop2()\r\n'
    '\tif (CalcItemCount(3, 6, 1, 2391,-1) < CSP_NEEDJEWEL_PROP2) then return -1; end\r\n'
    'end;\r\n'
    '\r\n'
    '-- 使用宝石换取进岛洗点的机会 - 技能点&潜能点\r\n'
    '-- JEnter - JewelEnter\r\n'
    'function CSP_JEnterClearMap_All2()\r\n'
    '\tif (CalcItemCount(3, 6, 1, 2390,-1) < CSP_NEEDJEWEL_SKILL2) then return -1; end\r\n'
    'end;\r\n'
)

SAMPLE_HEAD = (
    'CSP_NEEDJEWEL_SKILL = 3;\r\n'
    'CSP_NEEDJEWEL_PROP = 6;\r\n'
    'CSP_NEEDJEWEL_SKILL2 = 1; -- 1个白玉\r\n'
    'CSP_NEEDJEWEL_PROP2 = 1; -- 1个紫玉\r\n'
    'CSP_NEEDLEVEL = 50;\r\n'
)


def make_fixture(root: Path) -> tuple[Path, Path, Path]:
    data = root / "data"
    shxt = root / "shxt"
    srv = root / "srv"
    (data / "server/maps").mkdir(parents=True)
    (data / "server/settings/task").mkdir(parents=True)
    (data / "client/maps").mkdir(parents=True)

    (data / "server/maps/WorldSet.ini").write_text(
        "[Init]\nCount=1\n[World]\nWorld00=53\n",
        encoding="utf-8",
    )

    ml_lines = ["[List]"]
    for mid in ttd.ISLAND_MAPS:
        ml_lines.append(f"{mid}=特殊用地\\梦境")
        ml_lines.append(f"{mid}_name=Tẩy Tủy đảo ({mid - 241})")
    for mid in ttd.CAVE_MAPS:
        ml_lines.append(f"{mid}=特殊用地\\梦境山洞")
        ml_lines.append(f"{mid}_name=Tẩy Tủy đảo sơn động ({(mid - 249) // 10 + 1})")
    (data / "server/settings/MapList.ini").write_text("\n".join(ml_lines) + "\n", encoding="utf-8")

    rv_lines = []
    for mid in ttd.ISLAND_MAPS:
        rv_lines.extend([f"[{mid}]", "region=1,1", "1=51680, 102400", ""])
    (data / "server/settings/RevivePos.ini").write_text("\n".join(rv_lines), encoding="utf-8")
    (data / "server/settings/task/missions.txt").write_text(
        "MissionID\tScriptFile\n10\t\\script\\missions\\clearskill\\mission.lua\n",
        encoding="utf-8",
    )
    (data / "server/settings/timertask.txt").write_text(
        "TimerID\tScriptFile\n20\t\\script\\missions\\clearskill\\timer.lua\n",
        encoding="utf-8",
    )

    # Tạo địa hình ở client SHXT 2006 và dữ liệu vùng + script ở server 6.0.
    for grp in ttd.MAP_GROUPS.values():
        cw = shxt / f"maps/{grp['orig_rel']}.wor"
        cw.parent.mkdir(parents=True, exist_ok=True)
        cw.write_text("[MAIN]\nrect=1,1,2,2\n", encoding="utf-8")
        cr = shxt / f"maps/{grp['orig_rel']}/v_001/001_Region_C.dat"
        cr.parent.mkdir(parents=True, exist_ok=True)
        cr.write_bytes(b"regc")

        sw = srv / f"maps/{grp['orig_rel']}.wor"
        sw.parent.mkdir(parents=True, exist_ok=True)
        sw.write_text("[MAIN]\nrect=1,1,2,2\n", encoding="utf-8")
        sr = srv / f"maps/{grp['orig_rel']}/v_001/001_Region_S.dat"
        sr.parent.mkdir(parents=True, exist_ok=True)
        sr.write_bytes(b"regs")

    for rel in ttd.CLEARSKILL_SCRIPTS:
        p = srv / rel
        p.parent.mkdir(parents=True, exist_ok=True)
        if rel.endswith("clearhole.lua"):
            p.write_bytes(SAMPLE_CLEARHOLE.encode("utf-8"))
        elif rel.endswith("head.lua"):
            p.write_bytes(SAMPLE_HEAD.encode("utf-8"))
        else:
            p.write_bytes(b"function main() end\n")

    for _, orig_rel in ttd.NPC_SCRIPTS:
        p = srv / orig_rel
        p.parent.mkdir(parents=True, exist_ok=True)
        if orig_rel.endswith("路人_叛僧.lua"):
            p.write_bytes(SAMPLE_LO_NHAN_BAN_TANG.encode("utf-8"))
        else:
            p.write_bytes(b"function main() end\n")

    for _, orig_rel in ttd.TRAP_SCRIPTS:
        p = srv / orig_rel
        p.parent.mkdir(parents=True, exist_ok=True)
        p.write_bytes(b"function main() end\n")

    return data, shxt, srv


class TayTuyDaoSyncTests(unittest.TestCase):
    def test_patch_lo_nhan_ban_tang_fixes_oncancel_idempotently(self) -> None:
        raw = ttd.BOM + SAMPLE_LO_NHAN_BAN_TANG.encode("utf-8")
        once = ttd.patch_lo_nhan_ban_tang_bytes(raw)
        self.assertNotIn(b"OnCanCel", once)
        self.assertEqual(once.count(b"/OnCancel"), 2)
        self.assertEqual(ttd.patch_lo_nhan_ban_tang_bytes(once), once)

    def test_patch_clearhole_removes_post_shxt_jade_functions_idempotently(self) -> None:
        raw = ttd.BOM + SAMPLE_CLEARHOLE.encode("utf-8")
        once = ttd.patch_clearhole_bytes(raw)
        text = once.decode("utf-8-sig")
        for tok in ttd.POST_SHXT_CLEARHOLE_TOKENS:
            self.assertNotIn(tok, text)
        self.assertIn("CSP_JEnterClearMap_Skill", text)
        self.assertIn("CSP_JEnterClearMap_Prop", text)
        self.assertIn("CSP_JEnterClearMap_All", text)
        self.assertIn("CSP_LeaveClearMap", text)
        self.assertEqual(ttd.patch_clearhole_bytes(once), once)

    def test_patch_head_removes_post_shxt_constants_idempotently(self) -> None:
        raw = ttd.BOM + SAMPLE_HEAD.encode("utf-8")
        once = ttd.patch_head_bytes(raw)
        text = once.decode("utf-8-sig")
        self.assertNotIn("CSP_NEEDJEWEL_SKILL2", text)
        self.assertNotIn("CSP_NEEDJEWEL_PROP2", text)
        self.assertIn("CSP_NEEDJEWEL_SKILL", text)
        self.assertIn("CSP_NEEDJEWEL_PROP", text)
        self.assertEqual(ttd.patch_head_bytes(once), once)

    def test_sync_registers_77_worlds_patches_scripts_and_is_idempotent(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            data, shxt, srv = make_fixture(Path(tmp))

            # Trước khi sync: --check phải báo lỗi.
            before = ttd.sync(data, check_only=True)
            self.assertTrue(before["errors"])

            # Chạy sync lần 1.
            first = ttd.sync(data, shxt_dir=shxt, server_dir=srv)
            self.assertEqual(first["errors"], [])
            self.assertEqual(len(first["registered"]), 77)
            self.assertEqual(first["copied_map_c"], 4)
            self.assertEqual(first["copied_map_s"], 4)
            self.assertEqual(first["copied_lua"], 21)
            self.assertEqual(
                set(first["patched_files"]),
                {"lo_nhan_ban_tang.lua", "clearhole.lua", "head.lua"},
            )

            # Chạy sync lần 2 phải không sửa gì thêm.
            second = ttd.sync(data, shxt_dir=shxt, server_dir=srv)
            self.assertEqual(second["errors"], [])
            self.assertEqual(second["registered"], [])
            self.assertEqual(second["copied_map_c"], 0)
            self.assertEqual(second["copied_map_s"], 0)
            self.assertEqual(second["copied_lua"], 0)
            self.assertEqual(second["patched_files"], [])

            # Chế độ --check sau sync phải xanh hoàn toàn.
            checked = ttd.sync(data, check_only=True)
            self.assertEqual(checked["errors"], [])
            self.assertEqual(checked["patched_files"], [])

            count, entries = ttd.parse_worldset((data / "server/maps/WorldSet.ini").read_bytes())
            self.assertEqual(count, 78)
            self.assertEqual(len(entries), 78)


if __name__ == "__main__":
    unittest.main()
