//! Party ("Tổ đội") on the client: the `team_*` / `lead` server lines, the
//! Ctrl+right-click player menu (original `PopUpContextPeopleMenu`) and the invite prompt.
//!
//! Protocol: `docs/spec/to-doi-party-spec.md` and `bins/gameserver/src/team.rs`.
//! Names on the wire have spaces replaced by `_`.
//!
//! `panel`: the party panel on `P`. `hp`: member HP rows at the left.

use std::collections::HashMap;

use bevy::prelude::*;

use crate::module::ModulesOn;
use crate::audio::{Audio, UiSound};
use crate::bitmap_font::{Align, BitmapText, UiFont};
use crate::chat_ui::ChatState;
use crate::files::Files;
use crate::friend_ui::{blacklist_add_command, friend_invite_command, FriendState};
use crate::ui::load_spr_frame;
use crate::ui_manager::{UiLayer, UiLayoutMetrics, UiPointerState, UiSurface, UiSurfaceKind};
use crate::{Form, Net, RemotePlayers};

const TEXT_MAIN: Color = Color::srgb_u8(244, 235, 218);
const BORDER_GOLD: Color = Color::srgba(0.86, 0.70, 0.36, 0.85);
const PANEL_BG: Color = Color::srgba(0.08, 0.07, 0.05, 0.96);
const HOVER_BG: Color = Color::srgba(0.70, 0.56, 0.28, 0.35);
const INVITE_W: f32 = 300.0;

// Exact SHXT 2006 `dan_xuat_thuyet_minh_van_tu.ini` `[Menu]` palette & ornamental top/bottom border (`12×9`).
const MENU_BORDER_SPR: &str = r"\Spr\Ui\vat_pham_trang_bi_thuyet_minh_thai_don\vat_pham_trang_bi_thuyet_minh_thai_don_bien_dieu_3.spr";
const MENU_BG: Color = Color::srgba(0.0, 30.0 / 255.0, 19.0 / 255.0, 0.86);
const MENU_SEL_BG: Color = Color::srgba(0.0, 50.0 / 255.0, 0.0, 0.96);
const MENU_TEXT: Color = Color::srgb_u8(125, 255, 216);
const MENU_SEL_TEXT: Color = Color::srgb_u8(0, 255, 0);

/// Writes a component field only when the value differs. Writing through Bevy's `Mut` marks the
/// component changed (and the UI layout dirty) even when the value is the same.
macro_rules! set_if_neq {
    ($place:expr, $value:expr) => {{
        let value = $value;
        if $place != value {
            $place = value;
        }
    }};
}

mod hp;
pub(crate) mod panel;

pub use hp::{spawn_team_hp, sync_team_hp};
pub use panel::{spawn_team_panel, sync_team_panel, update_team_panel};
use panel::PanelBtn;

/// One person of the party snapshot (`team_member`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TeamMember {
    pub id: u32,
    pub level: i32,
    pub leader: bool,
    pub world: i32,
    /// Wire name (`_` for spaces); see [`TeamMember::display_name`].
    pub name: String,
}

impl TeamMember {
    pub fn display_name(&self) -> String {
        self.name.replace('_', " ")
    }

    /// `MemberList` line: "name (level)".
    pub fn row_label(&self) -> String {
        format!("{} ({})", self.display_name(), self.level)
    }
}

/// Ctrl+right-click menu on another player, at a logical UI position.
#[derive(Clone, Debug, PartialEq)]
pub struct PeopleMenu {
    pub target: u32,
    pub target_name: String,
    pub pos: Vec2,
    /// Show "Mời vào nhóm" ([`TeamState::can_invite`]).
    pub invite: bool,
    /// Show "Xin vào nhóm" when local player has no party and target is recruiting (`#620`).
    pub can_apply: bool,
}

/// Result of clicking one entry in [`PeopleMenu`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PeopleAction {
    /// Send a wire command to the gameserver.
    SendCommand(String),
    /// Focus the chat bar on the whisper channel for this player (`InputNameMsg` `0x417960`).
    Whisper(String),
    Follow(u32),
}

