import contextlib
import io
import tempfile
import unittest
from pathlib import Path

import doi_ten_du_lieu as d


def cay(goc):
    return sorted(str(p.relative_to(goc)) for p in goc.rglob("*"))


def chay(*a):
    with contextlib.redirect_stdout(io.StringIO()), contextlib.redirect_stderr(io.StringIO()):
        return d.main([str(x) for x in a])


class DoiTen(unittest.TestCase):
    def setUp(self):
        tam = tempfile.TemporaryDirectory()
        self.addCleanup(tam.cleanup)
        self.goc = Path(tam.name)
        (self.goc / "maps/两湖区/巴陵县").mkdir(parents=True)
        (self.goc / "maps/两湖区/巴陵县/001_Region_C.dat").write_text("x")

    def test_kiem_tra_khong_ghi(self):
        truoc = cay(self.goc)
        self.assertEqual(chay(self.goc), 0)
        self.assertEqual(cay(self.goc), truoc)

    def test_ghi_chay_lai_va_hoan_tac(self):
        truoc = cay(self.goc)
        self.assertEqual(chay(self.goc, "--ghi"), 0)
        f = self.goc / "maps/luong_ho_khu/ba_lang_huyen/001_Region_C.dat"
        self.assertEqual(f.read_text(), "x")
        sau = cay(self.goc)
        self.assertEqual(chay(self.goc, "--ghi"), 0)
        self.assertEqual(cay(self.goc), sau)
        self.assertEqual(chay(self.goc, "--hoan-tac"), 0)
        self.assertEqual(cay(self.goc), truoc)

    def test_hoan_tac_khong_co_nhat_ky(self):
        truoc = cay(self.goc)
        self.assertEqual(chay(self.goc, "--ghi"), 0)
        (self.goc / d.NHAT_KY).unlink()
        self.assertEqual(chay(self.goc, "--hoan-tac"), 0)
        self.assertEqual(cay(self.goc), truoc)

    def test_trung_ten_hoac_thieu_ten_thi_khong_ghi(self):
        for them in ("maps/luong_ho_khu", "maps/两湖区/没有这个名字"):
            p = self.goc / them
            p.mkdir()
            truoc = cay(self.goc)
            self.assertEqual(chay(self.goc, "--ghi"), 1)
            self.assertEqual(cay(self.goc), truoc)
            p.rmdir()


if __name__ == "__main__":
    unittest.main()
