//! Evaluates `NpcS.txt` level formulas via `\script\npclevelscript\*.lua`.

use std::collections::{HashMap, HashSet};
use std::ffi::CStr;
use std::path::PathBuf;
use std::sync::{LazyLock, Mutex};

use jx_data::DataRoot;
use jx_lua::vm::MiniLua;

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

impl NpcFormulaParams {
    fn key(&self) -> [u64; 24] {
        [
            self.exp_param.to_bits(),
            self.exp_p1.to_bits(),
            self.exp_p2.to_bits(),
            self.exp_p3.to_bits(),
            self.life_param.to_bits(),
            self.life_p1.to_bits(),
            self.life_p2.to_bits(),
            self.life_p3.to_bits(),
            self.ar_param.to_bits(),
            self.ar_p1.to_bits(),
            self.ar_p2.to_bits(),
            self.ar_p3.to_bits(),
            self.def_param.to_bits(),
            self.def_p1.to_bits(),
            self.def_p2.to_bits(),
            self.def_p3.to_bits(),
            self.min_dmg_param.to_bits(),
            self.min_dmg_p1.to_bits(),
            self.min_dmg_p2.to_bits(),
            self.min_dmg_p3.to_bits(),
            self.max_dmg_param.to_bits(),
            self.max_dmg_p1.to_bits(),
            self.max_dmg_p2.to_bits(),
            self.max_dmg_p3.to_bits(),
        ]
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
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

type EvalCacheKey = (Vec<PathBuf>, String, i32, i32, [u64; 24], NpcLevelDataParams);

/// Evaluates `NpcS.txt` level formulas via `\script\npclevelscript\*.lua` (cached per script and globally by inputs).
pub struct NpcLevelScriptEvaluator<'a> {
    root: &'a DataRoot,
    states: HashMap<String, Option<MiniLua>>,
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
        static KNOWN: LazyLock<Mutex<HashMap<EvalCacheKey, NpcComputedStats>>> =
            LazyLock::new(Mutex::default);

        let lv = level.max(1);
        let key = script_vpath.trim().replace('/', "\\").to_ascii_lowercase();
        let cache_key = (
            self.root.folders().map(|dir| dir.to_path_buf()).collect(),
            key.clone(),
            series,
            lv,
            p.key(),
            ld.clone(),
        );
        if let Some(&cached) = KNOWN.lock().expect("npc eval cache").get(&cache_key) {
            return cached;
        }

        let state = if key.is_empty() {
            None
        } else {
            if !self.states.contains_key(&key) {
                let loaded = self.load_level_script(script_vpath);
                self.states.insert(key, loaded);
            }
            self.states.get(&cache_key.1).and_then(|o| o.as_ref())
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

        let min_dmg = eval_field("MinDamage", p.min_dmg_param, p.min_dmg_p1, p.min_dmg_p2, p.min_dmg_p3).max(0);
        let computed = NpcComputedStats {
            hp_max: eval_field("Life", p.life_param, p.life_p1, p.life_p2, p.life_p3).max(1),
            exp: eval_field("Exp", p.exp_param, p.exp_p1, p.exp_p2, p.exp_p3).max(0),
            ar: eval_field("AttackRating", p.ar_param, p.ar_p1, p.ar_p2, p.ar_p3).max(1),
            def: eval_field("Defense", p.def_param, p.def_p1, p.def_p2, p.def_p3).max(0),
            min_dmg,
            max_dmg: eval_field("MaxDamage", p.max_dmg_param, p.max_dmg_p1, p.max_dmg_p2, p.max_dmg_p3).max(min_dmg),
            life_replenish: eval_level_data("LifeReplenish", &ld.life_replenish),
            fire_res: eval_level_data("FireResist", &ld.fire_resist),
            cold_res: eval_level_data("ColdResist", &ld.cold_resist),
            light_res: eval_level_data("LightResist", &ld.light_resist),
            poison_res: eval_level_data("PoisonResist", &ld.poison_resist),
            phys_res: eval_level_data("PhysicsResist", &ld.physics_resist),
        };
        KNOWN.lock().expect("npc eval cache").insert(cache_key, computed);
        computed
    }

    fn load_level_script(&self, vpath: &str) -> Option<MiniLua> {
        let code = self.root.read_text(vpath).ok()?;
        let st = MiniLua::new()?;
        let _ = st.exec_raw("include_noop", "function Include() end");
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
    st: &MiniLua,
    series: i32,
    level: i32,
    style: &str,
    param_str: &str,
) -> Option<f64> {
    let cname = CStr::from_bytes_with_nul(b"GetNpcLevelData\0").ok()?;
    if !st.push_global_fn(cname) {
        return None;
    }
    st.push_int(series as i64);
    st.push_int(level as i64);
    st.push_str(style);
    st.push_str(param_str);
    if !st.call_one(4) {
        return None;
    }
    st.pop_num()
}

fn call_get_npc_key_data(
    st: &MiniLua,
    series: i32,
    level: i32,
    style: &str,
    p1: f64,
    p2: f64,
    p3: f64,
) -> Option<f64> {
    let cname = CStr::from_bytes_with_nul(b"GetNpcKeyData\0").ok()?;
    if !st.push_global_fn(cname) {
        return None;
    }
    st.push_int(series as i64);
    st.push_int(level as i64);
    st.push_str(style);
    st.push_num(p1);
    st.push_num(p2);
    st.push_num(p3);
    if !st.call_one(6) {
        return None;
    }
    st.pop_num()
}
