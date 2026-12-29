//! Evaluates skill `LvlSetScript` (`GetSkillLevelData(setting, data, level)`) via Lua 5.4.

use std::collections::HashMap;
use std::ffi::{c_char, c_int, c_void, CStr, CString};
use std::path::PathBuf;
use std::ptr;
use std::sync::{LazyLock, Mutex};

use jx_data::DataRoot;
use jx_lua::compat::{lua4_compat_source, LUA4_PRELUDE};

const LUA_TNUMBER: c_int = 3;
const LUA_TSTRING: c_int = 4;
const LUA_TFUNCTION: c_int = 6;
const LUA_GLOBALSINDEX_NEW_API: c_int = 0;

extern "C" {
    fn luaL_newstate() -> *mut c_void;
    fn luaL_openlibs(l: *mut c_void);
    fn lua_close(l: *mut c_void);
    fn luaL_loadbufferx(
        l: *mut c_void,
        buff: *const c_char,
        sz: usize,
        name: *const c_char,
        mode: *const c_char,
    ) -> c_int;
    fn lua_pcallk(
        l: *mut c_void,
        nargs: c_int,
        nresults: c_int,
        errfunc: c_int,
        ctx: isize,
        k: *const c_void,
    ) -> c_int;
    fn lua_getglobal(l: *mut c_void, name: *const c_char) -> c_int;
    fn lua_pushlstring(l: *mut c_void, s: *const c_char, len: usize) -> *const c_char;
    fn lua_pushinteger(l: *mut c_void, n: i64);
    fn lua_type(l: *mut c_void, idx: c_int) -> c_int;
    fn lua_tointegerx(l: *mut c_void, idx: c_int, isnum: *mut c_int) -> i64;
    fn lua_tolstring(l: *mut c_void, idx: c_int, len: *mut usize) -> *const c_char;
    fn lua_settop(l: *mut c_void, idx: c_int);
}

struct SkillLua(*mut c_void);

impl SkillLua {
    fn new() -> Option<Self> {
        let ptr = unsafe { luaL_newstate() };
        if ptr.is_null() {
            return None;
        }
        unsafe { luaL_openlibs(ptr) };
        let st = Self(ptr);
        st.exec_raw("jx_prelude", LUA4_PRELUDE).ok()?;
        Some(st)
    }

    fn exec_raw(&self, name: &str, code: &str) -> Result<(), ()> {
        let cname = CString::new(format!("@{name}")).map_err(|_| ())?;
        unsafe {
            let rc = luaL_loadbufferx(
                self.0,
                code.as_ptr() as *const c_char,
                code.len(),
                cname.as_ptr(),
                ptr::null(),
            );
            if rc != 0 {
                lua_settop(self.0, -2);
                return Err(());
            }
            if lua_pcallk(self.0, 0, LUA_GLOBALSINDEX_NEW_API, 0, 0, ptr::null()) != 0 {
                lua_settop(self.0, -2);
                return Err(());
            }
        }
        Ok(())
    }

    fn exec_chunk(&self, name: &str, code: &str) -> Result<(), ()> {
        let rewritten = lua4_compat_source(code);
        self.exec_raw(name, &rewritten)
    }
}

impl Drop for SkillLua {
    fn drop(&mut self) {
        if !self.0.is_null() {
            unsafe { lua_close(self.0) };
        }
    }
}

/// Evaluates a skill's `LvlSetScript` (`GetSkillLevelData(setting, data, level)`) from `DataRoot`,
/// returning a map of `setting_name -> (v1, v2, v3)` for the requested skill level.
pub fn eval_skill_script_attribs(
    root: &DataRoot,
    script_vpath: &str,
    settings: &[(String, String)],
    level: i32,
) -> HashMap<String, (i32, i32, i32)> {
    eval_skill_script_attribs_ordered(root, script_vpath, settings, level)
        .into_iter()
        .collect()
}

