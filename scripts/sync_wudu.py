#!/usr/bin/env python3
"""Đồng bộ Ngũ Độc và vá cục bộ hai NPC (#649)."""
import argparse
import hashlib
import json
from pathlib import Path
import re
import sys

sys.path.insert(0, str(Path(__file__).resolve().parent))
import sync_quest_data as sync

MANIFEST = Path(__file__).with_name('wudu_data_manifest.json')
RECRUITER = 'script/global/各派接引弟子/五毒接引弟子.lua'
MASTER = 'script/江南区/五毒教/总寨/npc/路人_教主黑面郎君.lua'
BOM = b'\xef\xbb\xbf'


def verify_fallbacks(client, server, output, manifest):
    """Kiểm tra hash nguồn server trước khi công cụ chung ghi bất kỳ file nào."""
    inventory = {item['path']: item['sha256'] for item in manifest['server_script_inventory']}
    if len(inventory) != len(manifest['server_script_inventory']):
        raise sync.SyncError('Manifest có đường dẫn nguồn trùng')
    for rel in manifest['scripts']:
        if sync.safe(output, 'server/' + rel).is_file() or sync.safe(client, rel).is_file():
            continue
        source = sync.safe(server, rel)
        if rel not in inventory or not source.is_file():
            raise sync.SyncError(f'Thiếu nguồn hoặc hash: {rel}')
        if hashlib.sha256(source.read_bytes()).hexdigest() != inventory[rel]:
            raise sync.SyncError(f'Hash nguồn server không khớp: {rel}')


def validate_patches(client, server, output):
    """Kiểm tra cả hai bản vá trước khi đồng bộ để tránh runtime dở dang."""
    for rel, fn in ((RECRUITER, patch_recruiter), (MASTER, patch_master)):
        dest = sync.safe(output, 'server/' + rel)
        candidates = (dest, sync.safe(client, rel), sync.safe(server, rel))
        path = next((p for p in candidates if p.is_file()), None)
        if path is None:
            raise sync.SyncError(f'Thiếu {rel}')
        fn(sync.script_bytes(path.read_bytes()))


def patch_recruiter(raw):
    bom = BOM if raw.startswith(BOM) else b''
    body = raw.removeprefix(bom)
    old, new = b'add_wu(GetLevel())', b'add_wu(10)'
    if body.count(old) == 1:
        return bom + body.replace(old, new)
    if old not in body and body.count(new) == 1:
        return bom + body
    raise sync.SyncError(f'{RECRUITER}: không nhận diện lời nhập môn')


def patch_master(raw):
    bom = BOM if raw.startswith(BOM) else b''
    body = raw.removeprefix(bom)
    eol = b'\r\n' if b'\r\n' in body else b'\n'
    def section(name):
        matches = list(re.finditer(rb'(?m)^function ' + name + rb'\(\)', body))
        if len(matches) != 1:
            raise sync.SyncError(f'{MASTER}: cần đúng một hàm {name!r}')
        return matches[0].start()
    start, old, legacy, tail = [section(n) for n in (b'main', b'oldMain', b'oldentence', b'common_talk')]
    if not start < old < legacy < tail:
        raise sync.SyncError(f'{MASTER}: thứ tự hàm không hợp lệ')
    head = body[:start]
    hooks = (
        b'allbrother',
        b'daiyitoushi',
        b'lv120skill',
        b'dailogsys',
        b'mastergift',
        b'vt06',
        b'teachersday06_v',
        b'vng_event',
    )
    include_line = re.compile(rb'''[ \t]*Include[ \t]*\([ \t]*(?:"(?:[^"\\\r\n]|\\.)*"|'(?:[^'\\\r\n]|\\.)*'|\[\[[^\r\n]*\]\])[ \t]*\)[ \t]*;?[ \t]*(?:--[^\r\n]*)?(?:\r?\n|$)''')
    kept = []
    for line in head.splitlines(keepends=True):
        if line.lstrip().startswith(b'--'):
            kept.append(line)
        elif b'Include' in line and any(h in line.lower() for h in hooks):
            if include_line.fullmatch(line) is None:
                raise sync.SyncError(f'{MASTER}: Include có nội dung chưa nhận diện')
        else:
            kept.append(line)
    head = b''.join(kept)
    entry = b'function main()\n\toldMain()\nend\nfunction oldMain()\n\toldentence()\nend;\n'.replace(b'\n', eol)
    block = body[legacy:tail]
    pattern = rb'(?m)^[ \t]*local tbDes = [^\r\n]*daiyitoushi_main\(3\)[^\r\n]*common_talk[^\r\n]*\r?\n(?:[ \t]*\r?\n)*[ \t]*Say\([^\r\n]*getn\(tbDes\)[^\r\n]*\r?\n'
    block, count = re.subn(pattern, b'\tcommon_talk()' + eol, block)
    if count > 1 or not re.search(rb'(?m)^[ \t]*common_talk\(\)[ \t]*\r?\nend;?[ \t]*(?:\r?\n)*\Z', block):
        raise sync.SyncError(f'{MASTER}: không nhận diện menu')
    result = head + entry + block + body[tail:]
    if any(
        h in result
        for h in (b'tbVNG_LY2011', b'allbrother_0801', b'vt06_', b'teachersday06_v', b'lvl120skill', b'daiyitoushi')
    ):
        raise sync.SyncError(f'{MASTER}: còn hook hậu SHXT')
    return bom + result


def patch(root, check=False):
    writes, expected = {}, {}
    for rel, fn in ((RECRUITER, patch_recruiter), (MASTER, patch_master)):
        path = sync.safe(root, rel)
        if not path.is_file():
            raise sync.SyncError(f'Thiếu {rel}')
        original = path.read_bytes()
        updated = fn(original)
        if original != updated:
            writes[path], expected[path] = updated, original
    if writes and not check:
        sync.commit_files(writes, expected)
    return list(writes)


def main():
    if '--patch-only' in sys.argv[1:]:
        parser = argparse.ArgumentParser(description=__doc__)
        parser.add_argument('--patch-only', action='store_true')
        parser.add_argument('--check', action='store_true')
        parser.add_argument('server_root', nargs='?', type=Path, default=Path('data/server'))
        args = parser.parse_args()
        try:
            changed = patch(args.server_root, args.check)
            verb = 'cần vá' if args.check else 'đã vá'
            print(f'{len(changed)} file {verb}')
            return int(args.check and bool(changed))
        except (OSError, ValueError, sync.SyncError) as error:
            print(f'LỖI: {error}')
            return 1

    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('client', type=Path)
    parser.add_argument('server', type=Path)
    parser.add_argument('--output', type=Path, default=Path('data'))
    parser.add_argument('--check', action='store_true')
    parser.add_argument('--report', type=Path)
    args = parser.parse_args()
    try:
        manifest = json.loads(MANIFEST.read_text(encoding='utf-8'))
        verify_fallbacks(args.client, args.server, args.output, manifest)
        validate_patches(args.client, args.server, args.output)
        rc = sync.main(MANIFEST, require_clean=True)
        if rc:
            return rc
        changed = patch(args.output / 'server', args.check)
        verb = 'cần vá' if args.check else 'đã vá'
        print(f'{len(changed)} file {verb}')
        return int(args.check and bool(changed))
    except (OSError, ValueError, sync.SyncError) as error:
        print(f'LỖI: {error}')
        return 1

if __name__ == '__main__':
    raise SystemExit(main())
