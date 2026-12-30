//! Lua 5.4 as a static library. A program may have only one copy of it, so every crate that
//! calls Lua links this one: `use jx_lua as _;`.

use std::collections::HashMap;
use std::hash::{Hash, Hasher};

pub mod compat;
pub mod vm;

/// Minimal abstraction for loading Lua script source text by virtual path, independent of disk
/// layout or archive/VFS format.
pub trait ScriptSource {
    /// Opaque cache scope key (e.g. hash of root directories or asset bundle identity) so
    /// evaluators can memoize script outputs per source.
    fn cache_scope(&self) -> u64;

    /// Reads the script text for `path` (callers may pass `/` or `\` separators).
    fn read_script(&self, path: &str) -> Option<String>;
}

impl<T: ScriptSource + ?Sized> ScriptSource for &T {
    fn cache_scope(&self) -> u64 {
        (**self).cache_scope()
    }

    fn read_script(&self, path: &str) -> Option<String> {
        (**self).read_script(path)
    }
}

impl<T: ScriptSource + ?Sized> ScriptSource for std::sync::MutexGuard<'_, T> {
    fn cache_scope(&self) -> u64 {
        (**self).cache_scope()
    }

    fn read_script(&self, path: &str) -> Option<String> {
        (**self).read_script(path)
    }
}

impl<T: ScriptSource + ?Sized> ScriptSource for std::sync::RwLockReadGuard<'_, T> {
    fn cache_scope(&self) -> u64 {
        (**self).cache_scope()
    }

    fn read_script(&self, path: &str) -> Option<String> {
        (**self).read_script(path)
    }
}

impl ScriptSource for () {
    fn cache_scope(&self) -> u64 {
        0
    }

    fn read_script(&self, _path: &str) -> Option<String> {
        None
    }
}

impl ScriptSource for HashMap<String, String> {
    fn cache_scope(&self) -> u64 {
        let mut keys: Vec<&str> = self.keys().map(String::as_str).collect();
        keys.sort_unstable();
        let mut h = std::collections::hash_map::DefaultHasher::new();
        for k in keys {
            k.hash(&mut h);
            self[k].hash(&mut h);
        }
        h.finish()
    }

    fn read_script(&self, path: &str) -> Option<String> {
        if let Some(s) = self.get(path) {
            return Some(s.clone());
        }
        let norm = path.trim().trim_start_matches(['\\', '/']).replace('\\', "/");
        if let Some(s) = self.get(&norm) {
            return Some(s.clone());
        }
        let lower = norm.to_ascii_lowercase();
        self.iter()
            .find(|(k, _)| k.trim_start_matches(['\\', '/']).replace('\\', "/").to_ascii_lowercase() == lower)
            .map(|(_, v)| v.clone())
    }
}

#[cfg(test)]
mod tests {
    use std::ffi::{c_char, c_int, c_void};

    extern "C" {
        fn luaL_newstate() -> *mut c_void;
        fn lua_close(l: *mut c_void);
        fn luaL_loadstring(l: *mut c_void, code: *const c_char) -> c_int;
        fn lua_callk(l: *mut c_void, args: c_int, results: c_int, ctx: isize, k: *const c_void);
        fn lua_tointegerx(l: *mut c_void, idx: c_int, isnum: *mut c_int) -> i64;
    }

    #[test]
    fn lua_runs() {
        unsafe {
            let l = luaL_newstate();
            assert!(!l.is_null());
            assert_eq!(luaL_loadstring(l, c"return 6 * 7".as_ptr()), 0);
            lua_callk(l, 0, 1, 0, std::ptr::null());
            assert_eq!(lua_tointegerx(l, -1, std::ptr::null_mut()), 42);
            lua_close(l);
        }
    }
}
