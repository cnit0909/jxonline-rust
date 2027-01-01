//! Text coordinates used by the quest journal, independent of rendering or game rules.
use std::ops::Range;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TextCoord {
    pub range: Range<usize>,
    pub x: i32,
    pub y: i32,
}

/// Parenthesized pairs or standalone HUD x/y. Short slash pairs are counters,
/// not travel targets; ranges, decimals, signed values and embedded IDs are excluded.
pub fn coordinates(text: &str) -> Vec<TextCoord> {
    let b = text.as_bytes();
    let mut out = Vec::new();
    let mut i = 0;
    while i < b.len() {
        let start = i;
        let paren = b[i] == b'(';
        if paren {
            i += 1;
            while i < b.len() && b[i] == b' ' {
                i += 1;
            }
        }
        let a = i;
        while i < b.len() && b[i].is_ascii_digit() {
            i += 1;
        }
        if a == i {
            i = start + 1;
            continue;
        }
        let x = text[a..i].parse::<i32>().ok();
        while i < b.len() && b[i] == b' ' {
            i += 1;
        }
        let sep = b.get(i).copied();
        if !matches!(sep, Some(b',' | b'/')) || (!paren && sep != Some(b'/')) {
            i = start + 1;
            continue;
        }
        i += 1;
        while i < b.len() && b[i] == b' ' {
            i += 1;
        }
        let a = i;
        while i < b.len() && b[i].is_ascii_digit() {
            i += 1;
        }
        let y = text[a..i].parse::<i32>().ok();
        if paren {
            while i < b.len() && b[i] == b' ' {
                i += 1;
            }
            if b.get(i) != Some(&b')') {
                i = start + 1;
                continue;
            }
            i += 1;
        }
        let bad_edge = |c: char| c.is_alphanumeric() || matches!(c, '.' | '/' | '-' | '+');
        let right_bad = text[i..].chars().next().is_some_and(|c| {
            c.is_alphanumeric()
                || matches!(c, '/' | '-' | '+')
                || (c == '.' && b.get(i + 1).is_some_and(u8::is_ascii_digit))
        });
        // Parentheses already delimit the pair: map labels need not include
        // a space before them. Bare x/y still needs lexical boundaries.
        let boundary =
            (paren || !text[..start].chars().next_back().is_some_and(bad_edge)) && !right_bad;
        if let (Some(x), Some(y)) = (x, y) {
            let slash = sep == Some(b'/');
            let context = normalize_map(&text[..start]);
            let tail_words: Vec<&str> = context.split_whitespace().rev().take(4).collect();
            let tail = format!(
                " {} ",
                tail_words.into_iter().rev().collect::<Vec<_>>().join(" ")
            );
            let counter = [
                "cap",
                "cap nhiem vu",
                "ti le",
                "ty le",
                "tien do",
                "luyen cong",
                "da giet",
                "da danh",
                "ha guc",
                "tieu diet",
                "hp",
                "mp",
                "sinh luc",
                "noi luc",
            ]
            .iter()
            .any(|s| tail.contains(&format!(" {s} ")));
            if boundary
                && x > 0
                && y > 0
                && x <= 9999
                && y <= 9999
                && (!slash
                    || (x >= 100
                        && y >= 100
                        && !counter
                        && !text[i..].trim_start().starts_with('%')))
            {
                out.push(TextCoord {
                    range: start..i,
                    x,
                    y,
                });
            }
        }
    }
    out
}

