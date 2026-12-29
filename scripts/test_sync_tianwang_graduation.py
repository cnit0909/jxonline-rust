"""#573: vá Lua SHXT cục bộ, lặp lại được và không ghi dở dữ liệu."""
from pathlib import Path
import re
import sys
import tempfile
import unittest

sys.path.insert(0, str(Path(__file__).resolve().parent))
import sync_tianwang as sync

NPC09 = '''function main()
    UTask_tw = GetTask(3)
    if UTask_tw >= 70*256 then
        Talk("Một ngày làm huynh đệ")
    end
end
function L50_prise()
    DelItem(95)
    SetTask(3,60*256)
end
'''
NPC10 = r'''Include("\\script\\global\\skills_table.lua")
Include([[\script\event\teachersday06_v\prize_qingyika.lua]]);
Include("\\script\\task\\lv120skill\\head.lua")
Include("\\script\\misc\\daiyitoushi\\toushi_function.lua")
-- [stripped post-SHXT] Include("\\script\\task\\150skilltask\\g_task.lua")
Include("\\script\\dailogsys\\g_dialog.lua")
function main()
    if vt06_isactive() ~= 0 then return end
    G_TASK:OnMessage("Thiên Vương")
    lvl120skill_learn()
end
function oldentence()
    UTask_tw = GetTask(3)
    if UTask_tw == 80*256 and GetCamp() == 4 then
        SetTask(3,70*256)
        return
    end
    local tbDes = {"Đái nghệ/#daiyitoushi_main(1)", "Khác/common_talk"};

    Say("Có việc gì?", getn(tbDes), tbDes);
end
function common_talk()
    Talk(1,"","SHXT")
end
function L60_prise()
    AddRepute(120)
    SetTask(3,70*256)
end
function return_complete()
    Msg2Faction(GetName().." đã trở lại")
end
'''


class TianwangGraduationPatchTests(unittest.TestCase):
    def test_preserves_bom_line_endings_quest_logic_and_second_run(self):
        for eol in ('\n', '\r\n'):
            for bom in ('', '\ufeff'):
                with self.subTest(eol=eol, bom=bool(bom)):
                    old9 = (bom + NPC09.replace('\n', eol)).encode()
                    old10 = (bom + NPC10.replace('\n', eol)).encode()
                    new9 = sync.patch_twnpc09_bytes(old9)
                    new10 = sync.patch_twnpc10_bytes(old10)
                    self.assertEqual(sync.patch_twnpc09_bytes(new9), new9)
                    self.assertEqual(sync.patch_twnpc10_bytes(new10), new10)
                    self.assertEqual(new9.startswith(sync.BOM), bool(bom))
                    self.assertEqual(new10.startswith(sync.BOM), bool(bom))
                    self.assertIn(b'Talk(1,"",', new9)
                    for token in (b'vt06_', b'G_TASK', b'lvl120skill', b'daiyitoushi', b'DailogClass'):
                        self.assertNotIn(token, new10)
                    marker = b'function common_talk()'
                    self.assertEqual(old10[old10.index(marker):], new10[new10.index(marker):])
                    self.assertIn(b'SetTask(3,70*256)', new10)  # Giữ sửa dữ liệu cũ.
                    self.assertIn(b'oldentence()', new10)
                    if eol == '\r\n':
                        self.assertNotIn(b'\n', new9.replace(b'\r\n', b''))
                        self.assertNotIn(b'\n', new10.replace(b'\r\n', b''))

    def test_unknown_source_layout_fails_closed(self):
        for source in (b'function main() end\n', NPC10.replace('common_talk', 'unknown').encode()):
            with self.assertRaises(sync.SyncError):
                sync.patch_twnpc10_bytes(source)
        with self.assertRaises(sync.SyncError):
            sync.patch_twnpc09_bytes(b'function main() Talk("x") end')

    def test_duplicate_quest_functions_fail_closed(self):
        for name in ('main', 'oldentence', 'common_talk', 'L60_prise', 'return_complete'):
            with self.subTest(name=name), self.assertRaises(sync.SyncError):
                sync.patch_twnpc10_bytes((NPC10 + f'function {name}()\nend\n').encode())
        for name in ('main', 'L50_prise'):
            with self.subTest(npc='09', name=name), self.assertRaises(sync.SyncError):
                sync.patch_twnpc09_bytes((NPC09 + f'function {name}()\nend\n').encode())

    def test_menu_in_quest_tail_must_not_be_rewritten(self):
        patched = sync.patch_twnpc10_bytes(NPC10.encode())
        extra_menu = b'''function other_menu()
    local tbDes = {"Other/#daiyitoushi_main(1)", "Quest/common_talk"};
    Say("Other", getn(tbDes), tbDes);
end
'''
        with self.assertRaises(sync.SyncError):
            sync.patch_twnpc10_bytes(patched + extra_menu)

    def test_include_with_extra_statement_is_not_silently_deleted(self):
        source = NPC10.replace(
            'Include("\\\\script\\\\task\\\\lv120skill\\\\head.lua")',
            'Include("\\\\script\\\\task\\\\lv120skill\\\\head.lua"); SetTask(3,123)',
        )
        self.assertIn('SetTask(3,123)', source)
        with self.assertRaises(sync.SyncError):
            sync.patch_twnpc10_bytes(source.encode())

    def test_bad_last_target_does_not_write_any_file(self):
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            files = {
                sync.RECRUITER: b'add_tw(10)',
                sync.SKILLS_TABLE: b'function add_tw(lvl)\nAddMagic(322)\nAddMagic(323)\nAddMagic(325)\nend\n',
                sync.TWENEMY01: b'GetItemCount(91)',
                sync.TWNPC03: b'function main()\nold_main()\nend\nfunction old_main() end\n',
                sync.TWNPC06: b'function main() end\n',
                sync.TWNPC09: NPC09.encode(),
                sync.TWNPC10: b'unknown',
                sync.HE_MUXUE: b'function main() end\n',
                sync.QIU_YING: b'function main() end\n',
            }
            for rel, source in files.items():
                path = root / rel
                path.parent.mkdir(parents=True, exist_ok=True)
                path.write_bytes(source)
            with self.assertRaisesRegex(sync.SyncError, re.escape(sync.TWNPC10)):
                sync.apply_local_patches(root)
            self.assertEqual(files, {p.relative_to(root).as_posix(): p.read_bytes() for p in root.rglob('*') if p.is_file()})


if __name__ == '__main__':
    unittest.main()
