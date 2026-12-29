#!/usr/bin/env python3
"""Đồng bộ file tọa độ/trap chiến trường Tống Kim SHXT và lọc hook hậu-SHXT (#529).

1. Sao chép các file tọa độ & trap `.txt` còn thiếu cho 10 chiến trường SHXT
   (`plain`, `river`, `town`, `valley`, `forest`, `barrack`, `olden`, `narrow`,
   `woods`, `bridge`) từ `server1/settings/maps/<folder>/` sang
   `data/server/settings/battles/maps/<folder>/` với đúng tên UTF-8 trong `mapinfo.txt`.
   (Client SHXT 2006 không chứa bảng tọa độ/trap phía server của chiến trường.)
2. Comment các hook hậu-SHXT / PGaming trong `data/server/script/battles/`
   (`vngbattlesign` trùng sinh 2011, `doubleexp` 2012, `BigBoss`, `qianqiu_yinglie` 2009,
   `change_destiny`, `battle_rank_award0808` / `battle_finish_activity` PGaming 21h,
   `talkdailytask` 2011) theo quy ước `-- [stripped post-SHXT] `.

Cách dùng:
    python3 scripts/sync_tong_kim_battle_data.py --check
    python3 scripts/sync_tong_kim_battle_data.py --patch-only
    python3 scripts/sync_tong_kim_battle_data.py --server-dir ~/jxser_6_bachkim/server1
"""

from __future__ import annotations

import argparse
import os
import re
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
STRIP_TAG = "-- [stripped post-SHXT] "

SHXT_BATTLE_FOLDERS: tuple[str, ...] = (
    "plain",
    "river",
    "town",
    "valley",
    "forest",
    "barrack",
    "olden",
    "narrow",
    "woods",
    "bridge",
)


def _mangled_bytes_for_ref(ref_name: str) -> bytes | None:
    """Ánh xạ tên UTF-8 trong `mapinfo.txt` sang tên byte bị lỗi mã hóa trong `server1/settings/maps/`."""
    m = re.fullmatch(r"帅旗(\d+)\.txt", ref_name)
    if m:
        return b"+)\xef\xbf\xbd\xef\xbf\xbd" + m.group(1).encode("ascii") + b".txt"
    m = re.fullmatch(r"大营(\d+)\.txt", ref_name)
    if m:
        return b"n\xef\xbf\xbda\xef\xbf\xbd" + m.group(1).encode("ascii") + b".txt"
    m = re.fullmatch(r"大营(\d+)野外\.txt", ref_name)
    if m:
        return b"n\xef\xbf\xbda\xef\xbf\xbd" + m.group(1).encode("ascii") + b"p\xef\xbf\xbd+\xef\xbf\xbd.txt"
    m = re.fullmatch(r"大营(\d+)to野外trap\.txt", ref_name)
    if m:
        return b"n\xef\xbf\xbda\xef\xbf\xbd" + m.group(1).encode("ascii") + b"top\xef\xbf\xbd+\xef\xbf\xbdtrap.txt"
    m = re.fullmatch(r"大营(\d+)to后营(\d+)trap\.txt", ref_name)
    if m:
        return (
            b"n\xef\xbf\xbda\xef\xbf\xbd"
            + m.group(1).encode("ascii")
            + b"to\xef\xbf\xbd\xef\xbf\xbda\xef\xbf\xbd"
            + m.group(2).encode("ascii")
            + b"trap.txt"
        )
    m = re.fullmatch(r"后营(\d+)\.txt", ref_name)
    if m:
        return b"\xef\xbf\xbd\xef\xbf\xbda\xef\xbf\xbd" + m.group(1).encode("ascii") + b".txt"
    m = re.fullmatch(r"后营(\d+)trap\.txt", ref_name)
    if m:
        return b"\xef\xbf\xbd\xef\xbf\xbda\xef\xbf\xbd" + m.group(1).encode("ascii") + b"trap.txt"
    return None


