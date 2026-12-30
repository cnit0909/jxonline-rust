//! Overhead player menu-state icons (`data/client/spr/npcres/style/menustate01.spr..04.spr`)
//! and trade-open banner text (`#620`, `#621`).
//!
//! Server wire protocol:
//! - `menu_state <player_id> <state> [banner]` (`0` = normal, `1` = team open, `2` = trade open, `3` = trading)
//! - `team_open_state <0|1>` (leader's own recruitment flag)

use std::collections::HashMap;

use bevy::input::keyboard::{Key, KeyboardInput};
use bevy::input::ButtonState;
use bevy::prelude::*;

use crate::bitmap_font::BitmapText;
use crate::chat_ui::ChatState;
use crate::files::Files;
use crate::hud_ui::PlayerStats;
use crate::ui::load_spr_frames;
use crate::ui_manager::{UiLayer, UiPointerState, UiSurface, UiSurfaceKind};
use crate::{fnv1a_acct, Form, Net, Player, RemotePlayerMark};

pub const MENU_STATE_NORMAL: u8 = 0;
pub const MENU_STATE_TEAM_OPEN: u8 = 1;
pub const MENU_STATE_TRADE_OPEN: u8 = 2;
pub const MENU_STATE_TRADING: u8 = 3;

/// Original SHXT 2006 sprite paths relative to `data/client`.
pub const MENUSTATE_SPR_PATHS: [&str; 4] = [
    r"\spr\npcres\style\menustate01.spr",
    r"\spr\npcres\style\menustate02.spr",
    r"\spr\npcres\style\menustate03.spr",
    r"\spr\npcres\style\menustate04.spr",
];

/// Vertical offset above the player's anchor (above name/HP bars at y=82 on foot, +22 mounted).
pub const ICON_OFFSET_Y: f32 = 106.0;
pub const HORSE_LIFT_Y: f32 = 22.0;
pub const BANNER_OFFSET_Y: f32 = 124.0;
/// Z offset matching overhead nameplate layer (`150.0` local).
const OVERHEAD_Z: f32 = 151.0;

/// Loaded handles for `menustate01.spr..04.spr`.
#[derive(Resource, Default)]
pub struct MenuStateIcons {
    pub handles: [Option<Handle<Image>>; 4],
}

impl MenuStateIcons {
    pub fn load(files: &Files, images: &mut Assets<Image>) -> Self {
        let handles = std::array::from_fn(|i| load_spr_frames(files, images, MENUSTATE_SPR_PATHS[i]).into_iter().next());
        Self { handles }
    }

    pub fn for_state(&self, state: u8) -> Option<Handle<Image>> {
        match state {
            MENU_STATE_TEAM_OPEN => self.handles[0].clone(),
            MENU_STATE_TRADE_OPEN => self.handles[1].clone(),
            MENU_STATE_TRADING => self.handles[2].clone(),
            4 => self.handles[3].clone(),
            _ => None,
        }
    }
}

/// Runtime menu-state tracking for self and nearby players.
#[derive(Resource, Default, Debug)]
pub struct MenuStates {
    pub self_state: u8,
    pub self_banner: String,
    pub others: HashMap<u32, (u8, String)>,
    /// Open trade-banner input prompt (`#621`).
    pub banner_prompt_open: bool,
    pub banner_draft: String,
}

/// Truncate a trade banner cleanly on a UTF-8 character boundary to at most `255` bytes.
pub fn truncate_banner(input: &str) -> String {
    let cleaned = input.replace(['\r', '\n'], " ");
    let trimmed = cleaned.trim();
    if trimmed.len() <= 255 {
        return trimmed.to_string();
    }
    let mut end = 255;
    while end > 0 && !trimmed.is_char_boundary(end) {
        end -= 1;
    }
    trimmed[..end].to_string()
}

impl MenuStates {
    pub fn clear(&mut self) {
        self.self_state = MENU_STATE_NORMAL;
        self.self_banner.clear();
        self.others.clear();
        self.banner_prompt_open = false;
        self.banner_draft.clear();
    }