/// Evaluates `GetSkillLevelData` preserving the exact `LvlSetting1..N` declaration order.
pub fn eval_skill_script_attribs_ordered(
    root: &DataRoot,
    script_vpath: &str,
    settings: &[(String, String)],
    level: i32,
) -> Vec<(String, (i32, i32, i32))> {
    type Known =
        HashMap<(Vec<PathBuf>, String, Vec<(String, String)>, i32), Vec<(String, (i32, i32, i32))>>;
    static KNOWN: LazyLock<Mutex<Known>> = LazyLock::new(Mutex::default);

    let lv = level.max(1);
    let script = script_vpath.trim();
    if script.is_empty() || settings.is_empty() {
        return Vec::new();
    }
    let key = (
        root.folders().map(|dir| dir.to_path_buf()).collect(),
        script.to_string(),
        settings.to_vec(),
        lv,
    );
    if let Some(found) = KNOWN.lock().expect("skill attributes").get(&key) {
        return found.clone();
    }
    let out = run_skill_script(root, script, settings, lv);
    KNOWN
        .lock()
        .expect("skill attributes")
        .insert(key, out.clone());
    out
}

fn run_skill_script(
    root: &DataRoot,
    trimmed: &str,
    settings: &[(String, String)],
    lv: i32,
) -> Vec<(String, (i32, i32, i32))> {
    let mut out = Vec::new();
    let rel = trimmed.trim_start_matches(['\\', '/']).replace('\\', "/");
    let Ok(code) = root.read_text(&rel).or_else(|_| root.read_text(trimmed)) else {
        return out;
    };
    let Some(st) = SkillLua::new() else {
        return out;
    };
    if st.exec_chunk(&rel, &code).is_err() {
        return out;
    }
    for (setting, data) in settings {
        let s_name = setting.trim();
        if s_name.is_empty() {
            continue;
        }
        if let Some(vals) = call_get_skill_level_data(&st, s_name, data.trim(), lv) {
            out.push((s_name.to_ascii_lowercase(), vals));
        }
    }
    out
}

fn call_get_skill_level_data(
    st: &SkillLua,
    setting: &str,
    data: &str,
    level: i32,
) -> Option<(i32, i32, i32)> {
    let cfn = CStr::from_bytes_with_nul(b"GetSkillLevelData\0").ok()?;
    unsafe {
        let ty = lua_getglobal(st.0, cfn.as_ptr());
        if ty != LUA_TFUNCTION {
            lua_settop(st.0, -2);
            return None;
        }
        lua_pushlstring(st.0, setting.as_ptr() as *const c_char, setting.len());
        lua_pushlstring(st.0, data.as_ptr() as *const c_char, data.len());
        lua_pushinteger(st.0, level as i64);
        if lua_pcallk(st.0, 3, 1, 0, 0, ptr::null()) != 0 {
            lua_settop(st.0, -2);
            return None;
        }
        let parsed = match lua_type(st.0, -1) {
            LUA_TNUMBER => {
                let mut ok: c_int = 0;
                let v = lua_tointegerx(st.0, -1, &mut ok);
                (ok != 0).then_some((v as i32, 0, 0))
            }
            LUA_TSTRING => {
                let mut len: usize = 0;
                let p = lua_tolstring(st.0, -1, &mut len);
                if p.is_null() {
                    None
                } else {
                    let bytes = std::slice::from_raw_parts(p as *const u8, len);
                    std::str::from_utf8(bytes)
                        .ok()
                        .and_then(parse_skill_level_triple)
                }
            }
            _ => None,
        };
        lua_settop(st.0, -2);
        parsed
    }
}

fn parse_skill_level_triple(raw: &str) -> Option<(i32, i32, i32)> {
    let clean = raw.trim().trim_matches('"');
    if clean.is_empty() {
        return None;
    }
    let mut parts = clean.split(',');
    let v1 = parts.next()?.trim().parse::<i32>().ok()?;
    let v2 = parts
        .next()
        .and_then(|s| s.trim().parse::<i32>().ok())
        .unwrap_or(0);
    let v3 = parts
        .next()
        .and_then(|s| s.trim().parse::<i32>().ok())
        .unwrap_or(v1);
    Some((v1, v2, v3))
}
