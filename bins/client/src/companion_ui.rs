//! Compact "Chiêu mộ đồng đội" roster bar (`U`) that drives the authentic JX player
//! windows (`C` Thuộc tính & Trang bị, `K` Kỹ năng, `F4` Hành trang) directly.
//!
//! Selecting a companion backs up your real `PlayerStats` + `InventoryState::equipped`,
//! mirrors the companion's exact server `stat` / `skill` / `eq` lines into those real
//! windows (same art, Vietnamese labels, tooltips, plain `+` buttons, `Ctrl+Click` fill),
//! and routes `add_stat` / `add_skill` / `unequip` to `simbot_*` until you switch back.

use bevy::prelude::*;

use crate::bitmap_font::{Align, BitmapText, UiFont};
use crate::hud_ui::{InGameUiState, PlayerStats, SkillEntry, UiBlocker};
use crate::inv_ui::{ClientItem, EQUIP_SLOT_COUNT};
use crate::module::{add_lines, ClientSet, EnterGame, LeaveGame, ModuleLines, ServerLine};
use crate::ui_manager::{UiLayer, UiPointerState, UiSurface, UiSurfaceKind};
use crate::Net;

pub const ID: &str = "simbot";

pub const PANEL_W: f32 = 272.0;
pub const PANEL_H: f32 = 292.0;
const PANEL_H_RECRUIT: f32 = 448.0;
const COMP_ROWS: usize = 6;
const MIN_LEVEL: i32 = 1;
const MAX_LEVEL: i32 = 200;
const MAX_COMPANIONS: usize = 7;

/// All 10 SHXT sects with their Vietnamese labels and Five-Element accent color.
pub const FACTIONS: [(&str, &str, Color); 10] = [
    ("shaolin", "Thiếu Lâm", Color::srgb_u8(236, 206, 118)),  // Kim
    ("tianwang", "Thiên Vương", Color::srgb_u8(236, 206, 118)), // Kim
    ("tangmen", "Đường Môn", Color::srgb_u8(126, 214, 134)),   // Mộc
    ("wudu", "Ngũ Độc", Color::srgb_u8(126, 214, 134)),        // Mộc
    ("emei", "Nga Mi", Color::srgb_u8(120, 198, 240)),         // Thủy
    ("cuiyan", "Thúy Yên", Color::srgb_u8(120, 198, 240)),     // Thủy
    ("gaibang", "Cái Bang", Color::srgb_u8(242, 134, 102)),    // Hỏa
    ("tianren", "Thiên Nhẫn", Color::srgb_u8(242, 134, 102)),  // Hỏa
    ("wudang", "Võ Đang", Color::srgb_u8(216, 178, 130)),      // Thổ
    ("kunlun", "Côn Lôn", Color::srgb_u8(216, 178, 130)),      // Thổ
];

const BG_OUTER: Color = Color::srgba_u8(18, 13, 9, 244);
const BG_HEADER: Color = Color::srgb_u8(38, 28, 20);
const BG_CARD: Color = Color::srgb_u8(28, 21, 16);
const BG_BTN: Color = Color::srgb_u8(48, 36, 25);
const BG_BTN_HOVER: Color = Color::srgb_u8(74, 54, 34);
const BG_BTN_PRIMARY: Color = Color::srgb_u8(124, 86, 30);
const BG_BTN_PRIMARY_HOVER: Color = Color::srgb_u8(158, 112, 40);
const BG_BTN_DANGER: Color = Color::srgb_u8(94, 36, 28);
const BG_BTN_DANGER_HOVER: Color = Color::srgb_u8(126, 48, 38);
const BG_SELECTED: Color = Color::srgb_u8(66, 52, 28);
const BORDER_GOLD: Color = Color::srgb_u8(188, 148, 76);
const BORDER_DIM: Color = Color::srgb_u8(92, 72, 48);
const TEXT_GOLD: Color = Color::srgb_u8(255, 224, 140);
const TEXT_MAIN: Color = Color::srgb_u8(236, 226, 206);
const TEXT_MUTED: Color = Color::srgb_u8(168, 152, 130);
const TEXT_GREEN: Color = Color::srgb_u8(136, 232, 142);
const TEXT_WARN: Color = Color::srgb_u8(255, 192, 110);

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CompanionSummary {
    pub bot_id: u32,
    pub faction: String,
    pub level: i32,
    pub attr_points: i32,
    pub skill_points: i32,
    pub active: bool,
    pub name: String,
}

#[derive(Clone, Debug, Default)]
pub struct CompanionViewSnapshot {
    pub bot_id: u32,
    pub name: String,
    pub stat_line: Option<String>,
    pub skills: Vec<SkillEntry>,
    pub equipped: Vec<Option<ClientItem>>,
}

#[derive(Clone)]
pub struct SavedPlayerView {
    stats: PlayerStats,
    equipped: [Option<ClientItem>; EQUIP_SLOT_COUNT],
}

#[derive(Resource, Debug)]
pub struct CompanionState {
    pub open: bool,
    pub pick_faction: usize,
    pub pick_level: i32,
    pub level_editing: bool,
    pub level_buf: String,
    pub list: Vec<CompanionSummary>,
    incoming_list: Vec<CompanionSummary>,
    pub selected_id: Option<u32>,
    /// When `Some(bot_id)`, the real `C` / `K` / `F4` windows display this companion
    /// and route `add_stat` / `add_skill` / `unequip` commands to `simbot_*`.
    pub viewing_id: Option<u32>,
    pub viewing_name: String,
    pub pending_fetch_id: Option<u32>,
    pub initial_list_requested: bool,
    pub exit_requested: bool,
    pub comp_scroll: usize,
    pub status_msg: String,
    pub order_follow: bool,
    pub order_attack: bool,
    pub confirm_delete_id: Option<u32>,
    home_role: Option<String>,
    pending_bind_switch: Option<Option<String>>,
    incoming_view: Option<CompanionViewSnapshot>,
    pending_view: Option<CompanionViewSnapshot>,
    saved_player: Option<SavedPlayerView>,
}

