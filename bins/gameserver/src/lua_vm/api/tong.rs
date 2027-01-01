//! SHXT guild (`KPlayerTong`) Lua APIs matching `re/dump/jx_linux_y`:
//! - `CreateTong` (`LuaOpenTong` `0x0812b300`) + alias `OpenTong`
//! - `GetTong` (`0x0812ae20`) -> `(tong_name, flag)`
//! - `GetTongName` (`0x0812aea0`) -> `(tong_name, tong_name_id)`
//! - `GetTongCamp` (`0x08126810`) -> `camp`
//! - `GetTongFigure` (`0x08137940`) -> `figure` (`0=Master, 1=Director, 2=Manager, 3=Member, -1=no guild`)
//! - `GetTongMaster` (`0x08135470`) -> `master_name`
//! - `GetTongMemberCount` (`0x0812b000` -> `KPlayerTong::GetMemberCount` `0x080e6c40`) -> `count` by bitmask (default `15`)
//! - `ForceLeaveTong` (`0x08122d30` -> `KPlayer::ForceLeaveTong` `0x080c1c10`) -> `1` if left, `0` if not in a guild
//! - `Msg2Tong` (`0x0812e560`) -> `Msg2Tong(dwTongID, szMsg)` (with 1-arg `Msg2Tong(szMsg)` fallback)

use super::*;
use jx_role::{TongData, TongFigure};
use std::cell::RefCell;

/// Read-only snapshot of one guild exposed to Lua scripts.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ScriptTongInfo {
    pub name_id: u32,
    pub camp: i32,
    pub master: String,
    /// `KPlayerTong::m_nMemberCount` (`+0x4d8`, bit `0x1`).
    pub member_count: usize,
    /// `KPlayerTong::m_nManagerCount` (`+0x4dc`, bit `0x2`).
    pub manager_count: usize,
    /// `KPlayerTong::m_nDirectorCount` (`+0x4e0`, bit `0x4`).
    pub director_count: usize,
    /// Master presence (bit `0x8`).
    pub has_master: bool,
}

impl ScriptTongInfo {
    pub fn from_tong_data(t: &TongData) -> Self {
        let mut member_count = 0;
        let mut manager_count = 0;
        let mut director_count = 0;
        let mut has_master = false;
        for m in &t.members {
            match m.figure {
                TongFigure::Member => member_count += 1,
                TongFigure::Manager => manager_count += 1,
                TongFigure::Director => director_count += 1,
                TongFigure::Master => has_master = true,
            }
        }
        Self {
            name_id: crate::tong::tong_name_id(&t.name),
            camp: t.camp,
            master: t.master.clone(),
            member_count,
            manager_count,
            director_count,
            has_master,
        }
    }

    /// Mirrors `KPlayerTong::GetMemberCount(int nType)` (`0x080e6c40`):
    /// bit 0 (`1`) = Members, bit 1 (`2`) = Managers, bit 2 (`4`) = Directors, bit 3 (`8`) = Master.
    pub fn count_by_mask(&self, mask: i32) -> usize {
        let mut total = 0;
        if (mask & 0x1) != 0 {
            total += self.member_count;
        }
        if (mask & 0x2) != 0 {
            total += self.manager_count;
        }
        if (mask & 0x4) != 0 {
            total += self.director_count;
        }
        if (mask & 0x8) != 0 && self.has_master {
            total += 1;
        }
        total
    }
}

/// Maps `jx_role::TongFigure` to the original `jx_linux_y` / `tong_header.lua` figure codes:
/// `TONG_MASTER = 0`, `TONG_ELDER (Director) = 1`, `TONG_MANAGER = 2`, `TONG_MASS (Member) = 3`.
pub fn lua_tong_figure(fig: TongFigure) -> i64 {
    match fig {
        TongFigure::Master => 0,
        TongFigure::Director => 1,
        TongFigure::Manager => 2,
        TongFigure::Member => 3,
    }
}

thread_local! {
    static TONG_SNAPSHOT: RefCell<Option<HashMap<String, ScriptTongInfo>>> = const { RefCell::new(None) };
}

/// Snapshot current `TongManager` for Lua API lookups during `f`.
pub fn with_tong_snapshot<R>(tongs: HashMap<String, ScriptTongInfo>, f: impl FnOnce() -> R) -> R {
    let prev = TONG_SNAPSHOT.with(|s| s.borrow_mut().replace(tongs));
    let out = f();
    TONG_SNAPSHOT.with(|s| *s.borrow_mut() = prev);
    out
}

pub(crate) fn current_tong_snapshot() -> HashMap<String, ScriptTongInfo> {
    TONG_SNAPSHOT.with(|s| s.borrow().clone().unwrap_or_default())
}

