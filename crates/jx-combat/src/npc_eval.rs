//! Evaluates `NpcS.txt` level formulas via `\script\npclevelscript\*.lua`.

use std::collections::{HashMap, HashSet};
use std::ffi::{c_char, c_int, c_void, CString};
use std::ptr;

use jx_data::DataRoot;
use jx_lua::compat::{lua4_compat_source, LUA4_PRELUDE};

const LUA_TFUNCTION: c_int = 6;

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
    fn lua_pushnumber(l: *mut c_void, n: f64);
    fn lua_tonumberx(l: *mut c_void, idx: c_int, isnum: *mut c_int) -> f64;
    fn lua_settop(l: *mut c_void, idx: c_int);
}

struct NpcLua(*mut c_void);

impl NpcLua {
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
            if lua_pcallk(self.0, 0, 0, 0, 0, ptr::null()) != 0 {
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

impl Drop for NpcLua {
    fn drop(&mut self) {
        if !self.0.is_null() {
            unsafe { lua_close(self.0) };
        }
    }
}

#[derive(Clone, Copy, Debug)]
pub struct NpcFormulaParams {
    pub exp_param: f64,
    pub exp_p1: f64,
    pub exp_p2: f64,
    pub exp_p3: f64,
    pub life_param: f64,
    pub life_p1: f64,
    pub life_p2: f64,
    pub life_p3: f64,
    pub ar_param: f64,
    pub ar_p1: f64,
    pub ar_p2: f64,
    pub ar_p3: f64,
    pub def_param: f64,
    pub def_p1: f64,
    pub def_p2: f64,
    pub def_p3: f64,
    pub min_dmg_param: f64,
    pub min_dmg_p1: f64,
    pub min_dmg_p2: f64,
    pub min_dmg_p3: f64,
    pub max_dmg_param: f64,
    pub max_dmg_p1: f64,
    pub max_dmg_p2: f64,
    pub max_dmg_p3: f64,
}

#[derive(Clone, Debug)]
pub struct NpcLevelDataParams {
    pub life_replenish: String,
    pub fire_resist: String,
    pub cold_resist: String,
    pub light_resist: String,
    pub poison_resist: String,
    pub physics_resist: String,
}

impl Default for NpcLevelDataParams {
    fn default() -> Self {
        Self {
            life_replenish: "0|0".into(),
            fire_resist: "0|0".into(),
            cold_resist: "0|0".into(),
            light_resist: "0|0".into(),
            poison_resist: "0|0".into(),
            physics_resist: "0|0".into(),
        }
    }
}

#[derive(Clone, Copy, Debug)]
pub struct NpcComputedStats {
    pub hp_max: i32,
    pub exp: i32,
    pub ar: i32,
    pub def: i32,
    pub min_dmg: i32,
    pub max_dmg: i32,
    pub life_replenish: i32,
    pub phys_res: i32,
    pub fire_res: i32,
    pub cold_res: i32,
    pub light_res: i32,
    pub poison_res: i32,
}

/// Evaluates `NpcS.txt` level formulas via `\script\npclevelscript\*.lua` (cached per script file).
pub struct NpcLevelScriptEvaluator<'a> {
    root: &'a DataRoot,
    states: HashMap<String, Option<NpcLua>>,
}

fn extract_include_paths(code: &str) -> Vec<String> {
    let mut out = Vec::new();
    for line in code.lines() {
        let trimmed = line.trim();
        if trimmed.starts_with("--") {
            continue;
        }
        if let Some(pos) = trimmed.find("Include(") {
            let rest = &trimmed[pos + "Include(".len()..];
            if let Some(q1) = rest.find(['"', '\'']) {
                let quote = rest.as_bytes()[q1] as char;
                if let Some(q2) = rest[q1 + 1..].find(quote) {
                    let raw = &rest[q1 + 1..q1 + 1 + q2];
                    let norm = raw.replace("\\\\", "\\");
                    if !norm.is_empty() {
                        out.push(norm);
                    }
                }
            }
        }
    }
    out
}

impl<'a> NpcLevelScriptEvaluator<'a> {
    pub fn new(root: &'a DataRoot) -> Self {
        Self {
            root,
            states: HashMap::new(),
        }
    }

    pub fn eval(&mut self, script_vpath: &str, level: i32, p: &NpcFormulaParams) -> NpcComputedStats {
        self.eval_with_series(script_vpath, 0, level, p)
    }

    pub fn eval_with_series(
        &mut self,
        script_vpath: &str,
        series: i32,
        level: i32,
        p: &NpcFormulaParams,
    ) -> NpcComputedStats {
        self.eval_with_series_and_level_data(
            script_vpath,
            series,
            level,
            p,
            &NpcLevelDataParams::default(),
        )
    }

