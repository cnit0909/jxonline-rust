//! Minimal safe wrapper around the statically linked Lua 5.4 VM with Lua 4 compatibility.

use std::ffi::{c_char, c_int, c_void, CStr, CString};
use std::ptr;

use crate::compat::{lua4_compat_source, LUA4_PRELUDE};

pub const LUA_TNUMBER: c_int = 3;
pub const LUA_TSTRING: c_int = 4;
pub const LUA_TFUNCTION: c_int = 6;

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
    fn lua_type(l: *mut c_void, idx: c_int) -> c_int;
    fn lua_tointegerx(l: *mut c_void, idx: c_int, isnum: *mut c_int) -> i64;
    fn lua_tonumberx(l: *mut c_void, idx: c_int, isnum: *mut c_int) -> f64;
    fn lua_tolstring(l: *mut c_void, idx: c_int, len: *mut usize) -> *const c_char;
    fn lua_settop(l: *mut c_void, idx: c_int);
}

/// One isolated Lua 5.4 state preloaded with [`LUA4_PRELUDE`].
pub struct MiniLua(*mut c_void);

impl MiniLua {
    /// Creates a new Lua state with standard libraries and the Lua 4 compatibility prelude.
    pub fn new() -> Option<Self> {
        let ptr = unsafe { luaL_newstate() };
        if ptr.is_null() {
            return None;
        }
        unsafe { luaL_openlibs(ptr) };
        let st = Self(ptr);
        st.exec_raw("jx_prelude", LUA4_PRELUDE).ok()?;
        Some(st)
    }

    /// Executes already-compatible Lua 5.4 source code.
    pub fn exec_raw(&self, name: &str, code: &str) -> Result<(), ()> {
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

    /// Rewrites Lua 4 syntax with [`lua4_compat_source`] and executes it.
    pub fn exec_chunk(&self, name: &str, code: &str) -> Result<(), ()> {
        let rewritten = lua4_compat_source(code);
        self.exec_raw(name, &rewritten)
    }

    /// Pushes global `name` onto the stack and returns true if it is a function.
    pub fn push_global_fn(&self, name: &CStr) -> bool {
        unsafe {
            let ty = lua_getglobal(self.0, name.as_ptr());
            if ty != LUA_TFUNCTION {
                lua_settop(self.0, -2);
                return false;
            }
            true
        }
    }

    pub fn push_str(&self, s: &str) {
        unsafe {
            lua_pushlstring(self.0, s.as_ptr() as *const c_char, s.len());
        }
    }

    pub fn push_int(&self, n: i64) {
        unsafe { lua_pushinteger(self.0, n) };
    }

    pub fn push_num(&self, n: f64) {
        unsafe { lua_pushnumber(self.0, n) };
    }

    /// Calls a function with `nargs` expecting 1 result. Returns false on error (error popped).
    pub fn call_one(&self, nargs: c_int) -> bool {
        unsafe {
            if lua_pcallk(self.0, nargs, 1, 0, 0, ptr::null()) != 0 {
                lua_settop(self.0, -2);
                return false;
            }
            true
        }
    }

    pub fn top_type(&self) -> c_int {
        unsafe { lua_type(self.0, -1) }
    }

    pub fn pop_int(&self) -> Option<i64> {
        unsafe {
            let mut ok: c_int = 0;
            let v = lua_tointegerx(self.0, -1, &mut ok);
            lua_settop(self.0, -2);
            (ok != 0).then_some(v)
        }
    }

    pub fn pop_num(&self) -> Option<f64> {
        unsafe {
            let mut ok: c_int = 0;
            let v = lua_tonumberx(self.0, -1, &mut ok);
            lua_settop(self.0, -2);
            (ok != 0).then_some(v)
        }
    }

    pub fn pop_str(&self) -> Option<String> {
        unsafe {
            let mut len: usize = 0;
            let p = lua_tolstring(self.0, -1, &mut len);
            let out = if p.is_null() {
                None
            } else {
                let bytes = std::slice::from_raw_parts(p as *const u8, len);
                std::str::from_utf8(bytes).ok().map(str::to_string)
            };
            lua_settop(self.0, -2);
            out
        }
    }

    pub fn pop_one(&self) {
        unsafe { lua_settop(self.0, -2) };
    }
}

impl Drop for MiniLua {
    fn drop(&mut self) {
        if !self.0.is_null() {
            unsafe { lua_close(self.0) };
        }
    }
}