fn push_string(lib: &LuaLib, l: *mut c_void, s: &str) {
    unsafe {
        (lib.pushlstring)(l, s.as_ptr() as *const c_char, s.len());
    }
}

// `LuaOpenTong` (`0x0812b300`), registered as `CreateTong` (and alias `OpenTong`).
lua_cb!(cb_open_tong, |ctx, _lib, l| {
    if let Some(slot) = ctx.cur_slot_mut(l) {
        slot.outcome.open_tong_create = true;
    }
    0
});

// `LuaGetTong` (`0x0812ae20`): returns `(tong_name, flag)`.
lua_cb!(cb_get_tong, |ctx, lib, l| {
    let Some(player) = ctx.cur_player(l) else {
        push_string(lib, l, "");
        (lib.pushinteger)(l, 0);
        return 2;
    };
    let name = &player.stats.tong_name;
    let flag = if name.is_empty() { 0 } else { 1 };
    push_string(lib, l, name);
    (lib.pushinteger)(l, flag);
    2
});

// `LuaGetTongName` (`0x0812aea0`): returns `(tong_name, tong_name_id)`.
lua_cb!(cb_get_tong_name, |ctx, lib, l| {
    let Some(player) = ctx.cur_player(l) else {
        push_string(lib, l, "");
        (lib.pushinteger)(l, 0);
        return 2;
    };
    let name = &player.stats.tong_name;
    let id = crate::tong::tong_name_id(name);
    push_string(lib, l, name);
    (lib.pushinteger)(l, id as i64);
    2
});

// `LuaGetTongCamp` (`0x08126810`): returns guild camp (`0` when not in a guild).
lua_cb!(cb_get_tong_camp, |ctx, lib, l| {
    let camp = ctx
        .cur_player(l)
        .filter(|p| !p.stats.tong_name.is_empty())
        .and_then(|p| ctx.tongs.get(&p.stats.tong_name))
        .map(|t| t.camp as i64)
        .unwrap_or(0);
    (lib.pushinteger)(l, camp);
    1
});

// `LuaGetTongFigure` (`0x08137940`): returns original figure code
// (`0=Master, 1=Director, 2=Manager, 3=Member`, or `-1` when not in a guild).
lua_cb!(cb_get_tong_figure, |ctx, lib, l| {
    let fig = ctx
        .cur_player(l)
        .filter(|p| !p.stats.tong_name.is_empty())
        .and_then(|p| p.stats.tong_figure)
        .map(lua_tong_figure)
        .unwrap_or(-1);
    (lib.pushinteger)(l, fig);
    1
});

// `LuaGetTongMaster` (`0x08135470`): returns guild master name (`""` when not in a guild).
lua_cb!(cb_get_tong_master, |ctx, lib, l| {
    let master = ctx
        .cur_player(l)
        .filter(|p| !p.stats.tong_name.is_empty())
        .and_then(|p| ctx.tongs.get(&p.stats.tong_name))
        .map(|t| t.master.as_str())
        .unwrap_or("");
    push_string(lib, l, master);
    1
});

// `LuaGetTongMemberCount` (`0x0812b000` -> `KPlayerTong::GetMemberCount` `0x080e6c40`):
// optional bitmask arg (default `0x0f` = all ranks; `1=Member, 2=Manager, 4=Director, 8=Master`).
lua_cb!(cb_get_tong_member_count, |ctx, lib, l| {
    let mask = if (lib.gettop)(l) > 0 {
        (lib.tointegerx)(l, 1, ptr::null_mut()) as i32
    } else {
        0x0f
    };
    let count = ctx
        .cur_player(l)
        .filter(|p| !p.stats.tong_name.is_empty())
        .and_then(|p| ctx.tongs.get(&p.stats.tong_name))
        .map(|t| t.count_by_mask(mask) as i64)
        .unwrap_or(0);
    (lib.pushinteger)(l, count);
    1
});

// `LuaForceLaveTong` (`0x08122d30` -> `KPlayer::ForceLeaveTong` `0x080c1c10`):
// force-leaves current guild, restores free camp (`4`), returns `1` on success.
lua_cb!(cb_force_leave_tong, |ctx, lib, l| {
    let Some(slot) = ctx.cur_slot_mut(l) else {
        (lib.pushinteger)(l, 0);
        return 1;
    };
    if slot.view.stats.tong_name.is_empty() {
        (lib.pushinteger)(l, 0);
        return 1;
    }
    let prev_tong = std::mem::take(&mut slot.view.stats.tong_name);
    slot.outcome.force_leave_tong = Some(prev_tong);
    slot.view.stats.tong_figure = None;
    slot.view.stats.tong_joined_at_unix = 0;
    slot.view.stats.camp = crate::tong::CAMP_FREE;
    slot.view.stats.cur_camp = crate::tong::CAMP_FREE;
    (lib.pushinteger)(l, 1);
    1
});