def parse_mapinfo_refs(mapinfo_text: str, folder: str) -> list[str]:
    """Trả về danh sách tên file tọa độ/trap được tham chiếu trong `mapinfo.txt`."""
    pat = re.compile(
        r"=\\+settings\\+battles\\+maps\\+" + re.escape(folder) + r"\\+([^\r\n]+)",
        re.IGNORECASE,
    )
    refs: list[str] = []
    seen: set[str] = set()
    for match in pat.finditer(mapinfo_text):
        name = match.group(1).strip()
        if name and name not in seen:
            seen.add(name)
            refs.append(name)
    return refs


def find_source_coord_file(src_dir: Path, ref_name: str) -> bytes | None:
    """Tìm file nguồn (UTF-8, GBK, hoặc tên byte mangled) trong `src_dir` và đọc nội dung."""
    if not src_dir.is_dir():
        return None
    dir_bytes = os.fsencode(src_dir)
    entries = set(os.listdir(dir_bytes))
    candidates: list[bytes] = [ref_name.encode("utf-8")]
    try:
        candidates.append(ref_name.encode("gbk"))
    except UnicodeEncodeError:
        pass
    mangled = _mangled_bytes_for_ref(ref_name)
    if mangled is not None:
        candidates.append(mangled)
    for cand in candidates:
        if cand in entries:
            with open(os.path.join(dir_bytes, cand), "rb") as fp:
                return fp.read()
    return None


def _comment_line(line: str) -> str:
    stripped = line.lstrip("\ufeff")
    if stripped.lstrip().startswith(STRIP_TAG):
        return stripped
    indent_len = len(stripped) - len(stripped.lstrip(" \t"))
    return f"{stripped[:indent_len]}{STRIP_TAG}{stripped[indent_len:]}"


def _comment_matching_lines(text: str, patterns: tuple[str, ...]) -> str:
    compiled = tuple(re.compile(p) for p in patterns)
    out: list[str] = []
    for line in text.split("\n"):
        bare = line.lstrip("\ufeff")
        if not bare.lstrip().startswith("--") and any(rx.search(bare) for rx in compiled):
            out.append(_comment_line(bare))
        else:
            out.append(bare)
    return "\n".join(out)


def _with_lf(text: str, fn) -> str:
    crlf = "\r\n" in text
    norm = text.replace("\r\n", "\n")
    res = fn(norm)
    return res.replace("\n", "\r\n") if crlf else res


def clean_battlehead(text: str) -> str:
    def _apply(s: str) -> str:
        s = _comment_matching_lines(
            s,
            (
                r'Include\("\\\\script\\\\missions\\\\boss\\\\bigboss\.lua"\)',
                r'Include\("\\\\script\\\\battles\\\\battle_rank_award\.lua"\)',
                r'Include\("\\\\script\\\\global\\\\pgaming\\\\configserver\\\\configall\.lua"\)',
                r'Include\("\\\\script\\\\misc\\\\vngpromotion\\\\ipbonus\\\\ipbonus_2_head\.lua"\)',
                r'Include\("\\\\script\\\\event\\\\jiefang_jieri\\\\200904\\\\qianqiu_yinglie\\\\head\.lua"\)',
                r'Include\("\\\\script\\\\battles\\\\doubleexp\.lua"\)',
                r"BigBoss:AddSongJinPoint\(",
                r"TB_QIANQIU_YINGLIE0904:add_sj_point",
                r"Songjin_checkdoubleexp\(",
            ),
        )
        # Bỏ các khối nhân điểm VLMC (2010) & IPBonus (2010) mà vẫn giữ cú pháp Lua hợp lệ.
        s = re.sub(
            r"\tif \(GetTask\(TSK_Get2ExpTK\) == nDate\) then\n"
            r"(?:[^\n]*\n){1,6}\tend\n",
            "\t-- [stripped post-SHXT] VLMC 2010 x2 block\n",
            s,
        )
        s = re.sub(
            r"\tif nDay == 0 or nDay == 5 or nDay == 6  then\n"
            r"\t\tif \(GetTask\(TASKID_RECIEVE_BONUS_TK\) == 1\) then\n"
            r"[^\n]*\n"
            r"\t\tend\n"
            r"\tend\n",
            "\t-- [stripped post-SHXT] IPBonus 2010 x1.5 block\n",
            s,
        )
        # Bỏ đoạn nhân x2/x4 theo khung giờ DinhHQ 2011 trong `bt_getgn_awardtimes`.
        s = re.sub(
            r"function bt_getgn_awardtimes\(\)\n"
            r"\tlocal nWeekDay = tonumber\(GetLocalDate\(\"%w\"\)\)\n"
            r"(?:[^\n]*\n){1,14}\tend\n",
            "function bt_getgn_awardtimes()\n\t-- [stripped post-SHXT] DinhHQ 2011 x2/x4 window\n",
            s,
        )
        return s

    return _with_lf(text, _apply)