/// Items of the player menu (`PopUpContextPeopleMenu` in `re/dump/game_y_unpacked.exe`,
/// `0x43f940..0x43fc00`, `RE.md` Phần 29): ordered identically to SHXT 2006.
#[derive(Component, Clone, Copy, Debug, PartialEq, Eq)]
pub enum PeopleItem {
    /// SHXT slot 0 (`tán gẫu`): always shown when target name is known.
    Chat,
    /// SHXT slot 1 (`hảo hữu`): shown when target is not yet a friend (`IsFriend == 0`).
    AddFriend,
    /// SHXT slot 2 (`giao dịch`).
    Trade,
    /// Browse a nearby simbot stall.
    Stall,
    /// SHXT slot 4 (`tổ đội`): shown when player can invite into party.
    Invite,
    /// Apply to join an open party (`team_apply <leader_id>`).
    ApplyTeam,
    /// View another player's equipped items (`c2sViewEquip`).
    ViewEquip,
    Follow,
    /// SHXT slot 8 (`sổ bìa đen`): shown when not a friend and not already blacklisted.
    Blacklist,
    /// SHXT slot 9 (`giết thù`).
    Revenge,
}

impl PeopleItem {
    pub const ALL: [Self; 10] = [
        Self::Chat,
        Self::AddFriend,
        Self::Trade,
        Self::Stall,
        Self::Invite,
        Self::ApplyTeam,
        Self::ViewEquip,
        Self::Follow,
        Self::Blacklist,
        Self::Revenge,
    ];

    pub fn label(self) -> &'static str {
        match self {
            PeopleItem::Chat => "Mật ngữ",
            PeopleItem::AddFriend => "Kết bạn",
            PeopleItem::Trade => "Giao dịch",
            PeopleItem::Stall => "Xem sạp bot",
            PeopleItem::Invite => "Mời vào nhóm",
            PeopleItem::ApplyTeam => "Xin vào nhóm",
            PeopleItem::ViewEquip => "Xem trang bị",
            PeopleItem::Follow => "Đi theo",
            PeopleItem::Blacklist => "Danh sách đen",
            PeopleItem::Revenge => "Cừu sát",
        }
    }

    /// Visibility rules matching SHXT 2006 `PopUpContextPeopleMenu` (`0x43f940..0x43fc00`).
    pub fn is_visible(self, menu: &PeopleMenu, friend: &FriendState) -> bool {
        let has_name = !menu.target_name.trim().is_empty();
        match self {
            PeopleItem::Chat => has_name,
            PeopleItem::AddFriend => has_name && !friend.is_friend(&menu.target_name),
            PeopleItem::Trade | PeopleItem::Revenge | PeopleItem::Stall | PeopleItem::ViewEquip | PeopleItem::Follow => true,
            PeopleItem::Invite => menu.invite,
            PeopleItem::ApplyTeam => menu.can_apply,
            PeopleItem::Blacklist => {
                has_name && !friend.is_friend(&menu.target_name) && !friend.is_blacklisted(&menu.target_name)
            }
        }
    }

    /// Resolves the action for clicking this item, delegating social commands to `friend_ui`.
    pub fn action(self, target: u32, target_name: &str) -> Option<PeopleAction> {
        let name = target_name.trim();
        match self {
            PeopleItem::Chat => (!name.is_empty()).then(|| PeopleAction::Whisper(name.to_string())),
            PeopleItem::AddFriend => friend_invite_command(name).map(PeopleAction::SendCommand),
            PeopleItem::Trade => Some(PeopleAction::SendCommand(format!("trade {target}"))),
            PeopleItem::Stall => Some(PeopleAction::SendCommand(format!("simbot_stall {target}"))),
            PeopleItem::Invite => Some(PeopleAction::SendCommand(format!("team_invite {target}"))),
            PeopleItem::ApplyTeam => Some(PeopleAction::SendCommand(format!("team_apply {target}"))),
            PeopleItem::ViewEquip => Some(PeopleAction::SendCommand(format!("viewequip {target}"))),
            PeopleItem::Follow => Some(PeopleAction::Follow(target)),
            PeopleItem::Blacklist => blacklist_add_command(name).map(PeopleAction::SendCommand),
            PeopleItem::Revenge => Some(PeopleAction::SendCommand(format!("pk_revenge {target}"))),
        }
    }
}