impl std::fmt::Debug for SavedPlayerView {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("SavedPlayerView").finish_non_exhaustive()
    }
}

impl Default for CompanionState {
    fn default() -> Self {
        Self {
            open: false,
            pick_faction: 8, // Võ Đang default
            pick_level: 60,
            level_editing: false,
            level_buf: String::new(),
            list: Vec::new(),
            incoming_list: Vec::new(),
            selected_id: None,
            viewing_id: None,
            viewing_name: String::new(),
            pending_fetch_id: None,
            initial_list_requested: false,
            exit_requested: false,
            comp_scroll: 0,
            status_msg: "Chọn đồng đội để điều khiển.".into(),
            order_follow: true,
            order_attack: true,
            confirm_delete_id: None,
            home_role: None,
            pending_bind_switch: None,
            incoming_view: None,
            pending_view: None,
            saved_player: None,
        }
    }
}

impl CompanionState {
    pub fn set_level(&mut self, next: i32) {
        self.pick_level = next.clamp(MIN_LEVEL, MAX_LEVEL);
    }

    pub fn active_count(&self) -> usize {
        self.list.iter().filter(|c| c.active).count()
    }

    pub fn max_comp_scroll(&self) -> usize {
        self.list.len().saturating_sub(COMP_ROWS)
    }

    pub fn request_delete(&mut self, id: u32) -> bool {
        if self.confirm_delete_id == Some(id) {
            self.confirm_delete_id = None;
            true
        } else {
            self.confirm_delete_id = Some(id);
            self.status_msg = format!("Bấm Xóa lần nữa để xác nhận xóa #{id}.");
            false
        }
    }

    pub fn commit_level_buf(&mut self) {
        if let Ok(v) = self.level_buf.parse::<i32>() {
            self.set_level(v);
        }
        self.level_editing = false;
        self.level_buf.clear();
    }

    pub fn is_viewing(&self) -> bool {
        self.viewing_id.is_some()
    }

    pub fn saved_stats_mut(&mut self) -> Option<&mut PlayerStats> {
        self.saved_player.as_mut().map(|s| &mut s.stats)
    }

    pub fn saved_equipped_mut(&mut self) -> Option<&mut [Option<ClientItem>; EQUIP_SLOT_COUNT]> {
        self.saved_player.as_mut().map(|s| &mut s.equipped)
    }

    pub fn request_exit_view(&mut self) {
        if self.viewing_id.is_some() || self.saved_player.is_some() {
            self.exit_requested = true;
        }
    }

    /// Parses server wire lines owned by the companion roster bar.
    pub fn handle_line(&mut self, line: &str) -> bool {
        if line == "companion_list_begin" {
            self.incoming_list.clear();
            return true;
        }
        if line == "companion_list_end" {
            self.list = std::mem::take(&mut self.incoming_list);
            self.comp_scroll = self.comp_scroll.min(self.max_comp_scroll());
            if self.selected_id.is_none()
                || self.selected_id.is_some_and(|id| !self.list.iter().any(|c| c.bot_id == id))
            {
                self.selected_id = self.list.first().map(|c| c.bot_id);
                if self.viewing_id.is_some() {
                    self.request_exit_view();
                }
            }
            if self.open {
                if let Some(id) = self.selected_id {
                    if self.viewing_id != Some(id) {
                        self.pending_fetch_id = Some(id);
                    }
                }
            }
            return true;
        }
        if let Some(rest) = line.strip_prefix("companion_entry ") {
            let parts: Vec<&str> = rest.splitn(7, ' ').collect();
            if parts.len() == 7 {
                if let (Ok(bot_id), Ok(level), Ok(attr_points), Ok(skill_points), Ok(active)) = (
                    parts[0].parse(),
                    parts[2].parse(),
                    parts[3].parse(),
                    parts[4].parse(),
                    parts[5].parse::<i32>(),
                ) {
                    self.incoming_list.push(CompanionSummary {
                        bot_id,
                        faction: parts[1].to_string(),
                        level,
                        attr_points,
                        skill_points,
                        active: active != 0,
                        name: parts[6].to_string(),
                    });
                }
            }
            return true;
        }
        if let Some(rest) = line.strip_prefix("companion_view_begin ") {
            if let Some((id_s, name)) = rest.split_once(' ') {
                if let Ok(bot_id) = id_s.parse::<u32>() {
                    self.incoming_view = Some(CompanionViewSnapshot {
                        bot_id,
                        name: name.to_string(),
                        stat_line: None,
                        skills: Vec::new(),
                        equipped: vec![None; EQUIP_SLOT_COUNT],
                    });
                }
            }
            return true;
        }
        if let Some(inner) = line.strip_prefix("companion_view ") {
            if let Some(snap) = self.incoming_view.as_mut() {
                if inner.starts_with("stat ") {
                    snap.stat_line = Some(inner.to_string());
                } else if inner.starts_with("skill ") {
                    let parts: Vec<&str> = inner.split_whitespace().collect();
                    if parts.len() >= 5 {
                        if let (Ok(id), Ok(level), Ok(max_level), Ok(req_level)) = (
                            parts[1].parse::<u16>(),
                            parts[2].parse::<i32>(),
                            parts[3].parse::<i32>(),
                            parts[4].parse::<i32>(),
                        ) {
                            let skill_style = parts.get(5).and_then(|s| s.parse::<i32>().ok()).unwrap_or(0);
                            let is_aura = parts.get(6).is_some_and(|s| *s == "1");
                            snap.skills.push(SkillEntry {
                                id,
                                level,
                                max_level,
                                req_level,
                                skill_style,
                                is_aura,
                            });
                        }
                    }
                } else if inner.starts_with("eq ") {
                    let parts: Vec<&str> = inner.split_whitespace().collect();
                    if parts.len() >= 18 {
                        if let Ok(slot) = parts[1].parse::<usize>() {
                            if slot < EQUIP_SLOT_COUNT {
                                snap.equipped[slot] = ClientItem::parse_fields(&parts[2..]);
                            }
                        }
                    }
                }
            }
            return true;
        }
        if line.starts_with("companion_view_end ") {
            if let Some(snap) = self.incoming_view.take() {
                self.pending_view = Some(snap);
            }
            return true;
        }
        if let Some(rest) = line.strip_prefix("companion_swapped ") {
            if let Some((id_s, name)) = rest.split_once(' ') {
                if let Ok(bot_id) = id_s.parse::<u32>() {
                    self.viewing_id = Some(bot_id);
                    self.viewing_name = name.to_string();
                    self.pending_bind_switch = Some(Some(name.to_string()));
                }
            }
            return true;
        }
        if line == "companion_unswapped" {
            self.viewing_id = None;
            self.viewing_name.clear();
            self.exit_requested = false;
            self.pending_bind_switch = Some(None);
            return true;
        }
        if let Some(msg) = line.strip_prefix("companion_msg ") {
            self.status_msg = msg.to_string();
            return true;
        }
        if let Some(rest) = line.strip_prefix("companion_order ") {
            let mut it = rest.split_whitespace();
            if let (Some(mv), Some(cb)) = (it.next(), it.next()) {
                self.order_follow = mv == "follow";
                self.order_attack = cb == "attack";
            }
            return true;
        }
        false
    }
}

