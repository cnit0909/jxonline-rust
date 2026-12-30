//! Reusable right-click context menu (`ContextMenu`) with viewport clamping,
//! per-item visibility/enabled flags, SHXT hover highlight, outside-click dismissal,
//! and centralized `Esc` dismissal via `ui_manager::handle_escape_key`.

use bevy::prelude::*;

use crate::audio::{Audio, UiSound};
use crate::bitmap_font::BitmapText;
use crate::ui_kit::hit_test;
use crate::ui_manager::{UiLayer, UiPointerState, UiSurface, UiSurfaceKind};
use crate::Form;

/// Maximum fixed slots pre-spawned in the shared context menu container.
pub const MAX_CONTEXT_MENU_ITEMS: usize = 12;
const MENU_WIDTH: f32 = 136.0;
const ROW_HEIGHT: f32 = 22.0;
const MENU_PAD: f32 = 4.0;
const EDGE_MARGIN: f32 = 4.0;

const MENU_BG: Color = Color::srgba(0.08, 0.07, 0.05, 0.95);
const MENU_BORDER: Color = Color::srgb_u8(168, 138, 82);
const ROW_HOVER_BG: Color = Color::srgba(0.45, 0.36, 0.20, 0.85);
const TEXT_NORMAL: Color = Color::srgb_u8(255, 250, 210);
const TEXT_HOVER: Color = Color::srgb_u8(255, 255, 120);
const TEXT_DISABLED: Color = Color::srgb_u8(130, 124, 110);

/// One entry in a [`ContextMenuState`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ContextMenuItem {
    pub id: &'static str,
    pub label: String,
    pub visible: bool,
    pub enabled: bool,
}

impl ContextMenuItem {
    pub fn new(id: &'static str, label: impl Into<String>) -> Self {
        Self {
            id,
            label: label.into(),
            visible: true,
            enabled: true,
        }
    }

    pub fn visible(mut self, visible: bool) -> Self {
        self.visible = visible;
        self
    }

    pub fn enabled(mut self, enabled: bool) -> Self {
        self.enabled = enabled;
        self
    }
}

/// Active context menu payload.
#[derive(Clone, Debug, PartialEq)]
pub struct ActiveContextMenu {
    pub tag: &'static str,
    pub anchor: Vec2,
    pub items: Vec<ContextMenuItem>,
    pub hovered_visible_idx: Option<usize>,
}

/// Single shared context-menu resource.
#[derive(Resource, Default, Debug)]
pub struct ContextMenuState {
    pub active: Option<ActiveContextMenu>,
}

impl ContextMenuState {
    pub fn is_open(&self) -> bool {
        self.active.is_some()
    }

    pub fn open(&mut self, tag: &'static str, anchor: Vec2, items: Vec<ContextMenuItem>) {
        if items.iter().any(|it| it.visible) {
            self.active = Some(ActiveContextMenu {
                tag,
                anchor,
                items,
                hovered_visible_idx: None,
            });
        } else {
            self.active = None;
        }
    }

    pub fn close(&mut self) {
        self.active = None;
    }

    /// Returns visible items capped to [`MAX_CONTEXT_MENU_ITEMS`].
    pub fn visible_items(&self) -> Vec<&ContextMenuItem> {
        self.active
            .as_ref()
            .map(|m| {
                m.items
                    .iter()
                    .filter(|it| it.visible)
                    .take(MAX_CONTEXT_MENU_ITEMS)
                    .collect()
            })
            .unwrap_or_default()
    }
}

/// Emitted when an enabled entry in [`ContextMenuState`] is clicked.
#[derive(Message, Clone, Copy, Debug, PartialEq, Eq)]
pub struct ContextMenuSelected {
    pub tag: &'static str,
    pub item_id: &'static str,
}

/// Clamp a context menu rectangle cleanly inside `viewport` (flipping left/up near edges).
pub fn clamp_menu_position(anchor: Vec2, menu_size: Vec2, viewport: Vec2) -> Vec2 {
    let max_x = (viewport.x - menu_size.x - EDGE_MARGIN).max(EDGE_MARGIN);
    let max_y = (viewport.y - menu_size.y - EDGE_MARGIN).max(EDGE_MARGIN);
    let x = if anchor.x + menu_size.x + EDGE_MARGIN <= viewport.x {
        anchor.x
    } else {
        anchor.x - menu_size.x
    }
    .clamp(EDGE_MARGIN, max_x);
    let y = if anchor.y + menu_size.y + EDGE_MARGIN <= viewport.y {
        anchor.y
    } else {
        anchor.y - menu_size.y
    }
    .clamp(EDGE_MARGIN, max_y);
    Vec2::new(x.floor(), y.floor())
}

