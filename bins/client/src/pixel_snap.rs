//! Keeps `WorldText` labels sharp when still while gliding smoothly with their NPC when moving.
//!
//! Snapping the camera or a moving `WorldText` to whole virtual pixels causes visible `1-2-1-2`
//! stepping (or ±0.5 px wobble of an NPC's name over its smoothly moving sprite). Instead:
//! - `WorldText` uses `ImageSampler::linear()` (with 1 px transparent border and even dimensions).
//! - While a label's screen-relative position `(raw - cam_at)` is changing (either the camera or
//!   the NPC is moving), we keep its exact unsnapped `raw` position so it stays 100% locked to its
//!   NPC with zero wobble.
//! - Once its screen-relative position is still (standing still, or the player's own overhead name
//!   whose offset from the camera is constant), we snap its `GlobalTransform` to exact camera texel
//!   centers so bilinear sampling hits 1:1 texels and renders razor-sharp.

use std::collections::HashMap;

use bevy::prelude::*;

/// A root that stays where the map puts it: its neighbours must keep touching.
#[derive(Component)]
pub struct MapRegion;

/// Nearest whole screen pixel. Halves always go up, so that the distance between two objects
/// does not depend on where the origin is (`round` goes away from zero).
fn snap(v: Vec2, scale: f32) -> Vec2 {
    (v * scale + 0.5).floor() / scale
}

/// The middle of an odd viewport is the middle of a pixel, not the edge of one.
fn camera_offset(viewport: UVec2, scale: f32) -> Vec2 {
    (viewport % 2).as_vec2() * 0.5 / scale
}

fn set_xy(tf: &mut GlobalTransform, xy: Vec2) {
    let mut affine = tf.affine();
    affine.translation.x = xy.x;
    affine.translation.y = xy.y;
    *tf = affine.into();
}

