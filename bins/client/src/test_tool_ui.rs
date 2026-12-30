//! Compact `Công cụ thử` (Test Tool) panel replacing paginated `Lệnh bài Admin` dialogs.
//!
//! Styled with the same compact dark-green translucent flat palette as `auto_ui.rs`.
//! Toggle with `F9` in-game. Every action sends `test_tool <action> [args]` to the
//! server, which enforces `JX_ADMIN_CARD_ACCOUNTS` (`is_admin`).
//!
//! SHXT scope: strictly capped at skill 90 (no 120/150+).

use bevy::prelude::*;

use crate::auto_ui::{
    FLAT_BORDER, FLAT_BTN_ACTIVE, FLAT_BTN_ACTIVE_BORDER, FLAT_BTN_BG, FLAT_BTN_BORDER,
    FLAT_BTN_DANGER, FLAT_BTN_GOLD, FLAT_DIVIDER, FLAT_HEADER_BG, FLAT_PANEL_BG, FLAT_TEXT_GOLD,
    FLAT_TEXT_LABEL, FLAT_TEXT_MAIN, FLAT_TEXT_MUTED,
};
use crate::bitmap_font::{Align, BitmapText};
use crate::hud_ui::PlayerStats;
use crate::module::ClientSet;
use crate::ui_kit::{hit_test_opt, TabBarState, UiKeyboardFocus, UiWindow, UiWindowClosed};
use crate::ui_manager::{UiLayer, UiPointerState, UiSurface, UiSurfaceKind};
use crate::{Form, Net};

pub const TEST_TOOL_WINDOW_ID: &str = "test_tool";
pub const TEST_TOOL_SIZE: Vec2 = Vec2::new(368.0, 320.0);

const FACTIONS: [&str; 10] = [
    "Thiếu Lâm",
    "Thiên Vương",
    "Đường Môn",
    "Ngũ Độc",
    "Nga Mi",
    "Thúy Yên",
    "Cái Bang",
    "Thiên Nhẫn",
    "Võ Đang",
    "Côn Lôn",
];

const GOLD_SETS: [&str; 4] = ["Định Quốc", "Kim Phong", "Nhu Tình", "An Bang"];

