import unittest
import hashlib
import tempfile
import sys
from pathlib import Path
sys.path.insert(0, str(Path(__file__).resolve().parent))
import sync_wudu as w


class WuduTests(unittest.TestCase):
    def test_fallback_hash_and_client_precedence(self):
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            client, server, output = (root / name for name in ('client', 'server', 'output'))
            rel = 'script/test.lua'
            source = server / rel
            source.parent.mkdir(parents=True)
            source.write_bytes(b'original')
            manifest = {'scripts': [rel], 'server_script_inventory': [
                {'path': rel, 'sha256': hashlib.sha256(b'original').hexdigest()}
            ]}
            w.verify_fallbacks(client, server, output, manifest)
            source.write_bytes(b'changed')
            with self.assertRaises(w.sync.SyncError):
                w.verify_fallbacks(client, server, output, manifest)
            preferred = client / rel
            preferred.parent.mkdir(parents=True)
            preferred.write_bytes(b'client')
            w.verify_fallbacks(client, server, output, manifest)

    def test_invalid_patch_does_not_write(self):
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            recruiter = root / w.RECRUITER
            master = root / w.MASTER
            recruiter.parent.mkdir(parents=True)
            master.parent.mkdir(parents=True)
            recruiter.write_bytes(b'add_wu(GetLevel())')
            master.write_bytes(b'unknown')
            with self.assertRaises(w.sync.SyncError):
                w.patch(root)
            self.assertEqual(recruiter.read_bytes(), b'add_wu(GetLevel())')

    def test_recruiter(self):
        result = w.patch_recruiter(b'add_wu(GetLevel())')
        self.assertEqual(result, b'add_wu(10)')
        self.assertEqual(w.patch_recruiter(result), result)
        with self.assertRaises(w.sync.SyncError):
            w.patch_recruiter(b'add_wu(90)')

    def test_master_preserves_quest_tail(self):
        source = b'''function main()\nend\nfunction oldMain()\nend\nfunction oldentence()\n local tbDes = {"#daiyitoushi_main(3)", "common_talk"};\n Say("x", getn(tbDes), tbDes);\nend;\nfunction common_talk()\n SetTask(10,123)\nend\n'''
        result = w.patch_master(source)
        self.assertTrue(result.endswith(source[source.index(b'function common_talk'):]))
        self.assertEqual(w.patch_master(result), result)
        self.assertNotIn(b'daiyitoushi', result)

    def test_unknown_master_fails(self):
        with self.assertRaises(w.sync.SyncError):
            w.patch_master(b'function main() end')

    def test_commented_include_is_preserved(self):
        source = b'-- [stripped post-SHXT] Include("mastergift.lua")\nfunction main()\nend\nfunction oldMain()\nend\nfunction oldentence()\n common_talk()\nend;\nfunction common_talk()\nend\n'
        self.assertTrue(w.patch_master(source).startswith(source.splitlines(keepends=True)[0]))

    def test_include_with_statement_is_rejected(self):
        source = b'Include("daiyitoushi.lua"); SetTask(10,123)\nfunction main()\nend\nfunction oldMain()\nend\nfunction oldentence()\n common_talk()\nend;\nfunction common_talk()\nend\n'
        with self.assertRaises(w.sync.SyncError):
            w.patch_master(source)

    def test_unrecognized_legacy_suffix_is_rejected(self):
        source = b'function main()\nend\nfunction oldMain()\nend\nfunction oldentence()\n common_talk()\n SetTask(10,123)\nend;\nfunction common_talk()\nend\n'
        with self.assertRaises(w.sync.SyncError):
            w.patch_master(source)

    def test_master_strips_teachersday06_v_and_preserves_bom_crlf(self):
        source = (
            b'\xef\xbb\xbf-- header\r\n'
            b'Include("\\\\script\\\\global\\\\skills_table.lua")\r\n'
            b'Include([[\\script\\event\\teachersday06_v\\prize_qingyika.lua]]);\r\n'
            b'Include("\\\\script\\\\task\\\\lv120skill\\\\head.lua")\r\n'
            b'-- [stripped post-SHXT] Include("\\\\script\\\\vng_event\\\\LunarYear2011\\\\npc\\\\mastergift.lua")\r\n'
            b'function main()\r\n\toldMain()\r\nend\r\n'
            b'function oldMain()\r\n\toldentence()\r\nend\r\n'
            b'function oldentence()\r\n'
            b'\tlocal tbDes = {"#daiyitoushi_main(3)", "common_talk"};\r\n'
            b'\tSay("x", getn(tbDes), tbDes);\r\n'
            b'end;\r\n'
            b'function common_talk()\r\n\tSetTask(10, 1)\r\nend\r\n'
        )
        result = w.patch_master(source)
        self.assertTrue(result.startswith(b'\xef\xbb\xbf-- header\r\n'))
        self.assertIn(b'skills_table.lua', result)
        self.assertNotIn(b'teachersday06_v', result)
        self.assertNotIn(b'lv120skill', result)
        self.assertNotIn(b'daiyitoushi', result)
        self.assertEqual(w.patch_master(result), result)

    def test_patch_is_idempotent_and_missing_source_does_not_write(self):
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            recruiter = root / w.RECRUITER
            master = root / w.MASTER
            recruiter.parent.mkdir(parents=True)
            recruiter.write_bytes(b'add_wu(GetLevel())')
            # Thiếu file Giáo Chủ -> lỗi và không ghi dở file Tiếp Dẫn.
            with self.assertRaises(w.sync.SyncError):
                w.patch(root)
            self.assertEqual(recruiter.read_bytes(), b'add_wu(GetLevel())')

            master.parent.mkdir(parents=True)
            master.write_bytes(
                b'Include([[\\script\\event\\teachersday06_v\\prize_qingyika.lua]]);\n'
                b'function main()\nend\nfunction oldMain()\nend\n'
                b'function oldentence()\n local tbDes = {"#daiyitoushi_main(3)", "common_talk"};\n'
                b' Say("x", getn(tbDes), tbDes);\nend;\nfunction common_talk()\nend\n'
            )
            # --check trước khi vá báo 2 file cần vá và không sửa đĩa.
            self.assertEqual(len(w.patch(root, check=True)), 2)
            self.assertEqual(recruiter.read_bytes(), b'add_wu(GetLevel())')
            # Vá lần 1 ghi 2 file; vá lần 2 và --check đều báo 0 thay đổi.
            self.assertEqual(len(w.patch(root, check=False)), 2)
            self.assertEqual(w.patch(root, check=False), [])
            self.assertEqual(w.patch(root, check=True), [])
