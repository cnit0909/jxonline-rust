#!/usr/bin/env python3
"""Đồng bộ nền Thiên Vương theo manifest và vá cục bộ SHXT (#561, #565, #570, #573).

Không ghi đè trọn script/global/skills_table.lua hay dữ liệu phái khác.
"""
from __future__ import annotations

import argparse
from pathlib import Path
import re
import sys

sys.path.insert(0, str(Path(__file__).resolve().parent))
import sync_quest_data
from sync_quest_data import SyncError, commit_files
import sync_six_sects_shxt

MANIFEST = Path(__file__).with_name("tianwang_data_manifest.json")
RECRUITER = "script/global/各派接引弟子/天王接引弟子.lua"
SKILLS_TABLE = "script/global/skills_table.lua"
TWENEMY01 = "script/两湖区/天王帮/天王岛山洞/npc/twenemy01/twenemy01.lua"
TWNPC03 = "script/两湖区/天王帮/天王帮/npc/twnpc03/twnpc03.lua"
TWNPC06 = "script/两湖区/天王帮/天王帮/npc/twnpc06/twnpc06.lua"
TWNPC09 = "script/两湖区/天王帮/天王帮/npc/twnpc09/twnpc09.lua"
TWNPC10 = "script/两湖区/天王帮/寝宫/npc/twnpc10/twnpc10.lua"
HE_MUXUE = "script/西南南区/翠烟门/百花厅/npc/路人_何暮雪.lua"
QIU_YING = "script/西北北区/昆仑派/昆仑派/npc/路人_丘英.lua"
BOM = b"\xef\xbb\xbf"

ALLBROTHER_INC_RE = re.compile(
    rb'(?mi)^[ \t]*Include[ \t]*\("\\\\script\\\\event\\\\springfestival08\\\\allbrother\\\\findnpctask\.lua"\)[ \t]*\r?\n'
)
ALLBROTHER_BLOCK_RE = re.compile(
    rb"(?ms)^[ \t]*if[ \t]+allbrother_0801_CheckIsDialog\((?:5|6|205)\)[ \t]*==[ \t]*1[ \t]+then[ \t]*\r?\n"
    rb"[ \t]*allbrother_0801_FindNpcTaskDialog\((?:5|6|205)\)[ \t]*\r?\n"
    rb"[ \t]*return[ \t]+0;?[ \t]*\r?\n"
    rb"[ \t]*end[ \t]*\r?\n"
)

EVENTSYS_MAIN_RE = re.compile(
    rb"(?ms)^function main\(\)[ \t]*\r?\n.*?^end[ \t]*(?:\r?\n|$)"
)
EVENTSYS_INC_RE = re.compile(
    rb'(?mi)^[ \t]*Include\("\\\\script\\\\(?:misc\\\\eventsys\\\\eventsys|dailogsys\\\\dailog)\.lua"\)[ \t]*\r?\n'
)


def patch_recruiter_bytes(content: bytes) -> bytes:
    """Sửa add_tw(GetLevel()) -> add_tw(10) để nhập môn cấp cao không cấp vượt bậc."""
    bom = BOM if content.startswith(BOM) else b""
    body = content.removeprefix(bom)
    if b"add_tw(GetLevel())" in body:
        body, count = re.subn(rb"add_tw\(GetLevel\(\)\)", b"add_tw(10)", body)
        if count != 1:
            raise SyncError(f"{RECRUITER}: tìm thấy {count} chỗ add_tw(GetLevel()); không ghi")
    elif b"add_tw(10)" not in body:
        raise SyncError(f"{RECRUITER}: không tìm thấy add_tw(GetLevel()) hay add_tw(10); không ghi")
    return bom + body