    /// Consume `menu_state <player_id> <state> [banner]` lines.
    pub fn handle_line(&mut self, line: &str, my_id: u32) -> bool {
        let mut parts = line.split_whitespace();
        let Some("menu_state") = parts.next() else {
            return false;
        };
        let (Some(pid), Some(state)) = (
            parts.next().and_then(|s| s.parse::<u32>().ok()),
            parts.next().and_then(|s| s.parse::<u8>().ok()),
        ) else {
            return true;
        };
        let banner = if state == MENU_STATE_TRADE_OPEN {
            parts.collect::<Vec<_>>().join(" ")
        } else {
            String::new()
        };
        if pid == my_id {
            self.self_state = state;
            self.self_banner = banner;
        } else if state == MENU_STATE_NORMAL {
            self.others.remove(&pid);
        } else {
            self.others.insert(pid, (state, banner));
        }
        true
    }

    /// True when remote player `player_id` currently advertises open party recruitment (`MENU_STATE_TEAM_OPEN`).
    pub fn is_team_open(&self, player_id: u32) -> bool {
        self.others
            .get(&player_id)
            .is_some_and(|(st, _)| *st == MENU_STATE_TEAM_OPEN)
    }

    /// Mirror local leader's `team_open_state` into `self_state` without overriding trade states.
    pub fn sync_team_open(&mut self, is_open: bool) {
        if is_open && matches!(self.self_state, MENU_STATE_NORMAL | MENU_STATE_TEAM_OPEN) {
            self.self_state = MENU_STATE_TEAM_OPEN;
        } else if !is_open && self.self_state == MENU_STATE_TEAM_OPEN {
            self.self_state = MENU_STATE_NORMAL;
        }
    }

    /// Open or toggle the trade-open banner prompt (`#621`).
    /// Returns `Some("trade_close_flag")` when turning off an active trade-open flag.
    pub fn toggle_trade_open_prompt(&mut self) -> Option<String> {
        if self.self_state == MENU_STATE_TRADE_OPEN {
            self.banner_prompt_open = false;
            self.banner_draft.clear();
            return Some("trade_close_flag".to_string());
        }
        self.banner_prompt_open = true;
        self.banner_draft = self.self_banner.clone();
        None
    }

    /// Submit the banner draft (UTF-8 truncated to `<= 255` bytes) and produce `trade_open [banner]`.
    pub fn submit_trade_banner(&mut self) -> String {
        let banner = truncate_banner(&self.banner_draft);
        self.banner_prompt_open = false;
        self.banner_draft.clear();
        if banner.is_empty() {
            "trade_open".to_string()
        } else {
            format!("trade_open {banner}")
        }
    }

    /// Cancel the open trade-banner prompt without changing server state.
    pub fn cancel_trade_banner(&mut self) {
        self.banner_prompt_open = false;
        self.banner_draft.clear();
    }

    pub fn blocks_keyboard(&self) -> bool {
        self.banner_prompt_open
    }

    /// Apply one keyboard event while the trade-banner prompt is open.
    /// Returns `Some(cmd)` when `Enter` submits the banner.
    pub fn edit_banner_key(&mut self, ev: &KeyboardInput) -> Option<String> {
        if !self.banner_prompt_open || ev.state != ButtonState::Pressed {
            return None;
        }
        match &ev.logical_key {
            Key::Enter => Some(self.submit_trade_banner()),
            Key::Backspace => {
                self.banner_draft.pop();
                None
            }
            Key::Space => {
                if self.banner_draft.len() < 255 {
                    self.banner_draft.push(' ');
                }
                None
            }
            Key::Character(s) => {
                for ch in s.chars() {
                    if !ch.is_control() && self.banner_draft.len() + ch.len_utf8() <= 255 {
                        self.banner_draft.push(ch);
                    }
                }
                None
            }
            _ => None,
        }
    }
}

#[derive(Component)]
pub struct TradeBannerPromptRoot;

#[derive(Component)]
pub struct TradeBannerDraftText;

#[derive(Component, Clone, Copy, PartialEq, Eq)]
pub enum TradeBannerBtn {
    Confirm,
    Cancel,
}

const PROMPT_BG: Color = Color::srgba(0.08, 0.07, 0.05, 0.96);
const PROMPT_BORDER: Color = Color::srgb_u8(168, 138, 82);
const INPUT_BG: Color = Color::srgba(0.03, 0.03, 0.03, 0.92);
const BTN_BG: Color = Color::srgb_u8(54, 44, 30);
const BTN_HOVER: Color = Color::srgb_u8(84, 68, 44);

