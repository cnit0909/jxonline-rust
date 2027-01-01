//! Reusable SHXT tab-bar state (`TabBarState`) and clickable tab button component (`TabBarBtn`).

use bevy::prelude::*;

use crate::audio::{Audio, UiSound};
use crate::ui_kit::button::SprButtonFrames;
use crate::ui_kit::hit_test;
use crate::ui_manager::{UiPointerState, UiSurfaceKind};
use crate::Form;

/// Pure tab selection state for multi-tab windows (bag tabs, friends, guild, quests, skills).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TabBarState {
    pub active: usize,
    pub count: usize,
}

impl TabBarState {
    pub fn new(count: usize) -> Self {
        Self { active: 0, count }
    }

    pub fn select(&mut self, idx: usize) -> bool {
        if idx >= self.count || idx == self.active {
            return false;
        }
        self.active = idx;
        true
    }

    pub fn next(&mut self) -> bool {
        if self.count <= 1 {
            return false;
        }
        self.active = (self.active + 1) % self.count;
        true
    }

    pub fn prev(&mut self) -> bool {
        if self.count <= 1 {
            return false;
        }
        self.active = if self.active == 0 {
            self.count - 1
        } else {
            self.active - 1
        };
        true
    }

    pub fn clamp(&mut self) {
        if self.count == 0 {
            self.active = 0;
        } else if self.active >= self.count {
            self.active = self.count - 1;
        }
    }
}

/// Clickable tab button belonging to a named `group`.
///
/// Clicking any enabled [`TabBarBtn`] activates it, deactivates sibling tabs in the same `group`,
/// updates `.spr` frames (`down` when active, `over` when hovered, `up` when idle, `disable` when disabled),
/// and emits [`UiTabSelected`].
#[derive(Component, Clone, Debug)]
pub struct TabBarBtn {
    pub group: &'static str,
    pub index: usize,
    pub surface: UiSurfaceKind,
    pub active: bool,
    pub enabled: bool,
    pub hovered: bool,
    pub just_selected: bool,
    pub frames: Option<SprButtonFrames>,
}

impl TabBarBtn {
    pub fn new(
        group: &'static str,
        index: usize,
        surface: UiSurfaceKind,
        active: bool,
        frames: Option<SprButtonFrames>,
    ) -> Self {
        Self {
            group,
            index,
            surface,
            active,
            enabled: true,
            hovered: false,
            just_selected: false,
            frames,
        }
    }

    pub fn current_handle(&self) -> Option<Handle<Image>> {
        let f = self.frames.as_ref()?;
        if !self.enabled {
            return Some(f.disable.clone().unwrap_or_else(|| f.up.clone()));
        }
        if self.active {
            Some(f.down.clone())
        } else if self.hovered {
            Some(f.over.clone())
        } else {
            Some(f.up.clone())
        }
    }
}

/// Emitted whenever a tab in a [`TabBarBtn`] group is selected.
#[derive(Message, Clone, Copy, Debug, PartialEq, Eq)]
pub struct UiTabSelected {
    pub group: &'static str,
    pub index: usize,
}

