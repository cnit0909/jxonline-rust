#!/usr/bin/env python3
"""Đổi tên file và thư mục dữ liệu sang tiếng Việt không dấu theo crates/jx-data/src/ten_file.tsv.

    python3 scripts/doi_ten_du_lieu.py data/client data/server            # chỉ kiểm tra
    python3 scripts/doi_ten_du_lieu.py data/client data/server --ghi      # đổi tên
    python3 scripts/doi_ten_du_lieu.py data/client data/server --hoan-tac # trả lại tên cũ

Mỗi lần ghi lưu nhật ký `.doi_ten.jsonl` ở gốc cây; hoàn tác đọc nhật ký này.
Cây không có nhật ký (ví dụ mới clone) được trả về tên gốc theo bảng, chữ ASCII viết thường.
Các script `sync_*.py` đọc và ghi tên gốc: hoàn tác trước khi chạy chúng, rồi đổi tên lại.
"""

import argparse
import json
import os
import re
import sys
from pathlib import Path

BANG = Path(__file__).resolve().parent.parent / "crates/jx-data/src/ten_file.tsv"
NHAT_KY = ".doi_ten.jsonl"
BO_QUA = {".git", ".github", NHAT_KY}


def thuong(ten):
    return re.sub("[A-Z]", lambda m: m[0].lower(), ten)


def doc_bang(path=BANG):
    dong = [d for d in path.read_text(encoding="utf-8").splitlines() if d and not d.startswith("#")]
    return dict(d.split("\t") for d in dong)


def can_doi(ten):
    return not ten.isascii() or " " in ten


def lap_ke_hoach(goc, bang):
    """Trả về (danh sách đổi tên từ sâu ra ngoài, danh sách lỗi)."""
    doi, loi = [], []
    for thu_muc, con, tep in os.walk(goc, topdown=False):
        rel = os.path.relpath(thu_muc, goc)
        rel = "" if rel == "." else rel
        if rel.split(os.sep)[0] in BO_QUA:
            continue
        ten_con = [t for t in con + tep if rel or t not in BO_QUA]
        da_dung = {thuong(t) for t in ten_con if not can_doi(t)}
        for ten in sorted(t for t in ten_con if can_doi(t)):
            cu = os.path.join(rel, ten)
            moi = bang.get(thuong(ten))
            if moi is None:
                loi.append(f"chưa có trong bảng: {cu}")
            elif moi in da_dung:
                loi.append(f"trùng tên mới {moi}: {cu}")
            else:
                da_dung.add(moi)
                doi.append((cu, os.path.join(rel, moi)))
    return doi, loi


def ghi(goc, doi):
    if not doi:
        return
    with open(goc / NHAT_KY, "a", encoding="utf-8") as nk:
        for cu, moi in doi:
            # Ghi nhật ký trước khi đổi: dừng giữa chừng vẫn hoàn tác được.
            nk.write(json.dumps([cu, moi], ensure_ascii=False) + "\n")
            nk.flush()
            os.rename(goc / cu, goc / moi)


def hoan_tac_theo_bang(goc, bang):
    nguoc = {moi: cu for cu, moi in bang.items()}
    doi = []
    for thu_muc, con, tep in os.walk(goc, topdown=False):
        rel = os.path.relpath(thu_muc, goc)
        rel = "" if rel == "." else rel
        if rel.split(os.sep)[0] in BO_QUA:
            continue
        for ten in con + tep:
            cu = nguoc.get(thuong(ten))
            if cu is None:
                continue
            if cu in con or cu in tep:
                sys.exit(f"đã có tên gốc {cu} cạnh {os.path.join(rel, ten)}")
            doi.append((os.path.join(rel, ten), os.path.join(rel, cu)))
    for moi, cu in doi:
        os.rename(goc / moi, goc / cu)
    return len(doi)


def hoan_tac(goc):
    nk = goc / NHAT_KY
    if not nk.exists():
        return hoan_tac_theo_bang(goc, doc_bang())
    dong = [json.loads(d) for d in nk.read_text(encoding="utf-8").splitlines()]
    so = 0
    for cu, moi in reversed(dong):
        if (goc / moi).exists() and not (goc / cu).exists():
            os.rename(goc / moi, goc / cu)
            so += 1
    nk.unlink()
    return so


def main(argv=None):
    p = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    p.add_argument("cay", nargs="+", type=Path)
    che_do = p.add_mutually_exclusive_group()
    che_do.add_argument("--ghi", action="store_true")
    che_do.add_argument("--hoan-tac", action="store_true")
    a = p.parse_args(argv)
    for goc in a.cay:
        if not goc.is_dir():
            sys.exit(f"không phải thư mục: {goc}")
    if a.hoan_tac:
        for goc in a.cay:
            print(f"{goc}: trả lại {hoan_tac(goc)} tên")
        return 0
    bang = doc_bang()
    ke_hoach = {goc: lap_ke_hoach(goc, bang) for goc in a.cay}
    loi = [f"{goc}: {l}" for goc, (_, ls) in ke_hoach.items() for l in ls]
    for goc, (doi, _) in ke_hoach.items():
        print(f"{goc}: {len(doi)} tên cần đổi")
    if loi:
        print("\n".join(loi), file=sys.stderr)
        return 1
    if a.ghi:
        for goc, (doi, _) in ke_hoach.items():
            ghi(goc, doi)
            print(f"{goc}: đã đổi {len(doi)} tên")
    return 0


if __name__ == "__main__":
    sys.exit(main())