/// Spawn the trade-open banner input modal (`#621`).
pub fn spawn_trade_banner_prompt(commands: &mut Commands) {
    commands
        .spawn((
            Node {
                display: Display::None,
                position_type: PositionType::Absolute,
                left: Val::Percent(35.0),
                top: Val::Percent(34.0),
                width: Val::Px(320.0),
                padding: UiRect::all(Val::Px(12.0)),
                flex_direction: FlexDirection::Column,
                row_gap: Val::Px(8.0),
                border: UiRect::all(Val::Px(1.0)),
                ..default()
            },
            GlobalZIndex(UiLayer::POPUP + 2),
            UiSurface::new(UiSurfaceKind::TradeBannerPrompt, UiLayer::POPUP + 2),
            BackgroundColor(PROMPT_BG),
            BorderColor::all(PROMPT_BORDER),
            TradeBannerPromptRoot,
        ))
        .with_children(|root| {
            root.spawn(BitmapText::label(
                "Mở giao dịch - Nhập lời rao (tối đa 255 byte):",
                12.0,
                Color::srgb_u8(255, 232, 128),
            ));
            root.spawn((
                Node {
                    width: Val::Percent(100.0),
                    min_height: Val::Px(26.0),
                    padding: UiRect::axes(Val::Px(6.0), Val::Px(4.0)),
                    border: UiRect::all(Val::Px(1.0)),
                    ..default()
                },
                BackgroundColor(INPUT_BG),
                BorderColor::all(PROMPT_BORDER),
            ))
            .with_children(|box_node| {
                box_node.spawn((
                    BitmapText::label("", 12.0, Color::WHITE),
                    TradeBannerDraftText,
                ));
            });
            root.spawn(Node {
                width: Val::Percent(100.0),
                justify_content: JustifyContent::FlexEnd,
                column_gap: Val::Px(8.0),
                ..default()
            })
            .with_children(|row| {
                for (btn, title) in [
                    (TradeBannerBtn::Confirm, "Mở giao dịch"),
                    (TradeBannerBtn::Cancel, "Hủy"),
                ] {
                    row.spawn((
                        Node {
                            padding: UiRect::axes(Val::Px(10.0), Val::Px(4.0)),
                            border: UiRect::all(Val::Px(1.0)),
                            ..default()
                        },
                        BackgroundColor(BTN_BG),
                        BorderColor::all(PROMPT_BORDER),
                        btn,
                    ))
                    .with_children(|b| {
                        b.spawn(BitmapText::label(title, 12.0, Color::srgb_u8(255, 250, 196)));
                    });
                }
            });
        });
}

/// Handle `/giaodich` toggle, keyboard input, and Confirm/Cancel clicks for the trade-banner prompt.
pub fn update_trade_banner_prompt(
    form: Res<Form>,
    net: Res<Net>,
    pointer: Res<UiPointerState>,
    mouse: Res<ButtonInput<MouseButton>>,
    mut chat: ResMut<ChatState>,
    mut states: ResMut<MenuStates>,
    mut keyboard: MessageReader<KeyboardInput>,
    mut btn_q: Query<(&TradeBannerBtn, &ComputedNode, &UiGlobalTransform, &mut BackgroundColor)>,
) {
    if !form.in_game {
        states.banner_prompt_open = false;
        keyboard.clear();
        return;
    }
    if std::mem::take(&mut chat.trade_open_toggle) {
        if let Some(cmd) = states.toggle_trade_open_prompt() {
            let _ = net.tx.send(cmd);
        }
    }
    if !states.banner_prompt_open {
        keyboard.clear();
        return;
    }
    for ev in keyboard.read() {
        if let Some(cmd) = states.edit_banner_key(ev) {
            let _ = net.tx.send(cmd);
            return;
        }
    }
    if !pointer.allows(UiSurfaceKind::TradeBannerPrompt) {
        for (_, _, _, mut bg) in &mut btn_q {
            bg.0 = BTN_BG;
        }
        return;
    }
    let cursor = pointer.cursor_phys;
    let released = mouse.just_released(MouseButton::Left);
    for (btn, node, tf, mut bg) in &mut btn_q {
        let hot = cursor.is_some_and(|pt| node.size.x > 0.0 && node.contains_point(*tf, pt));
        bg.0 = if hot { BTN_HOVER } else { BTN_BG };
        if hot && released {
            match btn {
                TradeBannerBtn::Confirm => {
                    let cmd = states.submit_trade_banner();
                    let _ = net.tx.send(cmd);
                }
                TradeBannerBtn::Cancel => states.cancel_trade_banner(),
            }
            return;
        }
    }
}