/// Quick warp targets for the `Bản đồ` tab (existing server world IDs).
const WARP_TARGETS: [(&str, u32); 6] = [
    ("Ba Lăng Huyện", 53),
    ("Tương Dương", 78),
    ("Biện Kinh", 37),
    ("Dương Châu", 80),
    ("Thành Đô", 11),
    ("Phượng Tường", 1),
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

const MAP_BOT_PRESETS: [usize; 5] = [0, 4, 6, 8, 10];
const MAX_MAP_BOTS_Y: usize = 30;

#[derive(Resource, Clone, Debug)]
pub struct TestToolState {
    pub open: bool,
    pub is_admin: bool,
    pub tab: TestToolTab,
    pub faction_idx: usize,
    pub map_bots_y: usize,
    pub map_bots_active: usize,
    pub map_bots_queried: bool,
    pub dirty: bool,
    pub status: String,
}

impl Default for TestToolState {
    fn default() -> Self {
        Self {
            open: false,
            is_admin: false,
            tab: TestToolTab::Character,
            faction_idx: 0,
            map_bots_y: 0,
            map_bots_active: 0,
            map_bots_queried: false,
            dirty: true,
            status: String::new(),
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
        self.open = !self.open;
        if self.open {
            self.map_bots_queried = false;
        }
        self.dirty = true;
    }

    pub fn close(&mut self) {
        if self.open {
            self.open = false;
            self.dirty = true;
        }
    }

    pub fn reset_session(&mut self) {
        if self.open || self.is_admin || !self.status.is_empty() {
            self.open = false;
            self.is_admin = false;
            self.map_bots_queried = false;
            self.status.clear();
            self.dirty = true;
        }
    }

    /// Consume server lines owned by the admin tool (`admin_flag 0|1`, `ok test_tool map_bots <Y> active=<N>`).
    pub fn handle_line(&mut self, line: &str) -> bool {
        if let Some(rest) = line.strip_prefix("admin_flag ") {
            let next = rest.trim() == "1";
            self.is_admin = next;
            if !next && self.open {
                self.open = false;
                self.dirty = true;
            }
            return true;
        }
        if let Some(rest) = line.strip_prefix("ok test_tool map_bots ") {
            let mut parts = rest.split_whitespace();
            if let Some(y) = parts.next().and_then(|v| v.parse::<usize>().ok()) {
                self.map_bots_y = y.min(MAX_MAP_BOTS_Y);
                if let Some(active) = parts
                    .next()
                    .and_then(|tok| tok.strip_prefix("active="))
                    .and_then(|v| v.parse::<usize>().ok())
                {
                    self.map_bots_active = active;
                }
                self.map_bots_queried = true;
                self.dirty = true;
                return true;
            }
        }
        false
    }
}

#[derive(Component)]
pub struct TestToolRoot;

#[derive(Component, Clone, Copy, Debug, PartialEq, Eq)]
pub enum TestToolBtn {
    Close,
    Tab(TestToolTab),
    LevelDelta(i32),
    LevelSet(i32),
    AddExp(i32),
    AddSilverVan(i32),
    Heal,
    CycleFaction,
    SwitchFaction,
    SkillsMax,
    SkillsReset,
    Skills90,
    GoldSet(u8),
    ThanHanhPhu,
    Warp(u32),
    MapBotsDelta(i32),
    MapBotsSet(usize),
    SpawnBoss,
}

pub fn plugin(app: &mut App) {
    app.init_resource::<TestToolState>().add_systems(
        Update,
        (
            handle_test_tool_input
                .in_set(ClientSet::Input)
                .before(crate::ui_manager::handle_escape_key),
            rebuild_test_tool_ui
                .in_set(ClientSet::Draw)
                .before(crate::ui_kit::sync_ui_windows),
        ),
    );
}

fn format_btn_cmd(btn: TestToolBtn, state: &TestToolState, current_level: i32) -> Option<String> {
    match btn {
        TestToolBtn::LevelDelta(d) => Some(format!("test_tool level {}", (current_level + d).clamp(1, 200))),
        TestToolBtn::LevelSet(lv) => Some(format!("test_tool level {}", lv.clamp(1, 200))),
        TestToolBtn::AddExp(n) => Some(format!("test_tool exp {n}")),
        TestToolBtn::AddSilverVan(van) => Some(format!("test_tool silver {van}")),
        TestToolBtn::Heal => Some("test_tool heal".to_string()),
        TestToolBtn::SwitchFaction => Some(format!("test_tool faction {}", state.faction_idx % FACTIONS.len())),
        TestToolBtn::SkillsMax => Some("test_tool skills_max".to_string()),
        TestToolBtn::SkillsReset => Some("test_tool skills_reset".to_string()),
        TestToolBtn::Skills90 => Some("test_tool skills_90".to_string()),
        TestToolBtn::GoldSet(idx) => Some(format!("test_tool gold_set {idx}")),
        TestToolBtn::ThanHanhPhu => Some("test_tool than_hanh_phu".to_string()),
        TestToolBtn::Warp(world_id) => Some(format!("map {world_id}")),
        TestToolBtn::MapBotsDelta(d) => {
            let next = (state.map_bots_y as i32 + d).clamp(0, MAX_MAP_BOTS_Y as i32) as usize;
            Some(format!("test_tool map_bots {next}"))
        }
        TestToolBtn::MapBotsSet(y) => Some(format!("test_tool map_bots {}", y.min(MAX_MAP_BOTS_Y))),
        TestToolBtn::SpawnBoss => Some("test_tool boss".to_string()),
        TestToolBtn::Close | TestToolBtn::Tab(_) | TestToolBtn::CycleFaction => None,
    }
}

#[allow(clippy::too_many_arguments)]
fn handle_test_tool_input(
    form: Res<Form>,
    keys: Res<ButtonInput<KeyCode>>,
    mouse: Res<ButtonInput<MouseButton>>,
    mut pointer: ResMut<UiPointerState>,
    focus: Option<Res<UiKeyboardFocus>>,
    stats: Res<PlayerStats>,
    net: Option<Res<Net>>,
    mut state: ResMut<TestToolState>,
    mut win_closed: MessageReader<UiWindowClosed>,
    btn_q: Query<(&TestToolBtn, &ComputedNode, &UiGlobalTransform)>,
) {
    for ev in win_closed.read() {
        if ev.id == TEST_TOOL_WINDOW_ID {
            state.close();
        }
    }
    if !form.in_game {
        state.reset_session();
        return;
    }

    let kb_busy = focus.is_some_and(|f| f.is_blocked());
    if !kb_busy && keys.just_pressed(KeyCode::F9) {
        state.toggle();
    }
    if state.open && state.tab == TestToolTab::Map && !state.map_bots_queried {
        state.map_bots_queried = true;
        if let Some(net) = net.as_deref() {
            let _ = net.tx.send("test_tool map_bots_status".to_string());
        }
    }
    if !state.open
        || !mouse.just_released(MouseButton::Left)
        || !pointer.allows_left(UiSurfaceKind::KitWindow)
    {
        return;
    }

    for (btn, cn, tf) in &btn_q {
        if !hit_test_opt(pointer.cursor_phys, cn, tf) {
            continue;
        }
        pointer.consume_left();
        match *btn {
            TestToolBtn::Close => state.close(),
            TestToolBtn::Tab(t) => {
                if state.tab != t {
                    state.tab = t;
                    if t == TestToolTab::Map {
                        state.map_bots_queried = false;
                    }
                    state.dirty = true;
                }
            }
            TestToolBtn::CycleFaction => {
                state.faction_idx = (state.faction_idx + 1) % FACTIONS.len();
                state.dirty = true;
            }
            other => {
                if let Some(cmd) = format_btn_cmd(other, &state, stats.level) {
                    if let Some(net) = net.as_deref() {
                        let _ = net.tx.send(cmd.clone());
                    }
                    state.status = format!("Đã gửi: {cmd}");
                    state.dirty = true;
                }
            }
        }
        break;
    }
}

fn spawn_tool_btn(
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
                padding: UiRect::axes(Val::Px(7.0), Val::Px(3.0)),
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
            b.spawn(BitmapText::label(label, 10.0, FLAT_TEXT_MAIN));
        });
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
                width: Val::Px(76.0),
                ..default()
            })
            .with_children(|l| {
                l.spawn(BitmapText::label(label, 10.5, FLAT_TEXT_LABEL));
            });
            r.spawn(Node {
                flex_grow: 1.0,
                flex_wrap: FlexWrap::Wrap,
                align_items: AlignItems::Center,
                column_gap: Val::Px(4.0),
                row_gap: Val::Px(3.0),
                ..default()
            })
            .with_children(build);
        });
}

