//! In-game admin `Công cụ thử` (Test Tool) panel extending SHXT dev/testing workflows.
//!
//! Toggle with `Alt + P` or the red gear button to the left of the top HUD healthbar (next to `Cấp`).
//! Access is gated on both sides:
//! - Client only opens the panel and shows the gear button after the server sends `admin_access 1`.
//! - Server validates `JX_ADMIN_CARD_ACCOUNTS` (`is_admin`) on every `test_tool` command.
//!
//! SHXT scope: strictly capped at skill 90 (no 120/150+).

use bevy::input::keyboard::KeyboardInput;
use bevy::input::mouse::MouseWheel;
use bevy::prelude::*;

use crate::auto_ui::{
    FLAT_BORDER, FLAT_BTN_ACTIVE, FLAT_BTN_ACTIVE_BORDER, FLAT_BTN_BG, FLAT_BTN_BORDER,
    FLAT_BTN_DANGER, FLAT_BTN_GOLD, FLAT_DIVIDER, FLAT_HEADER_BG, FLAT_PANEL_BG, FLAT_TEXT_GOLD,
    FLAT_TEXT_LABEL, FLAT_TEXT_MAIN, FLAT_TEXT_MUTED,
};
use crate::bitmap_font::BitmapText;
use crate::hud_ui::PlayerStats;
use crate::inv_ui::format_magic_line_with_param3;
use crate::minimap::format_scene_pos;
use crate::module::ClientSet;
use crate::ui_kit::{
    hit_test_opt, wheel_line_delta, InputOutcome, KeyboardFocusOwner, ModalPromptState,
    NumberField, ScrollListState, TabBarState, TextField, UiKeyboardFocus, UiWindow,
    UiWindowClosed,
};
use crate::ui_manager::{UiLayer, UiPointerState, UiSurface, UiSurfaceKind};
use crate::{Form, Net, Player};

pub const TEST_TOOL_WINDOW_ID: &str = "test_tool";
pub const TEST_TOOL_FOCUS_KEY: &str = "test_tool";
pub const TEST_TOOL_SIZE: Vec2 = Vec2::new(468.0, 490.0);
/// Left portion of the header bar reserved for dragging (leaves room for the 4 tabs + `[X]`).
pub const HEADER_DRAG_MAX_X: f32 = 210.0;
pub const GEAR_BTN_SIZE: f32 = 22.0;

const SERIES_NAMES: [&str; 5] = ["Kim", "Mộc", "Thủy", "Hỏa", "Thổ"];

/// `0` = Reset về chữ trắng (`faction none`), `1..=10` = faction index `0..=9`.
const FACTION_CHOICES: [(&str, &str); 11] = [
    ("Reset về chữ trắng", "none"),
    ("Thiếu Lâm (Kim)", "0"),
    ("Thiên Vương (Kim)", "1"),
    ("Đường Môn (Mộc)", "2"),
    ("Ngũ Độc (Mộc)", "3"),
    ("Nga Mi (Thủy)", "4"),
    ("Thúy Yên (Thủy)", "5"),
    ("Cái Bang (Hỏa)", "6"),
    ("Thiên Nhẫn (Hỏa)", "7"),
    ("Võ Đang (Thổ)", "8"),
    ("Côn Lôn (Thổ)", "9"),
];

const POINT_KINDS: [(&str, &str); 4] = [
    ("Kỹ năng", "skill"),
    ("Tiềm năng", "attr"),
    ("Danh vọng", "repute"),
    ("Lãnh đạo", "lead"),
];

const ITEM_CATS: [(&str, &str); 6] = [
    ("Tất cả", "all"),
    ("Trang bị", "equip"),
    ("Hoàng Kim", "gold"),
    ("Ngựa", "horse"),
    ("Thuốc", "potion"),
    ("Vật phẩm", "magic"),
];

const MAP_GROUPS: [&str; 6] = [
    "Tất cả",
    "Thành / Thôn",
    "Bãi luyện công",
    "Môn phái",
    "Động / Bãi phụ",
    "Đảo / Khác",
];

const SMALL_GOLD_BOSSES: [(&str, &str); 10] = [
    ("Ngẫu nhiên", "random"),
    ("Đạo Thanh Chân Nhân", "562"),
    ("Gia Luật Tị Ly", "563"),
    ("Hoàn Nhan Tuyết Y", "564"),
    ("Đoan Mộc Duệ", "565"),
    ("Cổ Bách", "566"),
    ("Chung Linh Tú", "567"),
    ("Hà Linh Phiêu", "568"),
    ("Lam Y Y", "582"),
    ("Mạnh Thương Lương", "583"),
];

const BIG_GOLD_BOSSES: [(&str, &str); 11] = [
    ("Ngẫu nhiên", "random"),
    ("Vương Tá", "739"),
    ("Huyền Giác Đại Sư", "740"),
    ("Đường Bất Nhiễm", "741"),
    ("Bạch Doanh Doanh", "742"),
    ("Thanh Tuyệt Sư Thái", "743"),
    ("Yên Hiểu Trái", "744"),
    ("Hà Nhân Ngã", "745"),
    ("Đơn Tư Nam", "746"),
    ("Tuyền Cơ Tử", "747"),
    ("Hàn Mông", "748"),
];

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum TestToolTab {
    #[default]
    Character,
    Item,
    Map,
    Monster,
}