def patch_skills_table_tw(content: bytes) -> bytes:
    """Chỉ vá add_tw (bỏ 708/1058/1059/1060) và tbAllSkill.tianwang[9]; không chạm phái khác."""
    bom = BOM if content.startswith(BOM) else b""
    body = content.removeprefix(bom)
    body = sync_six_sects_shxt.patch_function(body, "tw", (322, 323, 325), (708, 1058, 1059, 1060))

    block_re = re.compile(
        rb"(?ms)^(?P<indent>[ \t]+)tianwang[ \t]*=[ \t]*\{.*?^(?P=indent)\},?[ \t]*(?:\r?\n|$)"
    )
    matches = list(block_re.finditer(body))
    if len(matches) == 1:
        block = matches[0]
        def strip_708(m: re.Match[bytes]) -> bytes:
            cells = m[2].split(b",")
            if any(not c.strip().isdigit() for c in cells):
                raise SyncError(f"{SKILLS_TABLE}: tbAllSkill.tianwang[9] không hợp lệ")
            kept = [c for c in cells if int(c) != 708]
            return m[1] + b",".join(kept) + m[3]
        updated, count = re.subn(rb"(\[9\][ \t]*=[ \t]*\{)([^{}\r\n]*)(\})", strip_708, block[0])
        if count != 1:
            raise SyncError(f"{SKILLS_TABLE}: không tìm thấy tbAllSkill.tianwang[9]")
        body = body[:block.start()] + updated + body[block.end():]
    elif len(matches) > 1:
        raise SyncError(f"{SKILLS_TABLE}: có nhiều nhánh tbAllSkill.tianwang")

    return bom + body


def patch_twenemy01_bytes(content: bytes) -> bytes:
    """Sửa GetItemCount("Kê Huyết Thạch ") < 3 -> GetItemCount(91) < 3 (khớp twnpc02.lua)."""
    bom = BOM if content.startswith(BOM) else b""
    body = content.removeprefix(bom)
    old_call = 'GetItemCount("Kê Huyết Thạch ")'.encode("utf-8")
    if old_call in body:
        body, count = re.subn(re.escape(old_call), b"GetItemCount(91)", body)
        if count != 1:
            raise SyncError(f"{TWENEMY01}: tìm thấy {count} chỗ GetItemCount chuỗi; không ghi")
    elif b"GetItemCount(91)" not in body:
        raise SyncError(f"{TWENEMY01}: không tìm thấy GetItemCount Kê Huyết Thạch hay 91; không ghi")
    return bom + body


def patch_twnpc03_bytes(content: bytes) -> bytes:
    """Gỡ hook EventSys/dailogsys hậu SHXT trên Dương Hồ, giữ nguyên Uworld121."""
    bom = BOM if content.startswith(BOM) else b""
    body = content.removeprefix(bom)
    eol = b"\r\n" if b"\r\n" in body else b"\n"
    if b"function old_main()" not in body:
        raise SyncError(f"{TWNPC03}: thiếu hàm old_main(); không ghi")
    body = EVENTSYS_INC_RE.sub(b"", body)
    match = EVENTSYS_MAIN_RE.search(body)
    if match is None:
        raise SyncError(f"{TWNPC03}: không tìm thấy function main(); không ghi")
    clean_main = (
        b"function main()\n"
        b"\t-- SHXT #565: di thang vao old_main().\n"
        b"\told_main()\n"
        b"end\n"
    ).replace(b"\n", eol)
    if match.group(0) != clean_main:
        body = body[:match.start()] + clean_main + body[match.end():]
    if b"EventSys" in body:
        raise SyncError(f"{TWNPC03}: còn tham chiếu EventSys chưa xử lý; không ghi")
    garbled = "<<ẻ´ãưềở>>".encode("utf-8")
    if garbled in body:
        body, count = re.subn(re.escape(garbled), " điểm.".encode("utf-8"), body)
        if count != 1:
            raise SyncError(f"{TWNPC03}: tìm thấy {count} chỗ chuỗi lỗi mã hóa; không ghi")
    return bom + body


def _patch_allbrother_bytes(content: bytes, rel: str) -> bytes:
    """Gỡ Include và hook sự kiện hậu SHXT allbrother_0801, giữ nguyên nhánh nhiệm vụ."""
    bom = BOM if content.startswith(BOM) else b""
    body = content.removeprefix(bom)
    body = ALLBROTHER_INC_RE.sub(b"", body)
    body = ALLBROTHER_BLOCK_RE.sub(b"", body)
    if b"allbrother_0801" in body:
        raise SyncError(f"{rel}: còn tham chiếu allbrother_0801 chưa xử lý; không ghi")
    return bom + body


def patch_twnpc06_bytes(content: bytes) -> bytes:
    """Gỡ Include và hook sự kiện hậu SHXT allbrother_0801 khỏi twnpc06.lua (Hà Tẩu)."""
    return _patch_allbrother_bytes(content, TWNPC06)


