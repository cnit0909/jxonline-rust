//! Keeps the camera and everything that moves in the world on whole screen pixels.
//!
//! Positions are fractional while walking. The world text is sampled with `nearest`, so its
//! pixels jump at another moment than the smoothly filtered sprites under it, and a name
//! shakes over its NPC. Only the `GlobalTransform` changes: the movement keeps its fractions.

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

fn shift(tf: &mut GlobalTransform, by: Vec2) {
    let mut affine = tf.affine();
    affine.translation.x += by.x;
    affine.translation.y += by.y;
    *tf = affine.into();
}

/// Runs after `TransformSystems::Propagate` and `CameraUpdateSystems`.
///
/// Uses the `WorldCamera`'s own render-target scaling factor (1.0 when rendering into the
/// offscreen `virtual_res` image) rather than the OS window DPI, so world coordinates always
/// snap onto whole target pixels even on Retina / Windows 125%–150% displays.
///
/// Always snaps from the unsnapped local `Transform` so that Bevy's static-transform
/// optimization cannot accumulate drift when the viewport or DPI changes while a root is still,
/// and so that the player and an odd-viewport camera always step on the same threshold.
pub fn snap_world_to_pixels(
    roots: Query<
        (Entity, &Transform),
        (
            Without<ChildOf>,
            Without<MapRegion>,
            Without<Node>,
            Without<crate::virtual_res::UiDisplayCamera>,
        ),
    >,
    children: Query<&Children>,
    cameras: Query<(&Camera, Has<crate::virtual_res::WorldCamera>)>,
    mut globals: Query<&mut GlobalTransform>,
) {
    let scale = cameras
        .iter()
        .find_map(|(c, is_world)| is_world.then_some(c).and_then(Camera::target_scaling_factor))
        .filter(|&s| s > 0.0)
        .unwrap_or(1.0);
    for (root, local) in &roots {
        let Ok(tf) = globals.get(root) else { continue };
        let at = tf.translation().truncate();
        let raw = local.translation.truncate();
        let offset = cameras
            .get(root)
            .ok()
            .and_then(|(c, _)| c.physical_viewport_size())
            .map_or(Vec2::ZERO, |size| camera_offset(size, scale));
        let target = snap(raw, scale) + offset;
        let by = target - at;
        if by == Vec2::ZERO {
            continue;
        }
        // The parts move with their root, so that they never shift against each other.
        for e in std::iter::once(root).chain(children.iter_descendants(root)) {
            if let Ok(mut tf) = globals.get_mut(e) {
                shift(&mut tf, by);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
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
    fn a_name_keeps_whole_pixels_from_the_walking_camera() {
        let mut app = app();
        let cam = app.world_mut().spawn((Camera2d, Transform::default())).id();
        let npc = app.world_mut().spawn(Transform::from_xyz(100.0, -50.5, 0.0)).id();
        let name = app.world_mut().spawn((Transform::from_xyz(0.0, 80.0, 1.0), ChildOf(npc))).id();
        for step in 0..60 {
            let pos = Vec2::new(90.0 + step as f32 * 0.37, -40.0 - step as f32 * 0.19);
            app.world_mut().get_mut::<Transform>(cam).unwrap().translation = pos.extend(0.0);
            app.update();
            let gap = at(&app, name) - at(&app, cam);
            assert_eq!(gap, gap.round(), "step {step}");
            assert_eq!(at(&app, name) - at(&app, npc), Vec2::new(0.0, 80.0), "step {step}");
            assert_eq!(app.world().get::<Transform>(cam).unwrap().translation.truncate(), pos);
        }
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
                    Transform::default(),
                ))
                .id();
            let npc = app.world_mut().spawn(Transform::from_xyz(100.0, -50.5, 0.0)).id();
            let name = app.world_mut().spawn((Transform::from_xyz(0.0, 80.0, 1.0), ChildOf(npc))).id();

            for step in 0..200 {
                let pos = Vec2::new(90.0 + step as f32 * 0.37, -40.0 - step as f32 * 0.19);
                app.world_mut().get_mut::<Transform>(cam).unwrap().translation = pos.extend(0.0);
                app.update();
                let gap = at(&app, name) - at(&app, cam);
                assert_eq!(gap, gap.round(), "win_scale={win_scale} step={step} gap={gap:?}");
            }
        }
    }

    #[test]
    fn the_player_stays_in_the_middle_while_walking() {
        let mut app = app();
        let cam = app.world_mut().spawn((Camera2d, Transform::default())).id();
        let player = app.world_mut().spawn(Transform::default()).id();
        for step in 0..60 {
            let pos = Vec3::new(-5.0 + step as f32 * 0.25, 3.0 - step as f32 * 0.125, 0.0);
            for e in [cam, player] {
                app.world_mut().get_mut::<Transform>(e).unwrap().translation = pos;
            }
            app.update();
            assert_eq!(at(&app, player), at(&app, cam), "step {step}");
        }
    }

    #[test]
    fn player_keeps_constant_screen_offset_on_odd_viewport() {
        let mut app = app();
        let cam = app.world_mut().spawn((Camera2d, Transform::default())).id();
        set_viewport(&mut app, cam, UVec2::new(1025, 1001));
        let player = app.world_mut().spawn(Transform::default()).id();
        for step in 0..60 {
            let pos = Vec3::new(-5.0 + step as f32 * 0.25, 3.0 - step as f32 * 0.125, 0.0);
            for e in [cam, player] {
                app.world_mut().get_mut::<Transform>(e).unwrap().translation = pos;
            }
            app.update();
            assert_eq!(at(&app, cam) - at(&app, player), Vec2::new(0.5, 0.5), "step {step}");
        }
    }

    #[test]
    fn camera_does_not_drift_when_viewport_alternates_even_and_odd() {
        let mut app = app();
        let raw = Vec3::new(100.3, -50.2, 0.0);
        let cam = app.world_mut().spawn((Camera2d, Transform::from_translation(raw))).id();
        let expected_even = snap(raw.truncate(), 1.0);
        let expected_odd = expected_even + Vec2::new(0.5, 0.5);
        for i in 0..20 {
            let size = if i % 2 == 0 {
                UVec2::new(800, 600)
            } else {
                UVec2::new(801, 601)
            };
            set_viewport(&mut app, cam, size);
            app.update();
            let expected = if i % 2 == 0 { expected_even } else { expected_odd };
            assert_eq!(at(&app, cam), expected, "resize iteration {i}");
        }
    }

    #[test]
    fn halves_and_odd_viewports() {
        assert_eq!(snap(Vec2::new(-0.5, 0.5), 1.0), Vec2::new(0.0, 1.0));
        assert_eq!(snap(Vec2::new(0.3, 0.2), 2.0), Vec2::new(0.5, 0.0));
        assert_eq!(camera_offset(UVec2::new(1025, 768), 1.0), Vec2::new(0.5, 0.0));
    }
}
