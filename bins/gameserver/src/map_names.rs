//! The names of the maps, for news and for the windows of the player.

use std::collections::HashMap;

use jx_data::{DataRoot, TabFile};

use crate::region::LoadedMap;

/// Names that the pack gives to maps. They win over the names of `MapList.ini`.
const MAP_NAMES: &str = r"\settings\map_names.txt";

#[derive(Debug, Clone, Default)]
pub struct MapNames(HashMap<i32, String>);

impl MapNames {
    pub fn load(root: &DataRoot, maps: &[LoadedMap]) -> Self {
        Self::with(names_of_map_list(root), &names_of_pack(root), maps)
    }

    /// Only a loaded map gets its name from the pack, or from its folder when no list has it.
    fn with(mut names: HashMap<i32, String>, of_pack: &HashMap<i32, String>, maps: &[LoadedMap]) -> Self {
        for map in maps {
            if let Some(name) = of_pack.get(&map.id) {
                names.insert(map.id, name.clone());
            } else {
                names.entry(map.id).or_insert_with(|| {
                    map.folder.rsplit(['\\', '/']).next().unwrap_or(&map.folder).to_string()
                });
            }
        }
        Self(names)
    }

    pub fn label(&self, map: i32) -> String {
        self.0.get(&map).cloned().unwrap_or_else(|| format!("Bản đồ {map}"))
    }

    pub fn pairs(&self) -> Vec<(i32, String)> {
        self.0.iter().map(|(&map, name)| (map, name.clone())).collect()
    }

    /// The names with the table of the pack `jx`, for tests that do not open a pack.
    #[cfg(test)]
    pub fn of_jx(root: &DataRoot, maps: &[LoadedMap]) -> Self {
        let pack = concat!(env!("CARGO_MANIFEST_DIR"), "/../../packs/jx/server");
        Self::with(names_of_map_list(root), &names_of_pack(&DataRoot::open(pack).expect("packs/jx")), maps)
    }
}

fn names_of_pack(root: &DataRoot) -> HashMap<i32, String> {
    let Ok(text) = root.read_text(MAP_NAMES) else {
        return HashMap::new();
    };
    let table = TabFile::parse(&text);
    (2..=table.height())
        .map(|row| (table.get_int(row, "Map", 0), table.get(row, "Name").unwrap_or_default().to_string()))
        .collect()
}

fn names_of_map_list(root: &DataRoot) -> HashMap<i32, String> {
    let mut out = HashMap::new();
    let Ok(txt) = root.read_text(r"\settings\MapList.ini") else {
        return out;
    };
    for raw in txt.lines() {
        let line = raw.trim();
        let Some((k, v)) = line.split_once('=') else {
            continue;
        };
        let k = k.trim();
        let Some(id_str) = k.strip_suffix("_name") else {
            continue;
        };
        let Ok(wid) = id_str.parse::<i32>() else {
            continue;
        };
        let name = v.trim();
        if !name.is_empty() {
            out.insert(wid, name.to_string());
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn map(id: i32, folder: &str) -> LoadedMap {
        LoadedMap { id, folder: folder.to_string(), ..Default::default() }
    }

    #[test]
    fn a_loaded_map_has_the_name_of_the_pack_then_the_list_then_the_folder() {
        let list = HashMap::from([(1, "List 1".to_string()), (2, "List 2".to_string())]);
        let pack = HashMap::from([(1, "Pack 1".to_string()), (9, "Pack 9".to_string())]);
        let names = MapNames::with(list, &pack, &[map(1, r"a\one"), map(2, r"a\two"), map(3, r"a\three")]);
        assert_eq!([1, 2, 3, 9].map(|id| names.label(id)), ["Pack 1", "List 2", "three", "Bản đồ 9"]);
    }

    #[test]
    fn the_original_game_names_its_villages() {
        let pack = DataRoot::open(concat!(env!("CARGO_MANIFEST_DIR"), "/../../packs/jx/server")).unwrap();
        let names = names_of_pack(&pack);
        assert_eq!(names.len(), 75);
        assert_eq!(names[&53], "Ba Lăng Huyện");
        assert_eq!(names[&245], "Tẩy Tủy Đảo");
    }

    #[test]
    #[cfg_attr(no_server_data, ignore = "cần data/server")]
    fn the_cities_have_the_names_of_the_map_list() {
        let root = DataRoot::open("../../data/server").unwrap();
        let names = names_of_map_list(&root);
        for (wid, expected) in [
            (1, "Phượng Tường"),
            (11, "Thành Đô"),
            (37, "Biện Kinh"),
            (78, "Tương Dương"),
            (80, "Dương Châu"),
            (162, "Đại Lý"),
            (176, "Lâm An"),
        ] {
            assert_eq!(names.get(&wid).map(|s| s.as_str()), Some(expected), "world {wid}");
        }
        assert_eq!(MapNames::of_jx(&root, &[]).label(37), "Biện Kinh");
    }
}