#[derive(Resource, Default)]
pub struct TeamState {
    pub follow_request: Option<u32>,
    /// Party id, 0 = no party.
    pub id: u32,
    /// Member cap of the leader (leader not counted).
    pub cap: i32,
    /// Whether the leader opened recruitment (`KTeam::m_nState`).
    pub open: bool,
    /// Pending join applications shown to the leader: `(player_id, display_name)`.
    pub applications: Vec<(u32, String)>,
    /// Leader first.
    pub members: Vec<TeamMember>,
    building: Option<(u32, i32, Vec<TeamMember>)>,
    /// `team_hp`: id -> (hp, hp_max, world).
    pub hp: HashMap<u32, (i32, i32, i32)>,
    pub lead_level: i32,
    pub lead_exp: i64,
    pub lead_next: i64,
    /// Open invite prompt: (leader id, display name).
    pub invite: Option<(u32, String)>,
    /// Open trade invite: the display name. The same prompt shows it after a party invite.
    pub trade_invite: Option<String>,
    pub menu: Option<PeopleMenu>,
    menu_hovered: Option<PeopleItem>,
    /// Hovered invite button: `true` = "Đồng ý".
    invite_hovered: Option<bool>,
    /// Party panel (`P`).
    pub panel_open: bool,
    pub nearby_open: bool,
    pub nearby_scroll: usize,
    /// Selected `MemberList` line (player id).
    pub selected: Option<u32>,
    panel_hovered: Option<PanelBtn>,
    row_hovered: Option<usize>,
    /// `NearbyList` ("Người chơi"): the last `team_nearby` reply, nearest first.
    pub nearby: Vec<TeamMember>,
    near_building: Option<Vec<TeamMember>>,
    /// Selected `NearbyList` line (player id).
    pub near_selected: Option<u32>,
    near_hovered: Option<usize>,
}

fn wire_name(s: &str) -> String {
    s.replace(' ', "_")
}

impl TeamState {
    /// Applies one server line. Returns `true` when the line belongs to the party feature.
    pub fn handle_line(&mut self, line: &str) -> bool {
        let parts: Vec<&str> = line.split_whitespace().collect();
        let num = |i: usize| parts.get(i).and_then(|v| v.parse::<i64>().ok()).unwrap_or(0);
        match parts.first().copied() {
            Some("team_invited") => {
                let name = parts.get(2..).map(|p| p.join(" ")).unwrap_or_default();
                self.invite = Some((num(1) as u32, name.replace('_', " ")));
            }
            Some("team_apply_req") => {
                let id = num(1) as u32;
                let name = parts.get(2..).map(|p| p.join(" ")).unwrap_or_default().replace('_', " ");
                if !self.applications.iter().any(|(pid, _)| *pid == id) {
                    self.applications.push((id, name));
                }
            }
            Some("team_open_state") => {
                self.open = num(1) == 1;
            }
            Some("team_begin") => self.building = Some((num(1) as u32, num(2) as i32, Vec::new())),
            Some("team_member") => {
                if let Some((_, _, list)) = self.building.as_mut() {
                    list.push(TeamMember {
                        id: num(1) as u32,
                        level: num(2) as i32,
                        leader: num(3) == 1,
                        world: num(4) as i32,
                        name: parts.get(5..).map(|p| p.join("_")).unwrap_or_default(),
                    });
                }
            }
            Some("team_end") => {
                if let Some((id, cap, list)) = self.building.take() {
                    self.hp.retain(|k, _| list.iter().any(|m| m.id == *k));
                    self.id = id;
                    self.cap = cap;
                    self.members = list;
                    if self.selected.is_some_and(|id| !self.members.iter().any(|m| m.id == id)) {
                        self.selected = None;
                    }
                }
            }
            Some("team_none") => {
                self.id = 0;
                self.cap = 0;
                self.open = false;
                self.applications.clear();
                self.members.clear();
                self.hp.clear();
                self.building = None;
                self.selected = None;
            }
            Some("team_near_begin") => self.near_building = Some(Vec::new()),
            Some("team_near") => {
                if let Some(list) = self.near_building.as_mut() {
                    list.push(TeamMember {
                        id: num(1) as u32,
                        level: num(2) as i32,
                        leader: false,
                        world: 0,
                        name: parts.get(3..).map(|p| p.join("_")).unwrap_or_default(),
                    });
                }
            }
            Some("team_near_end") => {
                if let Some(list) = self.near_building.take() {
                    if self.near_selected.is_some_and(|id| !list.iter().any(|m| m.id == id)) {
                        self.near_selected = None;
                    }
                    self.nearby = list;
                    self.nearby_scroll = crate::nearby_ui::scroll_offset(self.nearby_scroll, self.nearby.len(), 0.0);
                }
            }
            Some("team_hp") => {
                self.hp.insert(num(1) as u32, (num(2) as i32, num(3) as i32, num(4) as i32));
            }
            Some("lead") => {
                self.lead_level = num(1) as i32;
                self.lead_exp = num(2);
                self.lead_next = num(3);
            }
            // Feedback comes in the `msg` line after it.
            Some("ok" | "fail") if parts.get(1).is_some_and(|v| v.starts_with("team_")) => {}
            _ => return false,
        }
        true
    }

