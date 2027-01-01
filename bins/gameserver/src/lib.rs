//! The JX GameServer. The program in `main.rs` only calls [`run`].

// The admin socket is a Unix domain socket; std has no stable equivalent on Windows.
#[cfg(unix)]
mod admin;
mod aura;
mod battle {
    pub use jx_events::battle::*;
    pub use jx_legacy_loader::load_map_info_files;
}
mod bishop_link;
mod boot;
mod combat;
#[cfg(test)]
mod cuiyan_quest_tests;
#[cfg(test)]
mod fengling_ferry_data_tests;
#[cfg(test)]
mod gaibang_data_tests;
#[cfg(test)]
mod huanghe_yaowang_map_tests;
#[cfg(test)]
mod jail_tests;
#[cfg(test)]
mod killer_cot_data_tests;
#[cfg(test)]
mod killer_cot_scripts_tests;
#[cfg(test)]
mod killer_quest_tests;
#[cfg(test)]
mod kunlun_data_tests;
#[cfg(test)]
mod mission_lua_tests;
use jx_item as item;
mod late_maps;
mod listen;
pub mod local;
mod lua_vm;
mod map_names;
mod map_rules;
mod map_spawns;
use jx_events::mission;
mod menu_state;
mod module;
mod pak_overlay;
mod pk;
mod player {
    use std::sync::LazyLock;
    pub use jx_player::*;

    static SHXT_FACTIONS: LazyLock<FactionTable> = LazyLock::new(jx_legacy_loader::shxt_faction_table);

    pub fn shxt_factions() -> &'static FactionTable {
        &SHXT_FACTIONS
    }

    pub fn faction_id(faction: &str) -> i32 {
        SHXT_FACTIONS.faction_id(faction)
    }

    pub fn faction_id_u8(faction: &str) -> Option<u8> {
        SHXT_FACTIONS.faction_id_u8(faction)
    }

    pub fn faction_camp(faction: &str) -> i32 {
        SHXT_FACTIONS.faction_camp(faction)
    }

    pub fn sect_skill_list(faction: &str) -> &'static [u16] {
        SHXT_FACTIONS.sect_skills(faction)
    }

    pub fn weapon_limit_name(eqt_limit: i32) -> &'static str {
        match eqt_limit {
            -1 => "Tay không (Tháo vũ khí)",
            0 => "Kiếm",
            1 => "Đao",
            2 => "Côn / Bổng",
            3 => "Thương",
            4 => "Chùy",
            5 => "Song Đao",
            100 => "Phi Tiêu",
            101 => "Phi Đao",
            102 => "Tụ Tiễn (Nỏ)",
            _ => "Vũ khí môn phái",
        }
    }

    pub fn horse_check_msg(err: HorseCheckError) -> &'static str {
        match err {
            HorseCheckError::CannotUseMounted => {
                "Kỹ năng này không thể thi triển khi đang cưỡi ngựa! Hãy bấm [M] để xuống ngựa."
            }
            HorseCheckError::RequiresMount => {
                "Kỹ năng này phải cưỡi ngựa mới thi triển được! Hãy bấm [M] để lên ngựa."
            }
            HorseCheckError::InvalidState => "Trạng thái cưỡi ngựa không hợp lệ cho kỹ năng này.",
        }
    }
}
#[cfg(test)]
mod player_combat_tests;
#[cfg(test)]
mod quest_walk;
use jx_player::replenish;
mod social;
mod team;
mod tong;
mod region;
#[cfg(test)]
mod sect_room_tests;
#[cfg(test)]
mod tay_son_dao_tests;
mod world;
#[cfg(test)]
mod wudang_quest_tests;
#[cfg(test)]
mod kiem_cac_map_tests;
#[cfg(test)]
mod xishan_liangshui_map_tests;
#[cfg(test)]
mod truong_giang_map_tests;
#[cfg(test)]
mod tangmen_data_tests;
#[cfg(test)]
mod tong_kim_map_tests;
mod tianwang_data_tests;
mod tianren_data_tests;

use std::env;
use std::io::Write;
use std::process::ExitCode;

use jx_data::{DataRoot, Layer, Pack, Start};

use crate::boot::{boot, print_report};
use crate::module::Modules;
use crate::region::load_all;