/// Runs after `TransformSystems::Propagate` and `CameraUpdateSystems`.
///
/// Uses the `WorldCamera`'s own render-target scaling factor (1.0 when rendering into the
/// offscreen `virtual_res` image) rather than the OS window DPI.
///
/// Always computes each `WorldText`'s unsnapped world position from its parent's `GlobalTransform`
/// (which is never modified here) and its local `Transform`, so Bevy's static-transform
/// optimization cannot accumulate drift when an NPC stands still while the camera moves.
pub fn snap_world_to_pixels(
    cameras: Query<
        (&Camera, &GlobalTransform, Has<crate::virtual_res::WorldCamera>),
        (
            With<Camera2d>,
            Without<crate::virtual_res::UiDisplayCamera>,
            Without<crate::bitmap_font::WorldText>,
        ),
    >,
    parents: Query<&GlobalTransform, Without<crate::bitmap_font::WorldText>>,
    mut texts: Query<
        (Entity, &Transform, Option<&ChildOf>, &mut GlobalTransform),
        With<crate::bitmap_font::WorldText>,
    >,
    mut prev_rels: Local<HashMap<Entity, Vec2>>,
) {
    let cam = cameras
        .iter()
        .find(|(_, _, is_world)| *is_world)
        .or_else(|| cameras.iter().next());
    let Some((cam_comp, cam_gt, _)) = cam else { return };
    let scale = cam_comp
        .target_scaling_factor()
        .filter(|&s| s > 0.0)
        .unwrap_or(1.0);
    let cam_at = cam_gt.translation().truncate();
    let offset = cam_comp
        .physical_viewport_size()
        .map_or(Vec2::ZERO, |size| camera_offset(size, scale));

    let old_rels = std::mem::take(&mut *prev_rels);
    for (entity, local, parent, mut gt) in &mut texts {
        let raw = parent
            .and_then(|p| parents.get(p.parent()).ok())
            .map_or(local.translation, |pg| pg.transform_point(local.translation))
            .truncate();
        let rel = raw - cam_at;
        let moving = old_rels
            .get(&entity)
            .is_some_and(|&prev| (rel - prev).length_squared() > 1e-4);
        prev_rels.insert(entity, rel);
        let target = if moving {
            raw
        } else {
            cam_at + snap(rel - offset, scale) + offset
        };
        if (gt.translation().truncate() - target).length_squared() > 0.0 {
            set_xy(&mut gt, target);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::bitmap_font::WorldText;
    use bevy::camera::Viewport;

    fn app() -> App {
        let mut app = App::new();
        app.add_plugins(TransformPlugin)
            .add_systems(PostUpdate, snap_world_to_pixels.after(TransformSystems::Propagate));
        app
    }

    fn at(app: &App, e: Entity) -> Vec2 {
        app.world().get::<GlobalTransform>(e).unwrap().translation().truncate()
    }

    fn set_viewport(app: &mut App, cam: Entity, physical_size: UVec2) {
        let mut c = app.world_mut().get_mut::<Camera>(cam).unwrap();
        c.viewport = Some(Viewport { physical_size, ..default() });
    }

    #[test]
    fn npc_name_glides_locked_to_npc_while_moving_and_snaps_sharp_when_still() {
        let mut app = app();
        let cam = app.world_mut().spawn((Camera2d, Transform::default())).id();
        let npc = app.world_mut().spawn(Transform::from_xyz(100.0, -50.5, 0.0)).id();
        let name = app
            .world_mut()
            .spawn((
                WorldText::new("Lễ Quan", 12, Color::WHITE),
                Transform::from_xyz(0.0, 80.0, 1.0),
                ChildOf(npc),
            ))
            .id();
        // Frame 0 (initial still frame): snapped to whole pixel relative to camera.
        app.world_mut().get_mut::<Transform>(cam).unwrap().translation = Vec3::new(90.0, -40.0, 0.0);
        app.update();
        let gap0 = at(&app, name) - at(&app, cam);
        assert!((gap0 - gap0.round()).length() < 1e-4);

        // Moving frames: camera and NPC name glide smoothly with ZERO offset wobble over NPC.
        let mut last_pos = Vec2::ZERO;
        for step in 1..=100 {
            let pos = Vec2::new(90.0 + step as f32 * 0.37, -40.0 - step as f32 * 0.19);
            last_pos = pos;
            app.world_mut().get_mut::<Transform>(cam).unwrap().translation = pos.extend(0.0);
            app.update();
            assert_eq!(at(&app, cam), pos, "step {step}");
            assert_eq!(at(&app, name) - at(&app, npc), Vec2::new(0.0, 80.0), "step {step}");
        }

        // Camera stops: next frame snaps WorldText back onto an exact whole pixel relative to camera.
        app.world_mut().get_mut::<Transform>(cam).unwrap().translation = last_pos.extend(0.0);
        app.update();
        let gap_still = at(&app, name) - at(&app, cam);
        assert!((gap_still - gap_still.round()).length() < 1e-4, "still gap={gap_still:?}");
        assert!((at(&app, name) - Vec2::new(100.0, 29.5)).abs().max_element() <= 0.5 + 1e-4);
    }

    #[test]
    fn offscreen_world_camera_ignores_window_dpi_scaling() {
        for win_scale in [1.25_f32, 1.5, 2.0] {
            let mut app = app();
            let mut win = Window::default();
            win.resolution.set_scale_factor_override(Some(win_scale));
            app.world_mut().spawn(win);

            let mut cam_comp = Camera::default();
            cam_comp.computed.target_info = Some(bevy::camera::RenderTargetInfo {
                physical_size: UVec2::new(1024, 576),
                scale_factor: 1.0,
            });
            let cam = app
                .world_mut()
                .spawn((
                    Camera2d,
                    cam_comp,
                    crate::virtual_res::WorldCamera,
                    Transform::from_xyz(90.37, -40.19, 0.0),
                ))
                .id();
            let npc = app.world_mut().spawn(Transform::from_xyz(100.0, -50.5, 0.0)).id();
            let name = app
                .world_mut()
                .spawn((
                    WorldText::new("NPC", 12, Color::WHITE),
                    Transform::from_xyz(0.0, 80.0, 1.0),
                    ChildOf(npc),
                ))
                .id();

            app.update();
            let gap = at(&app, name) - at(&app, cam);
            assert!(
                (gap - gap.round()).length() < 1e-4,
                "win_scale={win_scale} gap={gap:?}"
            );
        }
    }

    #[test]
    fn the_player_and_name_stay_smoothly_centered_and_sharp_while_walking() {
        let mut app = app();
        let cam = app.world_mut().spawn((Camera2d, Transform::default())).id();
        let player = app.world_mut().spawn(Transform::default()).id();
        let pname = app
            .world_mut()
            .spawn((
                WorldText::new("Huy", 12, Color::WHITE),
                Transform::from_xyz(0.0, 82.0, 1.0),
                ChildOf(player),
            ))
            .id();
        for step in 0..60 {
            let pos = Vec3::new(-5.0 + step as f32 * 0.25, 3.0 - step as f32 * 0.125, 0.0);
            for e in [cam, player] {
                app.world_mut().get_mut::<Transform>(e).unwrap().translation = pos;
            }
            app.update();
            assert_eq!(at(&app, player), pos.truncate(), "step {step}");
            assert_eq!(at(&app, cam), pos.truncate(), "step {step}");
            assert_eq!(at(&app, pname) - at(&app, cam), Vec2::new(0.0, 82.0), "step {step}");
        }
    }

    #[test]
    fn world_text_aligns_to_pixel_centers_on_odd_viewport_when_still() {
        let mut app = app();
        let cam = app.world_mut().spawn((Camera2d, Transform::from_xyz(-5.25, 3.125, 0.0))).id();
        set_viewport(&mut app, cam, UVec2::new(1025, 1001));
        let npc = app.world_mut().spawn(Transform::from_xyz(100.0, -50.0, 0.0)).id();
        let name = app
            .world_mut()
            .spawn((
                WorldText::new("NPC", 12, Color::WHITE),
                Transform::from_xyz(0.0, 80.0, 1.0),
                ChildOf(npc),
            ))
            .id();
        app.update();
        let screen_delta = at(&app, name) - at(&app, cam) - Vec2::new(0.5, 0.5);
        assert!(
            (screen_delta - screen_delta.round()).length() < 1e-4,
            "screen_delta={screen_delta:?}"
        );
    }

    #[test]
    fn world_text_does_not_drift_when_viewport_alternates_even_and_odd() {
        let mut app = app();
        let raw = Vec3::new(100.3, -50.2, 0.0);
        let cam = app.world_mut().spawn((Camera2d, Transform::from_translation(raw))).id();
        let name = app
            .world_mut()
            .spawn((
                WorldText::new("Drop", 12, Color::WHITE),
                Transform::from_xyz(120.0, -30.5, 0.0),
            ))
            .id();
        for i in 0..20 {
            let size = if i % 2 == 0 {
                UVec2::new(800, 600)
            } else {
                UVec2::new(801, 601)
            };
            set_viewport(&mut app, cam, size);
            app.update();
            let off = if i % 2 == 0 { Vec2::ZERO } else { Vec2::new(0.5, 0.5) };
            let delta = at(&app, name) - at(&app, cam) - off;
            assert!((delta - delta.round()).length() < 1e-4, "resize iteration {i}");
            assert!((at(&app, name) - Vec2::new(120.0, -30.5)).abs().max_element() <= 1.0);
        }
    }

    #[test]
    fn halves_and_odd_viewports() {
        assert_eq!(snap(Vec2::new(-0.5, 0.5), 1.0), Vec2::new(0.0, 1.0));
        assert_eq!(snap(Vec2::new(0.3, 0.2), 2.0), Vec2::new(0.5, 0.0));
        assert_eq!(camera_offset(UVec2::new(1025, 768), 1.0), Vec2::new(0.5, 0.0));
    }
}