def clean_battlejoin(text: str) -> str:
    def _apply(s: str) -> str:
        s = _comment_matching_lines(
            s,
            (
                r'Include\("\\\\script\\\\battles\\\\vngbattlesign\.lua"\)',
                r'Include\("\\\\script\\\\battles\\\\check_ip_songjin\.lua"\)',
                r'Include\("\\\\script\\\\global\\\\pgaming\\\\configserver\\\\configall\.lua"\)',
                r"battlesSongJinCheck:FuncCheckIP\(",
            ),
        )
        s = re.sub(
            r"\tif ThamGiaTongKim ~= 1 then\n\t\treturn Talk\([^\n]+\n\tend\n",
            "\t-- [stripped post-SHXT] PGaming ThamGiaTongKim gate\n",
            s,
        )
        s = re.sub(
            r"\t\tif \(GetTask\(TASKID_COUNT_X2TONGKIM\) == 1\) then\n"
            r"\t\t\tSetTask\(TASKID_COUNT_X2TONGKIM, 0\)\n"
            r"\t\t\tSetTask\(TASKID_RECIEVE_BONUS_TK, 1\)\n"
            r"\t\telse\n"
            r"\t\t\tSetTask\(TASKID_RECIEVE_BONUS_TK, 0\)\n"
            r"\t\tend\n",
            "\t\t-- [stripped post-SHXT] IPBonus TASKID_COUNT_X2TONGKIM\n",
            s,
        )
        s = re.sub(
            r"\t\tlocal nRet = tbVNG2011_ChangeSign:CheckChangeSign\(\);\n"
            r"\t\tlocal nTimeNow = tbVNG2011_ChangeSign:GetTimeNow\(\)\n"
            r"\t\tif \( nRet ~= 1 \) then\n"
            r"\t\t\tSay\([^\n]+\n"
            r"\t\t\tSubWorld = nOldSubWorld\n"
            r"\t\t\treturn\n"
            r"\t\tend\n",
            "\t\t-- [stripped post-SHXT] tbVNG2011_ChangeSign (trùng sinh 2011)\n",
            s,
        )
        return s

    return _with_lf(text, _apply)


def clean_butcher_head(text: str) -> str:
    def _apply(s: str) -> str:
        return _comment_matching_lines(
            s,
            (
                r'Include\("\\\\script\\\\event\\\\change_destiny\\\\mission\.lua"\)',
                r'Include\("\\\\script\\\\lib\\\\log\.lua"\)',
                r'Include\("\\\\script\\\\activitysys\\\\g_activity\.lua"\)',
                r'Include\("\\\\script\\\\activitysys\\\\playerfunlib\.lua"\)',
                r"battle_finish_activity\(",
                r"tbChangeDestiny:completeMission_Battle\(",
                r"TB_QIANQIU_YINGLIE0904:",
                r"battle_rank_award0808\(",
                r"battle_rank_activity\(",
                r"BigBoss:RemoveSongJinBonus\(",
                r"tbLog:PlayerActionLog\(",
                r"G_ACTIVITY:OnMessage\(",
            ),
        )

    return _with_lf(text, _apply)


def clean_butcher_smalltimer(text: str) -> str:
    def _apply(s: str) -> str:
        return _comment_matching_lines(
            s,
            (
                r'Include\("\\\\script\\\\event\\\\jiefang_jieri\\\\200904\\\\qianqiu_yinglie\\\\sj_announce\.lua"\)',
                r'Include\("\\\\script\\\\activitysys\\\\config\\\\32\\\\talkdailytask\.lua"\)',
                r"tbTalkDailyTask:AddTalkNpc\(",
                r"bt_announce\(",
                r"TB_QIANQIU_YINGLIE0904:announce\(",
            ),
        )

    return _with_lf(text, _apply)


