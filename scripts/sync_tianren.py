#!/usr/bin/env python3
"""Đồng bộ nền Thiên Nhẫn theo manifest và vá cục bộ SHXT (#562, #567, #568, #571).

Không ghi đè trọn script/global/skills_table.lua hay các nhánh dùng chung với phái khác.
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
import sync_tianren_shxt

MANIFEST = Path(__file__).with_name("tianren_data_manifest.json")
RECRUITER = "script/global/各派接引弟子/天忍接引弟子.lua"
SKILLS_TABLE = "script/global/skills_table.lua"
BOM = b"\xef\xbb\xbf"


def patch_recruiter_bytes(content: bytes) -> bytes:
    """Sửa add_tr(GetLevel()) -> add_tr(10) để nhập môn cấp cao không cấp vượt bậc."""
    bom = BOM if content.startswith(BOM) else b""
    body = content.removeprefix(bom)
    if b"add_tr(GetLevel())" in body:
        body, count = re.subn(rb"add_tr\(GetLevel\(\)\)", b"add_tr(10)", body)
        if count != 1:
            raise SyncError(f"{RECRUITER}: tìm thấy {count} chỗ add_tr(GetLevel()); không ghi")
    elif b"add_tr(10)" not in body:
        raise SyncError(f"{RECRUITER}: không tìm thấy add_tr(GetLevel()) hay add_tr(10); không ghi")
    return bom + body


def patch_skills_table_tr(content: bytes) -> bytes:
    """Chỉ vá add_tr (bỏ 715/1075/1076) và tbAllSkill.tianren[9]; không chạm phái khác."""
    bom = BOM if content.startswith(BOM) else b""
    body = content.removeprefix(bom)
    body = sync_six_sects_shxt.patch_function(body, "tr", (361, 362, 391), (715, 1075, 1076))

    block_re = re.compile(
        rb"(?ms)^(?P<indent>[ \t]+)tianren[ \t]*=[ \t]*\{.*?^(?P=indent)\},?[ \t]*(?:\r?\n|$)"
    )
    matches = list(block_re.finditer(body))
    if len(matches) == 1:
        block = matches[0]

        def strip_715(m: re.Match[bytes]) -> bytes:
            cells = m[2].split(b",")
            if any(not c.strip().isdigit() for c in cells):
                raise SyncError(f"{SKILLS_TABLE}: tbAllSkill.tianren[9] không hợp lệ")
            kept = [c for c in cells if int(c) != 715]
            return m[1] + b",".join(kept) + m[3]

        updated, count = re.subn(rb"(\[9\][ \t]*=[ \t]*\{)([^{}\r\n]*)(\})", strip_715, block[0])
        if count != 1:
            raise SyncError(f"{SKILLS_TABLE}: không tìm thấy tbAllSkill.tianren[9]")
        body = body[:block.start()] + updated + body[block.end():]
    elif len(matches) > 1:
        raise SyncError(f"{SKILLS_TABLE}: có nhiều nhánh tbAllSkill.tianren")
    return bom + body


TRNPC01 = "script/中原北区/天忍教/天忍教室外/npc/trnpc01/trnpc01.lua"
TRNPC03 = "script/中原北区/天忍教/天忍教室外/npc/trnpc03/trnpc03.lua"
TRNPC05 = "script/中原北区/天忍教/天忍教室内3/npc/trnpc05/trnpc05.lua"
TRNPC08 = "script/中原北区/天忍教/天忍教室内3/npc/trnpc08/trnpc08.lua"
TRNPC09 = "script/中原北区/天忍教/天忍教室内3/npc/trnpc09/trnpc09.lua"


def patch_trnpc08_bytes(content: bytes) -> bytes:
    """Giữ lời thoại và nhánh 1003/123; vô hiệu hóa phần mở nhiệm vụ 150."""
    bom = BOM if content.startswith(BOM) else b""
    body = content.removeprefix(bom)
    newline = b"\r\n" if b"\r\n" in body else b"\n"
    dialog = re.compile(rb"(?ms)^function Skill150Dialog\(szTitle\)\r?\n.*?^end[ \t]*(?=\r?\n|$)")
    matches = list(dialog.finditer(body))
    if len(matches) > 1 or (b"Skill150Dialog" in body and not matches):
        raise SyncError(f"{TRNPC08}: không tìm thấy duy nhất Skill150Dialog; không ghi")
    if matches:
        # Giữ nguyên mọi lời gọi và thứ tự ưu tiên trong main().
        replacement = newline.join([
            b"function Skill150Dialog(szTitle)",
            b"\t-- SHXT #571: chi giu loi thoai, khong mo nhiem vu 150.",
            b'\tTalk(1, "", szTitle)',
            b"end",
        ])
        legacy = matches[0][0]
        known_hook = re.compile(
            rb'(?m)^[ \t]*G_TASK:OnMessage\("[^"\r\n]*",[ \t]*tbDailog,[ \t]*"DialogWithNpc"\)[; \t]*\r?$'
        )
        if legacy != replacement and (
            legacy.count(b"G_TASK") != 1 or len(known_hook.findall(legacy)) != 1
            or b"CheckIsCanGet150SkillTask" in legacy
        ):
            raise SyncError(f"{TRNPC08}: thân Skill150Dialog chưa được kiểm tra; không ghi")
        body = dialog.sub(lambda _: replacement, body)
    body = re.sub(
        rb'(?m)^[ \t]*Include\("\\\\script\\\\task\\\\150skilltask\\\\g_task.lua"\)[; \t]*(?:\r?\n|$)',
        b"", body,
    )
    body = re.sub(
        rb"(?m)^[ \t]*CheckIsCanGet150SkillTask\(\)[; \t]*(?:--[^\r\n]*)?(?:\r?\n|$)",
        b"", body,
    )
    if (b"G_TASK" in body or b"CheckIsCanGet150SkillTask" in body
            or re.search(rb"(?m)^[ \t]*Include[^\r\n]*150skilltask", body)):
        raise SyncError(f"{TRNPC08}: còn hook 150 ở dạng chưa kiểm tra; không ghi")
    return bom + body


def patch_trnpc01_bytes(content: bytes) -> bytes:
    """Sửa lỗi gõ nhầm Utask_world30/Uworld30 ở nhánh chuyển đổi UTask_world30 == 10."""
    bom = BOM if content.startswith(BOM) else b""
    body = content.removeprefix(bom)
    old = re.compile(
        rb"Utask_world30[ \t]*=[ \t]*SetByte\(GetTask\(30\),[ \t]*1,[ \t]*127\)"
        rb"(?P<sep>\r?\n[ \t]*)SetTask\(30,[ \t]*Uworld30\)"
    )
    fixed = re.compile(
        rb"Uworld30[ \t]*=[ \t]*SetByte\(GetTask\(30\),[ \t]*1,[ \t]*127\)"
        rb"\r?\n[ \t]*SetTask\(30,[ \t]*Uworld30\)"
    )
    if old.search(body):
        body, count = old.subn(rb"Uworld30 = SetByte(GetTask(30),1,127)\g<sep>SetTask(30,Uworld30)", body)
        if count != 1:
            raise SyncError(f"{TRNPC01}: tìm thấy {count} nhánh Utask_world30 == 10; không ghi")
    elif not fixed.search(body):
        raise SyncError(f"{TRNPC01}: không tìm thấy nhánh chuyển đổi UTask_world30 == 10; không ghi")
    return bom + body


def patch_trnpc03_bytes(content: bytes) -> bytes:
    """Sửa GetTask(30) == 5 -> GetByte(GetTask(30),1) == 5 để không kẹt khi byte 2 khác 0."""
    bom = BOM if content.startswith(BOM) else b""
    body = content.removeprefix(bom)
    old = re.compile(rb"elseif[ \t]*\(GetTask\(30\)[ \t]*==[ \t]*5\)[ \t]*then")
    fixed = re.compile(rb"elseif[ \t]*\(GetByte\(GetTask\(30\),[ \t]*1\)[ \t]*==[ \t]*5\)[ \t]*then")
    if old.search(body):
        body, count = old.subn(rb"elseif (GetByte(GetTask(30),1) == 5) then", body)
        if count != 1:
            raise SyncError(f"{TRNPC03}: tìm thấy {count} chỗ GetTask(30) == 5; không ghi")
    elif not fixed.search(body):
        raise SyncError(f"{TRNPC03}: không tìm thấy GetTask(30) == 5 hay GetByte(GetTask(30),1) == 5; không ghi")
    return bom + body


def patch_trnpc05_bytes(content: bytes) -> bytes:
    """Bỏ hook CheckIsCanGet150SkillTask và Include skillbook.lua hậu SHXT, giữ nhánh cấp 30 (#577)."""
    bom = BOM if content.startswith(BOM) else b""
    body = content.removeprefix(bom)
    body = re.sub(
        rb'(?m)^[ \t]*Include\("\\\\script\\\\item\\\\skillbook\.lua"\)[; \t]*(?:\r?\n|$)',
        b"",
        body,
    )
    body = re.sub(
        rb"(?m)^[ \t]*CheckIsCanGet150SkillTask\(\)[; \t]*(?:--[^\r\n]*)?(?:\r?\n|$)",
        b"",
        body,
    )
    if b"CheckIsCanGet150SkillTask" in body:
        raise SyncError(f"{TRNPC05}: còn tham chiếu CheckIsCanGet150SkillTask chưa xử lý; không ghi")
    return bom + body


def _unique_function_start(body: bytes, name: bytes, path: str) -> int:
    declaration = re.compile(
        rb"(?m)^[ \t]*function[ \t]+" + re.escape(name) + rb"[ \t]*\([ \t]*\)"
    )
    matches = list(declaration.finditer(body))
    if len(matches) != 1:
        raise SyncError(f"{path}: cần đúng một hàm {name.decode()}(); không ghi")
    return matches[0].start()


def patch_trnpc09_bytes(content: bytes) -> bytes:
    """Gỡ lỗi nil tbVNG_LY2011 và hook vt06/120/daiyitoushi trên trnpc09.lua, đi thẳng vào common_talk()."""
    bom = BOM if content.startswith(BOM) else b""
    body = content.removeprefix(bom)
    eol = b"\r\n" if b"\r\n" in body else b"\n"
    starts = {
        name: _unique_function_start(body, name, TRNPC09)
        for name in (b"main", b"oldentence", b"common_talk", b"L60_prise", b"return_complete")
    }
    if not (starts[b"main"] < starts[b"oldentence"] < starts[b"common_talk"]):
        raise SyncError(f"{TRNPC09}: thứ tự main/oldentence/common_talk không nhận diện; không ghi")

    header = body[:starts[b"main"]]
    entry = body[starts[b"main"]:starts[b"oldentence"]]
    legacy = body[starts[b"oldentence"]:starts[b"common_talk"]]
    quest_tail = body[starts[b"common_talk"]:]

    includes = (b"teachersday06_v", b"lv120skill", b"daiyitoushi", b"mastergift")
    literal = rb'''(?:"(?:[^"\\\r\n]|\\.)*"|'(?:[^'\\\r\n]|\\.)*'|\[\[[^\r\n]*\]\])'''
    include_line = re.compile(
        rb"[ \t]*(?:--[^\r\n]*?)?Include[ \t]*\([ \t]*" + literal
        + rb"[ \t]*\)[ \t]*;?[ \t]*(?:--[^\r\n]*)?(?:\r?\n|$)"
    )
    kept: list[bytes] = []
    for line in header.splitlines(keepends=True):
        if re.search(rb"\bInclude[ \t]*\(", line) and any(t in line for t in includes):
            if include_line.fullmatch(line) is None:
                raise SyncError(f"{TRNPC09}: Include kèm nội dung chưa nhận diện; không ghi")
        elif b"dinhhq: new lunar year 2011" in line:
            continue
        else:
            kept.append(line)
    header = b"".join(kept)

    clean_entry = (
        b"function main()\n"
        b"\t-- SHXT #574: giu sua du lieu cu, sau do di thang vao common_talk().\n"
        b"\toldentence()\n"
        b"end\n"
    ).replace(b"\n", eol)
    if entry != clean_entry:
        allowed_entry = re.compile(
            rb"(?ms)\Afunction[ \t]+main\(\)[ \t]*\r?\n.*?^end[ \t]*(?:\r?\n)*"
            rb"(?:function[ \t]+oldMain\(\)[ \t]*\r?\n.*?^end[ \t]*;?[ \t]*(?:\r?\n)*)?\Z"
        )
        if allowed_entry.fullmatch(entry) is None:
            raise SyncError(f"{TRNPC09}: khối main/oldMain chưa nhận diện; không ghi")
        entry = clean_entry

    menu = re.compile(
        rb"(?m)^[ \t]*local[ \t]+tbDes[ \t]*=[ \t]*\{[^\r\n]*daiyitoushi_main\(7\)[^\r\n]*common_talk[^\r\n]*\};?[ \t]*\r?\n"
        rb"(?:[ \t]*\r?\n)*[ \t]*Say\([^\r\n]*getn\(tbDes\)[^\r\n]*\);?[ \t]*(?:\r?\n|$)"
    )
    legacy, _ = menu.subn(b"\tcommon_talk()" + eol, legacy)
    clean_end = re.search(rb"(?m)^[ \t]*common_talk\(\)[ \t]*\r?\nend[ \t]*(?:\r?\n)*\Z", legacy)
    if clean_end is None:
        raise SyncError(f"{TRNPC09}: không nhận diện menu common_talk trong oldentence(); không ghi")

    body = header + entry + legacy + quest_tail
    for token in includes + (b"vt06_", b"lvl120skill", b"tbVNG_LY2011", b"tbMasterGift", b"daiyitoushi_main"):
        if token in body:
            raise SyncError(f"{TRNPC09}: còn hook {token.decode()}; không ghi")
    return bom + body


def apply_local_patches(server_root: Path, check: bool = False) -> list[str]:
    targets = [
        (RECRUITER, patch_recruiter_bytes),
        (SKILLS_TABLE, patch_skills_table_tr),
        (TRNPC01, patch_trnpc01_bytes),
        (TRNPC03, patch_trnpc03_bytes),
        (TRNPC05, patch_trnpc05_bytes),
        (TRNPC08, patch_trnpc08_bytes),
        (TRNPC09, patch_trnpc09_bytes),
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
            shxt_changes = sync_tianren_shxt.sync(ns.server_root, check=ns.check)
        except (OSError, ValueError, SyncError) as error:
            print(f"LỖI: {error}")
            return 1
        all_changes = list(dict.fromkeys([*changed, *shxt_changes]))
        for rel in all_changes:
            print(("Cần vá: " if ns.check else "Đã vá: ") + rel)
        if not all_changes:
            print("0 file cần vá.")
        return 1 if (ns.check and all_changes) else 0

    parser = argparse.ArgumentParser(add_help=False)
    parser.add_argument("--output", type=Path, default=Path("data"))
    parser.add_argument("--check", action="store_true")
    known, _ = parser.parse_known_args(args)

    # Kiểm tra trước sync_tianren_shxt nếu skills_table.lua có sẵn ở đích.
    server_root = known.output / "server"
    skills_table = server_root / SKILLS_TABLE
    if skills_table.is_file():
        try:
            sync_tianren_shxt.sync(server_root, check=True)
        except (OSError, ValueError) as error:
            print(f"LỖI (sync_tianren_shxt): {error}")
            return 1

    old_argv = sys.argv
    try:
        if argv is not None:
            sys.argv = [old_argv[0], *argv]
        rc = sync_quest_data.main(MANIFEST)
    finally:
        sys.argv = old_argv

    if rc != 0:
        return rc

    if skills_table.is_file():
        try:
            changes = sync_tianren_shxt.sync(server_root, check=known.check)
            local_changes = apply_local_patches(server_root, check=known.check)
        except (OSError, ValueError, SyncError) as error:
            print(f"LỖI (sync_tianren): {error}")
            return 1
        all_changes = list(dict.fromkeys([*changes, *local_changes]))
        for rel in all_changes:
            print(("Cần vá SHXT: " if known.check else "Đã vá SHXT: ") + rel)
        if known.check and all_changes:
            return 1
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