def patch_he_muxue_bytes(content: bytes) -> bytes:
    """Gỡ allbrother_0801 khỏi 路人_何暮雪.lua, bảo toàn nhánh Thúy Yên cấp 30 (task 6)."""
    return _patch_allbrother_bytes(content, HE_MUXUE)


def patch_qiu_ying_bytes(content: bytes) -> bytes:
    """Gỡ allbrother_0801 khỏi 路人_丘英.lua."""
    return _patch_allbrother_bytes(content, QIU_YING)


def unique_function_start(body: bytes, name: bytes, path: str) -> int:
    declaration = re.compile(
        rb'(?m)^[ \t]*function[ \t]+' + re.escape(name) + rb'[ \t]*\([ \t]*\)'
    )
    matches = list(declaration.finditer(body))
    if len(matches) != 1:
        raise SyncError(f"{path}: cần đúng một hàm {name.decode()}(); không ghi")
    return matches[0].start()


def patch_twnpc09_bytes(content: bytes) -> bytes:
    """Chuẩn hóa lời Talk sau xuất sư, không thay luật nhiệm vụ."""
    bom = BOM if content.startswith(BOM) else b""
    body = content.removeprefix(bom)
    for name in (b'main', b'L50_prise'):
        unique_function_start(body, name, TWNPC09)
    pattern = re.compile(rb'(?m)^(?P<i>[ \t]*)Talk\((?P<t>"(?:[^"\\]|\\.)*")\)[ \t]*(?P<e>\r?\n|$)')
    body, count = pattern.subn(lambda m: m['i'] + b'Talk(1,"",' + m['t'] + b')' + m['e'], body)
    if count > 1 or re.search(rb'\bTalk\([ \t]*["\']', body):
        raise SyncError(f"{TWNPC09}: còn Talk một tham số chưa nhận diện; không ghi")
    return bom + body


def patch_twnpc10_bytes(content: bytes) -> bytes:
    """Giữ sửa dữ liệu cũ và common_talk; bỏ menu/sự kiện hậu SHXT."""
    bom = BOM if content.startswith(BOM) else b""
    body = content.removeprefix(bom)
    eol = b"\r\n" if b"\r\n" in body else b"\n"
    starts = {
        name: unique_function_start(body, name, TWNPC10)
        for name in (b'main', b'oldentence', b'common_talk', b'L60_prise', b'return_complete')
    }
    if not starts[b'main'] < starts[b'oldentence'] < starts[b'common_talk']:
        raise SyncError(f"{TWNPC10}: thứ tự main/oldentence/common_talk không nhận diện; không ghi")
    # Chỉ sửa phần trước common_talk. Không tìm/thay menu trong các hàm nhiệm vụ.
    header = body[:starts[b'main']]
    entry = body[starts[b'main']:starts[b'oldentence']]
    legacy = body[starts[b'oldentence']:starts[b'common_talk']]
    quest_tail = body[starts[b'common_talk']:]
    includes = (b'teachersday06_v', b'lv120skill', b'daiyitoushi', b'150skilltask', b'dailogsys')
    literal = rb'''(?:"(?:[^"\\\r\n]|\\.)*"|'(?:[^'\\\r\n]|\\.)*'|\[\[[^\r\n]*\]\])'''
    include_line = re.compile(
        rb'[ \t]*(?:--[^\r\n]*?)?Include[ \t]*\([ \t]*' + literal
        + rb'[ \t]*\)[ \t]*;?[ \t]*(?:--[^\r\n]*)?(?:\r?\n|$)'
    )
    kept = []
    for line in header.splitlines(keepends=True):
        if re.search(rb'\bInclude[ \t]*\(', line) and any(t in line for t in includes):
            if include_line.fullmatch(line) is None:
                raise SyncError(f"{TWNPC10}: Include kèm nội dung chưa nhận diện; không ghi")
        else:
            kept.append(line)
    header = b''.join(kept)
    main = EVENTSYS_MAIN_RE.search(entry)
    if main is None:
        raise SyncError(f"{TWNPC10}: không nhận diện khối main; không ghi")
    replacement = (b'function main()\n'
                   b'\t-- SHXT #573: giu sua du lieu cu, sau do vao common_talk().\n'
                   b'\toldentence()\nend\n').replace(b'\n', eol)
    entry = entry[:main.start()] + replacement + entry[main.end():]
    menu = re.compile(
        rb'(?m)^[ \t]*local[ \t]+tbDes[ \t]*=[ \t]*\{[^\r\n]*daiyitoushi_main\(1\)[^\r\n]*common_talk[^\r\n]*\};?[ \t]*\r?\n'
        rb'(?:[ \t]*\r?\n)*[ \t]*Say\([^\r\n]*getn\(tbDes\)[^\r\n]*\);?[ \t]*(?:\r?\n|$)')
    legacy, count = menu.subn(b'\tcommon_talk()' + eol, legacy)
    clean_end = re.search(rb'(?m)^[ \t]*common_talk\(\)[ \t]*\r?\nend[ \t]*(?:\r?\n)*\Z', legacy)
    if count > 1 or clean_end is None:
        raise SyncError(f"{TWNPC10}: không nhận diện menu common_talk; không ghi")
    body = header + entry + legacy + quest_tail
    for token in includes + (b'vt06_', b'G_TASK', b'lvl120skill', b'DailogClass'):
        if token in body:
            raise SyncError(f"{TWNPC10}: còn hook {token.decode()}; không ghi")
    return bom + body


