"""Kiểm tra đồng bộ bằng dữ liệu tạm, không cần client hoặc server thật."""
import tempfile
import unittest
from pathlib import Path

import sync_kiem_cac_maps as sync


class SyncTests(unittest.TestCase):
    def test_repeat_preserves_existing_files(self):
        with tempfile.TemporaryDirectory() as tmp:
            base = Path(tmp)
            data, client_src, server_src = (base / n for n in ("data", "client", "server"))
            server = data / "server"
            (server / "maps").mkdir(parents=True)
            (server / "settings").mkdir()
            (server / "maps/worldset.ini").write_bytes(b"[Init]\nCount=1\n[World]\nWorld00=1\n")
            (server / "settings/maplist.ini").write_text("\n".join(
                f"{mid}_NpcAutoLevel{key}={val}"
                for mid, lvl in [(5, 45), (6, 45), (19, 25), (43, 25)]
                for key, val in [("Flag", 1), ("Min", lvl), ("Max", lvl)]))
            for src, suffix in [(client_src, "_region_c.dat"), (server_src, "_region_s.dat")]:
                for rel in sync.MAP_PATHS.values():
                    wor = src / f"maps/{rel}.wor"
                    wor.parent.mkdir(parents=True, exist_ok=True)
                    wor.write_bytes(b"client world" if src == client_src else b"server world")
                    region = src / f"maps/{rel}/v_001/001{suffix}"
                    region.parent.mkdir(parents=True)
                    region.write_bytes(b"region")
            for rel in sync.REQUIRED:
                p = server_src / rel
                p.parent.mkdir(parents=True, exist_ok=True)
                p.write_bytes("--测试\n".encode("gbk"))
            first = sync.sync(data, client_src, server_src)
            self.assertTrue(all(n > 0 for n in first))
            for rel in sync.MAP_PATHS.values():
                self.assertEqual(sync.find_ci(server, f"maps/{rel}.wor").read_bytes(), b"client world")
            dest = sync.find_ci(server, sync.INCOMING[0])
            self.assertTrue(dest.read_bytes().startswith(sync.BOM))
            dest.write_bytes(b"local")
            self.assertEqual(sync.sync(data, client_src, server_src), (0, 0, 0))
            self.assertEqual(dest.read_bytes(), b"local")
            sync.verify(data)

    def test_missing_source_script_does_not_change_worldset(self):
        with tempfile.TemporaryDirectory() as tmp:
            base = Path(tmp)
            server = base / "data/server"
            (server / "maps").mkdir(parents=True)
            (server / "settings").mkdir()
            worldset = server / "maps/worldset.ini"
            original = b"[Init]\nCount=1\n[World]\nWorld00=1\n"
            worldset.write_bytes(original)
            (server / "settings/maplist.ini").write_text("\n".join(
                f"{mid}_NpcAutoLevel{key}={val}"
                for mid, lvl in [(5, 45), (6, 45), (19, 25), (43, 25)]
                for key, val in [("Flag", 1), ("Min", lvl), ("Max", lvl)]))
            with self.assertRaises(sync.SyncError):
                sync.sync(base / "data", base / "client", base / "source")
            self.assertEqual(worldset.read_bytes(), original)

    def test_reject_incorrect_level(self):
        with tempfile.TemporaryDirectory() as tmp:
            path = Path(tmp) / "maplist.ini"
            path.write_text("5_NpcAutoLevelFlag=1")
            with self.assertRaises(sync.SyncError):
                sync.check_levels(path)


if __name__ == "__main__":
    unittest.main()