impl TestToolTab {
    pub const ALL: [(Self, &'static str); 4] = [
        (Self::Character, "Nhân vật"),
        (Self::Item, "Đồ"),
        (Self::Map, "Bản đồ"),
        (Self::Monster, "Quái"),
    ];

    pub fn index(self) -> usize {
        Self::ALL.iter().position(|(t, _)| *t == self).unwrap_or(0)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DropdownId {
    PointKind,
    Faction,
    MobSeries,
    BossHk,
    CustomAttr(usize),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum InputId {
    Level,
    Exp,
    Silver,
    Points,
    ItemQuery,
    CustomVal(usize),
    MapQuery,
    TpX,
    TpY,
    MobQuery,
    MobLevel,
    MobCount,
}

#[derive(Clone, Debug)]
#[allow(dead_code)]
pub struct ItemRow {
    pub key: String,
    pub cat: String,
    pub detail: u8,
    pub level: i32,
    pub quality: u8,
    pub customizable: bool,
    pub fixed_series: i32,
    pub name: String,
    pub summary: String,
}

#[derive(Clone, Copy, Debug)]
#[allow(dead_code)]
pub struct MagicOpt {
    pub attr_id: u16,
    pub req_level: i32,
    pub min_val: i32,
    pub max_val: i32,
    pub min_val3: i32,
    pub max_val3: i32,
}

#[derive(Clone, Debug)]
pub struct CustomLineChoice {
    pub attr_id: u16,
    pub req_level: i32,
    pub val: NumberField,
}

#[derive(Clone, Debug)]
pub struct MapRow {
    pub world_id: i32,
    pub group: String,
    pub name: String,
    pub min_lv: i32,
    pub max_lv: i32,
}

#[derive(Clone, Debug)]
#[allow(dead_code)]
pub struct MobRow {
    pub template_id: i32,
    pub here: bool,
    pub series: i32,
    pub kind: i32,
    pub name: String,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct DevFlagsState {
    pub god: bool,
    pub one_hit: bool,
    pub no_mana: bool,
    pub no_cd: bool,
    pub no_spawn: bool,
}

#[derive(Resource, Clone, Debug)]
pub struct TestToolState {
    pub admin_access: bool,
    pub open: bool,
    pub tab: TestToolTab,
    pub dirty: bool,
    pub status: String,
    pub focused: Option<InputId>,
    pub open_dropdown: Option<DropdownId>,
    pub dropdown_scroll: ScrollListState,
    pub flags: DevFlagsState,

    // Character tab
    pub level_in: NumberField,
    pub exp_in: NumberField,
    pub silver_in: NumberField,
    pub points_kind: usize,
    pub points_in: NumberField,
    pub faction_idx: usize,

    // Item tab
    pub item_query: TextField,
    pub item_cat: usize,
    pub item_total: usize,
    pub item_rows: Vec<ItemRow>,
    pub item_building: Vec<ItemRow>,
    pub item_scroll: ScrollListState,
    pub item_selected: Option<String>,
    pub item_loaded: bool,
    pub custom_open: bool,
    pub custom_series: u8,
    pub custom_opts: [Vec<MagicOpt>; 6],
    pub custom_opts_building: Option<(usize, Vec<MagicOpt>)>,
    pub custom_lines: [Option<CustomLineChoice>; 6],

    // Map tab
    pub map_query: TextField,
    pub map_group: usize,
    pub map_rows: Vec<MapRow>,
    pub map_building: Vec<MapRow>,
    pub map_scroll: ScrollListState,
    pub map_loaded: bool,
    pub tp_x: NumberField,
    pub tp_y: NumberField,
    pub click_tp: bool,

    // Monster tab
    pub mob_query: TextField,
    pub mob_rows: Vec<MobRow>,
    pub mob_building: Vec<MobRow>,
    pub mob_scroll: ScrollListState,
    pub mob_selected: Option<i32>,
    pub mob_loaded: bool,
    pub mob_level: NumberField,
    pub mob_count: NumberField,
    pub mob_series: i32, // -1 = random, 0..=4 = element
    pub mob_boss: bool,
    pub mob_aggro: bool,
    pub mob_alive: usize,
    pub mob_boss_count: usize,
    pub boss_hk_big: bool,
    pub boss_hk_idx: usize,

    // Live refresh signatures
    last_stats_sig: (i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, u8),
    last_pos_sig: (i32, i32, i32),
}

impl Default for TestToolState {
    fn default() -> Self {
        Self {
            admin_access: false,
            open: false,
            tab: TestToolTab::Character,
            dirty: true,
            status: String::new(),
            focused: None,
            open_dropdown: None,
            dropdown_scroll: ScrollListState::new(9),
            flags: DevFlagsState::default(),

            level_in: NumberField::new(1, 200).with_initial(90).with_max_digits(3),
            exp_in: NumberField::new(1, 2_000_000_000).with_initial(100_000).with_max_digits(10),
            silver_in: NumberField::new(1, 2_000_000_000).with_initial(100_000).with_max_digits(10),
            points_kind: 0,
            points_in: NumberField::new(1, 100_000).with_initial(100).with_max_digits(9),
            faction_idx: 0,

            item_query: TextField::new().with_max_bytes(64).with_allow_spaces(true),
            item_cat: 0,
            item_total: 0,
            item_rows: Vec::new(),
            item_building: Vec::new(),
            item_scroll: ScrollListState::new(7),
            item_selected: None,
            item_loaded: false,
            custom_open: false,
            custom_series: 0,
            custom_opts: Default::default(),
            custom_opts_building: None,
            custom_lines: Default::default(),

            map_query: TextField::new().with_max_bytes(64).with_allow_spaces(true),
            map_group: 0,
            map_rows: Vec::new(),
            map_building: Vec::new(),
            map_scroll: ScrollListState::new(8),
            map_loaded: false,
            tp_x: NumberField::new(0, 9999).with_initial(200).with_max_digits(4),
            tp_y: NumberField::new(0, 9999).with_initial(200).with_max_digits(4),
            click_tp: false,

            mob_query: TextField::new().with_max_bytes(64).with_allow_spaces(true),
            mob_rows: Vec::new(),
            mob_building: Vec::new(),
            mob_scroll: ScrollListState::new(6),
            mob_selected: None,
            mob_loaded: false,
            mob_level: NumberField::new(0, 200).with_initial(0).with_max_digits(3),
            mob_count: NumberField::new(1, 50).with_initial(5).with_max_digits(2),
            mob_series: -1,
            mob_boss: false,
            mob_aggro: false,
            mob_alive: 0,
            mob_boss_count: 0,
            boss_hk_big: false,
            boss_hk_idx: 0,

            last_stats_sig: (0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0),
            last_pos_sig: (0, 0, 0),
        }
    }
}

impl TestToolState {
    pub fn tab_bar(&self) -> TabBarState {
        let mut bar = TabBarState::new(TestToolTab::ALL.len());
        bar.select(self.tab.index());
        bar
    }

    pub fn toggle(&mut self) {
        if !self.admin_access {
            return;
        }
        self.open = !self.open;
        if !self.open {
            self.focused = None;
            self.open_dropdown = None;
        }
        self.dirty = true;
    }

    pub fn close(&mut self) {
        if self.open || self.focused.is_some() || self.open_dropdown.is_some() {
            self.open = false;
            self.focused = None;
            self.open_dropdown = None;
            self.dirty = true;
        }
    }

    pub fn reset_session(&mut self) {
        *self = Self::default();
    }

    pub fn current_map_name(&self, world_id: i32) -> String {
        self.map_rows
            .iter()
            .find(|m| m.world_id == world_id)
            .map(|m| m.name.clone())
            .unwrap_or_else(|| format!("Bản đồ {world_id}"))
    }

    pub fn selected_item(&self) -> Option<&ItemRow> {
        let key = self.item_selected.as_deref()?;
        self.item_rows.iter().find(|r| r.key == key)
    }

    pub fn selected_mob(&self) -> Option<&MobRow> {
        let id = self.mob_selected?;
        self.mob_rows.iter().find(|r| r.template_id == id)
    }

    pub fn filtered_maps(&self) -> Vec<&MapRow> {
        let group_filter = MAP_GROUPS.get(self.map_group).copied().unwrap_or("Tất cả");
        let tokens = query_tokens(self.map_query.trimmed());
        self.map_rows
            .iter()
            .filter(|m| {
                (group_filter == "Tất cả" || m.group == group_filter)
                    && (tokens.is_empty() || {
                        let hay = fold_vi(&format!("{} {}", m.name, m.world_id));
                        tokens.iter().all(|t| hay.contains(t.as_str()))
                    })
            })
            .collect()
    }

    /// Parses server protocol lines (`admin_access ...` and `tt_*`). Returns `true` if consumed.
    pub fn handle_line(&mut self, line: &str) -> bool {
        if let Some(rest) = line.strip_prefix("admin_access ") {
            let on = rest.trim() == "1";
            self.admin_access = on;
            self.flags = DevFlagsState::default();
            self.click_tp = false;
            if !on {
                self.open = false;
                self.focused = None;
                self.open_dropdown = None;
            }
            self.dirty = true;
            return true;
        }
        if let Some(rest) = line.strip_prefix("tt_flags ") {
            let nums: Vec<bool> = rest.split_whitespace().map(|v| v == "1").collect();
            if nums.len() >= 5 {
                self.flags = DevFlagsState {
                    god: nums[0],
                    one_hit: nums[1],
                    no_mana: nums[2],
                    no_cd: nums[3],
                    no_spawn: nums[4],
                };
                self.dirty = true;
            }
            return true;
        }
        if let Some(rest) = line.strip_prefix("tt_item_list_begin ") {
            self.item_total = rest.trim().parse::<usize>().unwrap_or(0);
            self.item_building.clear();
            return true;
        }
        if let Some(rest) = line.strip_prefix("tt_item ") {
            let cols: Vec<&str> = rest.splitn(9, '|').collect();
            if cols.len() == 9 {
                self.item_building.push(ItemRow {
                    key: cols[0].to_string(),
                    cat: cols[1].to_string(),
                    detail: cols[2].parse().unwrap_or(0),
                    level: cols[3].parse().unwrap_or(1),
                    quality: cols[4].parse().unwrap_or(0),
                    customizable: cols[5] == "1",
                    fixed_series: cols[6].parse().unwrap_or(-1),
                    name: cols[7].to_string(),
                    summary: cols[8].to_string(),
                });
            }
            return true;
        }
        if line == "tt_item_list_end" {
            self.item_rows = std::mem::take(&mut self.item_building);
            self.item_loaded = true;
            self.item_scroll.set_total(self.item_rows.len());
            self.item_scroll.offset = 0;
            if self
                .item_selected
                .as_deref()
                .is_none_or(|k| !self.item_rows.iter().any(|r| r.key == k))
            {
                self.item_selected = self.item_rows.first().map(|r| r.key.clone());
                self.custom_open = false;
            }
            self.dirty = true;
            return true;
        }
        if let Some(rest) = line.strip_prefix("tt_magic_opts_begin ") {
            let slot = rest.trim().parse::<usize>().unwrap_or(0).min(5);
            self.custom_opts_building = Some((slot, Vec::new()));
            return true;
        }
        if let Some(rest) = line.strip_prefix("tt_magic_opt ") {
            let cols: Vec<&str> = rest.split('|').collect();
            if cols.len() >= 6 {
                if let Some((_, list)) = self.custom_opts_building.as_mut() {
                    list.push(MagicOpt {
                        attr_id: cols[0].parse().unwrap_or(0),
                        req_level: cols[1].parse().unwrap_or(1),
                        min_val: cols[2].parse().unwrap_or(0),
                        max_val: cols[3].parse().unwrap_or(0),
                        min_val3: cols[4].parse().unwrap_or(0),
                        max_val3: cols[5].parse().unwrap_or(0),
                    });
                }
            }
            return true;
        }
        if line == "tt_magic_opts_end" {
            if let Some((slot, list)) = self.custom_opts_building.take() {
                self.custom_opts[slot] = list;
                self.dirty = true;
            }
            return true;
        }
        if line == "tt_map_list_begin" {
            self.map_building.clear();
            return true;
        }
        if let Some(rest) = line.strip_prefix("tt_map ") {
            let cols: Vec<&str> = rest.splitn(5, '|').collect();
            if cols.len() == 5 {
                self.map_building.push(MapRow {
                    world_id: cols[0].parse().unwrap_or(0),
                    group: cols[1].to_string(),
                    name: cols[2].to_string(),
                    min_lv: cols[3].parse().unwrap_or(0),
                    max_lv: cols[4].parse().unwrap_or(0),
                });
            }
            return true;
        }
        if line == "tt_map_list_end" {
            self.map_rows = std::mem::take(&mut self.map_building);
            self.map_loaded = true;
            self.map_scroll.set_total(self.filtered_maps().len());
            self.map_scroll.offset = 0;
            self.dirty = true;
            return true;
        }
        if let Some(rest) = line.strip_prefix("tt_mob_status ") {
            let nums: Vec<usize> = rest.split_whitespace().filter_map(|v| v.parse().ok()).collect();
            if nums.len() >= 3 {
                self.mob_alive = nums[0];
                self.mob_boss_count = nums[1];
                self.flags.no_spawn = nums[2] == 1;
                self.dirty = true;
            }
            return true;
        }
        if line == "tt_mob_list_begin" {
            self.mob_building.clear();
            return true;
        }
        if let Some(rest) = line.strip_prefix("tt_mob ") {
            let cols: Vec<&str> = rest.splitn(5, '|').collect();
            if cols.len() == 5 {
                self.mob_building.push(MobRow {
                    template_id: cols[0].parse().unwrap_or(0),
                    here: cols[1] == "1",
                    series: cols[2].parse().unwrap_or(0),
                    kind: cols[3].parse().unwrap_or(0),
                    name: cols[4].to_string(),
                });
            }
            return true;
        }
        if line == "tt_mob_list_end" {
            self.mob_rows = std::mem::take(&mut self.mob_building);
            self.mob_loaded = true;
            self.mob_scroll.set_total(self.mob_rows.len());
            self.mob_scroll.offset = 0;
            if self
                .mob_selected
                .is_none_or(|id| !self.mob_rows.iter().any(|r| r.template_id == id))
            {
                self.mob_selected = self.mob_rows.first().map(|r| r.template_id);
            }
            self.dirty = true;
            return true;
        }
        false
    }
}

pub fn format_van_luong(cash: i32) -> String {
    let neg = cash < 0;
    let abs = cash.unsigned_abs();
    let van = abs / 10_000;
    let luong = abs % 10_000;
    let sign = if neg { "-" } else { "" };
    if van > 0 && luong > 0 {
        format!("{sign}{van} vạn {luong} lượng")
    } else if van > 0 {
        format!("{sign}{van} vạn")
    } else {
        format!("{sign}{luong} lượng")
    }
}

pub fn fold_vi(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for ch in s.chars() {
        let lower = ch.to_lowercase().next().unwrap_or(ch);
        let mapped = match lower {
            'à' | 'á' | 'ạ' | 'ả' | 'ã' | 'â' | 'ầ' | 'ấ' | 'ậ' | 'ẩ' | 'ẫ' | 'ă' | 'ằ' | 'ắ'
            | 'ặ' | 'ẳ' | 'ẵ' => 'a',
            'è' | 'é' | 'ẹ' | 'ẻ' | 'ẽ' | 'ê' | 'ề' | 'ế' | 'ệ' | 'ể' | 'ễ' => 'e',
            'ì' | 'í' | 'ị' | 'ỉ' | 'ĩ' => 'i',
            'ò' | 'ó' | 'ọ' | 'ỏ' | 'õ' | 'ô' | 'ồ' | 'ố' | 'ộ' | 'ổ' | 'ỗ' | 'ơ' | 'ờ' | 'ớ'
            | 'ợ' | 'ở' | 'ỡ' => 'o',
            'ù' | 'ú' | 'ụ' | 'ủ' | 'ũ' | 'ư' | 'ừ' | 'ứ' | 'ự' | 'ử' | 'ữ' => 'u',
            'ỳ' | 'ý' | 'ỵ' | 'ỷ' | 'ỹ' => 'y',
            'đ' => 'd',
            c => c,
        };
        out.push(mapped);
    }
    out
}

fn query_tokens(query: &str) -> Vec<String> {
    fold_vi(query.trim())
        .split_whitespace()
        .map(str::to_string)
        .collect()
}

fn magic_attr_label(attr_id: u16) -> String {
    let raw = format_magic_line_with_param3(attr_id, 0, 0);
    raw.replace("+0", "").replace("0%", "").trim().to_string()
}

fn unique_attrs_for_slot(opts: &[MagicOpt], used: &[u16], keep: Option<u16>) -> Vec<u16> {
    let mut ids = Vec::new();
    for o in opts {
        if ids.contains(&o.attr_id) {
            continue;
        }
        if used.contains(&o.attr_id) && keep != Some(o.attr_id) {
            continue;
        }
        ids.push(o.attr_id);
    }
    ids
}

fn levels_for_attr(opts: &[MagicOpt], attr_id: u16) -> Vec<&MagicOpt> {
    let mut rows: Vec<&MagicOpt> = opts.iter().filter(|o| o.attr_id == attr_id).collect();
    rows.sort_by_key(|o| o.req_level);
    rows
}

fn opt_range(opt: &MagicOpt) -> (i32, i32) {
    (opt.min_val.min(opt.max_val), opt.min_val.max(opt.max_val))
}

#[derive(Component)]
pub struct TestToolRoot;

/// Marker on the red gear button next to `Cấp` on the top HUD healthbar.
#[derive(Component)]
pub struct TestToolHudBtn;

/// Procedurally builds a crisp RGBA red gear icon for [`TestToolHudBtn`].
pub fn build_red_gear_icon(size: u32) -> Image {
    let s = size.max(12);
    let mut data = vec![0u8; (s * s * 4) as usize];
    let c = (s as f32 - 1.0) * 0.5;
    let r_max = s as f32 * 0.46;
    let r_root = s as f32 * 0.34;
    let r_inner = s as f32 * 0.145;
    let teeth = 8.0_f32;
    for y in 0..s {
        for x in 0..s {
            let dx = x as f32 - c;
            let dy = y as f32 - c;
            let dist = (dx * dx + dy * dy).sqrt();
            let ang = dy.atan2(dx);
            // Smooth square-ish tooth wave for crisp 8-tooth gear silhouette.
            let wave = (ang * teeth).cos();
            let r_outer = if wave > 0.25 {
                r_max
            } else if wave < -0.25 {
                r_root
            } else {
                r_root + (r_max - r_root) * ((wave + 0.25) / 0.5)
            };
            let idx = ((y * s + x) * 4) as usize;
            if dist <= r_outer && dist >= r_inner {
                let border = (r_outer - dist) < 1.1 || (dist - r_inner) < 1.0;
                if border {
                    data[idx] = 120;
                    data[idx + 1] = 16;
                    data[idx + 2] = 16;
                    data[idx + 3] = 255;
                } else {
                    let shade = (1.0 - (dy / r_max) * 0.22).clamp(0.72, 1.15);
                    data[idx] = (232.0 * shade).clamp(0.0, 255.0) as u8;
                    data[idx + 1] = (46.0 * shade).clamp(0.0, 255.0) as u8;
                    data[idx + 2] = (46.0 * shade).clamp(0.0, 255.0) as u8;
                    data[idx + 3] = 255;
                }
            }
        }
    }
    Image::new(
        bevy::render::render_resource::Extent3d {
            width: s,
            height: s,
            depth_or_array_layers: 1,
        },
        bevy::render::render_resource::TextureDimension::D2,
        data,
        bevy::render::render_resource::TextureFormat::Rgba8UnormSrgb,
        default(),
    )
}

pub fn is_toggle_hotkey_pressed(keys: &ButtonInput<KeyCode>) -> bool {
    let alt = keys.any_pressed([KeyCode::AltLeft, KeyCode::AltRight]);
    let ctrl = keys.any_pressed([KeyCode::ControlLeft, KeyCode::ControlRight]);
    alt && !ctrl && keys.just_pressed(KeyCode::KeyP)
}

#[derive(Component, Clone, Copy, Debug, PartialEq, Eq)]
pub enum DropdownBtn {
    Close,
    Scroll(isize),
    Select(DropdownId, usize),
}

#[derive(Component, Clone, Copy, Debug, PartialEq, Eq)]
pub enum TestToolBtn {
    Close,
    Tab(TestToolTab),
    Focus(InputId),
    OpenDropdown(DropdownId),

    // Character tab
    LevelSetInput,
    LevelDelta(i32),
    ExpPct(i32),
    ExpAddInput,
    SilverVan(i32),
    SilverAddInput,
    PointsAddInput,
    Heal,
    ToggleFlag(&'static str),
    Durability(&'static str),
    SwitchFaction,
    SkillsLearnBasic,
    SkillsMax,
    SkillsReset,
    Skills90Learn,
    Skills90Remove,

    // Item tab
    ItemCat(usize),
    ItemSearch,
    ItemScroll(isize),
    ItemPick(usize),
    ItemAddSelected,
    ItemCreateRandom,
    BagClearConfirm,
    CustomToggle,
    CustomSeries(u8),
    CustomClearLine(usize),
    CustomStepLv(usize, isize),
    CustomMaxAll,
    CustomCreate,

    // Map tab
    MapGroup(usize),
    MapScroll(isize),
    MapWarp(i32),
    TpClient,
    ToggleClickTp,

    // Monster tab
    MobSearch,
    MobScroll(isize),
    MobPick(usize),
    ToggleMobBoss,
    ToggleMobAggro,
    MobSpawn,
    MobDummy,
    MobBossZone,
    ToggleBossHkTier,
    BossHkSpawn,
    MobKillAll,
    MobClearAll,
    ToggleNoSpawn,
}

pub fn plugin(app: &mut App) {
    app.init_resource::<TestToolState>().add_systems(
        Update,
        (
            handle_test_tool_input
                .in_set(ClientSet::Input)
                .before(crate::ui_manager::handle_escape_key),
            sync_test_tool_hud_btn.in_set(ClientSet::Draw),
            rebuild_test_tool_ui
                .in_set(ClientSet::Draw)
                .before(crate::ui_kit::sync_ui_windows),
        ),
    );
}

fn send_cmd(net: Option<&Net>, state: &mut TestToolState, cmd: impl Into<String>) {
    let cmd = cmd.into();
    if let Some(net) = net {
        let _ = net.tx.send(cmd.clone());
    }
    state.status = format!("Gửi: {cmd}");
    state.dirty = true;
}

fn request_magic_opts_for_item(net: Option<&Net>, state: &mut TestToolState) {
    let Some(item) = state.selected_item().cloned() else {
        return;
    };
    let series = if item.fixed_series >= 0 {
        item.fixed_series.clamp(0, 4) as u8
    } else {
        state.custom_series.min(4)
    };
    state.custom_series = series;
    for slot in 0..6 {
        state.custom_opts[slot].clear();
        if let Some(net) = net {
            let _ = net.tx.send(format!("test_tool item_magic_opts {} {slot} {series}", item.detail));
        }
    }
}

fn dropdown_options(state: &TestToolState, id: DropdownId) -> (String, Vec<String>, Option<usize>) {
    match id {
        DropdownId::PointKind => (
            "Chọn loại điểm".to_string(),
            POINT_KINDS.iter().map(|(l, _)| (*l).to_string()).collect(),
            Some(state.points_kind % POINT_KINDS.len()),
        ),
        DropdownId::Faction => (
            "Chọn môn phái".to_string(),
            FACTION_CHOICES.iter().map(|(l, _)| (*l).to_string()).collect(),
            Some(state.faction_idx % FACTION_CHOICES.len()),
        ),
        DropdownId::MobSeries => {
            let mut opts = vec!["Ngẫu nhiên".to_string()];
            opts.extend(SERIES_NAMES.iter().map(|s| (*s).to_string()));
            let cur = if state.mob_series < 0 { 0 } else { (state.mob_series + 1) as usize };
            ("Chọn ngũ hành".to_string(), opts, Some(cur))
        }
        DropdownId::BossHk => {
            let opts: Vec<String> = if state.boss_hk_big {
                BIG_GOLD_BOSSES.iter().map(|(n, _)| (*n).to_string()).collect()
            } else {
                SMALL_GOLD_BOSSES.iter().map(|(n, _)| (*n).to_string()).collect()
            };
            let len = opts.len();
            (
                if state.boss_hk_big { "Chọn Boss Đại HK" } else { "Chọn Boss Tiểu HK" }.to_string(),
                opts,
                Some(state.boss_hk_idx % len),
            )
        }
        DropdownId::CustomAttr(slot) => {
            let used: Vec<u16> = state
                .custom_lines
                .iter()
                .enumerate()
                .filter(|(i, _)| *i != slot)
                .filter_map(|(_, l)| l.as_ref().map(|c| c.attr_id))
                .collect();
            let keep = state.custom_lines[slot].as_ref().map(|c| c.attr_id);
            let ids = unique_attrs_for_slot(&state.custom_opts[slot], &used, keep);
            let cur = keep.and_then(|k| ids.iter().position(|&id| id == k));
            let opts = ids.into_iter().map(magic_attr_label).collect();
            (format!("Chọn thuộc tính dòng {}", slot + 1), opts, cur)
        }
    }
}

fn format_btn_cmd(btn: TestToolBtn, state: &TestToolState, current_level: i32) -> Option<String> {
    match btn {
        TestToolBtn::LevelDelta(d) => Some(format!("test_tool level {}", (current_level + d).clamp(1, 200))),
        TestToolBtn::LevelSetInput => Some(format!("test_tool level {}", state.level_in.value().clamp(1, 200))),
        TestToolBtn::ExpPct(pct) => Some(format!("test_tool exp_pct {}", pct.clamp(1, 100))),
        TestToolBtn::ExpAddInput => Some(format!("test_tool exp {}", state.exp_in.value().max(1))),
        TestToolBtn::SilverVan(van) => Some(format!("test_tool silver_van {van}")),
        TestToolBtn::SilverAddInput => Some(format!("test_tool silver {}", state.silver_in.value().max(1))),
        TestToolBtn::PointsAddInput => {
            let (_, kind) = POINT_KINDS[state.points_kind % POINT_KINDS.len()];
            Some(format!("test_tool points {kind} {}", state.points_in.value().max(1)))
        }
        TestToolBtn::Heal => Some("test_tool heal".to_string()),
        TestToolBtn::Durability(mode) => Some(format!("test_tool durability {mode}")),
        TestToolBtn::SwitchFaction => {
            let (_, arg) = FACTION_CHOICES[state.faction_idx % FACTION_CHOICES.len()];
            Some(format!("test_tool faction {arg}"))
        }
        TestToolBtn::SkillsLearnBasic => Some("test_tool skills_learn_basic".to_string()),
        TestToolBtn::SkillsMax => Some("test_tool skills_max".to_string()),
        TestToolBtn::SkillsReset => Some("test_tool skills_reset".to_string()),
        TestToolBtn::Skills90Learn => Some("test_tool skills_90_learn".to_string()),
        TestToolBtn::Skills90Remove => Some("test_tool skills_90_remove".to_string()),
        TestToolBtn::MapWarp(wid) => Some(format!("test_tool map {wid}")),
        TestToolBtn::TpClient => Some(format!("test_tool tp_client {} {}", state.tp_x.value(), state.tp_y.value())),
        TestToolBtn::MobDummy => Some("test_tool mob_dummy".to_string()),
        TestToolBtn::MobBossZone => Some("test_tool mob_boss_zone".to_string()),
        TestToolBtn::MobKillAll => Some("test_tool mob_kill_all".to_string()),
        TestToolBtn::MobClearAll => Some("test_tool mob_clear_all".to_string()),
        TestToolBtn::BossHkSpawn => {
            let (tier, tpl) = if state.boss_hk_big {
                ("big", BIG_GOLD_BOSSES[state.boss_hk_idx % BIG_GOLD_BOSSES.len()].1)
            } else {
                ("small", SMALL_GOLD_BOSSES[state.boss_hk_idx % SMALL_GOLD_BOSSES.len()].1)
            };
            Some(format!("test_tool boss_hk {tier} {tpl}"))
        }
        TestToolBtn::MobSpawn => {
            let mob = state.selected_mob()?;
            Some(format!(
                "test_tool mob_spawn {} {} {} {} {} {}",
                mob.template_id,
                state.mob_level.value(),
                state.mob_count.value().clamp(1, 50),
                state.mob_series,
                u8::from(state.mob_boss),
                u8::from(state.mob_aggro),
            ))
        }
        _ => None,
    }
}

fn ensure_tab_loaded(tab: TestToolTab, state: &mut TestToolState, net: Option<&Net>) {
    match tab {
        TestToolTab::Character => {
            if let Some(net) = net {
                let _ = net.tx.send("test_tool status".to_string());
            }
        }
        TestToolTab::Item => {
            if !state.item_loaded {
                let (_, cat) = ITEM_CATS[state.item_cat % ITEM_CATS.len()];
                send_cmd(net, state, format!("test_tool item_search {cat} {}", state.item_query.trimmed()));
            }
        }
        TestToolTab::Map => {
            if !state.map_loaded {
                send_cmd(net, state, "test_tool map_list");
            }
        }
        TestToolTab::Monster => {
            if !state.mob_loaded {
                send_cmd(net, state, format!("test_tool mob_search {}", state.mob_query.trimmed()));
            } else if let Some(net) = net {
                let _ = net.tx.send("test_tool mob_status".to_string());
            }
        }
    }
}

fn build_custom_create_cmd(state: &TestToolState) -> Option<String> {
    let item = state.selected_item()?;
    let mut parts = item.key.split(':');
    if parts.next()? != "eq" {
        return None;
    }
    let detail = parts.next()?.parse::<u8>().ok()?;
    let particular = parts.next()?.parse::<u8>().ok()?;
    let level = parts.next()?.parse::<i32>().ok()?;
    let series = if item.fixed_series >= 0 {
        item.fixed_series.clamp(0, 4) as u8
    } else {
        state.custom_series.min(4)
    };
    let mut cmd = format!("test_tool item_create_custom {detail} {particular} {level} {series}");
    for slot in 0..6 {
        let Some(choice) = state.custom_lines[slot].as_ref() else {
            break;
        };
        cmd.push_str(&format!(" {}:{}:{}", choice.attr_id, choice.req_level, choice.val.value()));
    }
    Some(cmd)
}

#[allow(clippy::too_many_arguments)]
fn handle_test_tool_input(
    form: Res<Form>,
    keys: Res<ButtonInput<KeyCode>>,
    mut kb_events: MessageReader<KeyboardInput>,
    mut wheel_events: MessageReader<MouseWheel>,
    mouse: Res<ButtonInput<MouseButton>>,
    mut pointer: ResMut<UiPointerState>,
    mut focus: Option<ResMut<UiKeyboardFocus>>,
    mut modal_prompt: Option<ResMut<ModalPromptState>>,
    stats: Res<PlayerStats>,
    net: Option<Res<Net>>,
    mut state: ResMut<TestToolState>,
    mut win_closed: MessageReader<UiWindowClosed>,
    hud_btn_q: Query<(&ComputedNode, &UiGlobalTransform), With<TestToolHudBtn>>,
    dd_btn_q: Query<(&DropdownBtn, &ComputedNode, &UiGlobalTransform)>,
    btn_q: Query<(&TestToolBtn, &ComputedNode, &UiGlobalTransform)>,
) {
    let focus_owner = KeyboardFocusOwner::Custom(TEST_TOOL_FOCUS_KEY);
    for ev in win_closed.read() {
        if ev.id == TEST_TOOL_WINDOW_ID {
            state.close();
            if let Some(f) = focus.as_deref_mut() {
                f.release(focus_owner);
            }
        }
    }
    if !form.in_game {
        if state.open || state.admin_access || state.click_tp {
            state.reset_session();
            if let Some(f) = focus.as_deref_mut() {
                f.release(focus_owner);
            }
        }
        kb_events.clear();
        wheel_events.clear();
        return;
    }

    // Handle active text/number input inside Công cụ thử
    if state.open && state.focused.is_some() {
        let active_id = state.focused.unwrap();
        let mut submit = false;
        let mut cancel = false;
        for ev in kb_events.read() {
            let outcome = match active_id {
                InputId::Level => state.level_in.handle_key(ev),
                InputId::Exp => state.exp_in.handle_key(ev),
                InputId::Silver => state.silver_in.handle_key(ev),
                InputId::Points => state.points_in.handle_key(ev),
                InputId::ItemQuery => state.item_query.handle_key(ev),
                InputId::MapQuery => state.map_query.handle_key(ev),
                InputId::TpX => state.tp_x.handle_key(ev),
                InputId::TpY => state.tp_y.handle_key(ev),
                InputId::MobQuery => state.mob_query.handle_key(ev),
                InputId::MobLevel => state.mob_level.handle_key(ev),
                InputId::MobCount => state.mob_count.handle_key(ev),
                InputId::CustomVal(slot) => {
                    if let Some(line) = state.custom_lines[slot].as_mut() {
                        line.val.handle_key(ev)
                    } else {
                        InputOutcome::Unchanged
                    }
                }
            };
            match outcome {
                InputOutcome::Changed => {
                    state.dirty = true;
                    if active_id == InputId::MapQuery {
                        let total = state.filtered_maps().len();
                        state.map_scroll.set_total(total);
                        state.map_scroll.offset = 0;
                    }
                }
                InputOutcome::Submit => submit = true,
                InputOutcome::Cancel => cancel = true,
                InputOutcome::Unchanged => {}
            }
        }
        if submit {
            state.focused = None;
            if let Some(f) = focus.as_deref_mut() {
                f.release(focus_owner);
            }
            match active_id {
                InputId::ItemQuery => {
                    let (_, cat) = ITEM_CATS[state.item_cat % ITEM_CATS.len()];
                    let cmd = format!("test_tool item_search {cat} {}", state.item_query.trimmed());
                    send_cmd(net.as_deref(), &mut state, cmd);
                }
                InputId::MobQuery => {
                    let cmd = format!("test_tool mob_search {}", state.mob_query.trimmed());
                    send_cmd(net.as_deref(), &mut state, cmd);
                }
                InputId::Level => {
                    let cmd = format!("test_tool level {}", state.level_in.value().clamp(1, 200));
                    send_cmd(net.as_deref(), &mut state, cmd);
                }
                InputId::TpX | InputId::TpY => {
                    let cmd = format!("test_tool tp_client {} {}", state.tp_x.value(), state.tp_y.value());
                    send_cmd(net.as_deref(), &mut state, cmd);
                }
                _ => state.dirty = true,
            }
        } else if cancel {
            state.focused = None;
            if let Some(f) = focus.as_deref_mut() {
                f.release(focus_owner);
            }
            state.dirty = true;
        }
    } else {
        kb_events.clear();
        let kb_busy = focus.as_deref().is_some_and(|f| f.is_blocked());
        if !kb_busy && state.admin_access && is_toggle_hotkey_pressed(&keys) {
            state.toggle();
            if state.open {
                let tab = state.tab;
                ensure_tab_loaded(tab, &mut state, net.as_deref());
            }
        }
    }

    // Handle click on the red gear HUD button next to `Cấp` (visible only to admins).
    if state.admin_access
        && mouse.just_released(MouseButton::Left)
        && pointer.allows_left(UiSurfaceKind::TopHud)
    {
        for (cn, tf) in &hud_btn_q {
            if hit_test_opt(pointer.cursor_phys, cn, tf) {
                pointer.consume_left();
                state.toggle();
                if state.open {
                    let tab = state.tab;
                    ensure_tab_loaded(tab, &mut state, net.as_deref());
                }
                return;
            }
        }
    }

    // Wheel scrolling when pointer is over the panel
    if state.open && pointer.allows(UiSurfaceKind::TestToolPanel) {
        let dy = wheel_line_delta(&mut wheel_events);
        if dy.abs() > 0.0 {
            let changed = if state.open_dropdown.is_some() {
                state.dropdown_scroll.scroll_wheel(dy)
            } else {
                match state.tab {
                    TestToolTab::Item => state.item_scroll.scroll_wheel(dy),
                    TestToolTab::Map => state.map_scroll.scroll_wheel(dy),
                    TestToolTab::Monster => state.mob_scroll.scroll_wheel(dy),
                    TestToolTab::Character => false,
                }
            };
            if changed {
                state.dirty = true;
            }
        }
    } else {
        wheel_events.clear();
    }

    if !state.open || !mouse.just_released(MouseButton::Left) {
        return;
    }
    if !pointer.allows_left(UiSurfaceKind::TestToolPanel) {
        if state.focused.is_some() || state.open_dropdown.is_some() {
            state.focused = None;
            state.open_dropdown = None;
            if let Some(f) = focus.as_deref_mut() {
                f.release(focus_owner);
            }
            state.dirty = true;
        }
        return;
    }

    // Handle active dropdown overlay clicks FIRST so clicks never leak to widgets behind it.
    if state.open_dropdown.is_some() {
        let mut handled_dd = false;
        for (dbtn, cn, tf) in &dd_btn_q {
            if !hit_test_opt(pointer.cursor_phys, cn, tf) {
                continue;
            }
            pointer.consume_left();
            handled_dd = true;
            match *dbtn {
                DropdownBtn::Close => {
                    state.open_dropdown = None;
                    state.dirty = true;
                }
                DropdownBtn::Scroll(d) => {
                    if state.dropdown_scroll.scroll_by(d) {
                        state.dirty = true;
                    }
                }
                DropdownBtn::Select(id, idx) => {
                    match id {
                        DropdownId::PointKind => {
                            state.points_kind = idx % POINT_KINDS.len();
                        }
                        DropdownId::Faction => {
                            state.faction_idx = idx % FACTION_CHOICES.len();
                        }
                        DropdownId::MobSeries => {
                            state.mob_series = if idx == 0 { -1 } else { (idx - 1).min(4) as i32 };
                        }
                        DropdownId::BossHk => {
                            let len = if state.boss_hk_big {
                                BIG_GOLD_BOSSES.len()
                            } else {
                                SMALL_GOLD_BOSSES.len()
                            };
                            state.boss_hk_idx = idx % len;
                        }
                        DropdownId::CustomAttr(slot) => {
                            let used: Vec<u16> = state
                                .custom_lines
                                .iter()
                                .enumerate()
                                .filter(|(i, _)| *i != slot)
                                .filter_map(|(_, l)| l.as_ref().map(|c| c.attr_id))
                                .collect();
                            let keep = state.custom_lines[slot].as_ref().map(|c| c.attr_id);
                            let ids = unique_attrs_for_slot(&state.custom_opts[slot], &used, keep);
                            if let Some(&attr_id) = ids.get(idx) {
                                let lvs = levels_for_attr(&state.custom_opts[slot], attr_id);
                                if let Some(opt) = lvs.last() {
                                    let (lo, hi) = opt_range(opt);
                                    state.custom_lines[slot] = Some(CustomLineChoice {
                                        attr_id,
                                        req_level: opt.req_level,
                                        val: NumberField::new(i64::from(lo), i64::from(hi))
                                            .with_initial(i64::from(hi))
                                            .with_max_digits(5),
                                    });
                                }
                            }
                        }
                    }
                    state.open_dropdown = None;
                    state.dirty = true;
                }
            }
            break;
        }
        if handled_dd {
            return;
        }
        // Clicking anywhere else closes the dropdown before handling the next button cleanly.
        state.open_dropdown = None;
        state.dirty = true;
        return;
    }

    let mut hit_any_focus = false;
    for (btn, cn, tf) in &btn_q {
        if !hit_test_opt(pointer.cursor_phys, cn, tf) {
            continue;
        }
        pointer.consume_left();
        if let TestToolBtn::Focus(id) = *btn {
            hit_any_focus = true;
            state.focused = Some(id);
            if let Some(f) = focus.as_deref_mut() {
                f.claim(focus_owner);
            }
            state.dirty = true;
            break;
        }

        // Release text focus when clicking any non-input button
        if state.focused.is_some() {
            state.focused = None;
            if let Some(f) = focus.as_deref_mut() {
                f.release(focus_owner);
            }
            state.dirty = true;
        }

        match *btn {
            TestToolBtn::Close => state.close(),
            TestToolBtn::Tab(t) => {
                if state.tab != t {
                    state.tab = t;
                    state.open_dropdown = None;
                    state.dirty = true;
                    ensure_tab_loaded(t, &mut state, net.as_deref());
                }
            }
            TestToolBtn::OpenDropdown(id) => {
                let (_, opts, _) = dropdown_options(&state, id);
                state.dropdown_scroll.set_total(opts.len());
                state.dropdown_scroll.offset = 0;
                state.open_dropdown = if state.open_dropdown == Some(id) { None } else { Some(id) };
                state.dirty = true;
            }
            TestToolBtn::ToggleFlag(flag_name) => {
                let next = match flag_name {
                    "god" => {
                        state.flags.god = !state.flags.god;
                        state.flags.god
                    }
                    "one_hit" => {
                        state.flags.one_hit = !state.flags.one_hit;
                        state.flags.one_hit
                    }
                    "no_mana" => {
                        state.flags.no_mana = !state.flags.no_mana;
                        state.flags.no_mana
                    }
                    "no_cd" => {
                        state.flags.no_cd = !state.flags.no_cd;
                        state.flags.no_cd
                    }
                    _ => false,
                };
                send_cmd(net.as_deref(), &mut state, format!("test_tool flag {flag_name} {}", u8::from(next)));
            }
            TestToolBtn::ItemCat(idx) => {
                state.item_cat = idx % ITEM_CATS.len();
                let (_, cat) = ITEM_CATS[state.item_cat];
                let cmd = format!("test_tool item_search {cat} {}", state.item_query.trimmed());
                send_cmd(net.as_deref(), &mut state, cmd);
            }
            TestToolBtn::ItemSearch => {
                let (_, cat) = ITEM_CATS[state.item_cat % ITEM_CATS.len()];
                let cmd = format!("test_tool item_search {cat} {}", state.item_query.trimmed());
                send_cmd(net.as_deref(), &mut state, cmd);
            }
            TestToolBtn::ItemScroll(d) => {
                if state.item_scroll.scroll_by(d) {
                    state.dirty = true;
                }
            }
            TestToolBtn::ItemPick(idx) => {
                if let Some(row) = state.item_rows.get(idx) {
                    state.item_selected = Some(row.key.clone());
                    state.custom_open = false;
                    state.custom_lines = Default::default();
                    state.dirty = true;
                }
            }
            TestToolBtn::ItemAddSelected => {
                if let Some(item) = state.selected_item().cloned() {
                    send_cmd(net.as_deref(), &mut state, format!("test_tool item_add {}", item.key));
                }
            }
            TestToolBtn::ItemCreateRandom => {
                if let Some(item) = state.selected_item().cloned() {
                    send_cmd(net.as_deref(), &mut state, format!("test_tool item_create_random {}", item.key));
                }
            }
            TestToolBtn::BagClearConfirm => {
                if let Some(mp) = modal_prompt.as_deref_mut() {
                    let prompt = mp.open_confirm(
                        "test_tool_bag_clear",
                        "Xóa hành trang",
                        "Xóa toàn bộ vật phẩm trong Hành trang F4? Không thể hoàn tác!",
                    );
                    prompt.confirm_label = "Xóa hết".into();
                    prompt.wire_template = Some("test_tool bag_clear".into());
                }
            }
            TestToolBtn::CustomToggle => {
                state.custom_open = !state.custom_open;
                if state.custom_open {
                    state.custom_lines = Default::default();
                    request_magic_opts_for_item(net.as_deref(), &mut state);
                }
                state.dirty = true;
            }
            TestToolBtn::CustomSeries(s) => {
                state.custom_series = s.min(4);
                state.custom_lines = Default::default();
                request_magic_opts_for_item(net.as_deref(), &mut state);
                state.dirty = true;
            }
            TestToolBtn::CustomClearLine(slot) => {
                for s in slot..6 {
                    state.custom_lines[s] = None;
                }
                state.dirty = true;
            }
            TestToolBtn::CustomStepLv(slot, delta) => {
                if let Some(attr_id) = state.custom_lines[slot].as_ref().map(|c| c.attr_id) {
                    let lvs = levels_for_attr(&state.custom_opts[slot], attr_id);
                    if !lvs.is_empty() {
                        let cur_lv = state.custom_lines[slot].as_ref().unwrap().req_level;
                        let pos = lvs.iter().position(|o| o.req_level == cur_lv).unwrap_or(0);
                        let next_pos = (pos as isize + delta).clamp(0, lvs.len() as isize - 1) as usize;
                        let opt = lvs[next_pos];
                        let (lo, hi) = opt_range(opt);
                        state.custom_lines[slot] = Some(CustomLineChoice {
                            attr_id,
                            req_level: opt.req_level,
                            val: NumberField::new(i64::from(lo), i64::from(hi))
                                .with_initial(i64::from(hi))
                                .with_max_digits(5),
                        });
                        state.dirty = true;
                    }
                }
            }
            TestToolBtn::CustomMaxAll => {
                for slot in 0..6 {
                    if let Some(line) = state.custom_lines[slot].as_mut() {
                        let _ = line.val.set_max();
                    }
                }
                state.dirty = true;
            }
            TestToolBtn::CustomCreate => {
                if let Some(cmd) = build_custom_create_cmd(&state) {
                    send_cmd(net.as_deref(), &mut state, cmd);
                }
            }
            TestToolBtn::MapGroup(idx) => {
                state.map_group = idx % MAP_GROUPS.len();
                let total = state.filtered_maps().len();
                state.map_scroll.set_total(total);
                state.map_scroll.offset = 0;
                state.dirty = true;
            }
            TestToolBtn::MapScroll(d) => {
                if state.map_scroll.scroll_by(d) {
                    state.dirty = true;
                }
            }
            TestToolBtn::ToggleClickTp => {
                state.click_tp = !state.click_tp;
                state.status = format!(
                    "Bấm đất = dịch chuyển: {}",
                    if state.click_tp { "Bật" } else { "Tắt" }
                );
                state.dirty = true;
            }
            TestToolBtn::MobSearch => {
                let cmd = format!("test_tool mob_search {}", state.mob_query.trimmed());
                send_cmd(net.as_deref(), &mut state, cmd);
            }
            TestToolBtn::MobScroll(d) => {
                if state.mob_scroll.scroll_by(d) {
                    state.dirty = true;
                }
            }
            TestToolBtn::MobPick(idx) => {
                if let Some(row) = state.mob_rows.get(idx) {
                    state.mob_selected = Some(row.template_id);
                    state.dirty = true;
                }
            }
            TestToolBtn::ToggleMobBoss => {
                state.mob_boss = !state.mob_boss;
                state.dirty = true;
            }
            TestToolBtn::ToggleMobAggro => {
                state.mob_aggro = !state.mob_aggro;
                state.dirty = true;
            }
            TestToolBtn::ToggleBossHkTier => {
                state.boss_hk_big = !state.boss_hk_big;
                state.boss_hk_idx = 0;
                state.dirty = true;
            }
            TestToolBtn::ToggleNoSpawn => {
                let next = !state.flags.no_spawn;
                send_cmd(net.as_deref(), &mut state, format!("test_tool mob_no_spawn {}", u8::from(next)));
            }
            other => {
                if let Some(cmd) = format_btn_cmd(other, &state, stats.level) {
                    send_cmd(net.as_deref(), &mut state, cmd);
                }
            }
        }
        break;
    }

    if !hit_any_focus && state.focused.is_some() && !pointer.left_consumed {
        state.focused = None;
        if let Some(f) = focus.as_deref_mut() {
            f.release(focus_owner);
        }
        state.dirty = true;
    }
}

fn spawn_btn(
    parent: &mut ChildSpawnerCommands,
    label: impl Into<String>,
    action: TestToolBtn,
    bg: Color,
    border: Color,
) {
    parent
        .spawn((
            action,
            Node {
                padding: UiRect::axes(Val::Px(6.0), Val::Px(2.5)),
                border: UiRect::all(Val::Px(1.0)),
                border_radius: BorderRadius::all(Val::Px(2.0)),
                align_items: AlignItems::Center,
                justify_content: JustifyContent::Center,
                ..default()
            },
            BackgroundColor(bg),
            BorderColor::all(border),
        ))
        .with_children(|b| {
            b.spawn(BitmapText::label(label, 9.5, FLAT_TEXT_MAIN));
        });
}

fn spawn_input_box(
    parent: &mut ChildSpawnerCommands,
    id: InputId,
    text: String,
    width: f32,
    focused: bool,
) {
    parent
        .spawn((
            TestToolBtn::Focus(id),
            Node {
                width: Val::Px(width),
                min_height: Val::Px(18.0),
                padding: UiRect::axes(Val::Px(4.0), Val::Px(1.5)),
                border: UiRect::all(Val::Px(1.0)),
                border_radius: BorderRadius::all(Val::Px(2.0)),
                align_items: AlignItems::Center,
                overflow: Overflow::clip(),
                ..default()
            },
            BackgroundColor(Color::srgba_u8(12, 20, 16, 235)),
            BorderColor::all(if focused { FLAT_BTN_ACTIVE_BORDER } else { FLAT_BTN_BORDER }),
        ))
        .with_children(|b| {
            b.spawn(BitmapText::label(text, 9.5, FLAT_TEXT_MAIN));
        });
}

fn spawn_chk(parent: &mut ChildSpawnerCommands, label: &str, on: bool, action: TestToolBtn) {
    spawn_btn(
        parent,
        format!("{} {label}", if on { "[x]" } else { "[ ]" }),
        action,
        if on { FLAT_BTN_ACTIVE } else { FLAT_BTN_BG },
        if on { FLAT_BTN_ACTIVE_BORDER } else { FLAT_BTN_BORDER },
    );
}

fn spawn_row(parent: &mut ChildSpawnerCommands, label: &str, build: impl FnOnce(&mut ChildSpawnerCommands)) {
    parent
        .spawn(Node {
            width: Val::Percent(100.0),
            align_items: AlignItems::Center,
            column_gap: Val::Px(5.0),
            ..default()
        })
        .with_children(|r| {
            r.spawn(Node {
                width: Val::Px(68.0),
                flex_shrink: 0.0,
                ..default()
            })
            .with_children(|l| {
                l.spawn(BitmapText::label(label, 9.5, FLAT_TEXT_LABEL));
            });
            r.spawn(Node {
                flex_grow: 1.0,
                min_width: Val::Px(0.0),
                flex_wrap: FlexWrap::Wrap,
                align_items: AlignItems::Center,
                column_gap: Val::Px(3.0),
                row_gap: Val::Px(3.0),
                ..default()
            })
            .with_children(build);
        });
}

fn sync_test_tool_hud_btn(
    form: Res<Form>,
    state: Res<TestToolState>,
    mut q: Query<(&mut Node, &mut BorderColor, &mut BackgroundColor), With<TestToolHudBtn>>,
) {
    let show = form.in_game && state.admin_access;
    for (mut node, mut border, mut bg) in &mut q {
        let target_display = if show { Display::Flex } else { Display::None };
        if node.display != target_display {
            node.display = target_display;
        }
        if show {
            if state.open {
                *border = BorderColor::all(Color::srgb_u8(255, 110, 110));
                *bg = BackgroundColor(Color::srgba_u8(78, 18, 18, 240));
            } else {
                *border = BorderColor::all(Color::srgb_u8(190, 50, 50));
                *bg = BackgroundColor(Color::srgba_u8(28, 12, 12, 225));
            }
        }
    }
}

fn rebuild_test_tool_ui(
    mut commands: Commands,
    form: Res<Form>,
    stats: Res<PlayerStats>,
    player_q: Query<&Player>,
    mut state: ResMut<TestToolState>,
    existing: Query<Entity, With<TestToolRoot>>,
) {
    if !form.in_game {
        for e in &existing {
            commands.entity(e).despawn();
        }
        return;
    }

    let stats_sig = (
        stats.level,
        stats.hp,
        stats.hp_max,
        stats.mp,
        stats.mp_max,
        stats.exp,
        stats.next_exp,
        stats.cash,
        stats.skill_pts,
        stats.attr_pts,
        stats.series,
    );
    let world_id = form.spawn.map(|s| s.0).unwrap_or(0);
    let p_pos = player_q.iter().next().map(|p| p.pos).unwrap_or(Vec2::ZERO);
    let pos_sig = (world_id, p_pos.x as i32 / 256, p_pos.y as i32 / 512);

    if state.open {
        if state.tab == TestToolTab::Character && stats_sig != state.last_stats_sig {
            state.last_stats_sig = stats_sig;
            state.dirty = true;
        }
        if state.tab == TestToolTab::Map && pos_sig != state.last_pos_sig {
            state.last_pos_sig = pos_sig;
            state.dirty = true;
        }
    }

    if !state.dirty {
        return;
    }
    state.dirty = false;
    for e in &existing {
        commands.entity(e).despawn();
    }
    if !state.open || !state.admin_access {
        return;
    }

    let tab_bar = state.tab_bar();
    let series_label = SERIES_NAMES.get(stats.series as usize).copied().unwrap_or("?");

    commands
        .spawn((
            TestToolRoot,
            UiWindow::new(TEST_TOOL_WINDOW_ID, UiSurfaceKind::TestToolPanel, UiLayer::POPUP)
                .initially_open(true),
            Node {
                position_type: PositionType::Absolute,
                left: Val::Px(24.0),
                top: Val::Px(64.0),
                width: Val::Px(TEST_TOOL_SIZE.x),
                min_width: Val::Px(TEST_TOOL_SIZE.x),
                max_width: Val::Px(TEST_TOOL_SIZE.x),
                height: Val::Px(TEST_TOOL_SIZE.y),
                min_height: Val::Px(TEST_TOOL_SIZE.y),
                max_height: Val::Px(TEST_TOOL_SIZE.y),
                overflow: Overflow::clip(),
                flex_direction: FlexDirection::Column,
                border: UiRect::all(Val::Px(1.0)),
                border_radius: BorderRadius::all(Val::Px(3.0)),
                ..default()
            },
            BackgroundColor(FLAT_PANEL_BG),
            BorderColor::all(FLAT_BORDER),
            GlobalZIndex(UiLayer::POPUP),
            UiSurface::new(UiSurfaceKind::TestToolPanel, UiLayer::POPUP),
        ))
        .with_children(|col| {
            // Header bar (draggable)
            col.spawn((
                Node {
                    width: Val::Percent(100.0),
                    height: Val::Px(28.0),
                    padding: UiRect::axes(Val::Px(8.0), Val::Px(3.0)),
                    align_items: AlignItems::Center,
                    justify_content: JustifyContent::SpaceBetween,
                    column_gap: Val::Px(6.0),
                    border: UiRect::bottom(Val::Px(1.0)),
                    ..default()
                },
                BackgroundColor(FLAT_HEADER_BG),
                BorderColor::all(FLAT_DIVIDER),
            ))
            .with_children(|hdr| {
                hdr.spawn(BitmapText::label("Công cụ thử", 10.5, FLAT_TEXT_GOLD));
                hdr.spawn(Node {
                    column_gap: Val::Px(3.0),
                    align_items: AlignItems::Center,
                    ..default()
                })
                .with_children(|strip| {
                    for (idx, (tab, label)) in TestToolTab::ALL.into_iter().enumerate() {
                        let active = tab_bar.active == idx;
                        spawn_btn(
                            strip,
                            label,
                            TestToolBtn::Tab(tab),
                            if active { FLAT_BTN_ACTIVE } else { FLAT_BTN_BG },
                            if active { FLAT_BTN_ACTIVE_BORDER } else { FLAT_BTN_BORDER },
                        );
                    }
                    spawn_btn(strip, "X", TestToolBtn::Close, FLAT_BTN_DANGER, FLAT_BTN_BORDER);
                });
            });

            // Body
            col.spawn(Node {
                flex_grow: 1.0,
                min_height: Val::Px(0.0),
                width: Val::Percent(100.0),
                padding: UiRect::axes(Val::Px(9.0), Val::Px(7.0)),
                flex_direction: FlexDirection::Column,
                row_gap: Val::Px(5.0),
                overflow: Overflow::scroll_y(),
                ..default()
            })
            .with_children(|body| {
                match state.tab {
                    TestToolTab::Character => build_tab_char(body, &form, &stats, series_label, &state),
                    TestToolTab::Item => build_tab_item(body, &state),
                    TestToolTab::Map => build_tab_map(body, world_id, p_pos, &state),
                    TestToolTab::Monster => build_tab_mob(body, &state),
                }

                if !state.status.is_empty() {
                    body.spawn(Node {
                        margin: UiRect::top(Val::Px(2.0)),
                        padding: UiRect::top(Val::Px(3.0)),
                        border: UiRect::top(Val::Px(1.0)),
                        ..default()
                    })
                    .with_children(|s| {
                        s.spawn(
                            BitmapText::label(state.status.clone(), 9.0, FLAT_TEXT_GOLD)
                                .wrapped(TEST_TOOL_SIZE.x - 24.0),
                        );
                    });
                }
            });

            // Dropdown overlay popup rendered above body content
            if let Some(dd_id) = state.open_dropdown {
                let (title, opts, selected_idx) = dropdown_options(&state, dd_id);
                let vis = state.dropdown_scroll.visible_range();
                col.spawn((
                    Node {
                        position_type: PositionType::Absolute,
                        left: Val::Px(24.0),
                        right: Val::Px(24.0),
                        top: Val::Px(56.0),
                        flex_direction: FlexDirection::Column,
                        row_gap: Val::Px(3.0),
                        padding: UiRect::all(Val::Px(8.0)),
                        border: UiRect::all(Val::Px(1.0)),
                        border_radius: BorderRadius::all(Val::Px(3.0)),
                        ..default()
                    },
                    BackgroundColor(Color::srgba_u8(12, 22, 17, 250)),
                    BorderColor::all(FLAT_BTN_ACTIVE_BORDER),
                    ZIndex(20),
                ))
                .with_children(|dd| {
                    dd.spawn(Node {
                        width: Val::Percent(100.0),
                        justify_content: JustifyContent::SpaceBetween,
                        align_items: AlignItems::Center,
                        padding: UiRect::bottom(Val::Px(3.0)),
                        border: UiRect::bottom(Val::Px(1.0)),
                        ..default()
                    })
                    .with_children(|hdr| {
                        hdr.spawn(BitmapText::label(title, 10.0, FLAT_TEXT_GOLD));
                        hdr.spawn((
                            DropdownBtn::Close,
                            Node {
                                padding: UiRect::axes(Val::Px(6.0), Val::Px(2.0)),
                                border: UiRect::all(Val::Px(1.0)),
                                border_radius: BorderRadius::all(Val::Px(2.0)),
                                ..default()
                            },
                            BackgroundColor(FLAT_BTN_DANGER),
                            BorderColor::all(FLAT_BTN_BORDER),
                        ))
                        .with_children(|b| {
                            b.spawn(BitmapText::label("Đóng", 9.0, FLAT_TEXT_MAIN));
                        });
                    });

                    if opts.is_empty() {
                        dd.spawn(BitmapText::label("Không có lựa chọn.", 9.5, FLAT_TEXT_MUTED));
                    } else {
                        for idx in vis {
                            let is_sel = selected_idx == Some(idx);
                            dd.spawn((
                                DropdownBtn::Select(dd_id, idx),
                                Node {
                                    width: Val::Percent(100.0),
                                    padding: UiRect::axes(Val::Px(6.0), Val::Px(4.0)),
                                    border: UiRect::all(Val::Px(1.0)),
                                    border_radius: BorderRadius::all(Val::Px(2.0)),
                                    ..default()
                                },
                                BackgroundColor(if is_sel { FLAT_BTN_ACTIVE } else { FLAT_BTN_BG }),
                                BorderColor::all(if is_sel { FLAT_BTN_ACTIVE_BORDER } else { FLAT_DIVIDER }),
                            ))
                            .with_children(|b| {
                                b.spawn(BitmapText::label(
                                    opts[idx].clone(),
                                    9.5,
                                    if is_sel { FLAT_TEXT_GOLD } else { FLAT_TEXT_MAIN },
                                ));
                            });
                        }
                    }

                    if opts.len() > state.dropdown_scroll.visible_rows {
                        dd.spawn(Node {
                            width: Val::Percent(100.0),
                            justify_content: JustifyContent::FlexEnd,
                            column_gap: Val::Px(4.0),
                            padding: UiRect::top(Val::Px(2.0)),
                            ..default()
                        })
                        .with_children(|nav| {
                            for (lbl, delta) in [("▲", -5), ("▼", 5)] {
                                nav.spawn((
                                    DropdownBtn::Scroll(delta),
                                    Node {
                                        padding: UiRect::axes(Val::Px(7.0), Val::Px(2.0)),
                                        border: UiRect::all(Val::Px(1.0)),
                                        border_radius: BorderRadius::all(Val::Px(2.0)),
                                        ..default()
                                    },
                                    BackgroundColor(FLAT_BTN_BG),
                                    BorderColor::all(FLAT_BTN_BORDER),
                                ))
                                .with_children(|b| {
                                    b.spawn(BitmapText::label(lbl, 9.0, FLAT_TEXT_MAIN));
                                });
                            }
                        });
                    }
                });
            }
        });
}

fn build_tab_char(
    body: &mut ChildSpawnerCommands,
    form: &Form,
    stats: &PlayerStats,
    series_label: &str,
    state: &TestToolState,
) {
    spawn_row(body, "Nhân vật", |r| {
        r.spawn(BitmapText::label(
            format!(
                "{} · cấp {} · hệ {} · HP {}/{} · MP {}/{}",
                form.role, stats.level, series_label, stats.hp, stats.hp_max, stats.mp, stats.mp_max
            ),
            9.5,
            FLAT_TEXT_MAIN,
        ));
    });
    spawn_row(body, "Kinh nghiệm", |r| {
        r.spawn(BitmapText::label(
            format!("{} / {}", stats.exp, stats.next_exp),
            9.5,
            FLAT_TEXT_MAIN,
        ));
    });
    spawn_row(body, "Vàng", |r| {
        r.spawn(BitmapText::label(
            format!(
                "{} · KN {} · TN {} · DV {}",
                format_van_luong(stats.cash),
                stats.skill_pts,
                stats.attr_pts,
                stats.repute
            ),
            9.5,
            FLAT_TEXT_GOLD,
        ));
    });
    spawn_row(body, "Cấp", |r| {
        spawn_input_box(r, InputId::Level, state.level_in.display_with_caret(state.focused == Some(InputId::Level)), 42.0, state.focused == Some(InputId::Level));
        spawn_btn(r, "Đặt", TestToolBtn::LevelSetInput, FLAT_BTN_GOLD, FLAT_BTN_BORDER);
        spawn_btn(r, "-1", TestToolBtn::LevelDelta(-1), FLAT_BTN_BG, FLAT_BTN_BORDER);
        spawn_btn(r, "+1", TestToolBtn::LevelDelta(1), FLAT_BTN_BG, FLAT_BTN_BORDER);
        spawn_btn(r, "+10", TestToolBtn::LevelDelta(10), FLAT_BTN_BG, FLAT_BTN_BORDER);
    });
    spawn_row(body, "Thêm EXP", |r| {
        spawn_btn(r, "10% cấp", TestToolBtn::ExpPct(10), FLAT_BTN_BG, FLAT_BTN_BORDER);
        spawn_btn(r, "50% cấp", TestToolBtn::ExpPct(50), FLAT_BTN_BG, FLAT_BTN_BORDER);
        spawn_input_box(r, InputId::Exp, state.exp_in.display_with_caret(state.focused == Some(InputId::Exp)), 82.0, state.focused == Some(InputId::Exp));
        spawn_btn(r, "Thêm", TestToolBtn::ExpAddInput, FLAT_BTN_GOLD, FLAT_BTN_BORDER);
    });
    spawn_row(body, "Thêm Vàng", |r| {
        spawn_btn(r, "10 vạn", TestToolBtn::SilverVan(10), FLAT_BTN_BG, FLAT_BTN_BORDER);
        spawn_btn(r, "1.000 vạn", TestToolBtn::SilverVan(1_000), FLAT_BTN_BG, FLAT_BTN_BORDER);
        spawn_input_box(r, InputId::Silver, state.silver_in.display_with_caret(state.focused == Some(InputId::Silver)), 82.0, state.focused == Some(InputId::Silver));
        spawn_btn(r, "Thêm", TestToolBtn::SilverAddInput, FLAT_BTN_GOLD, FLAT_BTN_BORDER);
    });
    spawn_row(body, "Điểm", |r| {
        let (pk_label, _) = POINT_KINDS[state.points_kind % POINT_KINDS.len()];
        spawn_btn(r, format!("{pk_label} ▾"), TestToolBtn::OpenDropdown(DropdownId::PointKind), FLAT_BTN_BG, FLAT_BTN_BORDER);
        spawn_input_box(r, InputId::Points, state.points_in.display_with_caret(state.focused == Some(InputId::Points)), 72.0, state.focused == Some(InputId::Points));
        spawn_btn(r, "Thêm", TestToolBtn::PointsAddInput, FLAT_BTN_GOLD, FLAT_BTN_BORDER);
    });
    spawn_row(body, "Cheat", |r| {
        spawn_btn(r, "Hồi đầy", TestToolBtn::Heal, FLAT_BTN_ACTIVE, FLAT_BTN_ACTIVE_BORDER);
        spawn_chk(r, "Bất tử", state.flags.god, TestToolBtn::ToggleFlag("god"));
        spawn_chk(r, "1 đòn chết", state.flags.one_hit, TestToolBtn::ToggleFlag("one_hit"));
        spawn_chk(r, "0 nội lực", state.flags.no_mana, TestToolBtn::ToggleFlag("no_mana"));
        spawn_chk(r, "0 hồi chiêu", state.flags.no_cd, TestToolBtn::ToggleFlag("no_cd"));
    });
    spawn_row(body, "Độ bền", |r| {
        spawn_btn(r, "Còn 1", TestToolBtn::Durability("1"), FLAT_BTN_BG, FLAT_BTN_BORDER);
        spawn_btn(r, "Hỏng hết", TestToolBtn::Durability("0"), FLAT_BTN_DANGER, FLAT_BTN_BORDER);
        spawn_btn(r, "Đầy hết", TestToolBtn::Durability("full"), FLAT_BTN_ACTIVE, FLAT_BTN_ACTIVE_BORDER);
    });
    spawn_row(body, "Môn phái", |r| {
        let (fac_label, _) = FACTION_CHOICES[state.faction_idx % FACTION_CHOICES.len()];
        spawn_btn(r, format!("{fac_label} ▾"), TestToolBtn::OpenDropdown(DropdownId::Faction), FLAT_BTN_BG, FLAT_BTN_BORDER);
        spawn_btn(
            r,
            "Đổi",
            TestToolBtn::SwitchFaction,
            if state.faction_idx == 0 { FLAT_BTN_DANGER } else { FLAT_BTN_GOLD },
            FLAT_BTN_BORDER,
        );
    });
    spawn_row(body, "Võ công", |r| {
        spawn_btn(r, "Học chiêu (10x-6x)", TestToolBtn::SkillsLearnBasic, FLAT_BTN_BG, FLAT_BTN_BORDER);
        spawn_btn(r, "Max skill", TestToolBtn::SkillsMax, FLAT_BTN_GOLD, FLAT_BTN_BORDER);
        spawn_btn(r, "Reset skill", TestToolBtn::SkillsReset, FLAT_BTN_DANGER, FLAT_BTN_BORDER);
        spawn_btn(r, "Học chiêu 90", TestToolBtn::Skills90Learn, FLAT_BTN_ACTIVE, FLAT_BTN_ACTIVE_BORDER);
        spawn_btn(r, "Xóa chiêu 90", TestToolBtn::Skills90Remove, FLAT_BTN_DANGER, FLAT_BTN_BORDER);
    });
    body.spawn(
        BitmapText::label(
            "Chuẩn SHXT: giới hạn chiêu 90 (không 120/150). Đổi phái không tự cộng sẵn skill.",
            9.0,
            FLAT_TEXT_MUTED,
        )
        .wrapped(TEST_TOOL_SIZE.x - 24.0),
    );
}

fn build_tab_item(body: &mut ChildSpawnerCommands, state: &TestToolState) {
    // When the 6-line custom blue editor is open, collapse the search/list area so all 6 lines
    // and bottom action buttons fit inside the panel without clipping.
    let editing_custom = state.custom_open && state.selected_item().is_some_and(|s| s.customizable);

    if !editing_custom {
        spawn_row(body, "Tìm đồ", |r| {
            spawn_input_box(
                r,
                InputId::ItemQuery,
                state.item_query.display_with_caret(state.focused == Some(InputId::ItemQuery)),
                290.0,
                state.focused == Some(InputId::ItemQuery),
            );
            spawn_btn(r, "Tìm", TestToolBtn::ItemSearch, FLAT_BTN_GOLD, FLAT_BTN_BORDER);
        });
        spawn_row(body, "Loại", |r| {
            for (idx, (label, _)) in ITEM_CATS.iter().enumerate() {
                let active = state.item_cat == idx;
                spawn_btn(
                    r,
                    *label,
                    TestToolBtn::ItemCat(idx),
                    if active { FLAT_BTN_ACTIVE } else { FLAT_BTN_BG },
                    if active { FLAT_BTN_ACTIVE_BORDER } else { FLAT_BTN_BORDER },
                );
            }
            spawn_btn(r, "Xóa hành trang", TestToolBtn::BagClearConfirm, FLAT_BTN_DANGER, FLAT_BTN_BORDER);
        });
        body.spawn(BitmapText::label(
            format!(
                "{} món khớp (hiện {} món đầu) · cuộn chuột hoặc nút ▲/▼",
                state.item_total,
                state.item_rows.len()
            ),
            9.0,
            FLAT_TEXT_MUTED,
        ));

        // Scrollable item list
        let vis = state.item_scroll.visible_range();
        body.spawn((
            Node {
                width: Val::Percent(100.0),
                flex_direction: FlexDirection::Column,
                row_gap: Val::Px(2.0),
                padding: UiRect::all(Val::Px(3.0)),
                border: UiRect::all(Val::Px(1.0)),
                ..default()
            },
            BackgroundColor(Color::srgba_u8(10, 16, 13, 210)),
            BorderColor::all(FLAT_DIVIDER),
        ))
        .with_children(|list| {
            if vis.is_empty() {
                list.spawn(BitmapText::label("Chưa có kết quả.", 9.0, FLAT_TEXT_MUTED));
            } else {
                for idx in vis {
                    let row = &state.item_rows[idx];
                    let selected = state.item_selected.as_deref() == Some(row.key.as_str());
                    let name_color = match row.quality {
                        2 => FLAT_TEXT_GOLD,
                        1 => Color::srgb_u8(120, 185, 255),
                        _ => FLAT_TEXT_MAIN,
                    };
                    list.spawn((
                        TestToolBtn::ItemPick(idx),
                        Node {
                            width: Val::Percent(100.0),
                            padding: UiRect::axes(Val::Px(4.0), Val::Px(2.0)),
                            justify_content: JustifyContent::SpaceBetween,
                            align_items: AlignItems::Center,
                            ..default()
                        },
                        BackgroundColor(if selected { FLAT_BTN_ACTIVE } else { Color::NONE }),
                    ))
                    .with_children(|r| {
                        r.spawn(BitmapText::label(row.name.clone(), 9.5, name_color));
                        r.spawn(BitmapText::label(row.summary.clone(), 8.5, FLAT_TEXT_MUTED));
                    });
                }
            }
            list.spawn(Node {
                width: Val::Percent(100.0),
                justify_content: JustifyContent::FlexEnd,
                column_gap: Val::Px(4.0),
                ..default()
            })
            .with_children(|nav| {
                spawn_btn(nav, "▲", TestToolBtn::ItemScroll(-4), FLAT_BTN_BG, FLAT_BTN_BORDER);
                spawn_btn(nav, "▼", TestToolBtn::ItemScroll(4), FLAT_BTN_BG, FLAT_BTN_BORDER);
            });
        });
    }

    if let Some(sel) = state.selected_item() {
        spawn_row(body, "Đang chọn", |r| {
            r.spawn(BitmapText::label(format!("{} ({})", sel.name, sel.summary), 9.5, FLAT_TEXT_GOLD));
        });
        spawn_row(body, "Thao tác", |r| {
            if editing_custom {
                spawn_btn(r, "‹ Quay lại danh sách", TestToolBtn::CustomToggle, FLAT_BTN_BG, FLAT_BTN_BORDER);
                spawn_btn(r, "Tạo ngẫu nhiên", TestToolBtn::ItemCreateRandom, FLAT_BTN_GOLD, FLAT_BTN_BORDER);
            } else {
                spawn_btn(r, "Thêm vào túi", TestToolBtn::ItemAddSelected, FLAT_BTN_ACTIVE, FLAT_BTN_ACTIVE_BORDER);
                if sel.customizable {
                    spawn_btn(r, "Tạo ngẫu nhiên", TestToolBtn::ItemCreateRandom, FLAT_BTN_GOLD, FLAT_BTN_BORDER);
                    spawn_btn(r, "Tạo theo dòng…", TestToolBtn::CustomToggle, FLAT_BTN_BG, FLAT_BTN_BORDER);
                }
            }
        });

        if editing_custom {
            body.spawn((
                Node {
                    width: Val::Percent(100.0),
                    flex_direction: FlexDirection::Column,
                    row_gap: Val::Px(3.0),
                    padding: UiRect::all(Val::Px(5.0)),
                    border: UiRect::all(Val::Px(1.0)),
                    ..default()
                },
                BackgroundColor(Color::srgba_u8(12, 22, 18, 225)),
                BorderColor::all(FLAT_BTN_ACTIVE_BORDER),
            ))
            .with_children(|box_node| {
                spawn_row(box_node, "Ngũ hành", |r| {
                    if sel.fixed_series >= 0 {
                        r.spawn(BitmapText::label(
                            format!("{} (cố định)", SERIES_NAMES[sel.fixed_series.clamp(0, 4) as usize]),
                            9.5,
                            FLAT_TEXT_GOLD,
                        ));
                    } else {
                        for (s, label) in SERIES_NAMES.iter().enumerate() {
                            let active = state.custom_series == s as u8;
                            spawn_btn(
                                r,
                                *label,
                                TestToolBtn::CustomSeries(s as u8),
                                if active { FLAT_BTN_ACTIVE } else { FLAT_BTN_BG },
                                if active { FLAT_BTN_ACTIVE_BORDER } else { FLAT_BTN_BORDER },
                            );
                        }
                    }
                });

                for slot in 0..6 {
                    if slot > 0 && state.custom_lines[slot - 1].is_none() {
                        break;
                    }
                    let tag = if slot % 2 == 0 { "tiền" } else { "ẩn" };
                    let label = format!("Dòng {} ({tag})", slot + 1);
                    let line = state.custom_lines[slot].as_ref();
                    spawn_row(box_node, &label, |r| {
                        let attr_txt = line
                            .map(|c| magic_attr_label(c.attr_id))
                            .unwrap_or_else(|| "— chọn thuộc tính —".to_string());
                        spawn_btn(r, format!("{attr_txt} ▾"), TestToolBtn::OpenDropdown(DropdownId::CustomAttr(slot)), FLAT_BTN_BG, FLAT_BTN_BORDER);
                        if let Some(c) = line {
                            spawn_btn(r, "◄", TestToolBtn::CustomStepLv(slot, -1), FLAT_BTN_BG, FLAT_BTN_BORDER);
                            r.spawn(BitmapText::label(format!("C{}", c.req_level), 9.0, FLAT_TEXT_MAIN));
                            spawn_btn(r, "►", TestToolBtn::CustomStepLv(slot, 1), FLAT_BTN_BG, FLAT_BTN_BORDER);
                            let fid = InputId::CustomVal(slot);
                            spawn_input_box(
                                r,
                                fid,
                                c.val.display_with_caret(state.focused == Some(fid)),
                                46.0,
                                state.focused == Some(fid),
                            );
                            r.spawn(BitmapText::label(
                                format!("[{}–{}]", c.val.min, c.val.max),
                                8.5,
                                FLAT_TEXT_MUTED,
                            ));
                            spawn_btn(r, "×", TestToolBtn::CustomClearLine(slot), FLAT_BTN_DANGER, FLAT_BTN_BORDER);
                        }
                    });
                }

                spawn_row(box_node, "Hoàn tất", |r| {
                    spawn_btn(r, "Tạo vào túi", TestToolBtn::CustomCreate, FLAT_BTN_ACTIVE, FLAT_BTN_ACTIVE_BORDER);
                    spawn_btn(r, "Mọi dòng số cao nhất", TestToolBtn::CustomMaxAll, FLAT_BTN_GOLD, FLAT_BTN_BORDER);
                });
            });
        }
    }
}

fn build_tab_map(body: &mut ChildSpawnerCommands, world_id: i32, p_pos: Vec2, state: &TestToolState) {
    let cur_name = state.current_map_name(world_id);
    spawn_row(body, "Tọa độ", |r| {
        r.spawn(BitmapText::label(
            format!("{} — {cur_name} (#{world_id})", format_scene_pos(p_pos.x, p_pos.y)),
            9.5,
            FLAT_TEXT_GOLD,
        ));
    });
    spawn_row(body, "Dịch chuyển", |r| {
        r.spawn(BitmapText::label("X", 9.5, FLAT_TEXT_LABEL));
        spawn_input_box(r, InputId::TpX, state.tp_x.display_with_caret(state.focused == Some(InputId::TpX)), 46.0, state.focused == Some(InputId::TpX));
        r.spawn(BitmapText::label("Y", 9.5, FLAT_TEXT_LABEL));
        spawn_input_box(r, InputId::TpY, state.tp_y.display_with_caret(state.focused == Some(InputId::TpY)), 46.0, state.focused == Some(InputId::TpY));
        spawn_btn(r, "Đi", TestToolBtn::TpClient, FLAT_BTN_GOLD, FLAT_BTN_BORDER);
        spawn_chk(r, "Bấm đất = dịch chuyển", state.click_tp, TestToolBtn::ToggleClickTp);
    });
    spawn_row(body, "Tìm map", |r| {
        spawn_input_box(r, InputId::MapQuery, state.map_query.display_with_caret(state.focused == Some(InputId::MapQuery)), 280.0, state.focused == Some(InputId::MapQuery));
    });
    spawn_row(body, "Nhóm", |r| {
        for (idx, label) in MAP_GROUPS.iter().enumerate() {
            let active = state.map_group == idx;
            spawn_btn(
                r,
                *label,
                TestToolBtn::MapGroup(idx),
                if active { FLAT_BTN_ACTIVE } else { FLAT_BTN_BG },
                if active { FLAT_BTN_ACTIVE_BORDER } else { FLAT_BTN_BORDER },
            );
        }
    });

    let filtered = state.filtered_maps();
    let vis = state.map_scroll.visible_range();
    body.spawn((
        Node {
            width: Val::Percent(100.0),
            flex_direction: FlexDirection::Column,
            row_gap: Val::Px(2.0),
            padding: UiRect::all(Val::Px(3.0)),
            border: UiRect::all(Val::Px(1.0)),
            ..default()
        },
        BackgroundColor(Color::srgba_u8(10, 16, 13, 210)),
        BorderColor::all(FLAT_DIVIDER),
    ))
    .with_children(|list| {
        if filtered.is_empty() {
            list.spawn(BitmapText::label("Không có bản đồ khớp.", 9.0, FLAT_TEXT_MUTED));
        } else {
            for idx in vis {
                let Some(m) = filtered.get(idx) else { break };
                let is_here = m.world_id == world_id;
                let lv_txt = if m.max_lv > 0 {
                    format!(" ({}-{})", m.min_lv, m.max_lv)
                } else {
                    String::new()
                };
                list.spawn(Node {
                    width: Val::Percent(100.0),
                    padding: UiRect::axes(Val::Px(4.0), Val::Px(1.5)),
                    justify_content: JustifyContent::SpaceBetween,
                    align_items: AlignItems::Center,
                    ..default()
                })
                .with_children(|r| {
                    r.spawn(BitmapText::label(
                        format!("[{}] {}{lv_txt} — {}", m.world_id, m.name, m.group),
                        9.0,
                        if is_here { FLAT_TEXT_GOLD } else { FLAT_TEXT_MAIN },
                    ));
                    spawn_btn(
                        r,
                        if is_here { "Đang ở" } else { "Đi" },
                        TestToolBtn::MapWarp(m.world_id),
                        if is_here { FLAT_BTN_ACTIVE } else { FLAT_BTN_BG },
                        FLAT_BTN_BORDER,
                    );
                });
            }
        }
        list.spawn(Node {
            width: Val::Percent(100.0),
            justify_content: JustifyContent::FlexEnd,
            column_gap: Val::Px(4.0),
            ..default()
        })
        .with_children(|nav| {
            spawn_btn(nav, "▲", TestToolBtn::MapScroll(-5), FLAT_BTN_BG, FLAT_BTN_BORDER);
            spawn_btn(nav, "▼", TestToolBtn::MapScroll(5), FLAT_BTN_BG, FLAT_BTN_BORDER);
        });
    });
}

fn build_tab_mob(body: &mut ChildSpawnerCommands, state: &TestToolState) {
    spawn_row(body, "Tìm quái", |r| {
        spawn_input_box(r, InputId::MobQuery, state.mob_query.display_with_caret(state.focused == Some(InputId::MobQuery)), 290.0, state.focused == Some(InputId::MobQuery));
        spawn_btn(r, "Tìm", TestToolBtn::MobSearch, FLAT_BTN_GOLD, FLAT_BTN_BORDER);
    });

    let vis = state.mob_scroll.visible_range();
    body.spawn((
        Node {
            width: Val::Percent(100.0),
            flex_direction: FlexDirection::Column,
            row_gap: Val::Px(2.0),
            padding: UiRect::all(Val::Px(3.0)),
            border: UiRect::all(Val::Px(1.0)),
            ..default()
        },
        BackgroundColor(Color::srgba_u8(10, 16, 13, 210)),
        BorderColor::all(FLAT_DIVIDER),
    ))
    .with_children(|list| {
        if vis.is_empty() {
            list.spawn(BitmapText::label("Chưa có quái khớp.", 9.0, FLAT_TEXT_MUTED));
        } else {
            for idx in vis {
                let row = &state.mob_rows[idx];
                let selected = state.mob_selected == Some(row.template_id);
                let mark = if row.here { "★ " } else { "" };
                let ser = SERIES_NAMES.get(row.series as usize).copied().unwrap_or("?");
                list.spawn((
                    TestToolBtn::MobPick(idx),
                    Node {
                        width: Val::Percent(100.0),
                        padding: UiRect::axes(Val::Px(4.0), Val::Px(1.5)),
                        justify_content: JustifyContent::SpaceBetween,
                        align_items: AlignItems::Center,
                        ..default()
                    },
                    BackgroundColor(if selected { FLAT_BTN_ACTIVE } else { Color::NONE }),
                ))
                .with_children(|r| {
                    r.spawn(BitmapText::label(format!("{mark}{} (#{})", row.name, row.template_id), 9.0, FLAT_TEXT_MAIN));
                    r.spawn(BitmapText::label(format!("Hệ {ser}"), 8.5, FLAT_TEXT_MUTED));
                });
            }
        }
        list.spawn(Node {
            width: Val::Percent(100.0),
            justify_content: JustifyContent::FlexEnd,
            column_gap: Val::Px(4.0),
            ..default()
        })
        .with_children(|nav| {
            spawn_btn(nav, "▲", TestToolBtn::MobScroll(-4), FLAT_BTN_BG, FLAT_BTN_BORDER);
            spawn_btn(nav, "▼", TestToolBtn::MobScroll(4), FLAT_BTN_BG, FLAT_BTN_BORDER);
        });
    });

    spawn_row(body, "Tham số", |r| {
        r.spawn(BitmapText::label("Cấp", 9.0, FLAT_TEXT_LABEL));
        spawn_input_box(r, InputId::MobLevel, state.mob_level.display_with_caret(state.focused == Some(InputId::MobLevel)), 38.0, state.focused == Some(InputId::MobLevel));
        r.spawn(BitmapText::label("Số", 9.0, FLAT_TEXT_LABEL));
        spawn_input_box(r, InputId::MobCount, state.mob_count.display_with_caret(state.focused == Some(InputId::MobCount)), 34.0, state.focused == Some(InputId::MobCount));
        let ser_txt = if state.mob_series < 0 {
            "Hệ: NN"
        } else {
            SERIES_NAMES.get(state.mob_series as usize).copied().unwrap_or("?")
        };
        spawn_btn(r, format!("{ser_txt} ▾"), TestToolBtn::OpenDropdown(DropdownId::MobSeries), FLAT_BTN_BG, FLAT_BTN_BORDER);
        spawn_chk(r, "Trùm", state.mob_boss, TestToolBtn::ToggleMobBoss);
        spawn_chk(r, "Lao vào đánh", state.mob_aggro, TestToolBtn::ToggleMobAggro);
    });
    spawn_row(body, "Sinh quái", |r| {
        spawn_btn(r, "Sinh cạnh nhân vật", TestToolBtn::MobSpawn, FLAT_BTN_ACTIVE, FLAT_BTN_ACTIVE_BORDER);
        spawn_btn(r, "Cọc gỗ (5M HP)", TestToolBtn::MobDummy, FLAT_BTN_GOLD, FLAT_BTN_BORDER);
        spawn_btn(r, "Gọi trùm bãi", TestToolBtn::MobBossZone, FLAT_BTN_BG, FLAT_BTN_BORDER);
    });
    spawn_row(body, "Boss HK", |r| {
        spawn_btn(
            r,
            if state.boss_hk_big { "Đại HK" } else { "Tiểu HK" },
            TestToolBtn::ToggleBossHkTier,
            FLAT_BTN_BG,
            FLAT_BTN_BORDER,
        );
        let boss_name = if state.boss_hk_big {
            BIG_GOLD_BOSSES[state.boss_hk_idx % BIG_GOLD_BOSSES.len()].0
        } else {
            SMALL_GOLD_BOSSES[state.boss_hk_idx % SMALL_GOLD_BOSSES.len()].0
        };
        spawn_btn(r, format!("{boss_name} ▾"), TestToolBtn::OpenDropdown(DropdownId::BossHk), FLAT_BTN_BG, FLAT_BTN_BORDER);
        spawn_btn(r, "Triệu hồi", TestToolBtn::BossHkSpawn, FLAT_BTN_GOLD, FLAT_BTN_BORDER);
    });
    spawn_row(body, "Dọn map", |r| {
        spawn_btn(r, "Giết hết", TestToolBtn::MobKillAll, FLAT_BTN_DANGER, FLAT_BTN_BORDER);
        spawn_btn(r, "Xóa hết quái", TestToolBtn::MobClearAll, FLAT_BTN_DANGER, FLAT_BTN_BORDER);
        spawn_chk(r, "Dừng sinh quái", state.flags.no_spawn, TestToolBtn::ToggleNoSpawn);
    });
    spawn_row(body, "Trong bãi", |r| {
        r.spawn(BitmapText::label(
            format!("{} quái sống ({} trùm)", state.mob_alive, state.mob_boss_count),
            9.5,
            FLAT_TEXT_GOLD,
        ));
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_tool_commands_stay_within_shxt_scope() {
        let mut s = TestToolState::default();
        assert_eq!(format_btn_cmd(TestToolBtn::LevelDelta(10), &s, 50), Some("test_tool level 60".into()));
        assert_eq!(format_van_luong(0), "0 lượng");
        assert_eq!(format_van_luong(500), "500 lượng");
        assert_eq!(format_van_luong(10_000), "1 vạn");
        assert_eq!(format_van_luong(125_430), "12 vạn 5430 lượng");
        assert_eq!(format_btn_cmd(TestToolBtn::SkillsLearnBasic, &s, 50), Some("test_tool skills_learn_basic".into()));
        assert_eq!(format_btn_cmd(TestToolBtn::SkillsMax, &s, 90), Some("test_tool skills_max".into()));
        assert_eq!(format_btn_cmd(TestToolBtn::SkillsReset, &s, 90), Some("test_tool skills_reset".into()));
        assert_eq!(format_btn_cmd(TestToolBtn::Skills90Learn, &s, 90), Some("test_tool skills_90_learn".into()));
        assert_eq!(format_btn_cmd(TestToolBtn::Skills90Remove, &s, 90), Some("test_tool skills_90_remove".into()));
        assert_eq!(format_btn_cmd(TestToolBtn::SilverVan(1000), &s, 1), Some("test_tool silver_van 1000".into()));
        assert_eq!(format_btn_cmd(TestToolBtn::Heal, &s, 1), Some("test_tool heal".into()));
        s.faction_idx = 0;
        assert_eq!(format_btn_cmd(TestToolBtn::SwitchFaction, &s, 1), Some("test_tool faction none".into()));
        s.faction_idx = 3;
        assert_eq!(format_btn_cmd(TestToolBtn::SwitchFaction, &s, 1), Some("test_tool faction 2".into()));
        assert_eq!(format_btn_cmd(TestToolBtn::MapWarp(53), &s, 1), Some("test_tool map 53".into()));
        assert_eq!(format_btn_cmd(TestToolBtn::TpClient, &s, 1), Some("test_tool tp_client 200 200".into()));
    }

    #[test]
    fn test_tool_tab_order_and_access_gate() {
        let mut s = TestToolState::default();
        assert_eq!(TestToolTab::ALL.map(|(_, l)| l), ["Nhân vật", "Đồ", "Bản đồ", "Quái"]);
        s.toggle();
        assert!(!s.open, "non-admin must not open panel");
        assert!(s.handle_line("admin_access 1"));
        s.toggle();
        assert!(s.open, "admin must open panel");
        assert!(s.handle_line("admin_access 0"));
        assert!(!s.open, "revoking admin access must close panel");
    }

    #[test]
    fn test_tool_map_filter_supports_vietnamese_without_accents() {
        let mut s = TestToolState::default();
        assert!(s.handle_line("tt_map_list_begin"));
        assert!(s.handle_line("tt_map 53|Thành / Thôn|Ba Lăng Huyện|0|0"));
        assert!(s.handle_line("tt_map 37|Thành / Thôn|Biện Kinh|0|0"));
        assert!(s.handle_line("tt_map 10|Động / Bãi phụ|Nhạn Thạch Động|30|40"));
        assert!(s.handle_line("tt_map_list_end"));
        s.map_query = TextField::new().with_initial("ba lang");
        assert_eq!(s.filtered_maps().len(), 1);
        assert_eq!(s.filtered_maps()[0].world_id, 53);
    }

    #[test]
    fn test_tool_custom_blue_cmd_encoding() {
        let mut s = TestToolState::default();
        assert!(s.handle_line("tt_item_list_begin 1"));
        assert!(s.handle_line("tt_item eq:0:1:10|equip|0|10|0|1|-1|Huyền Thiết Kiếm|Vũ khí"));
        assert!(s.handle_line("tt_item_list_end"));
        s.custom_series = 2;
        s.custom_lines[0] = Some(CustomLineChoice {
            attr_id: 126,
            req_level: 10,
            val: NumberField::new(10, 50).with_initial(50),
        });
        assert_eq!(
            build_custom_create_cmd(&s),
            Some("test_tool item_create_custom 0 1 10 2 126:10:50".into())
        );
    }

    #[test]
    fn test_tool_hotkey_is_alt_p_and_gear_icon_is_red() {
        let mut keys = ButtonInput::<KeyCode>::default();
        keys.press(KeyCode::Backquote);
        assert!(!is_toggle_hotkey_pressed(&keys), "backquote must no longer toggle");

        let mut keys = ButtonInput::<KeyCode>::default();
        keys.press(KeyCode::KeyP);
        assert!(!is_toggle_hotkey_pressed(&keys), "bare P is Team hotkey");

        let mut keys = ButtonInput::<KeyCode>::default();
        keys.press(KeyCode::ControlLeft);
        keys.press(KeyCode::KeyP);
        assert!(!is_toggle_hotkey_pressed(&keys), "Ctrl+P is Tong hotkey");

        let mut keys = ButtonInput::<KeyCode>::default();
        keys.press(KeyCode::AltLeft);
        keys.press(KeyCode::KeyP);
        assert!(is_toggle_hotkey_pressed(&keys), "Alt+P must toggle test tool");

        let mut keys = ButtonInput::<KeyCode>::default();
        keys.press(KeyCode::AltRight);
        keys.press(KeyCode::KeyP);
        assert!(is_toggle_hotkey_pressed(&keys), "Right Alt+P must toggle test tool");

        let mut keys = ButtonInput::<KeyCode>::default();
        keys.press(KeyCode::ControlLeft);
        keys.press(KeyCode::AltLeft);
        keys.press(KeyCode::KeyP);
        assert!(!is_toggle_hotkey_pressed(&keys), "Ctrl+Alt+P must not toggle test tool");

        let img = build_red_gear_icon(GEAR_BTN_SIZE as u32);
        let bytes = img.data.expect("rgba data");
        assert_eq!(bytes.len(), (GEAR_BTN_SIZE as usize) * (GEAR_BTN_SIZE as usize) * 4);
        // Center hole is transparent; gear ring contains bright red pixels.
        let center_idx = (11 * 22 + 11) * 4;
        assert_eq!(bytes[center_idx + 3], 0, "gear center should be transparent");
        let has_red = bytes.chunks_exact(4).any(|px| px[3] == 255 && px[0] > 180 && px[1] < 80);
        assert!(has_red, "gear icon should contain bright red pixels");
    }
}
