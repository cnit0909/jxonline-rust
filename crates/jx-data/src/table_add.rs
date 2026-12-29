//! Adds the rows of a pack to a table of the lower layers, so that a pack does not need a copy of
//! the whole table.

use crate::text::decode_text_utf8_first;

/// The kinds of files that can take more rows.
pub(crate) fn can_add_to(path: &str) -> bool {
    path.ends_with(".txt") || path.ends_with(".ini")
}

/// `lower` with the rows of `upper`. `path` tells the kind of the table. The answer is UTF-8 with
/// a BOM, because some readers take a file without it as GBK.
pub fn add_rows(path: &str, lower: &[u8], upper: &[u8]) -> Result<Vec<u8>, String> {
    let (lower, upper) = (decode_text_utf8_first(lower), decode_text_utf8_first(upper));
    let text = if path.to_ascii_lowercase().ends_with(".ini") {
        add_keys(&lower, &upper)
    } else {
        add_lines(&lower, &upper).map_err(|err| format!("{path}: {err}"))?
    };
    Ok([b"\xef\xbb\xbf", text.as_bytes()].concat())
}

/// The new rows come last, so that the numbers of the old rows stay. Each cell goes under the
/// column with the same name.
fn add_lines(lower: &str, upper: &str) -> Result<String, String> {
    let lower = lower.trim_end_matches(['\r', '\n']);
    let columns = |table: &str| -> Vec<String> {
        table.lines().next().unwrap_or("").split('\t').map(|name| name.trim().to_ascii_lowercase()).collect()
    };
    let (old, new) = (columns(lower), columns(upper));
    if let Some(name) = new.iter().find(|name| !old.contains(name)) {
        return Err(format!("the table has no column {name}"));
    }
    let places: Vec<Option<usize>> = old.iter().map(|name| new.iter().position(|other| other == name)).collect();
    let mut text = lower.to_string();
    for row in upper.lines().skip(1).filter(|row| !row.is_empty()) {
        let cells: Vec<&str> = row.split('\t').collect();
        let cells = places.iter().map(|place| place.and_then(|place| cells.get(place)).copied().unwrap_or(""));
        text.push_str("\r\n");
        text.push_str(&cells.collect::<Vec<_>>().join("\t"));
    }
    text.push_str("\r\n");
    Ok(text)
}

/// A key goes into the section with the same name. A key that is there already gets the new value.
fn add_keys(lower: &str, upper: &str) -> String {
    let mut lines: Vec<String> = lower.trim_end().lines().map(str::to_string).collect();
    let mut section = None;
    for line in upper.lines().map(str::trim).filter(|line| !line.is_empty() && !line.starts_with([';', '#'])) {
        if section_name(line).is_some() {
            section = Some(line);
            if find_section(&lines, line).is_none() {
                lines.push(line.to_string());
            }
            continue;
        }
        let Some(key) = key_name(line) else { continue };
        let start = section.and_then(|section| find_section(&lines, section)).map_or(0, |head| head + 1);
        let end = (start..lines.len()).find(|&at| section_name(&lines[at]).is_some()).unwrap_or(lines.len());
        match (start..end).find(|&at| key_name(&lines[at]).is_some_and(|old| old.eq_ignore_ascii_case(key))) {
            Some(at) => lines[at] = line.to_string(),
            None => lines.insert(end, line.to_string()),
        }
    }
    lines.join("\r\n") + "\r\n"
}

fn section_name(line: &str) -> Option<&str> {
    line.trim().strip_prefix('[')?.strip_suffix(']').map(str::trim)
}

fn find_section(lines: &[String], head: &str) -> Option<usize> {
    let name = section_name(head)?;
    lines.iter().position(|line| section_name(line).is_some_and(|other| other.eq_ignore_ascii_case(name)))
}

fn key_name(line: &str) -> Option<&str> {
    let line = line.trim();
    if line.starts_with([';', '#']) {
        return None;
    }
    line.split_once('=').map(|(key, _)| key.trim())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{encode_gbk, IniFile, TabFile};

    fn text(bytes: Vec<u8>) -> String {
        decode_text_utf8_first(&bytes)
    }

    #[test]
    fn new_rows_come_last_under_the_columns_of_the_table() {
        let lower = encode_gbk("Name\tKind\t类型\r\nA\t0\t巴陵县\r\n\r\n");
        let table = text(add_rows("a.TXT", &lower, "类型\tname\n1\tHeo rừng\n\n2\tCọc\n".as_bytes()).unwrap());
        assert_eq!(table, "Name\tKind\t类型\r\nA\t0\t巴陵县\r\nHeo rừng\t\t1\r\nCọc\t\t2\r\n");
        assert_eq!(TabFile::parse(&table).get(3, "Name"), Some("Heo rừng"));
        let error = add_rows("a.txt", &lower, b"Name\tSpeed\nB\t4\n").unwrap_err();
        assert_eq!(error, "a.txt: the table has no column speed");
    }

    #[test]
    fn new_keys_go_into_their_section() {
        let lower = "[List]\r\n1=a\r\n2=b\r\n\r\n[Other]\r\n1=x\r\n";
        let file = text(add_rows("a.ini", lower.as_bytes(), b"[list]\n900=new\n2=c\n; note\n[Third]\n1=y\n").unwrap());
        assert_eq!(file.matches('[').count(), 3, "{file}");
        let ini = IniFile::parse(&file);
        let get = |section, key| ini.get(section, key);
        assert_eq!([get("List", "1"), get("List", "2"), get("List", "900")], [Some("a"), Some("c"), Some("new")]);
        assert_eq!([get("Other", "1"), get("Other", "900"), get("Third", "1")], [Some("x"), None, Some("y")]);
    }
}