pub fn plugin(app: &mut App) {
    add_lines(
        app,
        ID,
        &[
            "companion_list_begin",
            "companion_entry",
            "companion_list_end",
            "companion_view_begin",
            "companion_view",
            "companion_view_end",
            "companion_swapped",
            "companion_unswapped",
            "companion_msg",
            "companion_stat",
            "companion_skills_begin",
            "companion_skill",
            "companion_skills_end",
            "companion_gear_begin",
            "companion_eq",
            "companion_pbag",
            "companion_gear_end",
        ],
    );
    app.init_resource::<CompanionState>()
        .add_systems(ServerLine, read_line.after(crate::network))
        .add_systems(EnterGame, spawn)
        .add_systems(LeaveGame, |mut state: ResMut<CompanionState>| *state = CompanionState::default())
        .add_systems(
            Update,
            (
                sync_companion_mirror.in_set(ClientSet::Net).after(crate::module::read_server),
                handle_hotkey.in_set(ClientSet::Input),
                handle_buttons.in_set(ClientSet::Input).after(handle_hotkey),
                sync_ui.in_set(ClientSet::Draw),
            )
                .run_if(any_with_component::<CompanionRoot>),
        );
}

fn read_line(lines: Res<ModuleLines>, mut state: ResMut<CompanionState>) {
    if let Some(line) = lines.of(ID) {
        state.handle_line(line);
    }
}

fn sync_companion_mirror(
    mut state: ResMut<CompanionState>,
    mut f: ResMut<crate::Form>,
    mut stats: ResMut<PlayerStats>,
    net: Res<Net>,
    mut name_q: Query<&mut crate::WorldText, With<crate::PlayerNameTag>>,
) {
    if state.exit_requested {
        state.exit_requested = false;
        state.pending_view = None;
        let _ = net.tx.send("simbot_unswap".to_string());
    }
    if let Some(target) = state.pending_bind_switch.take() {
        let next_role = match target {
            Some(bot_name) => {
                if state.home_role.is_none() && !f.role.is_empty() {
                    state.home_role = Some(f.role.clone());
                }
                bot_name
            }
            None => state.home_role.take().unwrap_or_else(|| f.role.clone()),
        };
        f.role = next_role;
        for mut wt in &mut name_q {
            wt.text = f.role.clone();
        }
        stats.left_skill = 53;
        stats.right_skill = None;
        stats.quick_keys = [None; crate::hud_ui::QUICK_KEY_COUNT];
        stats.load_skill_binds(&f.account, &f.role);
    }
}

#[derive(Component)]
struct CompanionToggleBtn;

#[derive(Component)]
struct CompanionRoot;

#[derive(Component, Clone, Copy)]
enum CompBtn {
    Close,
    Faction(usize),
    LevelInput,
    Recruit,
    SummonAll,
    ToggleFollowOrder,
    ToggleAttackOrder,
    SelectComp(usize),
    ToggleComp(usize),
    ScrollComp(i32),
    OpenStatus,
    OpenSkills,
    ResetStats,
    ResetSkills,
    SetLevel,
    DeleteSelected,
    BackToPlayer,
}

#[derive(Component)]
struct LevelLabel;

#[derive(Component)]
struct LevelInputBox;

#[derive(Component)]
struct StatusMsgText;

#[derive(Component)]
struct CompListHeader;

#[derive(Component)]
struct CompListRow(usize);

#[derive(Component)]
struct CompListText(usize);

#[derive(Component)]
struct CompToggleBtn(usize);

#[derive(Component)]
struct CompToggleText(usize);

#[derive(Component)]
struct FactionButton(usize);

#[derive(Component)]
struct ViewingSection;

#[derive(Component)]
struct RecruitSection;

#[derive(Component)]
struct ViewingBannerText;

fn text_node(label: &str, size: f32, color: Color, align: Align) -> (BitmapText, Node) {
    let mut bt = BitmapText::label(label.to_string(), size, color);
    bt.align = align;
    (bt, Node::default())
}

fn spawn_btn(
    parent: &mut ChildSpawnerCommands,
    btn: CompBtn,
    label: &str,
    bg: Color,
    border: Color,
    w: f32,
    h: f32,
    fg: Color,
) {
    parent
        .spawn((
            btn,
            Node {
                width: Val::Px(w),
                height: Val::Px(h),
                justify_content: JustifyContent::Center,
                align_items: AlignItems::Center,
                border: UiRect::all(Val::Px(1.0)),
                ..default()
            },
            BackgroundColor(bg),
            BorderColor::all(border),
        ))
        .with_children(|b| {
            b.spawn(text_node(label, UiFont::SM_F32, fg, Align::Center));
        });
}

