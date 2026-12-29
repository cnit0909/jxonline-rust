#!/usr/bin/env python3
"""Bỏ kỹ năng Nga My sau SHXT khỏi skills_table.lua (task vuwa).

Chạy sau khi đồng bộ dữ liệu: python3 scripts/sync_emei_shxt.py [data/server]
Thêm --check để kiểm tra mà không ghi. Không sửa settings/ hoặc role đã lưu.
"""
from __future__ import annotations

import argparse
from pathlib import Path
import re

SCRIPT = "script/global/skills_table.lua"
SKILLS_TXT = "settings/skills.txt"
LATER_SKILLS = (712, 1061, 1062, 1114)
REQ80_SKILLS = ("328", "329", "331", "332")
LATER_ID = rb"\b(?:712|1061|1062|1114)\b"
LINE_END = rb"[ \t]*(?:--[^\r\n]*)?(?:\r?\n|$)"


def patch_add_em(content: bytes) -> bytes:
    headers = list(re.finditer(rb"(?m)^function add_em\(lvl\)[^\r\n]*(?:\r?\n|$)", content))
    if len(headers) != 1:
        raise ValueError("Không tìm thấy duy nhất hàm add_em(lvl); không ghi")
    start = headers[0].start()
    following = re.search(rb"(?m)^function[ \t]+", content[headers[0].end():])
    end = headers[0].end() + following.start() if following else len(content)
    body = content[start:end]
    for skill in LATER_SKILLS:
        sid = str(skill).encode("ascii")
        condition = rb"HaveMagic\(" + sid + rb"\)[ \t]*<=[ \t]*0"
        line = (
            rb"(?m)^[ \t]*if[ \t]+(?:\(" + condition + rb"\)|" + condition + rb")"
            rb"[ \t]+then[ \t]+AddMagic\(" + sid + rb",[ \t]*20\)[ \t]+end" + LINE_END
        )
        body = re.sub(line, b"", body)
    if re.search(LATER_ID, body):
        raise ValueError("add_em còn kỹ năng sau SHXT ở dạng chưa được kiểm tra; không ghi")
    for skill in (328, 380, 332):
        if not re.search(rb"AddMagic\(" + str(skill).encode("ascii") + rb"(?:[,\)])", body):
            raise ValueError(f"add_em thiếu nhánh cấp kỹ năng SHXT {skill}; không ghi")
    return content[:start] + body + content[end:]


def patch_support_list(content: bytes) -> bytes:
    # tbAllSkill là phần mở rộng server; bản client SHXT gốc không có bảng này.
    headers = list(re.finditer(rb"(?m)^[ \t]*tbAllSkill[ \t]*=\s*\{", content))
    if not headers:
        if re.search(rb"\btbAllSkill\b", content):
            raise ValueError("Có tham chiếu tbAllSkill nhưng không nhận diện được khai báo; không ghi")
        return content
    if len(headers) != 1:
        raise ValueError("Có nhiều bảng tbAllSkill; không ghi")
    start = headers[0].start()
    following = re.search(rb"(?m)^function[ \t]+", content[headers[0].end():])
    end = headers[0].end() + following.start() if following else len(content)
    table = content[start:end]
    blocks = list(re.finditer(
        rb"(?ms)^(?P<indent>[ \t]+)emei[ \t]*=[ \t]*\{.*?^(?P=indent)\},?[ \t]*(?:\r?\n|$)",
        table,
    ))
    if len(blocks) != 1:
        raise ValueError("Không tìm thấy duy nhất nhánh emei trong tbAllSkill; không ghi")
    block = blocks[0]
    row = re.compile(rb"(\[9\][ \t]*=[ \t]*\{)([^{}\r\n]*)(\})")

    def remove_712(match: re.Match[bytes]) -> bytes:
        cells = match[2].split(b",")
        if any(not cell.strip().isdigit() for cell in cells):
            raise ValueError("Danh sách emei[9] có dạng chưa được kiểm tra; không ghi")
        if {int(cell) for cell in cells} - {328, 380, 332, 712}:
            raise ValueError("Danh sách emei[9] có kỹ năng chưa được kiểm tra; không ghi")
        if not {328, 380, 332}.issubset({int(cell) for cell in cells}):
            raise ValueError("Danh sách emei[9] thiếu kỹ năng SHXT; không ghi")
        return match[1] + b",".join(cell for cell in cells if int(cell) != 712) + match[3]

    updated, count = row.subn(remove_712, block[0])
    if count != 1 or re.search(LATER_ID, updated):
        raise ValueError("Không xác định được danh sách emei[9] an toàn; không ghi")
    return content[:start] + table[:block.start()] + updated + table[block.end():] + content[end:]