fn rebuild_test_tool_ui(
    mut commands: Commands,
    form: Res<Form>,
    stats: Res<PlayerStats>,
    mut state: ResMut<TestToolState>,
    existing: Query<Entity, With<TestToolRoot>>,
) {
    if !form.in_game {
        for e in &existing {
            commands.entity(e).despawn();
        }
        return;
    }
    if !state.dirty {
        return;
    }
    state.dirty = false;
    for e in &existing {
        commands.entity(e).despawn();
    }
    if !state.open {
        return;
    }

    let tab_bar = state.tab_bar();
    let cur_faction = FACTIONS[state.faction_idx % FACTIONS.len()];

    commands
        .spawn((
            TestToolRoot,
            UiWindow::new(TEST_TOOL_WINDOW_ID, UiSurfaceKind::KitWindow, UiLayer::POPUP)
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
            UiSurface::new(UiSurfaceKind::KitWindow, UiLayer::POPUP),
        ))
        .with_children(|col| {
            // Header bar with title, single-row tabs, and [X] close button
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
                hdr.spawn(BitmapText::label("Công cụ thử", 11.0, FLAT_TEXT_GOLD));
                hdr.spawn(Node {
                    column_gap: Val::Px(3.0),
                    align_items: AlignItems::Center,
                    ..default()
                })
                .with_children(|strip| {
                    for (idx, (tab, label)) in TestToolTab::ALL.into_iter().enumerate() {
                        let active = tab_bar.active == idx;
                        spawn_tool_btn(
                            strip,
                            label,
                            TestToolBtn::Tab(tab),
                            if active { FLAT_BTN_ACTIVE } else { FLAT_BTN_BG },
                            if active { FLAT_BTN_ACTIVE_BORDER } else { FLAT_BTN_BORDER },
                        );
                    }
                    spawn_tool_btn(strip, "X", TestToolBtn::Close, FLAT_BTN_DANGER, FLAT_BTN_BORDER);
                });
            });

            // Body
            col.spawn(Node {
                flex_grow: 1.0,
                min_height: Val::Px(0.0),
                width: Val::Percent(100.0),
                padding: UiRect::axes(Val::Px(10.0), Val::Px(8.0)),
                flex_direction: FlexDirection::Column,
                row_gap: Val::Px(6.0),
                overflow: Overflow::scroll_y(),
                ..default()
            })
            .with_children(|body| {
                match state.tab {
                    TestToolTab::Character => {
                        let summary = format!(
                            "{} - cấp {} - máu {}/{}",
                            form.role, stats.level, stats.hp, stats.hp_max
                        );
                        spawn_row(body, "Nhân vật", |r| {
                            r.spawn(BitmapText::label(summary, 10.5, FLAT_TEXT_MAIN));
                        });
                        spawn_row(body, "Kinh nghiệm", |r| {
                            r.spawn(BitmapText::label(
                                format!("{} / {}", stats.exp, stats.next_exp),
                                10.5,
                                FLAT_TEXT_MAIN,
                            ));
                        });
                        spawn_row(body, "Ngân lượng", |r| {
                            r.spawn(BitmapText::label(format!("{}", stats.cash), 10.5, FLAT_TEXT_GOLD));
                        });
                        spawn_row(body, "Cấp", |r| {
                            spawn_tool_btn(r, "-1", TestToolBtn::LevelDelta(-1), FLAT_BTN_BG, FLAT_BTN_BORDER);
                            spawn_tool_btn(r, "+1", TestToolBtn::LevelDelta(1), FLAT_BTN_BG, FLAT_BTN_BORDER);
                            spawn_tool_btn(r, "+10", TestToolBtn::LevelDelta(10), FLAT_BTN_BG, FLAT_BTN_BORDER);
                            spawn_tool_btn(r, "Lv60", TestToolBtn::LevelSet(60), FLAT_BTN_BG, FLAT_BTN_BORDER);
                            spawn_tool_btn(r, "Lv90", TestToolBtn::LevelSet(90), FLAT_BTN_BG, FLAT_BTN_BORDER);
                            spawn_tool_btn(r, "Lv150", TestToolBtn::LevelSet(150), FLAT_BTN_BG, FLAT_BTN_BORDER);
                        });
                        spawn_row(body, "Thêm exp", |r| {
                            spawn_tool_btn(r, "+10k", TestToolBtn::AddExp(10_000), FLAT_BTN_BG, FLAT_BTN_BORDER);
                            spawn_tool_btn(r, "+100k", TestToolBtn::AddExp(100_000), FLAT_BTN_BG, FLAT_BTN_BORDER);
                            spawn_tool_btn(r, "+1M", TestToolBtn::AddExp(1_000_000), FLAT_BTN_BG, FLAT_BTN_BORDER);
                        });
                        spawn_row(body, "Thêm lượng", |r| {
                            spawn_tool_btn(r, "10 vạn", TestToolBtn::AddSilverVan(10), FLAT_BTN_BG, FLAT_BTN_BORDER);
                            spawn_tool_btn(r, "1.000 vạn", TestToolBtn::AddSilverVan(1_000), FLAT_BTN_BG, FLAT_BTN_BORDER);
                        });
                        spawn_row(body, "Máu", |r| {
                            spawn_tool_btn(r, "Hồi đầy", TestToolBtn::Heal, FLAT_BTN_ACTIVE, FLAT_BTN_ACTIVE_BORDER);
                        });
                        spawn_row(body, "Môn phái", |r| {
                            spawn_tool_btn(r, cur_faction, TestToolBtn::CycleFaction, FLAT_BTN_BG, FLAT_BTN_BORDER);
                            spawn_tool_btn(r, "Đổi", TestToolBtn::SwitchFaction, FLAT_BTN_GOLD, FLAT_BTN_BORDER);
                        });
                        spawn_row(body, "Võ công", |r| {
                            spawn_tool_btn(r, "Tất cả tối đa", TestToolBtn::SkillsMax, FLAT_BTN_BG, FLAT_BTN_BORDER);
                            spawn_tool_btn(r, "Trả điểm", TestToolBtn::SkillsReset, FLAT_BTN_BG, FLAT_BTN_BORDER);
                        });
                        spawn_row(body, "Chiêu sách", |r| {
                            spawn_tool_btn(r, "Học chiêu 90", TestToolBtn::Skills90, FLAT_BTN_ACTIVE, FLAT_BTN_ACTIVE_BORDER);
                        });
                        body.spawn(
                            BitmapText::label(
                                "Chuẩn SHXT: giới hạn chiêu 90 (không có 120/150). Yêu cầu JX_ADMIN_CARD_ACCOUNTS.",
                                9.5,
                                FLAT_TEXT_MUTED,
                            )
                            .wrapped(TEST_TOOL_SIZE.x - 24.0),
                        );
                    }
                    TestToolTab::Item => {
                        spawn_row(body, "Hoàng Kim", |r| {
                            for (idx, name) in GOLD_SETS.iter().enumerate() {
                                spawn_tool_btn(
                                    r,
                                    *name,
                                    TestToolBtn::GoldSet(idx as u8),
                                    FLAT_BTN_GOLD,
                                    FLAT_BTN_BORDER,
                                );
                            }
                        });
                        spawn_row(body, "Vật phẩm", |r| {
                            spawn_tool_btn(
                                r,
                                "Thần Hành Phù",
                                TestToolBtn::ThanHanhPhu,
                                FLAT_BTN_ACTIVE,
                                FLAT_BTN_ACTIVE_BORDER,
                            );
                        });
                        body.spawn(
                            BitmapText::label(
                                "Chọn bộ đồ Hoàng Kim hoặc Thần Hành Phù để nhận trực tiếp vào hành trang.",
                                10.0,
                                FLAT_TEXT_MUTED,
                            )
                            .wrapped(TEST_TOOL_SIZE.x - 24.0),
                        );
                    }
                    TestToolTab::Map => {
                        spawn_row(body, "Dịch chuyển", |r| {
                            for (name, wid) in WARP_TARGETS {
                                spawn_tool_btn(r, name, TestToolBtn::Warp(wid), FLAT_BTN_BG, FLAT_BTN_BORDER);
                            }
                        });
                        spawn_row(body, "Bot luyện (Y)", |r| {
                            r.spawn(BitmapText::label(
                                format!("Y={} (bật: {})", state.map_bots_y, state.map_bots_active),
                                10.0,
                                FLAT_TEXT_GOLD,
                            ));
                            spawn_tool_btn(r, "-1", TestToolBtn::MapBotsDelta(-1), FLAT_BTN_BG, FLAT_BTN_BORDER);
                            spawn_tool_btn(r, "+1", TestToolBtn::MapBotsDelta(1), FLAT_BTN_BG, FLAT_BTN_BORDER);
                            for preset in MAP_BOT_PRESETS {
                                let active = state.map_bots_y == preset;
                                spawn_tool_btn(
                                    r,
                                    preset.to_string(),
                                    TestToolBtn::MapBotsSet(preset),
                                    if active { FLAT_BTN_ACTIVE } else { FLAT_BTN_BG },
                                    if active { FLAT_BTN_ACTIVE_BORDER } else { FLAT_BTN_BORDER },
                                );
                            }
                        });
                    }
                    TestToolTab::Monster => {
                        spawn_row(body, "Boss HK", |r| {
                            spawn_tool_btn(
                                r,
                                "Gọi Tiểu Hoàng Kim",
                                TestToolBtn::SpawnBoss,
                                FLAT_BTN_GOLD,
                                FLAT_BTN_BORDER,
                            );
                        });
                        body.spawn(
                            BitmapText::label(
                                "Gọi 1 Boss Tiểu Hoàng Kim tại vị trí hiện tại để thử kỹ năng/rơi đồ.",
                                10.0,
                                FLAT_TEXT_MUTED,
                            )
                            .wrapped(TEST_TOOL_SIZE.x - 24.0),
                        );
                    }
                }

                if !state.status.is_empty() {
                    body.spawn(BitmapText {
                        align: Align::Left,
                        ..BitmapText::label(state.status.clone(), 9.5, FLAT_TEXT_GOLD)
                    });
                }
            });
        });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_tool_commands_stay_within_shxt_scope() {
        let mut s = TestToolState::default();
        assert_eq!(format_btn_cmd(TestToolBtn::LevelDelta(10), &s, 50), Some("test_tool level 60".into()));
        assert_eq!(format_btn_cmd(TestToolBtn::LevelSet(999), &s, 50), Some("test_tool level 200".into()));
        assert_eq!(format_btn_cmd(TestToolBtn::Skills90, &s, 90), Some("test_tool skills_90".into()));
        assert_eq!(format_btn_cmd(TestToolBtn::AddSilverVan(1000), &s, 1), Some("test_tool silver 1000".into()));
        assert_eq!(format_btn_cmd(TestToolBtn::Heal, &s, 1), Some("test_tool heal".into()));
        s.faction_idx = 2;
        assert_eq!(format_btn_cmd(TestToolBtn::SwitchFaction, &s, 1), Some("test_tool faction 2".into()));
        assert_eq!(format_btn_cmd(TestToolBtn::GoldSet(0), &s, 1), Some("test_tool gold_set 0".into()));
        assert_eq!(format_btn_cmd(TestToolBtn::ThanHanhPhu, &s, 1), Some("test_tool than_hanh_phu".into()));
        assert_eq!(format_btn_cmd(TestToolBtn::Warp(53), &s, 1), Some("map 53".into()));
        assert_eq!(format_btn_cmd(TestToolBtn::MapBotsSet(6), &s, 1), Some("test_tool map_bots 6".into()));
        assert_eq!(format_btn_cmd(TestToolBtn::MapBotsSet(99), &s, 1), Some("test_tool map_bots 30".into()));
        s.map_bots_y = 6;
        assert_eq!(format_btn_cmd(TestToolBtn::MapBotsDelta(-1), &s, 1), Some("test_tool map_bots 5".into()));
        assert_eq!(format_btn_cmd(TestToolBtn::MapBotsDelta(1), &s, 1), Some("test_tool map_bots 7".into()));
        assert!(s.handle_line("ok test_tool map_bots 8 active=7"));
        assert_eq!((s.map_bots_y, s.map_bots_active), (8, 7));
        assert_eq!(format_btn_cmd(TestToolBtn::SpawnBoss, &s, 1), Some("test_tool boss".into()));
    }

    #[test]
    fn test_tool_tab_bar_tracks_selected_tab() {
        let mut s = TestToolState::default();
        assert_eq!(s.tab_bar().active, 0);
        s.tab = TestToolTab::Monster;
        assert_eq!(s.tab_bar().active, 3);
    }

    #[test]
    fn admin_flag_updates_visibility_and_closes_when_revoked() {
        let mut s = TestToolState::default();
        assert!(!s.is_admin);
        assert!(s.handle_line("admin_flag 1"));
        assert!(s.is_admin);
        s.toggle();
        assert!(s.open);
        assert!(s.handle_line("admin_flag 0"));
        assert!(!s.is_admin);
        assert!(!s.open);
        assert!(!s.handle_line("other_line 1"));
    }
}
