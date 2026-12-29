//! Shared map cell lookup types used by combat and world systems.

use std::collections::{HashMap, HashSet};
use std::hash::Hash;

/// A region or a cell of a map: map, x, y.
pub type CellKey = (i32, i32, i32);
pub type SafeCells = HashSet<(i32, i32)>;

/// A table that can be asked for one entry. A rule of the game takes this, and not the kind of table.
pub trait Lookup<K, V> {
    fn get(&self, key: &K) -> Option<&V>;
    /// True when the table can never give an entry.
    fn is_empty(&self) -> bool;
    fn contains_key(&self, key: &K) -> bool {
        self.get(key).is_some()
    }
}

impl<K: Eq + Hash, V> Lookup<K, V> for HashMap<K, V> {
    fn get(&self, key: &K) -> Option<&V> {
        self.get(key)
    }

    fn is_empty(&self) -> bool {
        self.is_empty()
    }
}