def patched(content: bytes) -> bytes:
    bom = b"\xef\xbb\xbf" if content.startswith(b"\xef\xbb\xbf") else b""
    content = content.removeprefix(bom)
    return bom + patch_support_list(patch_add_em(content))


def patch_skills_txt(content: bytes) -> bytes:
    """Đặt ReqLevel=80 cho 328/329/331/332 và sửa tên skill 93 thành 'Từ Hàng Phổ Độ'."""
    bom = b"\xef\xbb\xbf" if content.startswith(b"\xef\xbb\xbf") else b""
    body = content.removeprefix(bom)
    lines = body.splitlines(keepends=True)
    if not lines:
        raise ValueError("settings/skills.txt rỗng; không ghi")
    header_raw = lines[0]
    header_nl = b"\r\n" if header_raw.endswith(b"\r\n") else (b"\n" if header_raw.endswith(b"\n") else b"")
    header = header_raw.rstrip(b"\r\n").split(b"\t")
    try:
        id_idx = header.index(b"SkillId")
        req_idx = header.index(b"ReqLevel")
    except ValueError as err:
        raise ValueError(f"settings/skills.txt thiếu cột SkillId/ReqLevel: {err}") from err
    name_idx = 0
    seen_93 = False
    seen_req80 = set()
    fixed_name = "Từ Hàng Phổ Độ".encode("utf-8")
    bad_name = "Từ Hàng Phổ D".encode("utf-8")
    out = [header_raw]
    for raw in lines[1:]:
        nl = b"\r\n" if raw.endswith(b"\r\n") else (b"\n" if raw.endswith(b"\n") else b"")
        cols = raw.rstrip(b"\r\n").split(b"\t")
        if len(cols) > max(id_idx, req_idx):
            sid = cols[id_idx].decode("ascii", errors="ignore").strip()
            if sid == "93":
                seen_93 = True
                if cols[name_idx] == bad_name:
                    cols[name_idx] = fixed_name
            elif sid in REQ80_SKILLS:
                seen_req80.add(sid)
                if cols[req_idx] != b"80":
                    cols[req_idx] = b"80"
        out.append(b"\t".join(cols) + nl)
    if not seen_93 or seen_req80 != set(REQ80_SKILLS):
        raise ValueError(
            f"settings/skills.txt thiếu kỹ năng Nga My (93={seen_93}, req80={sorted(seen_req80)}); không ghi"
        )
    return bom + b"".join(out)


def sync(root: Path, check: bool = False) -> list[str]:
    changed: list[str] = []
    for rel, transform in ((SCRIPT, patched), (SKILLS_TXT, patch_skills_txt)):
        path = root / rel
        if rel == SKILLS_TXT and not path.exists():
            continue
        original = path.read_bytes()
        updated = transform(original)
        if updated != original:
            changed.append(rel)
            if not check:
                path.write_bytes(updated)
    return changed


def main() -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("root", nargs="?", type=Path, default=Path("data/server"))
    parser.add_argument("--check", action="store_true")
    args = parser.parse_args()
    try:
        changed = sync(args.root, args.check)
    except (OSError, ValueError) as error:
        parser.exit(1, f"{error}\n")
    label = ", ".join(changed) if changed else "(không đổi)"
    print(f"{len(changed)} file {'cần sửa' if args.check else 'đã sửa'}: {label}")
    return int(args.check and bool(changed))


if __name__ == "__main__":
    raise SystemExit(main())