def apply_local_patches(server_root: Path, check: bool = False) -> list[str]:
    targets = [
        (RECRUITER, patch_recruiter_bytes),
        (SKILLS_TABLE, patch_skills_table_tw),
        (TWENEMY01, patch_twenemy01_bytes),
        (TWNPC03, patch_twnpc03_bytes),
        (TWNPC06, patch_twnpc06_bytes),
        (TWNPC09, patch_twnpc09_bytes),
        (TWNPC10, patch_twnpc10_bytes),
        (HE_MUXUE, patch_he_muxue_bytes),
        (QIU_YING, patch_qiu_ying_bytes),
    ]
    writes: dict[Path, bytes] = {}
    expected: dict[Path, bytes] = {}
    changed: list[str] = []
    for rel, patcher in targets:
        path = sync_quest_data.safe(server_root, rel)
        if not path.is_file():
            raise SyncError(f"Thiếu file cần vá: {rel}")
        original = path.read_bytes()
        updated = patcher(original)
        if updated != original:
            writes[path] = updated
            expected[path] = original
            changed.append(rel)
    if writes and not check:
        commit_files(writes, expected)
    return changed


def main(argv: list[str] | None = None) -> int:
    args = list(sys.argv[1:] if argv is None else argv)
    if "--patch-only" in args:
        parser = argparse.ArgumentParser(description=__doc__)
        parser.add_argument("--patch-only", action="store_true")
        parser.add_argument("--check", action="store_true")
        parser.add_argument("server_root", nargs="?", type=Path, default=Path("data/server"))
        ns = parser.parse_args(args)
        try:
            changed = apply_local_patches(ns.server_root, check=ns.check)
        except (OSError, ValueError, SyncError) as err:
            print(f"LỖI: {err}")
            return 1
        for rel in changed:
            print(("Cần vá: " if ns.check else "Đã vá: ") + rel)
        print(f"{len(changed)} file {'cần vá' if ns.check else 'đã vá'}.")
        return int(ns.check and bool(changed))

    parser = argparse.ArgumentParser(add_help=False)
    parser.add_argument("--output", type=Path, default=Path("data"))
    parser.add_argument("--check", action="store_true")
    known, _ = parser.parse_known_args(args)

    old_argv = sys.argv
    try:
        sys.argv = [old_argv[0], *args]
        rc = sync_quest_data.main(MANIFEST)
    finally:
        sys.argv = old_argv
    if rc != 0:
        return rc

    server_root = known.output / "server"
    if all((server_root / rel).is_file() for rel in (RECRUITER, SKILLS_TABLE, TWENEMY01, TWNPC03, TWNPC06, TWNPC09, TWNPC10, HE_MUXUE, QIU_YING)):
        try:
            changed = apply_local_patches(server_root, check=known.check)
        except (OSError, ValueError, SyncError) as err:
            print(f"LỖI: {err}")
            return 1
        for rel in changed:
            print(("Cần vá: " if known.check else "Đã vá: ") + rel)
        if known.check and changed:
            return 1
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