/// Centralized system updating hover, active selection, and `.spr` frames for all [`TabBarBtn`]s.
pub fn update_tab_bars(
    form: Res<Form>,
    mouse: Res<ButtonInput<MouseButton>>,
    mut pointer: ResMut<UiPointerState>,
    audio: Option<Res<Audio>>,
    mut selected_msgs: Option<ResMut<Messages<UiTabSelected>>>,
    mut tabs: Query<(
        &mut TabBarBtn,
        &ComputedNode,
        &UiGlobalTransform,
        Option<&InheritedVisibility>,
        Option<&mut ImageNode>,
    )>,
) {
    let released = mouse.just_released(MouseButton::Left);
    let mut newly_selected: Vec<(&'static str, usize)> = Vec::new();

    for (mut tab, cn, tf, vis, _) in &mut tabs {
        tab.just_selected = false;
        let visible = form.in_game && vis.is_none_or(|v| v.get());
        if !visible {
            tab.hovered = false;
            continue;
        }
        let over = pointer.allows(tab.surface)
            && pointer
                .cursor_phys
                .is_some_and(|pt| hit_test(cn, tf, pt));
        tab.hovered = over;
        if over && tab.enabled && released && pointer.allows_left(tab.surface) {
            pointer.consume_left();
            newly_selected.push((tab.group, tab.index));
            if let Some(audio) = audio.as_deref() {
                audio.play_ui(UiSound::WndOpenClose);
            }
        }
    }

    for (group, idx) in &newly_selected {
        if let Some(msgs) = &mut selected_msgs {
            msgs.write(UiTabSelected { group, index: *idx });
        }
    }

    for (mut tab, _, _, _, mut img) in &mut tabs {
        for &(group, idx) in &newly_selected {
            if tab.group == group {
                let was_active = tab.active;
                tab.active = tab.index == idx;
                if tab.active && !was_active {
                    tab.just_selected = true;
                }
            }
        }
        if let (Some(img), Some(want)) = (img.as_mut(), tab.current_handle()) {
            if img.image != want {
                img.image = want;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tab_bar_state_switches_and_clamps() {
        let mut bar = TabBarState::new(3);
        assert_eq!(bar.active, 0);
        assert!(!bar.select(0));
        assert!(!bar.select(3));
        assert!(bar.select(2));
        assert_eq!(bar.active, 2);
        assert!(bar.next());
        assert_eq!(bar.active, 0);
        assert!(bar.prev());
        assert_eq!(bar.active, 2);
        bar.count = 1;
        bar.clamp();
        assert_eq!(bar.active, 0);
    }

    #[test]
    fn update_tab_bars_switches_active_sibling_and_emits_message() {
        let mut world = World::new();
        world.insert_resource(Form { in_game: true, ..Default::default() });
        world.insert_resource(Audio::silent());
        world.init_resource::<Messages<UiTabSelected>>();
        let mut mouse = ButtonInput::<MouseButton>::default();
        mouse.press(MouseButton::Left);
        mouse.clear_just_pressed(MouseButton::Left);
        mouse.release(MouseButton::Left);
        world.insert_resource(mouse);
        world.insert_resource(UiPointerState {
            cursor_phys: Some(Vec2::new(120.0, 20.0)),
            top_surface: Some(UiSurfaceKind::KitWindow),
            pointer_over_ui: true,
            ..Default::default()
        });

        let mut cn = ComputedNode::default();
        cn.size = Vec2::new(40.0, 20.0);
        let t0 = world
            .spawn((
                TabBarBtn::new("guild", 0, UiSurfaceKind::KitWindow, true, None),
                cn.clone(),
                UiGlobalTransform::from(bevy::math::Affine2::from_translation(Vec2::new(40.0, 20.0))),
                InheritedVisibility::VISIBLE,
            ))
            .id();
        let t1 = world
            .spawn((
                TabBarBtn::new("guild", 1, UiSurfaceKind::KitWindow, false, None),
                cn,
                UiGlobalTransform::from(bevy::math::Affine2::from_translation(Vec2::new(120.0, 20.0))),
                InheritedVisibility::VISIBLE,
            ))
            .id();

        let mut schedule = Schedule::default();
        schedule.add_systems(update_tab_bars);
        schedule.run(&mut world);

        assert!(!world.get::<TabBarBtn>(t0).unwrap().active);
        assert!(world.get::<TabBarBtn>(t1).unwrap().active);
        assert!(world.get::<TabBarBtn>(t1).unwrap().just_selected);

        let msgs = world.resource::<Messages<UiTabSelected>>();
        let mut cursor = msgs.get_cursor();
        let evs: Vec<_> = cursor.read(msgs).copied().collect();
        assert_eq!(evs, vec![UiTabSelected { group: "guild", index: 1 }]);
    }
}
