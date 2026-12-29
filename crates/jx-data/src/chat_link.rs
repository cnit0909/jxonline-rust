//! Encoding used only in server-authenticated item chat events.
pub fn hex_encode(s: &str) -> String {
    use std::fmt::Write;
    let mut out = String::with_capacity(s.len() * 2);
    for b in s.bytes() {
        write!(&mut out, "{b:02x}").unwrap();
    }
    out
}

pub fn hex_decode(s: &str) -> Option<String> {
    if s.len() % 2 != 0 || !s.is_ascii() {
        return None;
    }
    let bytes: Option<Vec<u8>> = (0..s.len())
        .step_by(2)
        .map(|i| u8::from_str_radix(&s[i..i + 2], 16).ok())
        .collect();
    String::from_utf8(bytes?).ok()
}

/// Attach the server-observed equipment slot to an item snapshot.
pub fn item_snapshot(fields: &str, worn: Option<usize>) -> String {
    let slot = worn.map_or_else(|| "bag".to_string(), |n| n.to_string());
    format!("{slot}|{fields}")
}

pub fn parse_item_snapshot(snapshot: &str) -> Option<(Option<usize>, &str)> {
    let (slot, fields) = snapshot.split_once('|')?;
    let worn = if slot == "bag" { None } else { Some(slot.parse().ok()?) };
    (!fields.is_empty()).then_some((worn, fields))
}

/// Decode alternating UTF-8 text and item IDs. Item details are never accepted from clients.
pub fn split_draft(s: &str) -> Option<Vec<(String, Option<u32>)>> {
    let chunks: Vec<_> = s.split('.').collect();
    if chunks.len() < 3 || chunks.len() % 2 == 0 || chunks.len() > 33 {
        return None;
    }
    let decode_text = |s: &str| {
        let text = hex_decode(s)?;
        (!text.chars().any(char::is_control)).then_some(text)
    };
    let mut parts = Vec::new();
    for pair in chunks[..chunks.len() - 1].chunks_exact(2) {
        parts.push((decode_text(pair[0])?, Some(pair[1].parse().ok()?)));
    }
    parts.push((decode_text(chunks[chunks.len() - 1])?, None));
    Some(parts)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn round_trip_and_reject_bad_links() {
        let s = "kiếm ⚔";
        assert_eq!(hex_decode(&hex_encode(s)).as_deref(), Some(s));
        assert!(hex_decode("ff").is_none());
        assert!(hex_decode("0").is_none());
        assert_eq!(parse_item_snapshot(&item_snapshot("fields", Some(3))), Some((Some(3), "fields")));
        assert_eq!(parse_item_snapshot(&item_snapshot("fields", None)), Some((None, "fields")));
        assert!(parse_item_snapshot("invalid|fields").is_none());
        assert!(split_draft("~{bad}~").is_none());
        assert!(split_draft("0a.42.").is_none());
        assert_eq!(
            split_draft("61.42.62").unwrap(),
            vec![("a".into(), Some(42)), ("b".into(), None)]
        );
    }
}
