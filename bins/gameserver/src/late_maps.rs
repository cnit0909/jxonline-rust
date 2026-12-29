//! Maps that open when the first player needs them.
//!
//! The online server reads all maps at the start. The world of one player reads a map late: its
//! ground, traps and safe zone when something asks for them, and its people when a player comes in.
//! Until then the world knows only the name, the size and the middle of the map.

use std::collections::{HashMap, HashSet};
use std::hash::Hash;
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, OnceLock};

use jx_data::{DataRoot, Obstacles};

use crate::listen::world_data::{build_map_objs, safe_zones_of, GateSeeds, MapObjInstance};
use crate::map_rules::MapRules;
use crate::map_spawns::PlacedNpcs;
use crate::region::{load_map, LoadedMap};
use crate::world::WorldSlot;

/// A region or a cell of a map: map, x, y.
pub(crate) type CellKey = (i32, i32, i32);
pub(crate) type SafeCells = HashSet<(i32, i32)>;

/// A table that can be asked for one entry. A rule of the game takes this, and not the kind of table.
pub(crate) trait Lookup<K, V> {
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

/// The entries of the maps that were read at the start, and of the maps that open late.
pub(crate) struct ByMap<K, V> {
    /// Without late maps, these are all entries.
    pub ready: HashMap<K, V>,
    late: Option<(Arc<LateMaps>, Find<K, V>)>,
}

type Find<K, V> = for<'a> fn(&'a LateMaps, &K) -> Option<&'a V>;

impl<K, V> Default for ByMap<K, V> {
    fn default() -> Self {
        HashMap::new().into()
    }
}

impl<K, V> From<HashMap<K, V>> for ByMap<K, V> {
    fn from(ready: HashMap<K, V>) -> Self {
        Self { ready, late: None }
    }
}

impl<K, V> ByMap<K, V> {
    pub fn new(ready: HashMap<K, V>, late: Option<&Arc<LateMaps>>, find: Find<K, V>) -> Self {
        Self { ready, late: late.map(|maps| (Arc::clone(maps), find)) }
    }
}

impl<K: Eq + Hash, V> Lookup<K, V> for ByMap<K, V> {
    fn get(&self, key: &K) -> Option<&V> {
        self.ready.get(key).or_else(|| self.late.as_ref().and_then(|(maps, find)| find(maps, key)))
    }

    fn is_empty(&self) -> bool {
        self.ready.is_empty() && self.late.is_none()
    }
}

struct LateMap {
    slot: WorldSlot,
    open: OnceLock<OpenMap>,
}

struct OpenMap {
    map: LoadedMap,
    objs: Vec<MapObjInstance>,
    safe: Option<SafeCells>,
}

pub(crate) struct LateMaps {
    maps: HashMap<i32, LateMap>,
    /// The maps that have their people.
    peopled: Mutex<HashSet<i32>>,
    /// Its own view of the data, because a caller can hold the lock of the world. No other lock is
    /// taken while this one is held.
    root: Mutex<DataRoot>,
    placed: PlacedNpcs,
    gates: GateSeeds,
    rules: MapRules,
    objs: AtomicU32,
}

impl LateMaps {
    pub fn new(root: DataRoot, slots: Vec<WorldSlot>, gates: GateSeeds, rules: MapRules) -> Self {
        let late = |slot: WorldSlot| (slot.id, LateMap { slot, open: OnceLock::new() });
        Self {
            maps: slots.into_iter().map(late).collect(),
            peopled: Mutex::default(),
            placed: PlacedNpcs::load(&root),
            root: Mutex::new(root),
            gates,
            rules,
            objs: AtomicU32::new(0),
        }
    }

    fn open(&self, id: i32) -> Option<&OpenMap> {
        let late = self.maps.get(&id)?;
        Some(late.open.get_or_init(|| {
            let root = self.root.lock().expect("root of the maps");
            let mut map = load_map(&root, &late.slot).unwrap_or_default();
            self.placed.place(std::slice::from_mut(&mut map));
            let mut objs = build_map_objs(&root, std::slice::from_ref(&map));
            let first = self.objs.fetch_add(objs.len() as u32, Ordering::Relaxed);
            for obj in &mut objs {
                obj.id += first;
            }
            let safe = safe_zones_of(std::slice::from_ref(&map), &self.gates, &self.rules).remove(&id);
            println!("opened map {id}: {} cells, {} npcs", map.cells, map.npcs.len());
            OpenMap { map, objs, safe }
        }))
    }

    /// The maps that have their people. Take this before every other lock of the world, and hold it
    /// until the people of a new map are in the world.
    pub fn peopled(&self) -> MutexGuard<'_, HashSet<i32>> {
        self.peopled.lock().expect("peopled")
    }

    pub fn map(&self, id: i32) -> Option<&LoadedMap> {
        self.open(id).map(|open| &open.map)
    }

    #[cfg(test)]
    pub fn is_open(&self, id: i32) -> bool {
        self.maps[&id].open.get().is_some()
    }

    pub fn root(&self) -> &Mutex<DataRoot> {
        &self.root
    }

    pub fn objs(&self, id: i32) -> &[MapObjInstance] {
        self.open(id).map_or(&[], |open| &open.objs)
    }

    pub fn obstacles(&self, &(id, x, y): &CellKey) -> Option<&Obstacles> {
        self.open(id)?.map.obstacles.get(&(x, y))
    }

    pub fn trap(&self, &(id, x, y): &CellKey) -> Option<&u32> {
        self.open(id)?.map.traps.get(&(x, y))
    }

    pub fn safe_zone(&self, id: &i32) -> Option<&SafeCells> {
        self.open(*id)?.safe.as_ref()
    }
}
