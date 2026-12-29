import unittest
from sync_emei_join import patched


class EmeiJoinSyncTest(unittest.TestCase):
    def test_preserves_other_content_and_is_idempotent(self):
        source = b"\xef\xbb\xbffunction go()\r\n add_em(GetLevel()) -- comment\r\nend\r\n"
        expected = source.replace(b"add_em(GetLevel())", b"add_em(10)")
        self.assertEqual(patched(source), expected)
        self.assertEqual(patched(expected), expected)

    def test_ambiguous_source_is_rejected(self):
        for source in (b"", b"add_em(GetLevel()) add_em(GetLevel())",
                       b"add_em(10) add_em(GetLevel())"):
            with self.subTest(source=source), self.assertRaises(ValueError):
                patched(source)


if __name__ == "__main__":
    unittest.main()