/// Starts the server with the arguments of the program, and returns when it stops.
pub fn run() -> ExitCode {
    let mut positional: Vec<String> = Vec::new();
    let mut cli_admins: Vec<String> = Vec::new();
    let mut pack_dir: Option<String> = None;
    let mut raw_args = env::args().skip(1);
    while let Some(arg) = raw_args.next() {
        if let Some(val) = arg
            .strip_prefix("--admin-accounts=")
            .or_else(|| arg.strip_prefix("--admin="))
        {
            cli_admins.extend(val.split(',').map(|s| s.trim().to_string()).filter(|s| !s.is_empty()));
        } else if arg == "--admin-accounts" || arg == "--admin" {
            if let Some(val) = raw_args.next() {
                cli_admins.extend(val.split(',').map(|s| s.trim().to_string()).filter(|s| !s.is_empty()));
            }
        } else if let Some(val) = arg.strip_prefix("--pack=") {
            pack_dir = Some(val.to_string());
        } else if arg == "--pack" {
            pack_dir = raw_args.next();
        } else if arg == "--simbot" {
            env::set_var("JX_SIMBOT_ENABLED", "1");
        } else if let Some(val) = arg.strip_prefix("--simbot=") {
            env::set_var("JX_SIMBOT_ENABLED", val.trim());
        } else {
            positional.push(arg);
        }
    }
    if !cli_admins.is_empty() {
        let mut merged = env::var("JX_ADMIN_CARD_ACCOUNTS").unwrap_or_default();
        if !merged.is_empty() {
            merged.push(',');
        }
        merged.push_str(&cli_admins.join(","));
        env::set_var("JX_ADMIN_CARD_ACCOUNTS", merged);
    }
    let mut args = positional.into_iter();
    let data = args.next().unwrap_or_else(|| "data/server".to_string());
    let port = args
        .next()
        .and_then(|text| text.parse().ok())
        .unwrap_or(6666);
    let goddess_raw = args
        .next()
        .or_else(|| env::var("JX_GODDESS_ADDR").ok())
        .unwrap_or_else(|| "127.0.0.1:5001".to_string());
    let goddess_addr = (!matches!(
        goddess_raw.trim().to_ascii_lowercase().as_str(),
        "" | "none" | "off"
    ))
    .then_some(goddess_raw);
    let bishop_raw = args
        .next()
        .or_else(|| env::var("JX_BISHOP_ADDR").ok())
        .unwrap_or_else(|| "127.0.0.1:5632".to_string());
    let bishop_addr = (!matches!(
        bishop_raw.trim().to_ascii_lowercase().as_str(),
        "" | "none" | "off"
    ))
    .then_some(bishop_raw);
    let public_host = env::var("JX_PUBLIC_HOST")
        .ok()
        .filter(|s| !s.trim().is_empty())
        .unwrap_or_else(|| "127.0.0.1".to_string());
    let (root, start, only_maps, modules) = match open_data(&data, pack_dir.as_deref()) {
        Ok(opened) => opened,
        Err(err) => {
            eprintln!("gameserver: {err}");
            return ExitCode::from(1);
        }
    };
    if let Some((n_paks, n_entries, pak_root)) = pak_overlay::PakOverlay::global().summary() {
        println!(
            "pak overlay: {n_paks} archives ({n_entries} entries) from {}",
            pak_root.display()
        );
    }
    let (slots, player_tables) = find_maps(&root, only_maps.as_deref());
    let maps = load_maps(&root, &slots);
    if let Err(err) = listen::serve(port, root, &maps, start, modules, player_tables, goddess_addr, bishop_addr, public_host) {
        eprintln!("gameserver: {err}");
        return ExitCode::from(1);
    }
    ExitCode::SUCCESS
}

/// Finds these maps, or else all maps of the data, and prints the start report.
fn find_maps(root: &DataRoot, only_maps: Option<&[i32]>) -> (Vec<world::WorldSlot>, player::PlayerTables) {
    let report = boot(root, only_maps);
    print_report(root, &report);
    (report.worlds, jx_legacy_loader::load_player_tables(root))
}

/// Reads all regions of these maps.
fn load_maps(root: &DataRoot, slots: &[world::WorldSlot]) -> Vec<region::LoadedMap> {
    println!("regions");
    let _ = std::io::stdout().flush();
    let maps = load_all(root, slots);
    let cells: usize = maps.iter().map(|map| map.cells).sum();
    let npcs: usize = maps.iter().map(|map| map.npcs.len()).sum();
    println!("loaded {} maps, {cells} cells, {npcs} npcs", maps.len());
    let _ = std::io::stdout().flush();
    maps
}

/// The data folder with the layers of the pack on top of it, the start place, the list of maps and
/// the modules of the pack.
type OpenPack = (DataRoot, Start, Option<Vec<i32>>, Modules);

/// Without a pack in the arguments, it is the original game.
fn open_data(data: &str, pack_dir: Option<&str>) -> Result<OpenPack, Box<dyn std::error::Error>> {
    let pack = match pack_dir {
        Some(dir) => Pack::open(dir)?,
        None => Pack::open(jx_data::original_pack_dir())?,
    };
    open_pack(data, pack)
}

fn open_pack(data: &str, pack: Pack) -> Result<OpenPack, Box<dyn std::error::Error>> {
    println!("pack {}: {}", pack.id, pack.name);
    let modules = Modules::of_pack(&pack.modules).map_err(|err| format!("pack {}: {err}", pack.id))?;
    let mut layers = pack.server;
    layers.push(Layer { dir: data.into(), ..Layer::default() });
    Ok((DataRoot::open_layers(layers)?, pack.start, pack.maps, modules))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::world::WorldState;

    fn server_data() -> Option<DataRoot> {
        let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../data/server");
        DataRoot::open(path).ok()
    }

    #[test]
    #[cfg_attr(no_server_data, ignore = "cần data/server")]
    fn boots_the_gameserver_tree() {
        let Some(root) = server_data() else {
            return;
        };
        if let Some((n_paks, n_entries, pak_root)) = pak_overlay::PakOverlay::global().summary() {
        println!(
            "pak overlay: {n_paks} archives ({n_entries} entries) from {}",
            pak_root.display()
        );
    }
    let report = boot(&root, None);
        assert!(report.missing.is_empty(), "{:?}", report.missing);
        assert!(report.lua_files >= 500);
        assert!(report.worlds.len() >= 121);
        let loaded = report
            .worlds
            .iter()
            .filter(|slot| matches!(slot.state, WorldState::Loaded { .. }))
            .count();
        assert!(loaded >= 117, "expected >=117 loaded worlds, got {loaded}");
        assert!(report.timer_scripts_missing.len() <= 52);
    }
}