#[derive(Component)]
pub struct ContextMenuRoot;

#[derive(Component, Clone, Copy)]
pub struct ContextMenuRow(pub usize);

#[derive(Component, Clone, Copy)]
pub struct ContextMenuRowLabel(pub usize);

/// Spawn the single shared context menu popup at `UiLayer::POPUP + 3`.
pub fn spawn_context_menu(commands: &mut Commands) {
    commands
        .spawn((
            Node {
                display: Display::None,
                position_type: PositionType::Absolute,
                left: Val::Px(0.0),
                top: Val::Px(0.0),
                width: Val::Px(MENU_WIDTH),
                padding: UiRect::all(Val::Px(MENU_PAD)),
                flex_direction: FlexDirection::Column,
                border: UiRect::all(Val::Px(1.0)),
                ..default()
            },
            GlobalZIndex(UiLayer::POPUP + 3),
            UiSurface::new(UiSurfaceKind::ContextMenu, UiLayer::POPUP + 3),
            BackgroundColor(MENU_BG),
            BorderColor::all(MENU_BORDER),
            ContextMenuRoot,
        ))
        .with_children(|root| {
            for idx in 0..MAX_CONTEXT_MENU_ITEMS {
                root.spawn((
                    Node {
                        display: Display::None,
                        width: Val::Percent(100.0),
                        height: Val::Px(ROW_HEIGHT),
                        padding: UiRect::axes(Val::Px(6.0), Val::Px(2.0)),
                        align_items: AlignItems::Center,
                        ..default()
                    },
                    BackgroundColor(Color::NONE),
                    ContextMenuRow(idx),
                ))
                .with_children(|row| {
                    row.spawn((
                        BitmapText::label("", 12.0, TEXT_NORMAL),
                        ContextMenuRowLabel(idx),
                    ));
                });
            }
        });
}

/// Handle hover, item click, and outside-click dismissal for [`ContextMenuState`].
#[allow(clippy::too_many_arguments)]
pub fn update_context_menu(
    form: Res<Form>,
    mouse: Res<ButtonInput<MouseButton>>,
    mut pointer: ResMut<UiPointerState>,
    audio: Option<Res<Audio>>,
    mut state: ResMut<ContextMenuState>,
    mut selected: Option<ResMut<Messages<ContextMenuSelected>>>,
    root_q: Query<(&ComputedNode, &UiGlobalTransform), With<ContextMenuRoot>>,
    row_q: Query<(&ContextMenuRow, &ComputedNode, &UiGlobalTransform), Without<ContextMenuRoot>>,
) {
    if !form.in_game {
        state.close();
        return;
    }
    if !state.is_open() {
        return;
    }
    let cursor = pointer.cursor_phys;
    let over_menu = pointer.allows(UiSurfaceKind::ContextMenu)
        && cursor.is_some_and(|pt| root_q.iter().any(|(cn, tf)| hit_test(cn, tf, pt)));

    // Clicking outside the menu dismisses it immediately.
    if !over_menu
        && (mouse.just_pressed(MouseButton::Left) || mouse.just_pressed(MouseButton::Right))
    {
        state.close();
        return;
    }

    let hovered = if over_menu {
        cursor.and_then(|pt| {
            row_q
                .iter()
                .find(|(_, cn, tf)| hit_test(cn, tf, pt))
                .map(|(r, _, _)| r.0)
        })
    } else {
        None
    };

    if let Some(menu) = state.active.as_mut() {
        menu.hovered_visible_idx = hovered;
    }

    if over_menu && mouse.just_released(MouseButton::Left) && pointer.allows_left(UiSurfaceKind::ContextMenu) {
        pointer.consume_left();
        let picked = hovered.and_then(|row_idx| {
            let menu = state.active.as_ref()?;
            let visible: Vec<_> = menu
                .items
                .iter()
                .filter(|it| it.visible)
                .take(MAX_CONTEXT_MENU_ITEMS)
                .collect();
            let item = visible.get(row_idx)?;
            item.enabled.then_some((menu.tag, item.id))
        });
        if let Some((tag, item_id)) = picked {
            state.close();
            if let Some(audio) = audio.as_deref() {
                audio.play_ui(UiSound::WndOpenClose);
            }
            if let Some(msgs) = &mut selected {
                msgs.write(ContextMenuSelected { tag, item_id });
            }
        }
    }
}

