//! Bảng tên gốc (chữ Hán, dấu cách) ↔ tên mới (tiếng Việt không dấu) của file và thư mục dữ liệu.
//!
//! File vùng, trap và `.pak` vẫn trỏ tới tên gốc, nên mọi mã băm phải tính từ [`to_original`].

use std::borrow::Cow;
use std::collections::HashMap;
use std::sync::OnceLock;

const TABLE: &str = include_str!("ten_file.tsv");

struct Names {
    to_new: HashMap<&'static str, &'static str>,
    to_original: HashMap<&'static str, &'static str>,
}

fn rows() -> impl Iterator<Item = (&'static str, &'static str)> {
    TABLE.lines().filter(|l| !l.starts_with('#')).filter_map(|l| l.split_once('\t'))
}

fn names() -> &'static Names {
    static NAMES: OnceLock<Names> = OnceLock::new();
    NAMES.get_or_init(|| Names {
        to_new: rows().collect(),
        to_original: rows().map(|(old, new)| (new, old)).collect(),
    })
}

fn map_parts<'a>(path: &'a str, table: &HashMap<&str, &'static str>) -> Cow<'a, str> {
    let mut out = String::new();
    let mut changed = false;
    for piece in path.split_inclusive(['/', '\\']) {
        let name = piece.trim_end_matches(['/', '\\']);
        match table.get(name.to_ascii_lowercase().as_str()) {
            Some(other) => {
                changed = true;
                out.push_str(other);
                out.push_str(&piece[name.len()..]);
            }
            None => out.push_str(piece),
        }
    }
    if changed { Cow::Owned(out) } else { Cow::Borrowed(path) }
}

/// Đổi từng phần của đường dẫn sang tên mới. Tên không có trong bảng giữ nguyên.
pub fn to_new(path: &str) -> Cow<'_, str> {
    if path.is_ascii() && !path.contains(' ') {
        return Cow::Borrowed(path);
    }
    map_parts(path, &names().to_new)
}

/// Đổi từng phần của đường dẫn về tên gốc, dùng để tính mã băm trap và `.pak`.
pub fn to_original(path: &str) -> Cow<'_, str> {
    map_parts(path, &names().to_original)
}

/// Tên còn lại của một file hoặc thư mục: tên mới nếu nhận tên gốc, và ngược lại.
pub fn other_name(name: &str) -> Option<&'static str> {
    let low = name.to_ascii_lowercase();
    let n = names();
    n.to_new.get(low.as_str()).or_else(|| n.to_original.get(low.as_str())).copied()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn table_is_one_to_one_and_new_names_are_plain() {
        let n = names();
        let total = rows().count();
        assert_eq!(n.to_new.len(), total, "trùng tên gốc");
        assert_eq!(n.to_original.len(), total, "trùng tên mới");
        for (old, new) in rows() {
            assert!(!n.to_new.contains_key(new), "{new} vừa là tên gốc vừa là tên mới");
            assert_eq!(old, old.to_ascii_lowercase());
            assert!(
                !new.is_empty()
                    && new.bytes().all(|b| matches!(b, b'a'..=b'z' | b'0'..=b'9' | b'_' | b'-' | b'.')),
                "tên mới không hợp lệ: {new}"
            );
        }
    }

    #[test]
    fn paths_round_trip() {
        let old = r"\script\两湖区\巴陵县\npc\a.lua";
        let new = r"\script\luong_ho_khu\ba_lang_huyen\npc\a.lua";
        assert_eq!(to_new(old), new);
        assert_eq!(to_original(new), old);
        assert_eq!(to_new(new), new);
        assert_eq!(to_new("settings/Skills.txt"), "settings/Skills.txt");
    }

    /// Nơi được giữ tên gốc: công cụ đọc pak gốc, bảng lời thoại và các test của việc đổi tên.
    const KEEP_ORIGINAL: &[&str] = &[
        "bins/pak-export/",
        "bins/pak-unpack/",
        "bins/client/src/vi.rs",
        "bins/client/src/files.rs",
        "crates/jx-data/src/ten_file.rs",
        "crates/jx-data/src/vfs.rs",
    ];

    fn has_han(s: &str) -> bool {
        s.chars().any(|c| ('\u{3400}'..='\u{9fff}').contains(&c))
    }

    /// Đường dẫn chữ Hán: có phần mở rộng của file dữ liệu, hoặc một thư mục có trong bảng.
    fn is_original_path(token: &str) -> bool {
        const EXT: &[&str] = &[".lua", ".spr", ".ini", ".txt", ".wor", ".jpg", ".dat"];
        let parts: Vec<&str> = token.split(['/', '\\']).collect();
        parts.iter().any(|p| {
            let low = p.to_ascii_lowercase();
            has_han(p) && (EXT.iter().any(|e| low.ends_with(e)) || parts.len() > 1 && names().to_new.contains_key(low.as_str()))
        })
    }

    fn source_files(dir: &std::path::Path, out: &mut Vec<std::path::PathBuf>) {
        for entry in std::fs::read_dir(dir).into_iter().flatten().flatten() {
            let path = entry.path();
            if path.is_dir() {
                if !path.ends_with("target") {
                    source_files(&path, out);
                }
            } else if path.extension().is_some_and(|e| e == "rs" || e == "md" || e == "toml") {
                out.push(path);
            }
        }
    }

    #[test]
    fn path_check_finds_original_names_only() {
        for bad in [r"\script\两湖区\巴陵县\a.lua", "maps/巴陵县", "路人_船夫.lua"] {
            assert!(is_original_path(bad), "{bad}");
        }
        for ok in ["唐门", "名称", "maps/ba_lang_huyen", "金/木/水"] {
            assert!(!is_original_path(ok), "{ok}");
        }
    }

    #[test]
    fn code_and_docs_use_new_names_in_paths() {
        let repo = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
        let mut files: Vec<_> = ["DATA.md", "RE.md", "README.md", "TIPS.md", "AGENTS.md"].iter().map(|f| repo.join(f)).collect();
        source_files(&repo.join("bins"), &mut files);
        source_files(&repo.join("crates"), &mut files);
        let mut found = Vec::new();
        for path in files {
            let rel = path.strip_prefix(&repo).unwrap().to_string_lossy().replace('\\', "/");
            if KEEP_ORIGINAL.iter().any(|k| rel.starts_with(k)) {
                continue;
            }
            let text = std::fs::read_to_string(&path).unwrap_or_default();
            for (n, line) in text.lines().enumerate().filter(|(_, l)| has_han(l)) {
                let cut = |c: char| c.is_whitespace() || "\"'`,;:|(){}[]<>*“”（）、，。".contains(c);
                found.extend(line.split(cut).filter(|t| is_original_path(t)).map(|t| format!("{rel}:{}: {t}", n + 1)));
            }
        }
        assert!(found.is_empty(), "đường dẫn còn tên gốc, đổi theo ten_file.tsv:\n{}", found.join("\n"));
    }
}
