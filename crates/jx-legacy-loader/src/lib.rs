//! Legacy JX `.txt`/`.ini` table loaders and SHXT data adapters.
//!
//! Keeps all legacy disk-format parsing (GBK/UTF-8 tables, Chinese column headers,
//! `\settings\...` paths, and SHXT presets) in one adapter crate so the core gameplay
//! crates (`jx-item`, `jx-player`, `jx-combat`, `jx-aura`, `jx-pk`, `jx-events`)
//! stay free of `jx-data` and file-format dependencies.

pub mod combat;
pub mod events;
pub mod item;
pub mod player;
pub mod quest_coord;
pub mod skill_names;

pub use combat::{
    load_npc_gold_templates, load_npc_names_vi, load_npc_templates, translate_npc_name_vi,
};
pub use events::{
    load_id_script_table, load_map_info_files, load_mission_manager, load_system_time_tasks,
};
pub use item::{
    load_item_catalog, load_repair_params, parse_drop_rate_table, parse_enchase_row,
    KTC_SOURCE_SHOPS,
};
pub use player::{load_pk_config, load_player_tables, shxt_faction_table};
pub use skill_names::skill_vi_name;
