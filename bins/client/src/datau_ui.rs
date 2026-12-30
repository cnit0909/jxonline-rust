//! Dã Tẩu quest panel UI extracted from `p0_ui.rs` (#917).
//!
//! Preserves exact SHXT `UiDaTau.ini` coordinates, 3-choice Prise reward sprites,
//! and legacy 5-reward fallback while using `ui_kit::UiWindow`.

use bevy::prelude::*;

use crate::bitmap_font::{Align, BitmapText, UiFont};
use crate::files::Files;
use crate::p0_ui::{
    spawn_btn, P0Btn, P0PanelRoot, P0State, BTN_ACTIVE, BTN_DANGER, BTN_GOLD, PANEL_BG,
    PANEL_BORDER, TEXT_GOLD, TEXT_MAIN, TEXT_MUTED,
};
use crate::ui::{load_spr_frame, Ini, Rect4};
use crate::ui_kit::UiWindow;
use crate::ui_manager::{UiLayer, UiLayoutMetrics, UiSurface, UiSurfaceKind};

pub const DATAU_PANEL_SIZE: Vec2 = Vec2::new(433.0, 286.0);

pub fn datau_is_bare_at(p: Vec2) -> bool {
    if p.x < 0.0 || p.y < 0.0 || p.x >= DATAU_PANEL_SIZE.x || p.y >= DATAU_PANEL_SIZE.y {
        return false;
    }
    let inside = |x: f32, y: f32, w: f32, h: f32| p.x >= x && p.x < x + w && p.y >= y && p.y < y + h;
    !(inside(30.0, 40.0, 373.0, 140.0) || inside(20.0, 185.0, 393.0, 92.0))
}

#[derive(Component)]
pub struct DaTauPanelRoot;

#[derive(Clone, Debug)]
pub(crate) struct DaTauLayout {
    pub main: Rect4,
    pub main_img: String,
    pub notice: Rect4,
    pub notice_color: Color,
    pub reward_imgs: [String; 6],
    pub slot_rects: [Rect4; 3],
}

impl DaTauLayout {
    pub fn load(files: &Files) -> Self {
        let ini = Ini::load(files, "UiDaTau");
        let rect_or = |sec: &str, def: Rect4| {
            ini.find(sec)
                .map(|s| s.rect())
                .filter(|r| r.w > 0.0 && r.h > 0.0)
                .unwrap_or(def)
        };
        let main = rect_or("Main", Rect4 { x: 200.0, y: 150.0, w: 400.0, h: 400.0 });
        let main_img = ini
            .find("Main")
            .and_then(|s| s.str("Image"))
            .unwrap_or(r"\Spr\Ui\Custom\DaTau\Main.spr")
            .to_string();
        let notice = rect_or("Notice", Rect4 { x: 30.0, y: 40.0, w: 373.0, h: 140.0 });
        let notice_color = ini
            .find("Notice")
            .and_then(|s| s.color("Color"))
            .unwrap_or(Color::srgb_u8(255, 250, 196));
        let img = |sec: &str, def: &str| {
            ini.find(sec)
                .and_then(|s| s.str("Image"))
                .unwrap_or(def)
                .to_string()
        };
        Self {
            main,
            main_img,
            notice,
            notice_color,
            reward_imgs: [
                img("ExpBtn", r"\Spr\Ui\Custom\DaTau\ExpBtn.spr"),
                img("MoneyBtn", r"\Spr\Ui\Custom\DaTau\Money.spr"),
                img("ItemBtn", r"\Spr\Ui\Custom\DaTau\Item.spr"),
                img("PointBtn", r"\Spr\Ui\Custom\DaTau\PointBtn.spr"),
                img("LuckyBtn", r"\Spr\Ui\Custom\DaTau\Lucky.spr"),
                img("RandomBtn", r"\Spr\Ui\Custom\DaTau\Random.spr"),
            ],
            slot_rects: [
                rect_or("ExpBtn", Rect4 { x: 68.0, y: 192.0, w: 50.0, h: 50.0 }),
                rect_or("PointBtn", Rect4 { x: 188.0, y: 192.0, w: 50.0, h: 50.0 }),
                rect_or("LuckyBtn", Rect4 { x: 316.0, y: 192.0, w: 50.0, h: 50.0 }),
            ],
        }
    }
}

