import unittest
from sync_emei_disciple import patched


class EmeiDiscipleSyncTest(unittest.TestCase):
    def test_patch_is_scoped_and_idempotent(self):
        source = b"if (Uworld36 == 40) then\r\nelseif (Uworld == 60) then -- note\r\n"
        expected = source.replace(b"Uworld ==", b"Uworld36 ==")
        self.assertEqual(patched(source), expected)
        self.assertEqual(patched(expected), expected)

    def test_unknown_or_ambiguous_source_is_rejected(self):
        for source in (b"", b"elseif (Uworld == 60) then " * 2):
            with self.subTest(source=source), self.assertRaises(ValueError):
                patched(source)


if __name__ == "__main__":
    unittest.main()