pub fn normalize_map(s: &str) -> String {
    let mut out = String::new();
    for c in s.to_lowercase().chars() {
        if ('\u{300}'..='\u{36f}').contains(&c) {
            continue;
        }
        let c = match c {
            'à' | 'á' | 'ả' | 'ã' | 'ạ' | 'ă' | 'ằ' | 'ắ' | 'ẳ' | 'ẵ' | 'ặ' | 'â' | 'ầ' | 'ấ'
            | 'ẩ' | 'ẫ' | 'ậ' => 'a',
            'è' | 'é' | 'ẻ' | 'ẽ' | 'ẹ' | 'ê' | 'ề' | 'ế' | 'ể' | 'ễ' | 'ệ' => {
                'e'
            }
            'ì' | 'í' | 'ỉ' | 'ĩ' | 'ị' => 'i',
            'ò' | 'ó' | 'ỏ' | 'õ' | 'ọ' | 'ô' | 'ồ' | 'ố' | 'ổ' | 'ỗ' | 'ộ' | 'ơ' | 'ờ' | 'ớ'
            | 'ở' | 'ỡ' | 'ợ' => 'o',
            'ù' | 'ú' | 'ủ' | 'ũ' | 'ụ' | 'ư' | 'ừ' | 'ứ' | 'ử' | 'ữ' | 'ự' => {
                'u'
            }
            'ỳ' | 'ý' | 'ỷ' | 'ỹ' | 'ỵ' => 'y',
            'đ' => 'd',
            c => c,
        };
        if c.is_alphanumeric() {
            out.push(c);
        } else if !out.ends_with(' ') {
            out.push(' ');
        }
    }
    out.trim().to_string()
}

/// Extracts a floor number from phrases like `"tầng hầm thứ 3 của "` or `"tầng 3 "` right
/// before a matched map name.
fn floor_before(head: &str) -> Option<String> {
    let words: Vec<&str> = head.split_whitespace().collect();
    // "... tang ham thu 3 cua" / "... tang ham thu 3"
    // "... tang 3 cua" / "... tang 3"
    let trimmed = words
        .strip_suffix(&["cua"])
        .unwrap_or(&words);
    if let Some(last) = trimmed.last() {
        if last.chars().all(|c| c.is_ascii_digit()) && !last.is_empty() {
            let prefix = &trimmed[..trimmed.len() - 1];
            if prefix.ends_with(&["tang"])
                || prefix.ends_with(&["tang", "thu"])
                || prefix.ends_with(&["tang", "ham"])
                || prefix.ends_with(&["tang", "ham", "thu"])
            {
                return Some((*last).to_string());
            }
        }
    }
    None
}

/// Normalizes a map name list once for repeated lookups in hot paths like `protocol_lines`.
pub fn normalize_map_names(names: &[(i32, String)]) -> Vec<(i32, String)> {
    let mut out = Vec::with_capacity(names.len());
    for (id, name) in names {
        let norm = normalize_map(name);
        if norm.is_empty() {
            continue;
        }
        out.push((*id, norm.clone()));
        // Handle Vietnamese word-order flips for cave names ("Kim Quang động" <-> "Động Kim Quang").
        if let Some(stem) = norm.strip_suffix(" dong") {
            if !stem.is_empty() {
                out.push((*id, format!("dong {stem}")));
            }
        } else if let Some(stem) = norm.strip_prefix("dong ") {
            if !stem.is_empty() {
                out.push((*id, format!("{stem} dong")));
            }
        }
    }
    out
}

/// Whether `text` right before a coordinate names a location or indoor floor/room that must not
/// silently fall back to the player's current map.
pub fn has_place_hint(text: &str) -> bool {
    let lower = format!(" {} ", text.to_lowercase());
    if lower.contains(" động ") || lower.contains(" động(") {
        return true;
    }
    let norm = format!(" {} ", normalize_map(text));
    [
        " ban do ",
        " tang ham ",
        " tang ",
        " tien dien ",
        " tam cung ",
        " chinh dien ",
        " hau dien ",
        " dai dien ",
        " mat that ",
        " hau vien ",
        " noi dien ",
        " thuong dien ",
        " dia cung ",
    ]
    .iter()
    .any(|kw| norm.contains(kw))
}

/// The nearest preceding map name wins (the outdoor map after
/// the colon in an indoor doorway label). Subsequent comma-separated points
/// inherit it. Unknown named destinations stay unknown rather than becoming local.
pub fn map_before(text: &str, at: usize, names: &[(i32, String)]) -> Option<i32> {
    let normalized = normalize_map_names(names);
    map_before_normalized(text, at, &normalized)
}