fn spawn(mut commands: Commands) {
    // Floating toggle button hidden by user request (hotkey `U` stays active).
    commands
        .spawn((
            CompanionToggleBtn,
            UiBlocker,
            UiSurface::new(UiSurfaceKind::CompanionPanel, UiLayer::POPUP - 1),
            Node {
                position_type: PositionType::Absolute,
                left: Val::Px(260.0),
                top: Val::Px(10.0),
                width: Val::Px(102.0),
                height: Val::Px(24.0),
                justify_content: JustifyContent::Center,
                align_items: AlignItems::Center,
                border: UiRect::all(Val::Px(1.0)),
                display: Display::None,
                ..default()
            },
            BackgroundColor(BG_BTN_PRIMARY),
            BorderColor::all(BORDER_GOLD),
            GlobalZIndex(UiLayer::POPUP - 1),
        ))
        .with_children(|b| {
            b.spawn(text_node("Chiêu mộ [U]", UiFont::SM_F32, TEXT_GOLD, Align::Center));
        });

    // Right-docked compact roster bar so the real `C` / `K` / `F4` windows stay clear.
    commands
        .spawn((
            CompanionRoot,
            UiBlocker,
            UiSurface::new(UiSurfaceKind::CompanionPanel, UiLayer::POPUP),
            Node {
                position_type: PositionType::Absolute,
                right: Val::Px(14.0),
                top: Val::Px(190.0),
                width: Val::Px(PANEL_W),
                height: Val::Px(PANEL_H),
                flex_direction: FlexDirection::Column,
                border: UiRect::all(Val::Px(2.0)),
                display: Display::None,
                ..default()
            },
            BackgroundColor(BG_OUTER),
            BorderColor::all(BORDER_GOLD),
            GlobalZIndex(UiLayer::POPUP),
        ))
        .with_children(|root| {
            // Header
            root.spawn((
                Node {
                    width: Val::Percent(100.0),
                    height: Val::Px(30.0),
                    padding: UiRect::horizontal(Val::Px(10.0)),
                    justify_content: JustifyContent::SpaceBetween,
                    align_items: AlignItems::Center,
                    border: UiRect::bottom(Val::Px(1.0)),
                    ..default()
                },
                BackgroundColor(BG_HEADER),
                BorderColor::all(BORDER_GOLD),
            ))
            .with_children(|hdr| {
                hdr.spawn(text_node("CHIÊU MỘ ĐỒNG ĐỘI", UiFont::SM_F32, TEXT_GOLD, Align::Left));
                hdr.spawn(Node { column_gap: Val::Px(6.0), align_items: AlignItems::Center, ..default() })
                    .with_children(|r| {
                        r.spawn(text_node("[U]", UiFont::SM_F32, TEXT_MUTED, Align::Right));
                        spawn_btn(r, CompBtn::Close, "Đóng", BG_BTN_DANGER, BORDER_GOLD, 44.0, 20.0, TEXT_MAIN);
                    });
            });

            // Body
            root.spawn((
                Node {
                    width: Val::Percent(100.0),
                    flex_grow: 1.0,
                    padding: UiRect::all(Val::Px(8.0)),
                    flex_direction: FlexDirection::Column,
                    row_gap: Val::Px(6.0),
                    ..default()
                },
                BackgroundColor(BG_CARD),
            ))
            .with_children(|body| {
                // Roster header + scroll + Summon (top)
                body.spawn(Node {
                    width: Val::Percent(100.0),
                    justify_content: JustifyContent::SpaceBetween,
                    align_items: AlignItems::Center,
                    ..default()
                })
                .with_children(|hdr| {
                    hdr.spawn((CompListHeader, text_node("Đồng đội (0/7):", UiFont::SM_F32, TEXT_GOLD, Align::Left).0, Node::default()));
                    hdr.spawn(Node { column_gap: Val::Px(3.0), align_items: AlignItems::Center, ..default() }).with_children(|sb| {
                        spawn_btn(sb, CompBtn::SummonAll, "Triệu hồi", BG_BTN, BORDER_GOLD, 62.0, 20.0, TEXT_GOLD);
                        spawn_btn(sb, CompBtn::ToggleFollowOrder, "Theo", BG_BTN, BORDER_DIM, 38.0, 20.0, TEXT_MAIN);
                        spawn_btn(sb, CompBtn::ToggleAttackOrder, "Đánh", BG_BTN, BORDER_DIM, 38.0, 20.0, TEXT_MAIN);
                        spawn_btn(sb, CompBtn::ScrollComp(-1), "▲", BG_BTN, BORDER_DIM, 22.0, 20.0, TEXT_MAIN);
                        spawn_btn(sb, CompBtn::ScrollComp(1), "▼", BG_BTN, BORDER_DIM, 22.0, 20.0, TEXT_MAIN);
                    });
                });

                // Roster rows
                body.spawn(Node {
                    width: Val::Percent(100.0),
                    flex_direction: FlexDirection::Column,
                    row_gap: Val::Px(3.0),
                    flex_grow: 1.0,
                    ..default()
                })
                .with_children(|list| {
                    for i in 0..COMP_ROWS {
                        list.spawn((
                            CompListRow(i),
                            Node {
                                width: Val::Percent(100.0),
                                height: Val::Px(22.0),
                                column_gap: Val::Px(4.0),
                                align_items: AlignItems::Center,
                                display: Display::None,
                                ..default()
                            },
                        ))
                        .with_children(|row| {
                            row.spawn((
                                CompBtn::SelectComp(i),
                                Node {
                                    flex_grow: 1.0,
                                    height: Val::Px(22.0),
                                    padding: UiRect::horizontal(Val::Px(6.0)),
                                    align_items: AlignItems::Center,
                                    border: UiRect::all(Val::Px(1.0)),
                                    ..default()
                                },
                                BackgroundColor(BG_BTN),
                                BorderColor::all(BORDER_DIM),
                            ))
                            .with_children(|r| {
                                r.spawn((CompListText(i), text_node("", UiFont::SM_F32, TEXT_MAIN, Align::Left).0, Node::default()));
                            });
                            row.spawn((
                                CompBtn::ToggleComp(i),
                                CompToggleBtn(i),
                                Node {
                                    width: Val::Px(38.0),
                                    height: Val::Px(22.0),
                                    justify_content: JustifyContent::Center,
                                    align_items: AlignItems::Center,
                                    border: UiRect::all(Val::Px(1.0)),
                                    ..default()
                                },
                                BackgroundColor(BG_BTN_PRIMARY),
                                BorderColor::all(BORDER_GOLD),
                            ))
                            .with_children(|t| {
                                t.spawn((CompToggleText(i), text_node("ON", UiFont::SM_F32, TEXT_GREEN, Align::Center).0, Node::default()));
                            });
                        });
                    }
                });

                // Viewing controls (drives real C / K / F4 windows)
                body.spawn((
                    ViewingSection,
                    Node {
                        width: Val::Percent(100.0),
                        padding: UiRect::all(Val::Px(6.0)),
                        flex_direction: FlexDirection::Column,
                        row_gap: Val::Px(4.0),
                        border: UiRect::all(Val::Px(1.0)),
                        display: Display::None,
                        ..default()
                    },
                    BackgroundColor(BG_OUTER),
                    BorderColor::all(BORDER_GOLD),
                ))
                .with_children(|v| {
                    v.spawn((ViewingBannerText, text_node("", UiFont::SM_F32, TEXT_GREEN, Align::Left).0, Node::default()));
                    v.spawn(Node { width: Val::Percent(100.0), column_gap: Val::Px(4.0), ..default() })
                        .with_children(|r| {
                            spawn_btn(r, CompBtn::ResetStats, "Reset TN", BG_BTN_DANGER, BORDER_DIM, 76.0, 21.0, TEXT_MAIN);
                            spawn_btn(r, CompBtn::ResetSkills, "Reset KN", BG_BTN_DANGER, BORDER_DIM, 76.0, 21.0, TEXT_MAIN);
                            spawn_btn(r, CompBtn::DeleteSelected, "Xóa", BG_BTN_DANGER, BORDER_GOLD, 78.0, 21.0, TEXT_MAIN);
                        });
                    v.spawn(Node {
                        width: Val::Percent(100.0),
                        justify_content: JustifyContent::SpaceBetween,
                        align_items: AlignItems::Center,
                        column_gap: Val::Px(4.0),
                        ..default()
                    })
                    .with_children(|r| {
                        r.spawn(text_node("Cấp (1-200):", UiFont::SM_F32, TEXT_GOLD, Align::Left));
                        r.spawn((
                            CompBtn::LevelInput,
                            LevelInputBox,
                            Node {
                                width: Val::Px(56.0),
                                height: Val::Px(21.0),
                                justify_content: JustifyContent::Center,
                                align_items: AlignItems::Center,
                                border: UiRect::all(Val::Px(1.0)),
                                ..default()
                            },
                            BackgroundColor(BG_OUTER),
                            BorderColor::all(BORDER_GOLD),
                        ))
                        .with_children(|lbl| {
                            lbl.spawn((LevelLabel, text_node("60", UiFont::SM_F32, TEXT_GOLD, Align::Center).0, Node::default()));
                        });
                        spawn_btn(r, CompBtn::SetLevel, "Đổi cấp", BG_BTN, BORDER_GOLD, 78.0, 21.0, TEXT_GOLD);
                    });
                    v.spawn(Node { width: Val::Percent(100.0), column_gap: Val::Px(4.0), ..default() })
                        .with_children(|r| {
                            spawn_btn(r, CompBtn::BackToPlayer, "Về nhân vật chính", BG_BTN_PRIMARY, BORDER_GOLD, 238.0, 21.0, TEXT_GOLD);
                        });
                });

                // Recruit section: shown only when NOT controlling a companion.
                body.spawn((
                    RecruitSection,
                    Node {
                        width: Val::Percent(100.0),
                        flex_direction: FlexDirection::Column,
                        row_gap: Val::Px(6.0),
                        display: Display::Flex,
                        ..default()
                    },
                ))
                .with_children(|rec| {
                    // Divider between companion list and recruit form
                    rec.spawn((
                        Node {
                            width: Val::Percent(100.0),
                            height: Val::Px(1.0),
                            margin: UiRect::vertical(Val::Px(3.0)),
                            ..default()
                        },
                        BackgroundColor(BORDER_GOLD),
                    ));

                    // 1. Pick faction (bottom)
                    rec.spawn(text_node("1. Chọn phái:", UiFont::SM_F32, TEXT_GOLD, Align::Left));
                    rec.spawn(Node {
                        width: Val::Percent(100.0),
                        flex_wrap: FlexWrap::Wrap,
                        column_gap: Val::Px(4.0),
                        row_gap: Val::Px(3.0),
                        ..default()
                    })
                    .with_children(|grid| {
                        for (idx, (_, label, color)) in FACTIONS.iter().enumerate() {
                            grid.spawn((
                                CompBtn::Faction(idx),
                                FactionButton(idx),
                                Node {
                                    width: Val::Px(124.0),
                                    height: Val::Px(21.0),
                                    justify_content: JustifyContent::Center,
                                    align_items: AlignItems::Center,
                                    border: UiRect::all(Val::Px(1.0)),
                                    ..default()
                                },
                                BackgroundColor(BG_BTN),
                                BorderColor::all(BORDER_DIM),
                            ))
                            .with_children(|b| {
                                b.spawn(text_node(label, UiFont::SM_F32, *color, Align::Center));
                            });
                        }
                    });

                    // 2. Single-line level picker (bottom)
                    rec.spawn(Node {
                        width: Val::Percent(100.0),
                        justify_content: JustifyContent::SpaceBetween,
                        align_items: AlignItems::Center,
                        ..default()
                    })
                    .with_children(|row| {
                        row.spawn(text_node("2. Cấp bắt đầu (1-200):", UiFont::SM_F32, TEXT_GOLD, Align::Left));
                        row.spawn((
                            CompBtn::LevelInput,
                            LevelInputBox,
                            Node {
                                width: Val::Px(56.0),
                                height: Val::Px(22.0),
                                justify_content: JustifyContent::Center,
                                align_items: AlignItems::Center,
                                border: UiRect::all(Val::Px(1.0)),
                                ..default()
                            },
                            BackgroundColor(BG_OUTER),
                            BorderColor::all(BORDER_GOLD),
                        ))
                        .with_children(|lbl| {
                            lbl.spawn((LevelLabel, text_node("60", UiFont::SM_F32, TEXT_GOLD, Align::Center).0, Node::default()));
                        });
                    });

                    // Recruit
                    rec.spawn(Node { width: Val::Percent(100.0), column_gap: Val::Px(6.0), ..default() })
                        .with_children(|row| {
                            spawn_btn(row, CompBtn::Recruit, "Chiêu mộ", BG_BTN_PRIMARY, BORDER_GOLD, 128.0, 26.0, TEXT_MAIN);
                        });
                });
            });

            // Footer status
            root.spawn((
                Node {
                    width: Val::Percent(100.0),
                    height: Val::Px(24.0),
                    padding: UiRect::horizontal(Val::Px(8.0)),
                    align_items: AlignItems::Center,
                    border: UiRect::top(Val::Px(1.0)),
                    ..default()
                },
                BackgroundColor(BG_HEADER),
                BorderColor::all(BORDER_DIM),
            ))
            .with_children(|ftr| {
                ftr.spawn((StatusMsgText, text_node("", UiFont::SM_F32, TEXT_WARN, Align::Left).0, Node::default()));
            });
        });
}