/// Synchronize trade-banner prompt visibility and draft text with `MenuStates`.
pub fn sync_trade_banner_prompt(
    states: Res<MenuStates>,
    mut root_q: Query<&mut Node, With<TradeBannerPromptRoot>>,
    mut text_q: Query<&mut BitmapText, With<TradeBannerDraftText>>,
) {
    let display = if states.banner_prompt_open {
        Display::Flex
    } else {
        Display::None
    };
    for mut node in &mut root_q {
        if node.display != display {
            node.display = display;
        }
    }
    if states.banner_prompt_open {
        let shown = format!("{}_", states.banner_draft);
        for mut txt in &mut text_q {
            if txt.text != shown {
                txt.text = shown.clone();
            }
        }
    }
}

#[derive(Component)]
pub struct MenuStateIconMarker {
    pub owner_id: u32,
}

#[derive(Component)]
pub struct MenuStateBannerMarker {
    pub owner_id: u32,
}

/// Spawns/updates overhead `menustate01..04.spr` icons and trade-open banners for self & remotes.
pub fn sync_menu_state_overhead(
    mut commands: Commands,
    icons: Option<Res<MenuStateIcons>>,
    states: Res<MenuStates>,
    stats: Res<PlayerStats>,
    form: Res<Form>,
    local_q: Query<&Transform, With<Player>>,
    remote_q: Query<(&RemotePlayerMark, &Transform)>,
    mut icon_q: Query<
        (Entity, &MenuStateIconMarker, &mut Sprite, &mut Transform, &mut Visibility),
        (Without<Player>, Without<RemotePlayerMark>, Without<MenuStateBannerMarker>),
    >,
    mut banner_q: Query<
        (Entity, &MenuStateBannerMarker, &mut Text2d, &mut Transform, &mut Visibility),
        (Without<Player>, Without<RemotePlayerMark>, Without<MenuStateIconMarker>),
    >,
) {
    if !form.in_game {
        for (ent, ..) in &icon_q {
            commands.entity(ent).despawn();
        }
        for (ent, ..) in &banner_q {
            commands.entity(ent).despawn();
        }
        return;
    }
    let Some(icons) = icons else {
        return;
    };
    let my_id = fnv1a_acct(&form.account);
    let mut active: HashMap<u32, (Vec3, bool, u8, &str)> = HashMap::new();
    if states.self_state != MENU_STATE_NORMAL {
        if let Ok(tf) = local_q.single() {
            active.insert(my_id, (tf.translation, stats.horse, states.self_state, states.self_banner.as_str()));
        }
    }
    for (mark, tf) in &remote_q {
        if let Some((st, banner)) = states.others.get(&mark.id) {
            if *st != MENU_STATE_NORMAL {
                active.insert(mark.id, (tf.translation, mark.horse, *st, banner.as_str()));
            }
        }
    }

    let mut seen_icons = std::collections::HashSet::new();
    for (ent, marker, mut sprite, mut tf, mut vis) in &mut icon_q {
        if let Some(&(pos, horse, st, _)) = active.get(&marker.owner_id) {
            if let Some(handle) = icons.for_state(st) {
                let y_off = ICON_OFFSET_Y + if horse { HORSE_LIFT_Y } else { 0.0 };
                if sprite.image != handle {
                    sprite.image = handle;
                }
                tf.translation = Vec3::new(pos.x.round(), (pos.y + y_off).round(), pos.z + OVERHEAD_Z);
                *vis = Visibility::Visible;
                seen_icons.insert(marker.owner_id);
                continue;
            }
        }
        commands.entity(ent).despawn();
    }

    let mut seen_banners = std::collections::HashSet::new();
    for (ent, marker, mut text, mut tf, mut vis) in &mut banner_q {
        if let Some(&(pos, horse, st, banner)) = active.get(&marker.owner_id) {
            if st == MENU_STATE_TRADE_OPEN && !banner.is_empty() {
                let y_off = BANNER_OFFSET_Y + if horse { HORSE_LIFT_Y } else { 0.0 };
                if text.0 != banner {
                    text.0 = banner.to_string();
                }
                tf.translation = Vec3::new(pos.x.round(), (pos.y + y_off).round(), pos.z + OVERHEAD_Z + 1.0);
                *vis = Visibility::Visible;
                seen_banners.insert(marker.owner_id);
                continue;
            }
        }
        commands.entity(ent).despawn();
    }

    for (owner_id, (pos, horse, st, banner)) in active {
        if !seen_icons.contains(&owner_id) {
            if let Some(handle) = icons.for_state(st) {
                let y_off = ICON_OFFSET_Y + if horse { HORSE_LIFT_Y } else { 0.0 };
                commands.spawn((
                    Sprite::from_image(handle),
                    Transform::from_xyz(pos.x.round(), (pos.y + y_off).round(), pos.z + OVERHEAD_Z),
                    Visibility::Visible,
                    MenuStateIconMarker { owner_id },
                ));
            }
        }
        if !seen_banners.contains(&owner_id) && st == MENU_STATE_TRADE_OPEN && !banner.is_empty() {
            let y_off = BANNER_OFFSET_Y + if horse { HORSE_LIFT_Y } else { 0.0 };
            commands.spawn((
                Text2d::new(banner.to_string()),
                TextFont::from_font_size(12.0),
                TextColor(Color::srgb_u8(255, 232, 128)),
                Transform::from_xyz(pos.x.round(), (pos.y + y_off).round(), pos.z + OVERHEAD_Z + 1.0),
                Visibility::Visible,
                MenuStateBannerMarker { owner_id },
            ));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_menu_state_self_and_remote_lines() {
        let mut st = MenuStates::default();
        assert!(st.handle_line("menu_state 10 1", 10));
        assert_eq!(st.self_state, MENU_STATE_TEAM_OPEN);
        assert!(st.self_banner.is_empty());

        assert!(st.handle_line("menu_state 10 2 Ban do hoang kim", 10));
        assert_eq!(st.self_state, MENU_STATE_TRADE_OPEN);
        assert_eq!(st.self_banner, "Ban do hoang kim");

        assert!(st.handle_line("menu_state 20 2 Mua thuoc", 10));
        assert_eq!(st.others.get(&20).unwrap(), &(2, "Mua thuoc".to_string()));

        assert!(st.handle_line("menu_state 20 0", 10));
        assert!(!st.others.contains_key(&20));

        assert!(st.handle_line("menu_state 10 0", 10));
        assert_eq!(st.self_state, MENU_STATE_NORMAL);
        assert!(st.self_banner.is_empty());
    }

    #[test]
    fn sync_team_open_never_overrides_trade_state() {
        let mut st = MenuStates::default();
        st.sync_team_open(true);
        assert_eq!(st.self_state, MENU_STATE_TEAM_OPEN);

        st.self_state = MENU_STATE_TRADE_OPEN;
        st.sync_team_open(false);
        assert_eq!(st.self_state, MENU_STATE_TRADE_OPEN);
    }

    #[test]
    fn trade_banner_prompt_toggle_submit_and_truncate_621() {
        let mut st = MenuStates::default();
        assert_eq!(st.toggle_trade_open_prompt(), None);
        assert!(st.banner_prompt_open);

        st.banner_draft = "đ".repeat(200);
        let cmd = st.submit_trade_banner();
        assert!(cmd.starts_with("trade_open "));
        assert!(cmd.len() - "trade_open ".len() <= 255);
        assert!(!st.banner_prompt_open);

        st.self_state = MENU_STATE_TRADE_OPEN;
        assert_eq!(st.toggle_trade_open_prompt().as_deref(), Some("trade_close_flag"));
    }

    #[cfg_attr(no_client_data, ignore = "cần data/client")]
    #[test]
    fn decodes_all_four_menustate_spr_files() {
        let client_dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../data/client");
        for name in ["menustate01.spr", "menustate02.spr", "menustate03.spr", "menustate04.spr"] {
            let path = client_dir.join("spr/npcres/style").join(name);
            let bytes = std::fs::read(&path).unwrap_or_else(|e| panic!("read {path:?}: {e}"));
            let spr = jx_spr::decode(&bytes).unwrap_or_else(|e| panic!("decode {name}: {e:?}"));
            assert!(spr.width > 0 && spr.height > 0, "{name} has empty dimensions");
            assert!(spr.frame(0).is_some(), "{name} missing frame 0");
        }
    }
}
