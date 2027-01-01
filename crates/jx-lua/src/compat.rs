//! Lua 4 compatibility prelude and source rewriter for Lua 5.4.

/// Pure Lua 4 -> Lua 5.4 standard-library and bitwise/date compatibility shims.
pub const LUA4_PRELUDE: &str = r#"
strfind = string.find
strsub = string.sub
strlen = string.len
strlower = string.lower
strupper = string.upper
gsub = string.gsub
format = string.format
getglobal = function(k) return _G[k] end
date = os.date
floor = math.floor
ceil = math.ceil
abs = math.abs
mod = math.fmod
random = math.random
Random = function(n)
    if not n or n <= 0 then return 0 end
    return math.random(0, math.floor(n) - 1)
end
getn = function(t) return t and #t or 0 end
tinsert = table.insert
tremove = table.remove
sort = table.sort
unpack = table.unpack
call = function(f, t)
    t = t or {}
    return f(table.unpack(t, 1, t.n or #t))
end
FALSE = function(v) return v == 0 or v == nil end
TRUE = function(v) return v ~= 0 and v ~= nil end
FormatTime2Number = function(ts) return tonumber(os.date("%Y%m%d%H%M", ts or os.time())) or 0 end
FormatTime2Date = function(ts) return tonumber(os.date("%Y%m%d", ts or os.time())) or 0 end
GetLocalDate = function(fmt) return os.date(fmt or "%Y%m%d%H%M") end
GetByte = function(val, idx)
    val = math.floor(val or 0)
    idx = math.floor(idx or 1)
    if idx < 1 or idx > 4 then return 0 end
    return (val >> ((idx - 1) * 8)) & 0xFF
end
SetByte = function(val, idx, b)
    val = math.floor(val or 0)
    idx = math.floor(idx or 1)
    b = math.floor(b or 0) & 0xFF
    if idx < 1 or idx > 4 then return val end
    local shift = (idx - 1) * 8
    local mask = ~(0xFF << shift)
    return (val & mask) | (b << shift)
end
GetBit = function(val, idx)
    val = math.floor(val or 0)
    idx = math.floor(idx or 1)
    if idx < 1 or idx > 32 then return 0 end
    return (val >> (idx - 1)) & 1
end
SetBit = function(val, idx, b)
    val = math.floor(val or 0)
    idx = math.floor(idx or 1)
    if idx < 1 or idx > 32 then return val end
    local bit = 1 << (idx - 1)
    if b and b ~= 0 then
        return val | bit
    else
        return val & (~bit)
    end
end
"#;

pub fn lua4_compat_source(src: &str) -> String {
    let bytes = src.as_bytes();
    let mut out = String::with_capacity(src.len() + 32);
    let mut i = 0;
    while i < bytes.len() {
        if let Some(next) = skip_lua_trivia(bytes, i) {
            out.push_str(&src[i..next]);
            i = next;
            continue;
        }
        if bytes[i] == b'/' && bytes.get(i + 1) == Some(&b'*') {
            let next = skip_lua4_block_comment(bytes, i);
            out.push_str("--[[");
            out.push_str(&src[i + 2..next.saturating_sub(2).max(i + 2)]);
            out.push_str("]]");
            i = next;
            continue;
        }
        if bytes[i] == b'%' && lua4_upvalue_at(bytes, i) {
            i += 1;
            continue;
        }
        if is_lua_keyword_at(bytes, i, b"function") {
            if let Some((rewritten, next)) = rewrite_lua4_vararg_function(src, i) {
                out.push_str(&rewritten);
                i = next;
                continue;
            }
        }
        if is_lua_keyword_at(bytes, i, b"for") {
            if let Some((rewritten, next)) = rewrite_lua4_forin(src, i) {
                out.push_str(&rewritten);
                i = next;
                continue;
            }
        }
        if bytes[i] == b'%' && lua4_upvalue_at(bytes, i) {
            i += 1;
            continue;
        }
        let ch = src[i..].chars().next().unwrap();
        out.push(ch);
        i += ch.len_utf8();
    }
    out
}

fn skip_lua_trivia(bytes: &[u8], i: usize) -> Option<usize> {
    if i >= bytes.len() {
        return None;
    }
    if bytes[i] == b'-' && bytes.get(i + 1) == Some(&b'-') {
        if let Some(end) = skip_lua_long_bracket(bytes, i + 2) {
            return Some(end);
        }
        let mut j = i + 2;
        while j < bytes.len() && bytes[j] != b'\n' {
            j += 1;
        }
        return Some(j);
    }
    if bytes[i] == b'\'' || bytes[i] == b'"' {
        return Some(skip_lua_quoted(bytes, i));
    }
    if bytes[i] == b'[' {
        return skip_lua_long_bracket(bytes, i);
    }
    None
}

fn skip_lua_quoted(bytes: &[u8], start: usize) -> usize {
    let quote = bytes[start];
    let mut i = start + 1;
    while i < bytes.len() {
        if bytes[i] == b'\\' {
            i = (i + 2).min(bytes.len());
            continue;
        }
        if bytes[i] == quote {
            return i + 1;
        }
        i += 1;
    }
    bytes.len()
}

fn skip_lua4_block_comment(bytes: &[u8], start: usize) -> usize {
    let mut i = start + 2;
    while i + 1 < bytes.len() {
        if bytes[i] == b'*' && bytes[i + 1] == b'/' {
            return i + 2;
        }
        i += 1;
    }
    bytes.len()
}

fn rewrite_lua4_vararg_function(src: &str, fn_at: usize) -> Option<(String, usize)> {
    let bytes = src.as_bytes();
    let mut i = skip_lua_ws_and_comments(bytes, fn_at + 8);
    // Optional function name, including method syntax `Class:method`.
    if let Some(name_end) = read_lua_name(bytes, i) {
        i = name_end;
        if bytes.get(i) == Some(&b'.') || bytes.get(i) == Some(&b':') {
            i += 1;
            i = read_lua_name(bytes, i)?;
        }
        i = skip_lua_ws_and_comments(bytes, i);
    }
    if bytes.get(i) != Some(&b'(') {
        return None;
    }
    let params_start = i;
    let mut depth = 0i32;
    while i < bytes.len() {
        if let Some(next) = skip_lua_trivia(bytes, i) {
            i = next;
            continue;
        }
        match bytes[i] {
            b'(' => depth += 1,
            b')' => {
                depth -= 1;
                if depth == 0 {
                    let params = &src[params_start + 1..i];
                    if !params.contains("...") {
                        return None;
                    }
                    let mut rewritten = String::new();
                    rewritten.push_str(&src[fn_at..=i]);
                    rewritten.push_str(" local arg={...}; arg.n=#arg; ");
                    return Some((rewritten, i + 1));
                }
            }
            _ => {}
        }
        i += 1;
    }
    None
}

fn skip_lua_long_bracket(bytes: &[u8], start: usize) -> Option<usize> {
    if bytes.get(start) != Some(&b'[') {
        return None;
    }
    let mut i = start + 1;
    let mut eq = 0;
    while bytes.get(i) == Some(&b'=') {
        eq += 1;
        i += 1;
    }
    if bytes.get(i) != Some(&b'[') {
        return None;
    }
    i += 1;
    while i < bytes.len() {
        if bytes[i] == b']' {
            let mut j = i + 1;
            let mut close_eq = 0;
            while bytes.get(j) == Some(&b'=') {
                close_eq += 1;
                j += 1;
            }
            if close_eq == eq && bytes.get(j) == Some(&b']') {
                return Some(j + 1);
            }
        }
        i += 1;
    }
    Some(bytes.len())
}

fn is_lua_ident_byte(b: u8) -> bool {
    b.is_ascii_alphanumeric() || b == b'_'
}

fn is_lua_keyword_at(bytes: &[u8], i: usize, kw: &[u8]) -> bool {
    if i + kw.len() > bytes.len() || &bytes[i..i + kw.len()] != kw {
        return false;
    }
    let before_ok = i == 0 || !is_lua_ident_byte(bytes[i - 1]);
    let after_ok = i + kw.len() == bytes.len() || !is_lua_ident_byte(bytes[i + kw.len()]);
    before_ok && after_ok
}

fn skip_lua_ws_and_comments(bytes: &[u8], mut i: usize) -> usize {
    loop {
        while i < bytes.len() && bytes[i].is_ascii_whitespace() {
            i += 1;
        }
        if bytes.get(i) == Some(&b'-') && bytes.get(i + 1) == Some(&b'-') {
            i = skip_lua_trivia(bytes, i).unwrap_or(bytes.len());
            continue;
        }
        return i;
    }
}

fn read_lua_name(bytes: &[u8], i: usize) -> Option<usize> {
    if i >= bytes.len() || !(bytes[i].is_ascii_alphabetic() || bytes[i] == b'_') {
        return None;
    }
    let mut j = i + 1;
    while j < bytes.len() && is_lua_ident_byte(bytes[j]) {
        j += 1;
    }
    Some(j)
}

fn rewrite_lua4_forin(src: &str, for_at: usize) -> Option<(String, usize)> {
    let bytes = src.as_bytes();
    let mut i = skip_lua_ws_and_comments(bytes, for_at + 3);
    let name_end = read_lua_name(bytes, i)?;
    i = skip_lua_ws_and_comments(bytes, name_end);
    let mut saw_comma = false;
    while bytes.get(i) == Some(&b',') {
        saw_comma = true;
        i = skip_lua_ws_and_comments(bytes, i + 1);
        i = read_lua_name(bytes, i)?;
        i = skip_lua_ws_and_comments(bytes, i);
    }
    if !saw_comma || !is_lua_keyword_at(bytes, i, b"in") {
        return None;
    }
    let expr_start = skip_lua_ws_and_comments(bytes, i + 2);
    let (expr_end, do_end) = find_lua_forin_do(bytes, expr_start)?;
    let expr = src[expr_start..expr_end].trim();
    let expr = expr.strip_prefix('%').unwrap_or(expr).trim();
    if expr.is_empty() || lua5_forin_expr(expr) {
        return None;
    }
    let mut rewritten = String::new();
    rewritten.push_str(&src[for_at..expr_start]);
    rewritten.push_str("pairs(");
    rewritten.push_str(expr);
    rewritten.push_str(") ");
    rewritten.push_str(&src[expr_end..do_end]);
    Some((rewritten, do_end))
}

fn find_lua_forin_do(bytes: &[u8], start: usize) -> Option<(usize, usize)> {
    let mut i = start;
    let mut depth = 0i32;
    while i < bytes.len() {
        if let Some(next) = skip_lua_trivia(bytes, i) {
            i = next;
            continue;
        }
        match bytes[i] {
            b'(' | b'{' | b'[' => {
                depth += 1;
                i += 1;
            }
            b')' | b'}' | b']' => {
                depth -= 1;
                i += 1;
            }
            _ if depth == 0 && is_lua_keyword_at(bytes, i, b"do") => {
                return Some((i, i + 2));
            }
            _ => i += 1,
        }
    }
    None
}

fn lua4_upvalue_at(bytes: &[u8], i: usize) -> bool {
    if bytes.get(i) != Some(&b'%') || read_lua_name(bytes, i + 1).is_none() {
        return false;
    }
    let mut j = i;
    while j > 0 && bytes[j - 1].is_ascii_whitespace() {
        j -= 1;
    }
    if j == 0 {
        return true;
    }
    let prev = bytes[j - 1];
    if prev == b')' || prev == b']' || prev == b'}' || prev.is_ascii_digit() {
        return false;
    }
    if is_lua_ident_byte(prev) {
        let mut start = j - 1;
        while start > 0 && is_lua_ident_byte(bytes[start - 1]) {
            start -= 1;
        }
        let word = &bytes[start..j];
        return matches!(
            word,
            b"and" | b"or" | b"not" | b"return" | b"then" | b"do" | b"else" | b"elseif"
                | b"until" | b"in" | b"if" | b"while" | b"repeat" | b"local" | b"function"
        );
    }
    true
}

fn lua5_forin_expr(expr: &str) -> bool {
    let bytes = expr.as_bytes();
    let mut depth = 0i32;
    let mut i = 0;
    while i < bytes.len() {
        if let Some(next) = skip_lua_trivia(bytes, i) {
            i = next;
            continue;
        }
        match bytes[i] {
            b'(' | b'{' | b'[' => depth += 1,
            b')' | b'}' | b']' => depth -= 1,
            b',' if depth == 0 => return true,
            _ => {}
        }
        i += 1;
    }
    let trimmed = expr.trim_start();
    for name in ["pairs", "ipairs", "next"] {
        if let Some(rest) = trimmed.strip_prefix(name) {
            let rest = rest.trim_start();
            if rest.starts_with('(') || rest.is_empty() || rest.starts_with(',') {
                return true;
            }
        }
    }
    false
}