fn handle_hotkey(
    keys: Res<ButtonInput<KeyCode>>,
    mouse: Res<ButtonInput<MouseButton>>,
    pointer: ResMut<UiPointerState>,
    mut toggle_q: Query<(&ComputedNode, &UiGlobalTransform, &mut BackgroundColor), With<CompanionToggleBtn>>,
    mut state: ResMut<CompanionState>,
    net: Res<Net>,
) {
    if !state.initial_list_requested {
        state.initial_list_requested = true;
        let _ = net.tx.send("simbot_list".to_string());
    }
    let toggle = !state.level_editing && keys.just_pressed(KeyCode::KeyU);
    if state.open && state.level_editing {
        let digits = [
            (KeyCode::Digit0, '0'), (KeyCode::Digit1, '1'), (KeyCode::Digit2, '2'),
            (KeyCode::Digit3, '3'), (KeyCode::Digit4, '4'), (KeyCode::Digit5, '5'),
            (KeyCode::Digit6, '6'), (KeyCode::Digit7, '7'), (KeyCode::Digit8, '8'),
            (KeyCode::Digit9, '9'),
            (KeyCode::Numpad0, '0'), (KeyCode::Numpad1, '1'), (KeyCode::Numpad2, '2'),
            (KeyCode::Numpad3, '3'), (KeyCode::Numpad4, '4'), (KeyCode::Numpad5, '5'),
            (KeyCode::Numpad6, '6'), (KeyCode::Numpad7, '7'), (KeyCode::Numpad8, '8'),
            (KeyCode::Numpad9, '9'),
        ];
        for (kc, ch) in digits {
            if keys.just_pressed(kc) && state.level_buf.len() < 3 {
                state.level_buf.push(ch);
            }
        }
        if keys.just_pressed(KeyCode::Backspace) {
            state.level_buf.pop();
        }
        if keys.just_pressed(KeyCode::Enter) || keys.just_pressed(KeyCode::NumpadEnter) {
            state.commit_level_buf();
        }
        if keys.just_pressed(KeyCode::Escape) {
            state.level_editing = false;
            state.level_buf.clear();
        }
    } else if state.open && keys.just_pressed(KeyCode::Escape) {
        state.confirm_delete_id = None;
        state.open = false;
    }

    let _ = (mouse, pointer, &mut toggle_q);
    if toggle {
        state.open = !state.open;
        if state.open {
            let _ = net.tx.send("simbot_list".to_string());
        }
    }
}