#[derive(Default)]
pub(crate) struct DaTauUiArt {
    pub layout: Option<DaTauLayout>,
    pub bg: Option<Handle<Image>>,
    pub reward_icons: [Option<Handle<Image>>; 6],
}

impl DaTauUiArt {
    pub fn ensure_loaded(&mut self, files: &Files, images: &mut Assets<Image>) {
        if self.layout.is_none() {
            let dt = DaTauLayout::load(files);
            self.bg = load_spr_frame(files, images, &dt.main_img, 0);
            for (i, p) in dt.reward_imgs.iter().enumerate() {
                self.reward_icons[i] = load_spr_frame(files, images, p, 0);
            }
            self.layout = Some(dt);
        }
    }
}

/// Spawn the Dã Tẩu quest/reward panel using `UiDaTau.ini` coordinates and `ui_kit::UiWindow`.
pub(crate) fn spawn_datau_panel(
    commands: &mut Commands,
    p0: &P0State,
    cash: i32,
    layout: &UiLayoutMetrics,
    art: &DaTauUiArt,
) {
    let dt = p0.datau.clone();
    let can_complete = dt.is_completable(cash);
    let dt_layout = art.layout.as_ref().expect("datau_layout loaded");
    let has_bg = art.bg.is_some();
    let spare_x = ((layout.win_w - crate::ui::W) * 0.5).max(0.0);
    let spare_y = ((layout.win_h - crate::ui::H) * 0.5).max(0.0);
    let left_px = (dt_layout.main.x + spare_x).floor();
    let top_px = (dt_layout.main.y + spare_y).floor();

    let mut root = commands.spawn((
        P0PanelRoot,
        DaTauPanelRoot,
        UiWindow::new("datau", UiSurfaceKind::DaTauPanel, UiLayer::DOCK_LEFT).initially_open(true),
        Node {
            position_type: PositionType::Absolute,
            top: Val::Px(top_px),
            left: Val::Px(left_px),
            width: Val::Px(dt_layout.main.w),
            height: Val::Px(dt_layout.main.h),
            border: if has_bg { UiRect::ZERO } else { UiRect::all(Val::Px(1.5)) },
            border_radius: if has_bg { BorderRadius::ZERO } else { BorderRadius::all(Val::Px(6.0)) },
            ..default()
        },
        GlobalZIndex(UiLayer::DOCK_LEFT),
        UiSurface::new(UiSurfaceKind::DaTauPanel, UiLayer::DOCK_LEFT),
    ));
    if let Some(bg) = art.bg.clone() {
        root.insert(ImageNode::new(bg));
    } else {
        root.insert((BackgroundColor(PANEL_BG), BorderColor::all(PANEL_BORDER)));
    }

    root.with_children(|col| {
        if !dt.prise_options.is_empty() {
            // [Notice] area (30, 40, 373x140, HAlign=1)
            col.spawn(Node {
                position_type: PositionType::Absolute,
                left: Val::Px(dt_layout.notice.x),
                top: Val::Px(dt_layout.notice.y),
                width: Val::Px(dt_layout.notice.w),
                height: Val::Px(dt_layout.notice.h),
                flex_direction: FlexDirection::Column,
                justify_content: JustifyContent::Center,
                align_items: AlignItems::Center,
                row_gap: Val::Px(8.0),
                ..default()
            })
            .with_children(|notice| {
                let heading = if !dt.prise_title.is_empty() {
                    dt.prise_title.clone()
                } else {
                    dt.quest_desc()
                };
                notice.spawn(
                    BitmapText {
                        align: Align::Center,
                        ..BitmapText::label(heading, UiFont::SM_F32, dt_layout.notice_color)
                    }
                    .wrapped(dt_layout.notice.w),
                );
                for (idx, (lbl, _)) in dt.prise_options.iter().take(3).enumerate() {
                    notice.spawn(
                        BitmapText {
                            align: Align::Center,
                            ..BitmapText::label(format!("{}. {lbl}", idx + 1), UiFont::SM_F32, TEXT_GOLD)
                        }
                        .wrapped(dt_layout.notice.w),
                    );
                }
            });

            // 3 Prise reward buttons at exact UiDaTau.ini coordinates
            for (idx, (lbl, icon_id)) in dt.prise_options.iter().take(3).enumerate() {
                let r = dt_layout.slot_rects[idx];
                let (spr_idx, short_lbl) = match icon_id {
                    3 => (1, "Ngân lượng"),
                    4 => (0, "Kinh nghiệm"),
                    5 => (2, "Vật phẩm"),
                    6 => (5, "Ngẫu nhiên"),
                    7 => (3, "Danh vọng"),
                    _ => (4, "May mắn"),
                };
                let mut btn = col.spawn((
                    Node {
                        position_type: PositionType::Absolute,
                        left: Val::Px(r.x),
                        top: Val::Px(r.y),
                        width: Val::Px(r.w),
                        height: Val::Px(r.h),
                        justify_content: JustifyContent::Center,
                        align_items: AlignItems::Center,
                        ..default()
                    },
                    P0Btn::DaTauReward(idx as u8),
                ));
                if let Some(icon) = art.reward_icons[spr_idx].clone() {
                    btn.insert(ImageNode::new(icon));
                } else {
                    btn.insert(BackgroundColor(BTN_GOLD));
                    btn.with_children(|c| {
                        c.spawn(BitmapText {
                            align: Align::Center,
                            ..BitmapText::label(lbl.as_str(), 11.0, TEXT_MAIN)
                        });
                    });
                }
                col.spawn(Node {
                    position_type: PositionType::Absolute,
                    left: Val::Px(r.x + r.w * 0.5 - 58.0),
                    top: Val::Px(r.y + r.h + 4.0),
                    width: Val::Px(116.0),
                    justify_content: JustifyContent::Center,
                    ..default()
                })
                .with_children(|c| {
                    c.spawn(BitmapText {
                        align: Align::Center,
                        ..BitmapText::label(short_lbl, 11.0, TEXT_MAIN)
                    });
                });
            }
        } else {
            // Title centered at top + close button at top-right (legacy flow before #407)
            col.spawn(Node {
                position_type: PositionType::Absolute,
                left: Val::Px(28.0),
                top: Val::Px(8.0),
                width: Val::Px(dt_layout.main.w - 56.0),
                height: Val::Px(20.0),
                justify_content: JustifyContent::Center,
                align_items: AlignItems::Center,
                ..default()
            })
            .with_children(|h| {
                h.spawn(BitmapText {
                    align: Align::Center,
                    ..BitmapText::label(format!("Dã Tẩu - Chuỗi {}", dt.streak), UiFont::SM_F32, TEXT_GOLD)
                });
            });

            col.spawn(Node {
                position_type: PositionType::Absolute,
                right: Val::Px(8.0),
                top: Val::Px(8.0),
                ..default()
            })
            .with_children(|h| {
                spawn_btn(h, "X", P0Btn::CloseModals, BTN_DANGER, TEXT_MAIN, UiFont::XS_F32);
            });

            // [Notice] area: quest description + streak note
            col.spawn(Node {
                position_type: PositionType::Absolute,
                left: Val::Px(dt_layout.notice.x),
                top: Val::Px(dt_layout.notice.y),
                width: Val::Px(dt_layout.notice.w),
                height: Val::Px(dt_layout.notice.h),
                flex_direction: FlexDirection::Column,
                row_gap: Val::Px(8.0),
                ..default()
            })
            .with_children(|notice| {
                notice.spawn(
                    BitmapText::label(dt.quest_desc(), UiFont::SM_F32, dt_layout.notice_color)
                        .wrapped(dt_layout.notice.w),
                );
                if dt.reward_ready {
                    notice.spawn(
                        BitmapText::label(
                            "Hoàn thành nhiệm vụ! Hãy chọn 1 trong 5 phần thưởng bên dưới:",
                            UiFont::SM_F32,
                            TEXT_GOLD,
                        )
                        .wrapped(dt_layout.notice.w),
                    );
                } else {
                    notice.spawn(
                        BitmapText::label(
                            "Mốc chuỗi 5, 10, 15... chắc chắn thưởng Trang bị Hoàng Kim ở ô Trang bị.",
                            UiFont::XS_F32,
                            TEXT_MUTED,
                        )
                        .wrapped(dt_layout.notice.w),
                    );
                }
            });

            // Bottom action/reward area (y=192)
            if dt.reward_ready {
                let labels = ["Kinh nghiệm", "Ngân lượng", "Trang bị", "Tiềm năng", "May mắn"];
                let xs = [34.0, 112.0, 190.0, 268.0, 346.0];
                for idx in 0..5 {
                    let x = xs[idx];
                    let mut btn = col.spawn((
                        Node {
                            position_type: PositionType::Absolute,
                            left: Val::Px(x),
                            top: Val::Px(192.0),
                            width: Val::Px(50.0),
                            height: Val::Px(50.0),
                            justify_content: JustifyContent::Center,
                            align_items: AlignItems::Center,
                            ..default()
                        },
                        P0Btn::DaTauReward(idx as u8),
                    ));
                    if let Some(icon) = art.reward_icons[idx].clone() {
                        btn.insert(ImageNode::new(icon));
                    } else {
                        btn.insert(BackgroundColor(BTN_GOLD));
                        btn.with_children(|c| {
                            c.spawn(BitmapText {
                                align: Align::Center,
                                ..BitmapText::label(format!("{}", idx + 1), 13.0, TEXT_MAIN)
                            });
                        });
                    }
                    col.spawn(Node {
                        position_type: PositionType::Absolute,
                        left: Val::Px(x - 10.0),
                        top: Val::Px(246.0),
                        width: Val::Px(70.0),
                        height: Val::Px(16.0),
                        justify_content: JustifyContent::Center,
                        ..default()
                    })
                    .with_children(|l| {
                        l.spawn(BitmapText {
                            align: Align::Center,
                            ..BitmapText::label(labels[idx], 10.5, TEXT_MAIN)
                        });
                    });
                }
            } else {
                col.spawn(Node {
                    position_type: PositionType::Absolute,
                    left: Val::Px(dt_layout.notice.x),
                    top: Val::Px(204.0),
                    width: Val::Px(dt_layout.notice.w),
                    justify_content: JustifyContent::Center,
                    column_gap: Val::Px(12.0),
                    ..default()
                })
                .with_children(|r| {
                    if dt.kind == 0 {
                        spawn_btn(r, "Nhận Nhiệm Vụ Mới", P0Btn::DaTauAccept, BTN_ACTIVE, TEXT_MAIN, 12.5);
                    } else {
                        if can_complete {
                            spawn_btn(
                                r,
                                "Hoàn Thành & Nhận Thưởng",
                                P0Btn::DaTauComplete,
                                BTN_GOLD,
                                TEXT_MAIN,
                                12.5,
                            );
                        }
                        spawn_btn(r, "Hủy Nhiệm Vụ", P0Btn::DaTauCancel, BTN_DANGER, TEXT_MAIN, 12.0);
                    }
                });
            }
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn datau_is_bare_at_distinguishes_frame_and_interactive_zones() {
        assert!(!datau_is_bare_at(Vec2::new(-1.0, 10.0)));
        assert!(!datau_is_bare_at(Vec2::new(DATAU_PANEL_SIZE.x, 10.0)));
        // Title bar is bare/draggable
        assert!(datau_is_bare_at(Vec2::new(100.0, 12.0)));
        // Notice and reward areas are interactive
        assert!(!datau_is_bare_at(Vec2::new(100.0, 80.0)));
        assert!(!datau_is_bare_at(Vec2::new(100.0, 210.0)));
    }
}