/// Same as [`map_before`], taking names already normalized with [`normalize_map_names`].
pub fn map_before_normalized(
    text: &str,
    at: usize,
    normalized_names: &[(i32, String)],
) -> Option<i32> {
    let before = &text[..at];
    let has_cua_vao = format!(" {} ", normalize_map(before)).contains(" cua vao ");
    let scope = if has_cua_vao {
        // When formatted as "Cửa vào <indoor>: <outdoor> (x, y)", only the
        // outdoor side after ':' identifies the map containing the coordinates.
        // Never fall back to the indoor name when the outdoor label is unknown.
        if let Some((heading, outdoor)) = before.rsplit_once(':') {
            if format!(" {} ", normalize_map(heading)).contains(" cua vao ") {
                outdoor
            } else {
                before
            }
        } else {
            before
        }
    } else {
        before
    };
    let prefix = normalize_map(scope);
    let mut matches = Vec::new();
    for (id, name) in normalized_names {
        if name.is_empty() {
            continue;
        }
        for (pos, _) in prefix.match_indices(name.as_str()) {
            let end = pos + name.len();
            if (pos == 0 || prefix.as_bytes()[pos - 1] == b' ')
                && (end == prefix.len() || prefix.as_bytes()[end] == b' ')
            {
                matches.push((pos, name.len(), *id));
            }
        }
    }
    // Without a colon after "cửa vào", exclude only map names standing directly
    // after "cửa vào" (and any sub-matches inside them), so later or earlier
    // outer map names in the sentence still resolve normally.
    let doorway_spans: Vec<(usize, usize)> = matches
        .iter()
        .filter(|&&(pos, _, _)| {
            let head = prefix[..pos].trim_end();
            head == "cua vao" || head.ends_with(" cua vao")
        })
        .map(|&(pos, len, _)| (pos, pos + len))
        .collect();
    if !doorway_spans.is_empty() {
        matches.retain(|&(pos, len, _)| {
            let end = pos + len;
            !doorway_spans
                .iter()
                .any(|&(d_start, d_end)| pos >= d_start && end <= d_end)
        });
    }
    matches.sort_unstable_by_key(|&(pos, len, _)| std::cmp::Reverse((pos + len, len)));
    let &(pos, len, id) = matches.first()?;
    if matches
        .iter()
        .any(|&(p, l, w)| p == pos && l == len && w != id)
    {
        return None;
    }
    // If a floor qualifier directly precedes the matched map name
    // (e.g. "Tại tầng hầm thứ 3 của Thiên Nhẫn giáo gặp ... (213, 201)"),
    // match "<name> tang <N>" uniquely instead of returning the outer map.
    let head = prefix[..pos].trim_end();
    if let Some(floor) = floor_before(head) {
        let base_name = &prefix[pos..pos + len];
        let want = format!("{base_name} tang {floor}");
        let mut floor_ids: Vec<i32> = normalized_names
            .iter()
            .filter(|(wid, n)| *wid != id && n == &want)
            .map(|(wid, _)| *wid)
            .collect();
        floor_ids.sort_unstable();
        floor_ids.dedup();
        return match floor_ids.as_slice() {
            [fid] => Some(*fid),
            _ => None,
        };
    }
    Some(id)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn formats_boundaries_and_counters() {
        let s = "Bạch Thủy Động (182, 195), (190,204); 203/198; 0/5 3/10 10/20 168-176 50/100% cấp 100/200 foo203/198 (1,2)";
        assert_eq!(
            coordinates(s)
                .iter()
                .map(|p| (p.x, p.y))
                .collect::<Vec<_>>(),
            [(182, 195), (190, 204), (203, 198), (1, 2)]
        );
        assert_eq!(coordinates("Đi tới (213,189). Sau đó 203/198.").len(), 2);
        for s in [
            "(-182,195)",
            "( -182,195)",
            "(182,195",
            "(2147483648,195)",
            "12.203/198",
            "203/198/199",
        ] {
            assert!(coordinates(s).is_empty(), "{s}");
        }
        assert_eq!(
            coordinates("Tại đại sảnh ( 508, 322) , gặp Đường Cừu")
                .iter()
                .map(|p| (p.x, p.y))
                .collect::<Vec<_>>(),
            [(508, 322)]
        );
        assert_eq!(
            coordinates("Gặp Đường Bất Nhiễm ở từ đường ( 514, 318)")
                .iter()
                .map(|p| (p.x, p.y))
                .collect::<Vec<_>>(),
            [(514, 318)]
        );
    }
    #[test]
    fn attached_parentheses_and_overlapping_map_names() {
        assert_eq!(coordinates("Võ Đang Phái(210,195)").len(), 1);
        let names = vec![(81, "Võ Đang Sơn".into()), (999, "Sơn".into())];
        let text = "Võ Đang Sơn (210,195)";
        assert_eq!(map_before(text, text.find('(').unwrap(), &names), Some(81));
    }

    #[test]
    fn doorway_with_unknown_outdoor_map_does_not_target_indoor_world() {
        let names = vec![(84, "Tử Tiêu Đại Điện".into())];
        let text = "Cửa vào Tử Tiêu Đại Điện: Ngoại thành chưa có tên (210,195)";
        assert_eq!(map_before(text, text.find('(').unwrap(), &names), None);
        let text = "Vị trí: Cửa vào Tử Tiêu Đại Điện: Ngoại thành chưa có tên (210,195)";
        assert_eq!(map_before(text, text.find('(').unwrap(), &names), None);
        let text = "Vị trí: Cửa vào Tử Tiêu Đại Điện(210,195)";
        assert_eq!(map_before(text, text.find('(').unwrap(), &names), None);
        let text = "Cửa vào Tử Tiêu Đại Điện(210,195)";
        assert_eq!(map_before(text, text.find('(').unwrap(), &names), None);
    }

    #[test]
    fn slash_counters_are_ignored_while_real_slash_coords_pass() {
        for s in [
            "Đánh Mộc Cọc luyện công (32/50)",
            "Đánh Bao Cát luyện công (40/50)",
            "Đánh Mộc Nhân luyện công (49/50)",
            "Đã giết 45/100 quái",
            "Đã giết 120/200 quái",
            "Đã giết sơn tặc 120/200",
        ] {
            assert!(coordinates(s).is_empty(), "should ignore counter: {s}");
        }
        assert_eq!(
            coordinates("tại Động Kim Quang (197/194) và (119/243)")
                .iter()
                .map(|p| (p.x, p.y))
                .collect::<Vec<_>>(),
            [(197, 194), (119, 243)]
        );
    }

    #[test]
    fn cave_word_order_and_room_qualifiers() {
        let names = vec![
            (41, "Phục Ngưu Sơn Tây".into()),
            (42, "Thiên Tâm động".into()),
            (45, "Thiên Nhẫn giáo".into()),
            (49, "Thiên Nhẫn Giáo tầng 3".into()),
            (59, "Thiên Vương bang".into()),
            (60, "Tiền điện".into()),
            (78, "Tương Dương".into()),
            (79, "Mật đạo Nha môn Tương Dương".into()),
            (194, "Kim Quang động".into()),
        ];
        let cave = "bọn Sơn Phỉ tại Động Kim Quang (197/194)";
        assert_eq!(map_before(cave, cave.find('(').unwrap(), &names), Some(194));
        assert!(has_place_hint("tại Động Chưa Có Tên "));
        assert!(!has_place_hint("Gặp Dã Tẩu tại "));
        assert!(!has_place_hint("phía Đông "));
        assert!(!has_place_hint("đồng bọn "));

        // (201, 198) and (223, 196) are the outdoor doorway coordinates on map 59.
        let front = "Tại tiền điện Thiên Vương bang (201, 198) gặp Vương Hựu";
        assert_eq!(map_before(front, front.find('(').unwrap(), &names), Some(59));

        let bed = "Tại Tẩm cung Thiên Vương bang (223, 196)";
        assert_eq!(map_before(bed, bed.find('(').unwrap(), &names), Some(59));

        // "cửa vào" without ':' only excludes map names right after "cửa vào",
        // preserving outer map names later or earlier in the sentence.
        let yanghu = "Tại cửa vào điện Đông Thiên của Thiên Vương bang gặp Dương Hồ (218, 198)";
        assert_eq!(map_before(yanghu, yanghu.find('(').unwrap(), &names), Some(59));

        let front_door = "Tại cửa vào Tiền điện của Thiên Vương bang (201, 198)";
        assert_eq!(
            map_before(front_door, front_door.find('(').unwrap(), &names),
            Some(59)
        );

        let wudang90 = "Phục Ngưu Sơn Tây: cửa vào Thiên Tâm động (190, 200)";
        assert_eq!(
            map_before(wudang90, wudang90.find('(').unwrap(), &names),
            Some(41)
        );

        let sub_door = "Cửa vào Mật đạo Nha môn Tương Dương(210,195)";
        assert_eq!(
            map_before(sub_door, sub_door.find('(').unwrap(), &names),
            None
        );

        // Underground floor qualifier resolves to the matching floor map (49), not outer map (45).
        let floor3 = "Tại tầng hầm thứ 3 của Thiên Nhẫn giáo gặp Hoàn Nhan Tuyết Y (213, 201)";
        assert_eq!(map_before(floor3, floor3.find('(').unwrap(), &names), Some(49));
        let floor9 = "Tại tầng hầm thứ 9 của Thiên Nhẫn giáo gặp NPC (213, 201)";
        assert_eq!(map_before(floor9, floor9.find('(').unwrap(), &names), None);

        // Earlier "cấp" far from the coordinate must not reject a real slash coordinate.
        assert_eq!(
            coordinates("Nhiệm vụ cấp 20: đến Ba Lăng huyện (203/198)")
                .iter()
                .map(|p| (p.x, p.y))
                .collect::<Vec<_>>(),
            [(203, 198)]
        );
    }

    #[test]
    fn doorway_uses_map_after_colon_and_normalizes_names() {
        let names = vec![(81, "Võ Đang Phái".into()), (84, "Tử Tiêu Đại Điện".into())];
        let s = "Cửa vào Tử Tiêu Đại Điện: VO DANG PHAI (210, 195)";
        assert_eq!(map_before(s, s.find('(').unwrap(), &names), Some(81));
        let s = "Tử Tiêu Đại Điện (210,195)";
        assert_eq!(map_before(s, s.find('(').unwrap(), &names), Some(84));
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Waypoint {
    pub world: i32,
    pub x: i32,
    pub y: i32,
}

pub fn mapped_coordinates(text: &str, names: &[(i32, String)]) -> Vec<(TextCoord, Option<i32>)> {
    let normalized = normalize_map_names(names);
    mapped_coordinates_normalized(text, &normalized)
}

pub fn mapped_coordinates_normalized(
    text: &str,
    normalized_names: &[(i32, String)],
) -> Vec<(TextCoord, Option<i32>)> {
    let mut end = 0;
    let mut last_map = None;
    coordinates(text)
        .into_iter()
        .map(|point| {
            let between = &text[end..point.range.start];
            let map = map_before_normalized(between, between.len(), normalized_names).or_else(
                || {
                    let normalized = normalize_map(between);
                    (normalized.is_empty() || normalized == "va")
                        .then_some(last_map)
                        .flatten()
                },
            );
            last_map = map;
            end = point.range.end;
            (point, map)
        })
        .collect()
}

pub fn parse_waypoints(s: &str) -> Vec<Waypoint> {
    s.split(';')
        .filter_map(|p| {
            let (w, xy) = p.split_once(':')?;
            let (x, y) = xy.split_once(',')?;
            let p = Waypoint {
                world: w.parse().ok()?,
                x: x.parse().ok()?,
                y: y.parse().ok()?,
            };
            (p.world > 0 && p.x > 0 && p.x <= 9999 && p.y > 0 && p.y <= 9999).then_some(p)
        })
        .collect()
}

#[cfg(test)]
mod metadata_tests {
    use super::*;
    #[test]
    fn inherits_only_coordinate_lists_and_selects_nearest_map() {
        let names = vec![
            (81, "Võ Đang Phái".into()),
            (84, "Tử Tiêu Đại Điện".into()),
            (90, "Phục Ngưu Sơn Đông".into()),
        ];
        let points=mapped_coordinates("Cửa vào Tử Tiêu Đại Điện: Võ Đang Phái (210,195), (212,196); Phục Ngưu Sơn Đông gặp quái (227,216)",&names);
        assert_eq!(
            points.iter().map(|(_, w)| *w).collect::<Vec<_>>(),
            [Some(81), Some(81), Some(90)]
        );
        let mut ambiguous = names;
        ambiguous.push((999, "Võ Đang Phái".into()));
        assert_eq!(
            map_before("Võ Đang Phái", "Võ Đang Phái".len(), &ambiguous),
            None
        );
        assert_eq!(
            parse_waypoints("81:210,195;0:1,1;1:0,2;-1:5,6;bad;90:227,216").len(),
            2
        );
    }
}