fn handle_buttons(
    mut state: ResMut<CompanionState>,
    mut ui_state: ResMut<InGameUiState>,
    f: Res<crate::Form>,
    stats: Res<PlayerStats>,
    net: Res<Net>,
    mouse: Res<ButtonInput<MouseButton>>,
    mut pointer: ResMut<UiPointerState>,
    mut q: Query<(&ComputedNode, &UiGlobalTransform, &CompBtn, &mut BackgroundColor)>,
) {
    if !state.open {
        return;
    }
    let pt = pointer.cursor_phys;
    let clicked = mouse.just_pressed(MouseButton::Left) && pointer.allows_left(UiSurfaceKind::CompanionPanel);
    let mut fired = None;
    for (cn, tf, btn, mut bg) in &mut q {
        let hovered = pt.is_some_and(|p| cn.contains_point(*tf, p));
        let is_primary = matches!(btn, CompBtn::Recruit | CompBtn::BackToPlayer);
        let is_danger = matches!(btn, CompBtn::Close | CompBtn::ResetStats | CompBtn::ResetSkills | CompBtn::DeleteSelected);
        if !matches!(btn, CompBtn::ToggleComp(_)) {
            bg.0 = if hovered {
                if is_primary {
                    BG_BTN_PRIMARY_HOVER
                } else if is_danger {
                    BG_BTN_DANGER_HOVER
                } else {
                    BG_BTN_HOVER
                }
            } else if is_primary {
                BG_BTN_PRIMARY
            } else if is_danger {
                BG_BTN_DANGER
            } else {
                BG_BTN
            };
        }
        if clicked && hovered && fired.is_none() {
            fired = Some(*btn);
        }
    }
    if clicked && !matches!(fired, Some(CompBtn::LevelInput)) && state.level_editing {
        state.commit_level_buf();
    }
    if let Some(btn) = fired {
        pointer.consume_left();
        match btn {
            CompBtn::Close => {
                state.confirm_delete_id = None;
                state.open = false;
            }
            CompBtn::Faction(idx) => {
                if idx < FACTIONS.len() {
                    state.pick_faction = idx;
                }
            }
            CompBtn::LevelInput => {
                state.level_editing = true;
                state.level_buf = state.pick_level.to_string();
            }
            CompBtn::Recruit => {
                if state.level_editing {
                    state.commit_level_buf();
                }
                let faction = FACTIONS[state.pick_faction].0;
                let _ = net.tx.send(format!("simbot_recruit {faction} {}", state.pick_level));
            }
            CompBtn::SummonAll => {
                let _ = net.tx.send("simbot_summon".to_string());
            }
            CompBtn::ToggleFollowOrder => {
                let next = if state.order_follow { "stay" } else { "follow" };
                state.order_follow = !state.order_follow;
                let _ = net.tx.send(format!("simbot_order {next}"));
            }
            CompBtn::ToggleAttackOrder => {
                let next = if state.order_attack { "hold" } else { "attack" };
                state.order_attack = !state.order_attack;
                let _ = net.tx.send(format!("simbot_order {next}"));
            }
            CompBtn::SelectComp(i) => {
                let idx = state.comp_scroll + i;
                if let Some(entry) = state.list.get(idx) {
                    let id = entry.bot_id;
                    state.confirm_delete_id = None;
                    state.selected_id = Some(id);
                    // Save outgoing character's binds NOW, before server pushes the new character's skills.
                    stats.save_skill_binds(&f.account, &f.role);
                    let _ = net.tx.send(format!("simbot_swap {id}"));
                }
            }
            CompBtn::ToggleComp(i) => {
                let idx = state.comp_scroll + i;
                if let Some(entry) = state.list.get(idx) {
                    let next = if entry.active { 0 } else { 1 };
                    let _ = net.tx.send(format!("simbot_toggle {} {next}", entry.bot_id));
                }
            }
            CompBtn::ScrollComp(delta) => {
                let max = state.max_comp_scroll() as i32;
                state.comp_scroll = (state.comp_scroll as i32 + delta).clamp(0, max) as usize;
            }
            CompBtn::OpenStatus => {
                ui_state.status_open = true;
            }
            CompBtn::OpenSkills => {
                ui_state.skills_open = true;
            }
            CompBtn::ResetStats => {
                if let Some(id) = state.viewing_id.or(state.selected_id) {
                    let _ = net.tx.send(format!("simbot_reset_stats {id}"));
                }
            }
            CompBtn::ResetSkills => {
                if let Some(id) = state.viewing_id.or(state.selected_id) {
                    let _ = net.tx.send(format!("simbot_reset_skills {id}"));
                }
            }
            CompBtn::SetLevel => {
                if state.level_editing {
                    state.commit_level_buf();
                }
                if let Some(id) = state.viewing_id.or(state.selected_id) {
                    let _ = net.tx.send(format!("simbot_set_level {id} {}", state.pick_level));
                }
            }
            CompBtn::DeleteSelected => {
                if let Some(id) = state.viewing_id.or(state.selected_id) {
                    if state.request_delete(id) {
                        let _ = net.tx.send(format!("simbot_delete {id}"));
                        state.request_exit_view();
                    }
                }
            }
            CompBtn::BackToPlayer => {
                state.confirm_delete_id = None;
                stats.save_skill_binds(&f.account, &f.role);
                state.request_exit_view();
            }
        }
    }
}

