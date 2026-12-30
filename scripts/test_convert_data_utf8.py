#!/usr/bin/env python3
"""Tests for scripts/convert_data_utf8.py CP1252/TCVN3 punctuation handling."""

from __future__ import annotations

import sys
import tempfile
import unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent))
import convert_data_utf8 as conv  # noqa: E402


class ConvertDataUtf8Tests(unittest.TestCase):
    def test_tcvn3_decodes_cp1252_punctuation_without_c1_controls(self) -> None:
        raw = b"th\xd7\x85\x85heyhey \x91Long Tuy\xd2n\x92 \x93A\x94 1\x962 \x97\x97 ok\r\n"
        converted, _ = conv.convert_bytes(raw)
        text = converted.decode("utf-8-sig")
        self.assertEqual(text, "thì……heyhey ‘Long Tuyền’ “A” 1–2 —— ok\r\n")
        self.assertFalse(any(0x80 <= ord(ch) <= 0x9F for ch in text))

    def test_gbk_chinese_stays_gbk(self) -> None:
        raw = "-- 少林寺\r\n".encode("gbk")
        converted, _ = conv.convert_bytes(raw)
        self.assertEqual(converted.decode("utf-8-sig"), "-- 少林寺\r\n")

    def test_repair_c1_punct_text_fixes_nel_and_dashes_and_preserves_newlines(self) -> None:
        text = 'Say("thì\u0085\u0085heyhey", 0)\r\nSay("Thật là\u0085.", 0)\r\n-- \u0091A\u0092 \u0096 \u0097\r\n'
        repaired, counts = conv.repair_c1_punct_text(text)
        self.assertEqual(
            repaired,
            'Say("thì……heyhey", 0)\r\nSay("Thật là….", 0)\r\n-- ‘A’ – —\r\n',
        )
        self.assertEqual(counts["U+0085"], 3)
        self.assertEqual(counts["U+0091"], 1)
        self.assertEqual(counts["U+0092"], 1)
        self.assertEqual(counts["U+0096"], 1)
        self.assertEqual(counts["U+0097"], 1)

    def test_repair_c1_punct_skips_garbled_files_and_unmapped_lines(self) -> None:
        garbled = "a\u009d\u0085b\nc\u009db\n"
        repaired, counts = conv.repair_c1_punct_text(garbled)
        self.assertEqual(repaired, garbled)
        self.assertEqual(sum(counts.values()), 0)

        single_stray = "clean\u0097dash\nstray\u0090byte\n"
        repaired2, counts2 = conv.repair_c1_punct_text(single_stray)
        self.assertEqual(repaired2, "clean—dash\nstray\u0090byte\n")
        self.assertEqual(counts2["U+0097"], 1)

    def test_repair_c1_punct_tree_preserves_bom_flag(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            p_bom = root / "bom.lua"
            p_plain = root / "plain.lua"
            p_bom.write_bytes(b"\xef\xbb\xbf" + "Thật là\u0085.\r\n".encode("utf-8"))
            p_plain.write_bytes("Tín sứ lệnh \u0096 mộc\n".encode("utf-8"))

            stats = conv.repair_c1_punct_tree(root, dry_run=False)
            self.assertEqual(stats["files"], 2)
            self.assertEqual(p_bom.read_bytes(), b"\xef\xbb\xbf" + "Thật là….\r\n".encode("utf-8"))
            self.assertEqual(p_plain.read_bytes(), "Tín sứ lệnh – mộc\n".encode("utf-8"))


if __name__ == "__main__":
    unittest.main()
