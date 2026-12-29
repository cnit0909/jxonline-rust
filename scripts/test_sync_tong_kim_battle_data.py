import sys
import tempfile
import unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent))
import sync_tong_kim_battle_data as sync


class TestSyncTongKimBattleData(unittest.TestCase):
    def test_parse_mapinfo_refs_handles_single_and_double_backslashes(self):
        sample = (
            "[Area_1]\n"
            "homepos=\\\\settings\\\\battles\\\\maps\\\\woods\\\\后营2.txt\n"
            "symbolnpc=\\\\settings\\\\battles\\\\maps\\\\woods\\帅旗2.txt\n"
            "centertohomepos=\\\\settings\\\\battles\\\\maps\\\\woods\\\\后营2.txt\n"
        )
        self.assertEqual(
            sync.parse_mapinfo_refs(sample, "woods"),
            ["后营2.txt", "帅旗2.txt"],
        )

    def test_find_source_coord_file_matches_mangled_and_utf8(self):
        with tempfile.TemporaryDirectory() as tmp:
            d = Path(tmp)
            # Mangled server1 filename for 大营2.txt
            mangled = sync._mangled_bytes_for_ref("大营2.txt")
            assert mangled is not None
            with open(d.as_posix().encode("utf-8") + b"/" + mangled, "wb") as fp:
                fp.write(b"XPOS\tYPOS\n36736\t92960\n")
            data = sync.find_source_coord_file(d, "大营2.txt")
            self.assertEqual(data, b"XPOS\tYPOS\n36736\t92960\n")

    def test_script_cleaners_are_idempotent(self):
        head = (
            'Include("\\\\script\\\\battles\\\\doubleexp.lua")\n'
            'point = BigBoss:AddSongJinPoint(point);\n'
            'point = Songjin_checkdoubleexp(point)\n'
            "function bt_getgn_awardtimes()\n"
            "\tlocal nWeekDay = tonumber(GetLocalDate(\"%w\"))\n"
            "\treturn 4\n"
            "end\n"
        )
        once = sync.clean_battlehead(head)
        twice = sync.clean_battlehead(once)
        self.assertEqual(once, twice)
        self.assertIn("-- [stripped post-SHXT]", once)

        join = (
            'Include("\\\\script\\\\battles\\\\vngbattlesign.lua")\n'
            "\t\tlocal nRet = tbVNG2011_ChangeSign:CheckChangeSign();\n"
            "\t\tlocal nTimeNow = tbVNG2011_ChangeSign:GetTimeNow()\n"
            "\t\tif ( nRet ~= 1 ) then\n"
            '\t\t\tSay("blocked");\n'
            "\t\t\tSubWorld = nOldSubWorld\n"
            "\t\t\treturn\n"
            "\t\tend\n"
        )
        j_once = sync.clean_battlejoin(join)
        self.assertEqual(j_once, sync.clean_battlejoin(j_once))
        self.assertNotIn("CheckChangeSign", j_once)

        bhead = (
            "battle_rank_award0808(game_level)\n"
            "TB_QIANQIU_YINGLIE0904:sorter_award(game_level)\n"
            "tbLog:PlayerActionLog('x','y')\n"
        )
        b_once = sync.clean_butcher_head(bhead)
        self.assertEqual(b_once, sync.clean_butcher_head(b_once))
        self.assertIn("-- [stripped post-SHXT] battle_rank_award0808", b_once)

        stimer = "bt_announce(lsf_level, t);\r\nTB_QIANQIU_YINGLIE0904:announce(lsf_level, t);\r\n"
        s_once = sync.clean_butcher_smalltimer(stimer)
        self.assertEqual(s_once, sync.clean_butcher_smalltimer(s_once))
        self.assertIn("-- [stripped post-SHXT] bt_announce", s_once)
        self.assertIn("\r\n", s_once)

    def test_patch_scripts_preserves_crlf_and_bom(self):
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            target = root / "script/battles/butcher/smalltimer.lua"
            target.parent.mkdir(parents=True)
            target.write_bytes(b"\xef\xbb\xbflocal a = 1\r\nbt_announce(3, 30);\r\n")
            changed = sync.patch_scripts(root, check_only=False)
            self.assertEqual(changed, ["script/battles/butcher/smalltimer.lua"])
            out = target.read_bytes()
            self.assertTrue(out.startswith(b"\xef\xbb\xbf"))
            self.assertIn(b"\r\n", out)
            self.assertEqual(sync.patch_scripts(root, check_only=True), [])


if __name__ == "__main__":
    unittest.main()