    pub fn is_leader(&self, my_name: &str) -> bool {
        self.id != 0 && self.members.first().is_some_and(|m| m.leader && m.name == wire_name(my_name))
    }

    /// `id` is in my party.
    pub fn has_member(&self, id: u32) -> bool {
        self.id != 0 && self.members.iter().any(|m| m.id == id)
    }

    /// The line of the invite prompt (party invite, trade invite, or pending join application).
    fn invite_text(&self) -> Option<String> {
        if let Some((_, name)) = self.invite.as_ref() {
            return Some(format!("[{name}] mời bạn gia nhập đội ngũ."));
        }
        if let Some(name) = self.trade_invite.as_ref() {
            return Some(format!("{name} mời được giao dịch với bạn."));
        }
        self.applications
            .first()
            .map(|(_, name)| format!("[{name}] xin gia nhập đội ngũ."))
    }

    /// Answers the shown invite or pending join application. Returns the command.
    fn answer_invite(&mut self, accept: bool) -> Option<String> {
        if let Some((leader, _)) = self.invite.take() {
            return Some(format!("team_reply {leader} {}", u8::from(accept)));
        }
        if self.trade_invite.take().is_some() {
            return Some(if accept { "trade_accept" } else { "trade_decline" }.into());
        }
        if !self.applications.is_empty() {
            let (applicant, _) = self.applications.remove(0);
            return Some(format!("team_reply_apply {applicant} {}", u8::from(accept)));
        }
        None
    }

    /// The "Mời vào nhóm" item shows with no party, or for the leader of a party that is not full.
    pub fn can_invite(&self, my_name: &str) -> bool {
        self.id == 0 || (self.is_leader(my_name) && (self.members.len() as i32 - 1) < self.cap)
    }
}

#[derive(Component)]
pub struct TeamMenuRoot;

#[derive(Component)]
pub struct TeamInviteRoot;

#[derive(Component)]
pub struct TeamInviteText;

/// `true` = "Đồng ý", `false` = "Từ chối".
#[derive(Component, Clone, Copy)]
pub struct TeamInviteBtn(bool);

/// The actions that the modules allow.
fn people_items(modules: &ModulesOn) -> impl Iterator<Item = PeopleItem> {
    let trade = modules.has(crate::trade_ui::ID);
    PeopleItem::ALL.into_iter().filter(move |item| trade || *item != PeopleItem::Trade)
}