#[allow(clippy::too_many_arguments)]
/// Leadership tier line matching `level_lead_exp.txt` caps (#714, #715).
pub fn lead_cap_line(lead_level: i32) -> String {
    let (cap, next) = match lead_level {
        27.. => (7, None),
        19..=26 => (6, Some((27, 7))),
        12..=18 => (5, Some((19, 6))),
        6..=11 => (4, Some((12, 5))),
        1..=5 => (3, Some((6, 4))),
        _ => (0, Some((1, 3))),
    };
    match next {
        Some((nl, ncap)) => format!("Lãnh đạo cấp {lead_level}: tối đa {cap} bot. Cấp {nl}: {ncap} bot."),
        None => format!("Lãnh đạo cấp {lead_level}: tối đa {cap} bot."),
    }
}

/// Short Vietnamese status label for a companion row (#715).
pub fn companion_status_label(active: bool, follow: bool, attack: bool) -> &'static str {
    if !active {
        "Đang nghỉ"
    } else if !follow {
        "Đứng yên"
    } else if attack {
        "Đang đánh"
    } else {
        "Đang theo"
    }
}

fn sync_ui(
    state: Res<CompanionState>,
    team: Option<Res<crate::team_ui::TeamState>>,
    mut root_q: Query<&mut Node, With<CompanionRoot>>,
    mut view_sec_q: Query<&mut Node, (With<ViewingSection>, Without<CompanionRoot>, Without<RecruitSection>)>,
    mut recruit_sec_q: Query<&mut Node, (With<RecruitSection>, Without<CompanionRoot>, Without<ViewingSection>)>,
    mut comp_row_q: Query<(&CompListRow, &mut Node), (Without<CompanionRoot>, Without<ViewingSection>, Without<RecruitSection>)>,
    mut level_q: Query<&mut BitmapText, With<LevelLabel>>,
    mut msg_q: Query<&mut BitmapText, (With<StatusMsgText>, Without<LevelLabel>)>,
    mut list_hdr_q: Query<&mut BitmapText, (With<CompListHeader>, Without<LevelLabel>, Without<StatusMsgText>)>,
    mut view_txt_q: Query<&mut BitmapText, (With<ViewingBannerText>, Without<LevelLabel>, Without<StatusMsgText>, Without<CompListHeader>)>,
    mut comp_txt_q: Query<(&CompListText, &mut BitmapText), (Without<LevelLabel>, Without<StatusMsgText>, Without<CompListHeader>, Without<ViewingBannerText>)>,
    mut toggle_txt_q: Query<(&CompToggleText, &mut BitmapText), (Without<LevelLabel>, Without<StatusMsgText>, Without<CompListHeader>, Without<ViewingBannerText>, Without<CompListText>)>,
    mut faction_q: Query<(&FactionButton, &mut BorderColor, &mut BackgroundColor)>,
    mut lvl_box_q: Query<&mut BorderColor, (With<LevelInputBox>, Without<FactionButton>)>,
    mut toggle_btn_q: Query<(&CompToggleBtn, &mut BackgroundColor, &mut BorderColor), (Without<FactionButton>, Without<LevelInputBox>)>,
) {
    for mut node in &mut root_q {
        node.display = if state.open { Display::Flex } else { Display::None };
    }
    if !state.open {
        return;
    }

    let lvl_label = if state.level_editing {
        format!("{}|", state.level_buf)
    } else {
        state.pick_level.to_string()
    };
    for mut txt in &mut level_q {
        txt.set_if_neq(BitmapText::label(lvl_label.clone(), UiFont::SM_F32, TEXT_GOLD));
    }
    for mut border in &mut lvl_box_q {
        *border = BorderColor::all(if state.level_editing { TEXT_GOLD } else { BORDER_GOLD });
    }
    for mut txt in &mut msg_q {
        txt.set_if_neq(BitmapText::label(state.status_msg.clone(), UiFont::SM_F32, TEXT_WARN));
    }
    for mut txt in &mut list_hdr_q {
        let lead = team.as_ref().map_or(1, |t| t.lead_level.max(1));
        txt.set_if_neq(BitmapText::label(
            format!("Đồng đội ({}/{MAX_COMPANIONS}) - {}", state.active_count(), lead_cap_line(lead)),
            UiFont::SM_F32,
            TEXT_GOLD,
        ));
    }
    for (fb, mut border, mut bg) in &mut faction_q {
        let sel = fb.0 == state.pick_faction;
        *border = BorderColor::all(if sel { BORDER_GOLD } else { BORDER_DIM });
        bg.0 = if sel { BG_SELECTED } else { BG_BTN };
    }
    for (row, mut node) in &mut comp_row_q {
        let idx = state.comp_scroll + row.0;
        node.display = if idx < state.list.len() { Display::Flex } else { Display::None };
    }
    for (row, mut txt) in &mut comp_txt_q {
        let idx = state.comp_scroll + row.0;
        if let Some(entry) = state.list.get(idx) {
            let status = companion_status_label(entry.active, state.order_follow, state.order_attack);
            let color = if state.viewing_id == Some(entry.bot_id) { TEXT_GREEN } else if state.selected_id == Some(entry.bot_id) { TEXT_GOLD } else { TEXT_MAIN };
            txt.set_if_neq(BitmapText::label(format!("{} ({}) - {status}", entry.name, entry.level), UiFont::SM_F32, color));
        }
    }
    for (tb, mut bg, mut border) in &mut toggle_btn_q {
        let idx = state.comp_scroll + tb.0;
        if let Some(entry) = state.list.get(idx) {
            bg.0 = if entry.active { BG_BTN_PRIMARY } else { BG_OUTER };
            *border = BorderColor::all(if entry.active { TEXT_GREEN } else { BORDER_DIM });
        }
    }
    for (tt, mut txt) in &mut toggle_txt_q {
        let idx = state.comp_scroll + tt.0;
        if let Some(entry) = state.list.get(idx) {
            let (label, color) = if entry.active { ("ON", TEXT_GREEN) } else { ("OFF", TEXT_MUTED) };
            txt.set_if_neq(BitmapText::label(label.to_string(), UiFont::SM_F32, color));
        }
    }
    let viewing = state.viewing_id.is_some();
    for mut node in &mut root_q {
        node.height = Val::Px(if viewing { PANEL_H } else { PANEL_H_RECRUIT });
    }
    for mut node in &mut view_sec_q {
        node.display = if viewing { Display::Flex } else { Display::None };
    }
    for mut node in &mut recruit_sec_q {
        node.display = if viewing { Display::None } else { Display::Flex };
    }
    if viewing {
        for mut txt in &mut view_txt_q {
            txt.set_if_neq(BitmapText::label(
                format!("Đang xem: {}", state.viewing_name),
                UiFont::SM_F32,
                TEXT_GREEN,
            ));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_companion_wire_protocol_and_view_snapshot() {
        let mut s = CompanionState::default();
        s.set_level(200);
        assert_eq!(s.pick_level, 200);
        s.set_level(250);
        assert_eq!(s.pick_level, 200);
        s.set_level(-5);
        assert_eq!(s.pick_level, 1);

        assert!(s.handle_line("companion_list_begin"));
        assert!(s.handle_line("companion_entry 1 wudang 60 295 59 1 Tiêu Phong"));
        assert!(s.handle_line("companion_list_end"));
        assert_eq!(s.list.len(), 1);
        assert!(s.list[0].active);
        assert_eq!(s.active_count(), 1);
        assert_eq!(s.list[0].name, "Tiêu Phong");

        assert!(s.handle_line("companion_view_begin 1 Tiêu Phong"));
        assert!(s.handle_line("companion_view stat series=4 level=60 attr=295 spoint=59 str=25 dex=25 vit=25 eng=25"));
        assert!(s.handle_line("companion_view skill 151 0 20 10"));
        assert!(s.handle_line("companion_view_end 1"));
        let snap = s.pending_view.take().unwrap();
        assert_eq!(snap.bot_id, 1);
        assert_eq!(snap.skills.len(), 1);
        assert!(snap.stat_line.is_some());

        s.level_editing = true;
        s.level_buf = "85".into();
        s.commit_level_buf();
        assert_eq!(s.pick_level, 85);
        assert!(!s.level_editing);
    }

    #[test]
    fn leadership_line_status_labels_and_two_step_delete_work() {
        assert_eq!(
            lead_cap_line(12),
            "Lãnh đạo cấp 12: tối đa 5 bot. Cấp 19: 6 bot."
        );
        assert_eq!(lead_cap_line(27), "Lãnh đạo cấp 27: tối đa 7 bot.");
        assert_eq!(companion_status_label(false, true, true), "Đang nghỉ");
        assert_eq!(companion_status_label(true, false, true), "Đứng yên");
        assert_eq!(companion_status_label(true, true, true), "Đang đánh");
        assert_eq!(companion_status_label(true, true, false), "Đang theo");

        let mut s = CompanionState::default();
        assert!(!s.request_delete(3));
        assert_eq!(s.confirm_delete_id, Some(3));
        assert!(!s.request_delete(4));
        assert_eq!(s.confirm_delete_id, Some(4));
        assert!(s.request_delete(4));
        assert_eq!(s.confirm_delete_id, None);
    }
}