// `LuaMsg2Tong` (`0x0812e560`): original signature `Msg2Tong(dwTongID, szMsg)`;
// also accepts 1-arg `Msg2Tong(szMsg)` targeting the caller's own guild.
lua_cb!(cb_msg2tong, |ctx, lib, l| {
    let top = (lib.gettop)(l);
    let (target_tong, msg) = if top >= 2 {
        let tong_id = (lib.tointegerx)(l, 1, ptr::null_mut()) as u32;
        let Some(m) = read_str(lib, l, 2).filter(|s| !s.trim().is_empty()) else {
            return 0;
        };
        let resolved = ctx
            .tongs
            .iter()
            .find(|(_, info)| info.name_id == tong_id)
            .map(|(name, _)| name.clone())
            .or_else(|| {
                ctx.cur_player(l)
                    .filter(|p| {
                        !p.stats.tong_name.is_empty()
                            && (tong_id == 0
                                || crate::tong::tong_name_id(&p.stats.tong_name) == tong_id)
                    })
                    .map(|p| p.stats.tong_name.clone())
            });
        let Some(tn) = resolved else {
            return 0;
        };
        (tn, m)
    } else if top == 1 {
        let Some(m) = read_str(lib, l, 1).filter(|s| !s.trim().is_empty()) else {
            return 0;
        };
        let Some(tn) = ctx
            .cur_player(l)
            .filter(|p| !p.stats.tong_name.is_empty())
            .map(|p| p.stats.tong_name.clone())
        else {
            return 0;
        };
        (tn, m)
    } else {
        return 0;
    };
    if let Some(slot) = ctx.cur_slot_mut(l) {
        slot.outcome.tong_messages.push((target_tong, msg));
    }
    0
});

#[cfg(test)]
mod tests {
    use super::*;
    use crate::lua_vm::{register_jx_api, LuaState, PlayerSlot, ScriptCtx, ScriptPlayerView};
    use jx_role::TongFigure;
    use std::path::Path;

    fn test_root_and_tables() -> (DataRoot, PlayerTables) {
        let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../data/server");
        let root = if path.is_dir() {
            DataRoot::open(path).expect("server data")
        } else {
            let empty = std::env::temp_dir().join("jx-lua-tong-test-empty");
            let _ = std::fs::create_dir_all(&empty);
            DataRoot::open(&empty).expect("empty root")
        };
        let tables = jx_legacy_loader::load_player_tables(&root);
        (root, tables)
    }

    fn run_tong_lua(
        pv: &mut ScriptPlayerView,
        tongs: HashMap<String, ScriptTongInfo>,
        src: &str,
    ) -> ScriptOutcome {
        let (root, tables) = test_root_and_tables();
        let loaded_worlds = HashMap::new();
        let st = LuaState::new().expect("lua state");
        register_jx_api(&st);
        let pid = 1u32;
        let mut ctx = ScriptCtx {
            lib: lua_lib().expect("lib"),
            root: &root,
            tables: &tables,
            loaded_worlds: &loaded_worlds,
            included: HashSet::new(),
            tab_files: HashMap::new(),
            ini_files: HashMap::new(),
            caller_pid: pid,
            players: HashMap::from([(pid, PlayerSlot::new(pv.clone()))]),
            world_broadcasts: Vec::new(),
            world_mission_ops: Vec::new(),
            world_npc_ops: Vec::new(),
            world_battle_ops: Vec::new(),
            world_map_ops: Vec::new(),
            next_pending_npc_id: 0x7000_0001,
            return_int: None,
            str_stack: Vec::new(),
            rand_seed: 1,
            bench: None,
            tongs,
        };
        unsafe {
            let lib = ctx.lib;
            (lib.pushlightuserdata)(st.ptr, &mut ctx as *mut _ as *mut c_void);
            (lib.setglobal)(st.ptr, CTX_GLOBAL.as_ptr() as *const c_char);
            (lib.pushnumber)(st.ptr, pid as f64);
            (lib.setglobal)(st.ptr, c"PlayerIndex".as_ptr());
            st.exec_chunk("test_tong_lua", src).expect("load chunk");
            let _ = (lib.getglobal)(st.ptr, b"main\0".as_ptr() as *const c_char);
            let rc = (lib.pcallk)(st.ptr, 0, 0, 0, 0, ptr::null());
            assert_eq!(rc, 0, "lua pcall failed");
        }
        let slot = ctx.players.remove(&pid).unwrap();
        *pv = slot.view;
        slot.outcome
    }