pub fn spawn_team_ui(commands: &mut Commands, files: &Files, images: &mut Assets<Image>, modules: &ModulesOn) {
    let border_tile = load_spr_frame(files, images, MENU_BORDER_SPR, 0);

    // Authentic SHXT 2006 `KPopupMenu` (`dan_xuat_thuyet_minh_van_tu.ini` `[Menu]`):
    // emerald-green `rgb(0,30,19)`, mint-cyan text `rgb(125,255,216)`, Font=12,
    // top/bottom tiled `vat_pham_trang_bi_thuyet_minh_thai_don_bien_dieu_3.spr` (12x9).
    commands
        .spawn((
            Node {
                position_type: PositionType::Absolute,
                min_width: Val::Px(96.0),
                border: UiRect::horizontal(Val::Px(1.0)),
                flex_direction: FlexDirection::Column,
                display: Display::None,
                ..default()
            },
            BackgroundColor(MENU_BG),
            BorderColor::all(Color::BLACK),
            GlobalZIndex(UiLayer::POPUP),
            UiSurface::new(UiSurfaceKind::TeamMenu, UiLayer::POPUP),
            TeamMenuRoot,
        ))
        .with_children(|menu| {
            if let Some(tile) = border_tile.clone() {
                menu.spawn((
                    Node {
                        width: Val::Percent(100.0),
                        height: Val::Px(9.0),
                        ..default()
                    },
                    ImageNode {
                        image: tile,
                        image_mode: NodeImageMode::Tiled {
                            tile_x: true,
                            tile_y: false,
                            stretch_value: 1.0,
                        },
                        ..default()
                    },
                ));
            }
            for item in people_items(modules) {
                menu.spawn((
                    Node {
                        width: Val::Percent(100.0),
                        padding: UiRect::axes(Val::Px(10.0), Val::Px(2.0)),
                        justify_content: JustifyContent::Center,
                        align_items: AlignItems::Center,
                        ..default()
                    },
                    BackgroundColor(Color::NONE),
                    BitmapText {
                        text: item.label().into(),
                        size: UiFont::SM,
                        color: MENU_TEXT,
                        align: Align::Center,
                        ..default()
                    },
                    item,
                ));
            }
            if let Some(tile) = border_tile {
                menu.spawn((
                    Node {
                        width: Val::Percent(100.0),
                        height: Val::Px(9.0),
                        ..default()
                    },
                    ImageNode {
                        image: tile,
                        image_mode: NodeImageMode::Tiled {
                            tile_x: true,
                            tile_y: false,
                            stretch_value: 1.0,
                        },
                        ..default()
                    },
                ));
            }
        });

    commands
        .spawn((
            Node {
                position_type: PositionType::Absolute,
                left: Val::Percent(50.0),
                top: Val::Percent(20.0),
                margin: UiRect::left(Val::Px(-INVITE_W / 2.0)),
                width: Val::Px(INVITE_W),
                flex_direction: FlexDirection::Column,
                align_items: AlignItems::Center,
                row_gap: Val::Px(10.0),
                padding: UiRect::all(Val::Px(12.0)),
                border: UiRect::all(Val::Px(1.5)),
                border_radius: BorderRadius::all(Val::Px(6.0)),
                display: Display::None,
                ..default()
            },
            BackgroundColor(PANEL_BG),
            BorderColor::all(BORDER_GOLD),
            GlobalZIndex(UiLayer::POPUP),
            UiSurface::new(UiSurfaceKind::TeamInvite, UiLayer::POPUP),
            TeamInviteRoot,
        ))
        .with_children(|root| {
            root.spawn((BitmapText::label("", UiFont::MD_F32, TEXT_MAIN), TeamInviteText));
            root.spawn(Node { column_gap: Val::Px(16.0), ..default() }).with_children(|row| {
                for (accept, label) in [(true, "Đồng ý"), (false, "Từ chối")] {
                    row.spawn((
                        Node {
                            width: Val::Px(96.0),
                            height: Val::Px(28.0),
                            justify_content: JustifyContent::Center,
                            align_items: AlignItems::Center,
                            border: UiRect::all(Val::Px(1.0)),
                            border_radius: BorderRadius::all(Val::Px(4.0)),
                            ..default()
                        },
                        BackgroundColor(Color::NONE),
                        BorderColor::all(BORDER_GOLD),
                        TeamInviteBtn(accept),
                    ))
                    .with_children(|b| {
                        b.spawn(BitmapText::label(label, UiFont::SM_F32, TEXT_MAIN));
                    });
                }
            });
        });
}

fn under_cursor(pointer: &UiPointerState, cn: &ComputedNode, tf: &UiGlobalTransform) -> bool {
    pointer.cursor_phys.is_some_and(|pt| cn.size.x > 0.0 && cn.contains_point(*tf, pt))
}

/// Clicks on the player menu and the invite prompt. Runs before `walk`, which opens the menu.
#[allow(clippy::too_many_arguments)]
pub fn update_team_ui(
    f: Res<Form>,
    mouse: Res<ButtonInput<MouseButton>>,
    net: Res<Net>,
    audio: Res<Audio>,
    remote: Res<RemotePlayers>,
    friend: Res<FriendState>,
    mut chat: ResMut<ChatState>,
    mut team: ResMut<TeamState>,
    mut pointer: ResMut<UiPointerState>,
    item_q: Query<(&PeopleItem, &ComputedNode, &UiGlobalTransform)>,
    btn_q: Query<(&TeamInviteBtn, &ComputedNode, &UiGlobalTransform)>,
) {
    if !f.in_game {
        team.menu = None;
        return;
    }

    if let Some(menu) = team.menu.clone() {
        let over_menu = pointer.allows(UiSurfaceKind::TeamMenu);
        team.menu_hovered = item_q
            .iter()
            .find(|(item, cn, tf)| over_menu && item.is_visible(&menu, &friend) && under_cursor(&pointer, cn, tf))
            .map(|(item, ..)| *item);
        if !remote.positions.contains_key(&menu.target) {
            team.menu = None;
        } else if mouse.just_released(MouseButton::Left) {
            if let Some(item) = team.menu_hovered.filter(|_| pointer.allows_left(UiSurfaceKind::TeamMenu)) {
                pointer.consume_left();
                match item.action(menu.target, &menu.target_name) {
                    Some(PeopleAction::SendCommand(cmd)) => {
                        let _ = net.tx.send(cmd);
                    }
                    Some(PeopleAction::Follow(id)) => {
                        team.follow_request = Some(id);
                    }
                    Some(PeopleAction::Whisper(name)) => {
                        chat.prefill_whisper(&name);
                    }
                    None => {}
                }
                audio.play_ui(UiSound::WndOpenClose);
            }
            team.menu = None;
        } else if mouse.just_pressed(MouseButton::Right) && !over_menu {
            // A new Ctrl+right-click in `walk` opens it again at the new place.
            team.menu = None;
        }
    }
    if team.menu.is_none() {
        team.menu_hovered = None;
    }

    if team.invite_text().is_none() {
        team.invite_hovered = None;
        return;
    }
    let hovered = if pointer.allows(UiSurfaceKind::TeamInvite) {
        btn_q.iter().find_map(|(b, cn, tf)| under_cursor(&pointer, cn, tf).then_some(b.0))
    } else {
        None
    };
    if hovered.is_some() && hovered != team.invite_hovered {
        audio.play_ui(UiSound::OverOutgameBtn);
    }
    team.invite_hovered = hovered;
    if let Some(accept) = hovered {
        if mouse.just_released(MouseButton::Left) && pointer.allows_left(UiSurfaceKind::TeamInvite) {
            pointer.consume_left();
            if let Some(cmd) = team.answer_invite(accept) {
                let _ = net.tx.send(cmd);
            }
            audio.play_ui(UiSound::WndOpenClose);
            team.invite_hovered = None;
        }
    }
}

