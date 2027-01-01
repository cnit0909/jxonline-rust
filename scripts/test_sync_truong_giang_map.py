"""Kiểm tra đồng bộ #112 bằng dữ liệu nhỏ, không cần data/."""
from pathlib import Path
import sys
import tempfile
import unittest

sys.path.insert(0, str(Path(__file__).resolve().parent))
import sync_truong_giang_map as maps


def put(root: Path, rel: str, content: bytes) -> None:
    path = root / rel
    path.parent.mkdir(parents=True, exist_ok=True)
    path.write_bytes(content)


class TruongGiangSyncTests(unittest.TestCase):
    def fixture(self, root: Path) -> tuple[Path, Path, Path]:
        data, client, server = (root / name for name in ("data", "client", "server"))
        put(data, "server/maps/worldset.ini", b"[Init]\r\nCount=1\r\n[World]\r\nWorld00=11\r\n")
        put(data, "server/settings/maplist.ini", (
            "[List]\n" + "".join(f"{mid}={rel.replace('/', chr(92))}\n" for mid, rel in maps.MAPS.items())
        ).encode())
        for mid, rel in maps.MAPS.items():
            for src, side in ((client, "c"), (server, "s")):
                put(src, f"maps/{rel}.wor", b"[MAIN]\nrect=1,1,2,2\n")
                put(src, f"maps/{rel}/v_001/001_region_{side}.dat", bytes([mid]))
        for rel in maps.TRAPS:
            put(server, f"script/{rel}", "-- trap\nfunction main() end".encode())
        return data, client, server

    def test_sync_is_idempotent_and_does_not_add_map10(self):
        with tempfile.TemporaryDirectory() as tmp:
            data, client, server = self.fixture(Path(tmp))
            first = maps.sync(data, client, server, extracted=True)
            self.assertEqual(first["registered"], [9, 12, 23])
            self.assertTrue(first["map10_closed"])
            self.assertFalse(first["missing_regions"] or first["missing_traps"])
            ws = (data / "server/maps/worldset.ini").read_bytes()
            self.assertIn(b"Count=4\r\n", ws)
            second = maps.sync(data, client, server, extracted=True)
            self.assertEqual(second["registered"], [])
            self.assertEqual(ws, (data / "server/maps/worldset.ini").read_bytes())
            self.assertEqual(maps.inspect(data)["missing_worlds"], [])

    def test_missing_regions_or_traps_never_register(self):
        with tempfile.TemporaryDirectory() as tmp:
            data, client, server = self.fixture(Path(tmp))
            ws = data / "server/maps/worldset.ini"
            original = ws.read_bytes()
            next((server / "maps" / maps.MAPS[12]).rglob("*_region_s.dat")).unlink()
            with self.assertRaises(maps.SyncError):
                maps.sync(data, client, server, extracted=True)
            self.assertEqual(ws.read_bytes(), original)
        with tempfile.TemporaryDirectory() as tmp:
            data, client, server = self.fixture(Path(tmp))
            (server / "script" / maps.TRAPS[0]).unlink()
            ws = data / "server/maps/worldset.ini"
            original = ws.read_bytes()
            with self.assertRaises(maps.SyncError):
                maps.sync(data, client, server, extracted=True)
            self.assertEqual(ws.read_bytes(), original)

    def test_uses_server_client_regions_only_when_shxt_missing(self):
        with tempfile.TemporaryDirectory() as tmp:
            data, client, server = self.fixture(Path(tmp))
            rel = maps.MAPS[9]
            region = client / f"maps/{rel}/v_001/001_region_c.dat"
            region.unlink()
            put(server, f"maps/{rel}/v_001/001_region_c.dat", b"fallback")
            maps.sync(data, client, server, extracted=True)
            self.assertEqual((data / f"client/maps/{rel}/v_001/001_region_c.dat").read_bytes(), b"fallback")
            rel = maps.MAPS[12]
            put(server, f"maps/{rel}/v_001/001_region_c.dat", b"fallback")
            maps.sync(data, client, server, extracted=True)
            self.assertEqual((data / f"client/maps/{rel}/v_001/001_region_c.dat").read_bytes(), bytes([12]))

    def test_preserves_existing_map10_and_never_adds_it(self):
        with tempfile.TemporaryDirectory() as tmp:
            data, client, server = self.fixture(Path(tmp))
            ws = data / "server/maps/worldset.ini"
            ws.write_bytes(ws.read_bytes().replace(b"World00=11", b"World00=10"))
            result = maps.sync(data, client, server, extracted=True)
            self.assertEqual(result["registered"], [9, 12, 23])
            self.assertFalse(result["map10_closed"])
            self.assertEqual(result["missing_worlds"], [])
            self.assertEqual(result["missing_regions"], [])
            self.assertEqual(result["missing_traps"], [])


if __name__ == "__main__":
    unittest.main()