/// Synchronize [`ContextMenuRoot`] position, visible rows, and hover highlight with [`ContextMenuState`].
pub fn sync_context_menu(
    state: Res<ContextMenuState>,
    ui_scale: Option<Res<bevy::ui::UiScale>>,
    windows: Query<&Window>,
    mut root_q: Query<&mut Node, (With<ContextMenuRoot>, Without<ContextMenuRow>)>,
    mut row_q: Query<(&ContextMenuRow, &mut Node, &mut BackgroundColor), Without<ContextMenuRoot>>,
    mut lbl_q: Query<(&ContextMenuRowLabel, &mut BitmapText)>,
) {
    let visible = state.visible_items();
    let open = !visible.is_empty();
    let viewport = windows
        .iter()
        .next()
        .map(|w| {
            let s = ui_scale.as_deref().map(|u| u.0.max(0.01)).unwrap_or(1.0);
            Vec2::new(w.width() / s, w.height() / s)
        })
        .unwrap_or(Vec2::new(1280.0, 720.0));

    let menu_h = visible.len() as f32 * ROW_HEIGHT + MENU_PAD * 2.0 + 2.0;
    let pos = state
        .active
        .as_ref()
        .map(|m| clamp_menu_position(m.anchor, Vec2::new(MENU_WIDTH, menu_h), viewport))
        .unwrap_or(Vec2::ZERO);

    for mut node in &mut root_q {
        let want = if open { Display::Flex } else { Display::None };
        if node.display != want {
            node.display = want;
        }
        if open {
            node.left = Val::Px(pos.x);
            node.top = Val::Px(pos.y);
        }
    }

    let hovered = state.active.as_ref().and_then(|m| m.hovered_visible_idx);
    for (row, mut node, mut bg) in &mut row_q {
        if let Some(item) = visible.get(row.0) {
            if node.display != Display::Flex {
                node.display = Display::Flex;
            }
            let hot = hovered == Some(row.0) && item.enabled;
            let want_bg = if hot { ROW_HOVER_BG } else { Color::NONE };
            if bg.0 != want_bg {
                bg.0 = want_bg;
            }
        } else if node.display != Display::None {
            node.display = Display::None;
        }
    }
    for (lbl, mut txt) in &mut lbl_q {
        if let Some(item) = visible.get(lbl.0) {
            if txt.text != item.label {
                txt.text = item.label.clone();
            }
            let want_col = if !item.enabled {
                TEXT_DISABLED
            } else if hovered == Some(lbl.0) {
                TEXT_HOVER
            } else {
                TEXT_NORMAL
            };
            if txt.color != want_col {
                txt.color = want_col;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn clamp_menu_position_flips_and_stays_inside_all_corners() {
        let vp = Vec2::new(1024.0, 768.0);
        let size = Vec2::new(136.0, 120.0);

        // Normal middle placement
        assert_eq!(clamp_menu_position(Vec2::new(300.0, 200.0), size, vp), Vec2::new(300.0, 200.0));

        // Bottom-right corner flips left & up
        let br = clamp_menu_position(Vec2::new(1010.0, 750.0), size, vp);
        assert!(br.x >= EDGE_MARGIN && br.x + size.x <= vp.x - EDGE_MARGIN, "br={br:?}");
        assert!(br.y >= EDGE_MARGIN && br.y + size.y <= vp.y - EDGE_MARGIN, "br={br:?}");
        assert!(br.x < 1010.0 && br.y < 750.0);

        // Top-left negative anchor clamps to margin
        let tl = clamp_menu_position(Vec2::new(-10.0, -5.0), size, vp);
        assert_eq!(tl, Vec2::new(EDGE_MARGIN, EDGE_MARGIN));
    }

    #[test]
    fn context_menu_filters_hidden_items_and_closes_when_all_hidden() {
        let mut st = ContextMenuState::default();
        st.open(
            "friend",
            Vec2::new(100.0, 100.0),
            vec![
                ContextMenuItem::new("whisper", "Mật ngữ"),
                ContextMenuItem::new("hidden", "Ẩn").visible(false),
                ContextMenuItem::new("delete", "Xóa bạn").enabled(false),
            ],
        );
        assert!(st.is_open());
        let vis = st.visible_items();
        assert_eq!(vis.len(), 2);
        assert_eq!(vis[0].id, "whisper");
        assert_eq!(vis[1].id, "delete");
        assert!(!vis[1].enabled);

        // Opening with zero visible items leaves menu closed
        st.open("empty", Vec2::ZERO, vec![ContextMenuItem::new("x", "X").visible(false)]);
        assert!(!st.is_open());
    }
}