#[allow(clippy::too_many_arguments, clippy::type_complexity)]
pub fn sync_team_ui(
    team: Res<TeamState>,
    friend: Res<FriendState>,
    layout: Res<UiLayoutMetrics>,
    mut menu_q: Query<&mut Node, (With<TeamMenuRoot>, Without<TeamInviteRoot>, Without<PeopleItem>)>,
    mut item_q: Query<(&PeopleItem, &mut Node, &mut BackgroundColor, &mut BitmapText), (Without<TeamInviteBtn>, Without<TeamInviteText>)>,
    mut invite_q: Query<&mut Node, (With<TeamInviteRoot>, Without<TeamMenuRoot>, Without<PeopleItem>)>,
    mut text_q: Query<&mut BitmapText, (With<TeamInviteText>, Without<PeopleItem>)>,
    mut btn_q: Query<(&TeamInviteBtn, &mut BackgroundColor), Without<PeopleItem>>,
) {
    for mut n in &mut menu_q {
        match &team.menu {
            Some(m) => {
                set_if_neq!(n.display, Display::Flex);
                let x = (m.pos.x + 2.0).clamp(4.0, (layout.win_w - 120.0).max(4.0)).floor();
                let y = (m.pos.y + 2.0).clamp(4.0, (layout.win_h - 150.0).max(4.0)).floor();
                set_if_neq!(n.left, Val::Px(x));
                set_if_neq!(n.top, Val::Px(y));
            }
            None => set_if_neq!(n.display, Display::None),
        }
    }
    for (item, mut n, mut bg, mut txt) in &mut item_q {
        let shown = team.menu.as_ref().is_some_and(|m| item.is_visible(m, &friend));
        set_if_neq!(n.display, if shown { Display::Flex } else { Display::None });
        let hot = team.menu_hovered == Some(*item);
        set_if_neq!(bg.0, if hot { MENU_SEL_BG } else { Color::NONE });
        set_if_neq!(txt.color, if hot { MENU_SEL_TEXT } else { MENU_TEXT });
    }
    for mut n in &mut invite_q {
        set_if_neq!(n.display, if team.invite_text().is_some() { Display::Flex } else { Display::None });
    }
    if let Some(want) = team.invite_text() {
        for mut t in &mut text_q {
            if t.text != want {
                t.text = want.clone();
            }
        }
    }
    for (b, mut bg) in &mut btn_q {
        set_if_neq!(bg.0, if team.invite_hovered == Some(b.0) { HOVER_BG } else { Color::NONE });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    pub(super) fn feed(t: &mut TeamState, lines: &[&str]) {
        for l in lines {
            assert!(t.handle_line(l), "not a party line: {l}");
        }
    }

    #[test]
    fn the_menu_offers_a_trade_only_when_that_module_is_on() {
        let items = |ids: &[&str]| people_items(&ModulesOn::of(ids)).collect::<Vec<_>>();
        assert_eq!(items(&["trade"]), PeopleItem::ALL);
        assert!(!items(&[]).contains(&PeopleItem::Trade));
        assert_eq!(items(&[]).len(), PeopleItem::ALL.len() - 1);
    }

    #[test]
    fn snapshot_builds_the_party_leader_first() {
        let mut t = TeamState::default();
        feed(
            &mut t,
            &["team_begin 7 3", "team_member 11 20 1 53 Tieu_Phong", "team_member 22 18 0 11 Nhac", "team_end"],
        );
        assert_eq!((t.id, t.cap, t.members.len()), (7, 3, 2));
        assert_eq!(
            t.members[0],
            TeamMember { id: 11, level: 20, leader: true, world: 53, name: "Tieu_Phong".into() }
        );
        assert_eq!(t.members[0].display_name(), "Tieu Phong");
        assert!(t.is_leader("Tieu Phong"));
        assert!(!t.is_leader("Nhac"));
    }

    #[test]
    fn people_menu_items_send_their_command_and_social_actions_622() {
        assert_eq!(
            PeopleItem::ALL,
            [
                PeopleItem::Chat,
                PeopleItem::AddFriend,
                PeopleItem::Trade,
                PeopleItem::Stall,
                PeopleItem::Invite,
                PeopleItem::ApplyTeam,
                PeopleItem::ViewEquip,
                PeopleItem::Follow,
                PeopleItem::Blacklist,
                PeopleItem::Revenge,
            ]
        );
        assert_eq!(PeopleItem::Chat.label(), "Mật ngữ");
        assert_eq!(PeopleItem::AddFriend.label(), "Kết bạn");
        assert_eq!(PeopleItem::Blacklist.label(), "Danh sách đen");

        assert_eq!(
            PeopleItem::Chat.action(7, "Tieu Phong"),
            Some(PeopleAction::Whisper("Tieu Phong".into()))
        );
        assert_eq!(
            PeopleItem::AddFriend.action(7, "Tieu Phong"),
            Some(PeopleAction::SendCommand("friend_invite Tieu_Phong".into()))
        );
        assert_eq!(
            PeopleItem::Trade.action(7, "Tieu Phong"),
            Some(PeopleAction::SendCommand("trade 7".into()))
        );
        assert_eq!(
            PeopleItem::Stall.action(7, "Tieu Phong"),
            Some(PeopleAction::SendCommand("simbot_stall 7".into()))
        );
        assert_eq!(PeopleItem::Stall.label(), "Xem sạp bot");
        assert_eq!(PeopleItem::Follow.action(7, "Tieu Phong"), Some(PeopleAction::Follow(7)));
        assert_eq!(PeopleItem::Follow.label(), "Đi theo");
        assert_eq!(
            PeopleItem::Invite.action(7, "Tieu Phong"),
            Some(PeopleAction::SendCommand("team_invite 7".into()))
        );
        assert_eq!(
            PeopleItem::ApplyTeam.action(7, "Tieu Phong"),
            Some(PeopleAction::SendCommand("team_apply 7".into()))
        );
        assert_eq!(
            PeopleItem::ViewEquip.action(7, "Tieu Phong"),
            Some(PeopleAction::SendCommand("viewequip 7".into()))
        );
        assert_eq!(
            PeopleItem::Blacklist.action(7, "Tieu Phong"),
            Some(PeopleAction::SendCommand("blacklist_add Tieu_Phong".into()))
        );
        assert_eq!(
            PeopleItem::Revenge.action(7, "Tieu Phong"),
            Some(PeopleAction::SendCommand("pk_revenge 7".into()))
        );

        // SHXT visibility rules (`PopUpContextPeopleMenu` 0x43f940..0x43fc00):
        // - Stranger: Chat, AddFriend, Blacklist all visible.
        // - Already friend: Chat visible, AddFriend & Blacklist hidden.
        // - Already blacklisted (not friend): Chat & AddFriend visible, Blacklist hidden.
        let menu = PeopleMenu {
            target: 7,
            target_name: "Tieu Phong".into(),
            pos: Vec2::ZERO,
            invite: true,
            can_apply: false,
        };
        let mut fr = FriendState::default();
        assert!(PeopleItem::Chat.is_visible(&menu, &fr));
        assert!(PeopleItem::AddFriend.is_visible(&menu, &fr));
        assert!(PeopleItem::Blacklist.is_visible(&menu, &fr));
        assert!(!PeopleItem::ApplyTeam.is_visible(&menu, &fr), "ApplyTeam hidden unless target is recruiting and self has no party");
        let open_menu = PeopleMenu { can_apply: true, ..menu.clone() };
        assert!(PeopleItem::ApplyTeam.is_visible(&open_menu, &fr));

        fr.handle_line("friend_added Tieu_Phong Hảo_hữu 1");
        assert!(PeopleItem::Chat.is_visible(&menu, &fr));
        assert!(!PeopleItem::AddFriend.is_visible(&menu, &fr));
        assert!(!PeopleItem::Blacklist.is_visible(&menu, &fr));

        let mut fr_bl = FriendState::default();
        fr_bl.handle_line("blacklist_added Tieu_Phong");
        assert!(PeopleItem::Chat.is_visible(&menu, &fr_bl));
        assert!(PeopleItem::AddFriend.is_visible(&menu, &fr_bl));
        assert!(!PeopleItem::Blacklist.is_visible(&menu, &fr_bl));
    }

    #[test]
    fn the_prompt_asks_for_the_party_first_and_then_for_the_trade() {
        let mut t = TeamState { trade_invite: Some("Nhac".into()), ..Default::default() };
        feed(&mut t, &["team_invited 11 Tieu_Phong"]);
        assert_eq!(t.answer_invite(false).as_deref(), Some("team_reply 11 0"));
        assert_eq!(t.invite_text().as_deref(), Some("Nhac mời được giao dịch với bạn."));
        assert_eq!(t.answer_invite(true).as_deref(), Some("trade_accept"));
        assert_eq!((t.invite_text(), t.answer_invite(true)), (None, None));
    }

    #[test]
    fn party_is_unchanged_until_team_end() {
        let mut t = TeamState::default();
        feed(&mut t, &["team_begin 7 3", "team_member 11 20 1 53 A", "team_end"]);
        feed(&mut t, &["team_begin 7 3", "team_member 11 20 1 53 A"]);
        assert_eq!(t.members.len(), 1);
        feed(&mut t, &["team_member 22 9 0 53 B", "team_end"]);
        assert_eq!(t.members.len(), 2);
    }

    #[test]
    fn team_none_clears_party_and_hp() {
        let mut t = TeamState::default();
        feed(&mut t, &["team_begin 7 3", "team_member 11 20 1 53 A", "team_member 22 9 0 53 B", "team_end"]);
        feed(&mut t, &["team_hp 22 50 100 53"]);
        assert_eq!(t.hp.get(&22), Some(&(50, 100, 53)));
        feed(&mut t, &["team_none"]);
        assert_eq!((t.id, t.cap), (0, 0));
        assert!(t.members.is_empty() && t.hp.is_empty());
    }

    #[test]
    fn new_snapshot_drops_hp_of_people_who_left() {
        let mut t = TeamState::default();
        feed(&mut t, &["team_begin 7 3", "team_member 11 20 1 53 A", "team_member 22 9 0 53 B", "team_end"]);
        feed(&mut t, &["team_hp 22 50 100 53"]);
        feed(&mut t, &["team_begin 7 3", "team_member 11 20 1 53 A", "team_end"]);
        assert!(t.hp.is_empty());
    }

    #[test]
    fn invite_lead_and_replies() {
        let mut t = TeamState::default();
        feed(&mut t, &["team_invited 11 Tieu_Phong", "lead 6 1200 3400", "ok team_invite", "fail team_full"]);
        assert_eq!(t.invite, Some((11, "Tieu Phong".to_string())));
        assert_eq!((t.lead_level, t.lead_exp, t.lead_next), (6, 1200, 3400));
        assert!(!t.handle_line("stat 1 2 3"));
        assert!(!t.handle_line("fail blocked 1 2"));
        assert!(!t.handle_line("msg team_x"));
    }

    #[test]
    fn member_row_label() {
        let mut t = TeamState::default();
        feed(&mut t, &["team_begin 7 3", "team_member 11 20 1 53 Tieu_Phong", "team_end"]);
        assert_eq!(t.members[0].row_label(), "Tieu Phong (20)");
    }

    #[test]
    fn can_invite_with_no_party_or_as_leader_below_cap() {
        let mut t = TeamState::default();
        assert!(t.can_invite("A"));
        feed(&mut t, &["team_begin 7 1", "team_member 11 20 1 53 A", "team_end"]);
        assert!(t.can_invite("A"));
        feed(&mut t, &["team_begin 7 1", "team_member 11 20 1 53 A", "team_member 22 9 0 53 B", "team_end"]);
        assert!(!t.can_invite("A"), "full: 1 member for cap 1");
        assert!(!t.can_invite("B"), "a member cannot invite");
    }
}