SCRIPT_CLEANERS: tuple[tuple[str, object], ...] = (
    ("script/battles/battlehead.lua", clean_battlehead),
    ("script/battles/battlejoin.lua", clean_battlejoin),
    ("script/battles/butcher/head.lua", clean_butcher_head),
    ("script/battles/butcher/smalltimer.lua", clean_butcher_smalltimer),
)


def sync_coords(
    data_server: Path,
    server_dir: Path | None,
    check_only: bool,
) -> tuple[list[str], list[str]]:
    """Trả về `(copied_or_missing, unresolved)`."""
    changed: list[str] = []
    unresolved: list[str] = []
    for folder in SHXT_BATTLE_FOLDERS:
        dst_dir = data_server / "settings/battles/maps" / folder
        mapinfo = dst_dir / "mapinfo.txt"
        if not mapinfo.is_file():
            unresolved.append(f"missing {mapinfo}")
            continue
        refs = parse_mapinfo_refs(mapinfo.read_text(encoding="utf-8-sig", errors="replace"), folder)
        src_dir = (server_dir / "settings/maps" / folder) if server_dir else None
        for ref in refs:
            dst_file = dst_dir / ref
            if dst_file.is_file():
                continue
            rel = f"settings/battles/maps/{folder}/{ref}"
            if check_only or src_dir is None:
                changed.append(rel)
                continue
            raw = find_source_coord_file(src_dir, ref)
            if raw is None:
                unresolved.append(rel)
                continue
            dst_file.write_bytes(raw)
            changed.append(rel)
    return changed, unresolved


def patch_scripts(data_server: Path, check_only: bool) -> list[str]:
    changed: list[str] = []
    for rel, cleaner in SCRIPT_CLEANERS:
        p = data_server / rel
        if not p.is_file():
            continue
        raw = p.read_bytes()
        has_bom = raw.startswith(b"\xef\xbb\xbf")
        old = (raw[3:] if has_bom else raw).decode("utf-8")
        new = cleaner(old)
        if new != old:
            changed.append(rel)
            if not check_only:
                out_bytes = (b"\xef\xbb\xbf" if has_bom else b"") + new.encode("utf-8")
                p.write_bytes(out_bytes)
    return changed


def main() -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--repo-root", type=Path, default=ROOT)
    parser.add_argument("--server-dir", type=Path, default=None, help="Thư mục server1 gốc chứa settings/maps/")
    parser.add_argument("--patch-only", action="store_true", help="Chỉ lọc hook hậu-SHXT trong script/battles/")
    parser.add_argument("--check", action="store_true", help="Kiểm tra không ghi file")
    args = parser.parse_args()

    data_server = args.repo_root / "data/server"
    if not data_server.is_dir():
        print(f"error: missing {data_server}", file=sys.stderr)
        return 2

    script_changes = patch_scripts(data_server, check_only=args.check)
    coord_changes: list[str] = []
    unresolved: list[str] = []
    if not args.patch_only:
        coord_changes, unresolved = sync_coords(data_server, args.server_dir, check_only=args.check)

    if args.check:
        if script_changes or coord_changes or unresolved:
            if script_changes:
                print(f"scripts need SHXT patch ({len(script_changes)}): {script_changes}")
            if coord_changes:
                print(f"missing battle coord files ({len(coord_changes)}): {coord_changes[:10]}")
            if unresolved:
                print(f"unresolved ({len(unresolved)}): {unresolved[:10]}")
            return 1
        print("OK: Tong Kim SHXT battle coord files and scripts are up to date")
        return 0

    if unresolved:
        print(f"error: could not resolve {len(unresolved)} files: {unresolved[:10]}", file=sys.stderr)
        return 1
    print(f"synced {len(coord_changes)} battle coord files, patched {len(script_changes)} scripts")
    return 0


if __name__ == "__main__":
    sys.exit(main())