    #[test]
    fn lua_tong_apis_match_shxt_contract() {
        let (_, tables) = test_root_and_tables();
        let mut stats = CharacterStats::new_wood(&tables);
        stats.tong_name = "Hắc Hổ".into();
        stats.tong_figure = Some(TongFigure::Director);
        stats.camp = 1;
        stats.cur_camp = 1;
        let mut pv = ScriptPlayerView {
            name: "TruongLao".into(),
            team: Default::default(),
            world: 53,
            x: 0,
            y: 0,
            stats,
        };
        let tid = crate::tong::tong_name_id("Hắc Hổ");
        let mut tongs = HashMap::new();
        tongs.insert(
            "Hắc Hổ".into(),
            ScriptTongInfo {
                name_id: tid,
                camp: 1,
                master: "BangChu".into(),
                member_count: 4,
                manager_count: 1,
                director_count: 1,
                has_master: true,
            },
        );
        let outcome = run_tong_lua(
            &mut pv,
            tongs,
            r#"
            function main()
                local n1, f = GetTong()
                local n2, id = GetTongName()
                local camp = GetTongCamp()
                local fig = GetTongFigure()
                local master = GetTongMaster()
                local cnt_all = GetTongMemberCount()
                local cnt_mem = GetTongMemberCount(1)
                local cnt_mgr = GetTongMemberCount(2)
                local cnt_dir = GetTongMemberCount(4)
                local cnt_mas = GetTongMemberCount(8)
                local cnt_non_mas = GetTongMemberCount(7)
                Msg2Player(n1 .. "|" .. f .. "|" .. n2 .. "|" .. id .. "|" .. camp .. "|" .. fig .. "|" .. master .. "|" .. cnt_all .. "|" .. cnt_mem .. "|" .. cnt_mgr .. "|" .. cnt_dir .. "|" .. cnt_mas .. "|" .. cnt_non_mas)
                CreateTong()
                Msg2Tong(id, "Anh em tap trung!")
                Msg2Tong("Tin 1 tham so")
                local left = ForceLeaveTong()
                local n3, f3 = GetTong()
                Msg2Player(left .. "|" .. n3 .. "|" .. f3 .. "|" .. GetTongFigure())
            end
            "#,
        );
        // Director => `TONG_ELDER = 1` matching `tong_header.lua` & `0x08137940`.
        assert_eq!(
            outcome.messages[0],
            format!("Hắc Hổ|1|Hắc Hổ|{tid}|1|1|BangChu|7|4|1|1|1|6")
        );
        assert_eq!(outcome.messages[1], "1||0|-1");
        assert!(outcome.open_tong_create);
        assert_eq!(outcome.force_leave_tong.as_deref(), Some("Hắc Hổ"));
        assert_eq!(
            outcome.tong_messages,
            vec![
                ("Hắc Hổ".to_string(), "Anh em tap trung!".to_string()),
                ("Hắc Hổ".to_string(), "Tin 1 tham so".to_string()),
            ]
        );
        assert!(pv.stats.tong_name.is_empty());
        assert_eq!(pv.stats.camp, crate::tong::CAMP_FREE);
    }

    #[test]
    fn lua_tong_figure_codes_match_tong_header() {
        assert_eq!(lua_tong_figure(TongFigure::Master), 0);
        assert_eq!(lua_tong_figure(TongFigure::Director), 1);
        assert_eq!(lua_tong_figure(TongFigure::Manager), 2);
        assert_eq!(lua_tong_figure(TongFigure::Member), 3);
    }

    #[test]
    fn lua_tong_apis_when_no_guild() {
        let (_, tables) = test_root_and_tables();
        let mut pv = ScriptPlayerView {
            name: "LangKhach".into(),
            team: Default::default(),
            world: 53,
            x: 0,
            y: 0,
            stats: CharacterStats::new_wood(&tables),
        };
        let outcome = run_tong_lua(
            &mut pv,
            HashMap::new(),
            r#"
            function main()
                local n, f = GetTong()
                local n2, id = GetTongName()
                Msg2Player(n .. "|" .. f .. "|" .. n2 .. "|" .. id .. "|" .. GetTongCamp() .. "|" .. GetTongFigure() .. "|" .. GetTongMaster() .. "|" .. GetTongMemberCount() .. "|" .. ForceLeaveTong())
                OpenTong()
                Msg2Tong(0, "should ignore")
                Msg2Tong("should ignore")
            end
            "#,
        );
        assert_eq!(outcome.messages[0], "|0||0|0|-1||0|0");
        assert!(outcome.open_tong_create);
        assert!(outcome.force_leave_tong.is_none());
        assert!(outcome.tong_messages.is_empty());
    }
}