    pub fn eval_with_series_and_level_data(
        &mut self,
        script_vpath: &str,
        series: i32,
        level: i32,
        p: &NpcFormulaParams,
        ld: &NpcLevelDataParams,
    ) -> NpcComputedStats {
        let lv = level.max(1);
        let key = script_vpath.trim().replace('/', "\\").to_ascii_lowercase();
        let state = if key.is_empty() {
            None
        } else {
            if !self.states.contains_key(&key) {
                let loaded = self.load_level_script(script_vpath);
                self.states.insert(key.clone(), loaded);
            }
            self.states.get(&key).and_then(|o| o.as_ref())
        };

        let eval_field = |style: &str, param: f64, p1: f64, p2: f64, p3: f64| -> i32 {
            let base = if let Some(st) = state {
                call_get_npc_key_data(st, series, lv, style, p1, p2, p3).unwrap_or_else(|| {
                    let l = lv as f64;
                    p1 * l * l + p2 * l + p3
                })
            } else {
                let l = lv as f64;
                p1 * l * l + p2 * l + p3
            };
            ((param * base) / 100.0).floor() as i32
        };

        let eval_level_data = |style: &str, param_str: &str| -> i32 {
            let s = if param_str.trim().is_empty() { "0|0" } else { param_str.trim() };
            if let Some(st) = state {
                call_get_npc_level_data(st, series, lv, style, s)
                    .map(|v| v.round() as i32)
                    .unwrap_or(0)
            } else {
                0
            }
        };

        let hp_max = eval_field("Life", p.life_param, p.life_p1, p.life_p2, p.life_p3).max(1);
        let exp = eval_field("Exp", p.exp_param, p.exp_p1, p.exp_p2, p.exp_p3).max(0);
        let ar = eval_field("AttackRating", p.ar_param, p.ar_p1, p.ar_p2, p.ar_p3).max(1);
        let def = eval_field("Defense", p.def_param, p.def_p1, p.def_p2, p.def_p3).max(0);
        let min_dmg = eval_field("MinDamage", p.min_dmg_param, p.min_dmg_p1, p.min_dmg_p2, p.min_dmg_p3).max(0);
        let max_dmg = eval_field("MaxDamage", p.max_dmg_param, p.max_dmg_p1, p.max_dmg_p2, p.max_dmg_p3).max(min_dmg);
        let life_replenish = eval_level_data("LifeReplenish", &ld.life_replenish);
        let fire_res = eval_level_data("FireResist", &ld.fire_resist);
        let cold_res = eval_level_data("ColdResist", &ld.cold_resist);
        let light_res = eval_level_data("LightResist", &ld.light_resist);
        let poison_res = eval_level_data("PoisonResist", &ld.poison_resist);
        let phys_res = eval_level_data("PhysicsResist", &ld.physics_resist);
        NpcComputedStats {
            hp_max,
            exp,
            ar,
            def,
            min_dmg,
            max_dmg,
            life_replenish,
            phys_res,
            fire_res,
            cold_res,
            light_res,
            poison_res,
        }
    }

    fn load_level_script(&self, vpath: &str) -> Option<NpcLua> {
        let code = self.root.read_text(vpath).ok()?;
        let st = NpcLua::new()?;
        let _ = st.exec_chunk("include_noop", "function Include() end");
        let mut visited = HashSet::new();
        visited.insert(vpath.trim().replace('/', "\\").to_ascii_lowercase());
        let mut stack = extract_include_paths(&code);
        while let Some(inc) = stack.pop() {
            let k = inc.trim().replace('/', "\\").to_ascii_lowercase();
            if !visited.insert(k) {
                continue;
            }
            if let Ok(inc_code) = self.root.read_text(&inc) {
                for nested in extract_include_paths(&inc_code) {
                    stack.push(nested);
                }
                let _ = st.exec_chunk(&inc, &inc_code);
            }
        }
        if st.exec_chunk(vpath, &code).is_err() {
            return None;
        }
        Some(st)
    }
}

fn call_get_npc_level_data(
    st: &NpcLua,
    series: i32,
    level: i32,
    style: &str,
    param_str: &str,
) -> Option<f64> {
    let cname = CString::new("GetNpcLevelData").unwrap();
    unsafe {
        let ty = lua_getglobal(st.0, cname.as_ptr());
        if ty != LUA_TFUNCTION {
            lua_settop(st.0, -2);
            return None;
        }
        lua_pushinteger(st.0, series as i64);
        lua_pushinteger(st.0, level as i64);
        lua_pushlstring(st.0, style.as_ptr() as *const c_char, style.len());
        lua_pushlstring(st.0, param_str.as_ptr() as *const c_char, param_str.len());
        if lua_pcallk(st.0, 4, 1, 0, 0, ptr::null()) != 0 {
            lua_settop(st.0, -2);
            return None;
        }
        let mut ok: c_int = 0;
        let val = lua_tonumberx(st.0, -1, &mut ok);
        lua_settop(st.0, -2);
        (ok != 0).then_some(val)
    }
}

fn call_get_npc_key_data(
    st: &NpcLua,
    series: i32,
    level: i32,
    style: &str,
    p1: f64,
    p2: f64,
    p3: f64,
) -> Option<f64> {
    let cname = CString::new("GetNpcKeyData").unwrap();
    unsafe {
        let ty = lua_getglobal(st.0, cname.as_ptr());
        if ty != LUA_TFUNCTION {
            lua_settop(st.0, -2);
            return None;
        }
        lua_pushinteger(st.0, series as i64);
        lua_pushinteger(st.0, level as i64);
        lua_pushlstring(st.0, style.as_ptr() as *const c_char, style.len());
        lua_pushnumber(st.0, p1);
        lua_pushnumber(st.0, p2);
        lua_pushnumber(st.0, p3);
        if lua_pcallk(st.0, 6, 1, 0, 0, ptr::null()) != 0 {
            lua_settop(st.0, -2);
            return None;
        }
        let mut ok: c_int = 0;
        let val = lua_tonumberx(st.0, -1, &mut ok);
        lua_settop(st.0, -2);
        (ok != 0).then_some(val)
    }
}
