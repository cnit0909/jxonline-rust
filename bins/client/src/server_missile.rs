//! Missiles drawn from the server's `mnew` and `mend` lines instead of from `pcast`, so the
//! picture shows where each missile really flies and ends.

use bevy::prelude::*;

use crate::audio::Audio;
use crate::hud_ui::{SkillCatalog, GAME_FPS};
use crate::jx_features::{
    dir_from_screen, position_spr_effect, spawn_impact_burst, AnimInfo, MissleCatalog, MissleDef,
};
use crate::{AnimCache, Files, Form, NpcAction, NpcMark, RemotePlayers};

/// A missile without a `mend` disappears this long after its last flying tick.
const LOST_AFTER_SECS: f32 = 1.0;
/// `MISSLE_MMK_Stand` (`KMissle::StepFly`, `0x0808cbd0`): stationary missile.
const MOVE_STAND: i32 = 0;
/// `MISSLE_MMK_Helix` (`KMissle::StepFly`, `0x0808cbd0`): spiral around origin (e.g. rose circles 688-691).
const MOVE_HELIX: i32 = 4;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum EndReason {
    Hit,
    Expire,
    Gone,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct NewMissile {
    pub mid: u32,
    pub caster: u32,
    pub skill_id: u16,
    pub start: Vec2,
    /// Scene px per tick.
    pub vel: Vec2,
    pub move_kind: i32,
    /// Ticks before the flight starts, then ticks of flight.
    pub delay: f32,
    pub life: f32,
    /// Id of the NPC to follow (`MOVE_FOLLOW`), orbit radius (`MOVE_CIRCLE`, `+` tracks live caster),
    /// or first height speed (`MOVE_PARABOLA`).
    pub arg: i64,
}

/// `eMissleMoveKind` of the original, as in the gameserver.
const MOVE_CIRCLE: i32 = 3;
const MOVE_FOLLOW: i32 = 5;
const MOVE_PARABOLA: i32 = 7;
const MOVE_ROLL_BACK: i32 = 100;

impl NewMissile {
    /// Ticks of flight done `ticks` after the `mnew` line.
    fn flown(&self, ticks: f32) -> f32 {
        (ticks - self.delay).clamp(0.0, self.life)
    }

    /// Flown ticks after which a `MOVE_ROLL_BACK` missile turns round.
    fn turn(&self) -> f32 {
        (self.life / 2.0).floor()
    }

    /// Scene position `ticks` after the `mnew` line, for all kinds but `MOVE_FOLLOW`.
    fn position(&self, ticks: f32) -> Vec2 {
        if self.move_kind == MOVE_STAND {
            return self.start;
        }
        if self.move_kind == MOVE_HELIX {
            let flown = self.flown(ticks);
            let base_angle = self.vel.y.atan2(self.vel.x);
            let speed = self.vel.length().max(4.0);
            let angle = base_angle + flown * 0.25;
            let radius = 24.0 + flown * (speed * 0.25);
            return self.start + Vec2::new(angle.cos() * radius, angle.sin() * radius);
        }
        let mut flown = self.flown(ticks);
        if self.move_kind == MOVE_ROLL_BACK && flown > self.turn() {
            flown = 2.0 * self.turn() - flown;
        }
        self.start + self.vel * flown
    }

    /// Velocity at that time: it turns the sprite.
    fn heading(&self, ticks: f32) -> Vec2 {
        let back = self.move_kind == MOVE_ROLL_BACK && self.flown(ticks) > self.turn();
        if back { -self.vel } else { self.vel }
    }

    /// Scene position and tangent heading for a `MOVE_CIRCLE` (`MoveKind = 3`) missile
    /// (`KMissle::OnFly` `KMissle.c:1233-1267` / `KMissle::GetRelativePos` `0x0808c030`,
    /// e.g. Ngũ Độc 384 `M190` and Côn Lôn 386 `M192`).
    /// Advances at a fixed `2π / 64` rad/tick integrating `(cos(θ) - cos(θ₀)) * r` from start
    /// (so `AtFirer` sweeps an arc starting at the caster rather than jumping `r` away).
    /// Positive `arg` tracks the caster's live position (`RelativePosType == 2`);
    /// negative `arg` uses a fixed anchor at `self.start`.
    fn orbit(&self, ticks: f32, caster_pos: Option<Vec2>) -> (Vec2, Vec2) {
        let flown = self.flown(ticks);
        let speed = self.vel.length();
        let orbit_r = if self.arg != 0 {
            self.arg.unsigned_abs() as f32
        } else {
            speed + 50.0
        };
        let init_angle = if speed > 1e-4 {
            self.vel.y.atan2(self.vel.x)
        } else {
            0.0
        };
        let anchor = if self.arg > 0 {
            caster_pos.unwrap_or(self.start)
        } else {
            self.start
        };
        let step = std::f32::consts::TAU / 64.0;
        let angle = init_angle + step * flown;
        let (sa0, ca0) = init_angle.sin_cos();
        let (sa, ca) = angle.sin_cos();
        let at = anchor + Vec2::new(ca - ca0, sa - sa0) * orbit_r;
        let heading = Vec2::new(-sa, ca) * speed.max(1.0);
        (at, heading)
    }

    /// Frame of a sprite that plays once: its frames share the whole flight, whatever the
    /// interval in `AnimFileInfo2` (54 has 40 frames, interval 3 and 39 ticks).
    fn frame_once(&self, ticks: f32, frames: usize) -> usize {
        let done = self.flown(ticks) / self.life.max(1.0);
        ((done * frames as f32) as usize).min(frames.saturating_sub(1))
    }

    /// Height in px. Mirrors `KMissle::OnFly` (`0x0808d8e0`): integrates `z_acc` (1/1024 px/tick²)
    /// for any `move_kind` when `z_acc != 0` — arcs (`MOVE_PARABOLA`) use `arg` as initial Z speed,
    /// while sky-drops (e.g. `362` M171, `105` M8, `108` M9) use `z_speed` from `missles.txt`.
    fn height(&self, ticks: f32, base: i32, z_speed: i32, z_acc: i32) -> i32 {
        let vz0 = if self.move_kind == MOVE_PARABOLA {
            self.arg as f32
        } else if z_acc != 0 {
            z_speed as f32
        } else {
            return base;
        };
        let n = self.flown(ticks);
        let rise = (vz0 * n - z_acc as f32 * n * (n - 1.0) / 2.0) / 1024.0;
        (base as f32 + rise).max(0.0).round() as i32
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum MissileOp {
    New(NewMissile),
    End { mid: u32, at: Vec2, reason: EndReason },
    /// A missile of `skill_id` hit something here and flies on.
    Pierce { skill_id: u16, at: Vec2 },
    /// The player was moved to this map; missiles of another map are dropped.
    Warp(i32),
}

impl MissileOp {
    /// Reads `mnew <mid> <caster> <skill> <lv> <x> <y> <vx> <vy> <move_kind> <delay> <life> <arg>`
    /// or `mend <mid> <x> <y> <hit|expire|gone>` or `mhit <skill> <x> <y> srv`.
    pub(crate) fn parse(parts: &[&str]) -> Option<Self> {
        let num = |i: usize| parts.get(i)?.parse::<f32>().ok().filter(|v| v.is_finite());
        match *parts.first()? {
            "mnew" => Some(Self::New(NewMissile {
                mid: parts.get(1)?.parse().ok()?,
                caster: parts.get(2)?.parse().ok()?,
                skill_id: parts.get(3)?.parse().ok()?,
                start: Vec2::new(num(5)?, num(6)?),
                vel: Vec2::new(num(7)?, num(8)?),
                move_kind: parts.get(9)?.parse().ok()?,
                delay: num(10)?.max(0.0),
                life: num(11)?.max(0.0),
                arg: parts.get(12)?.parse().ok()?,
            })),
            "mend" => Some(Self::End {
                mid: parts.get(1)?.parse().ok()?,
                at: Vec2::new(num(2)?, num(3)?),
                reason: match *parts.get(4)? {
                    "hit" => EndReason::Hit,
                    "expire" => EndReason::Expire,
                    "gone" => EndReason::Gone,
                    _ => return None,
                },
            }),
            "mhit" if parts.get(4) == Some(&"srv") => Some(Self::Pierce {
                skill_id: parts.get(1)?.parse().ok()?,
                at: Vec2::new(num(2)?, num(3)?),
            }),
            _ => None,
        }
    }
}

#[derive(Component)]
pub(crate) struct ServerMissile {
    new: NewMissile,
    /// Seconds since the `mnew` line.
    t: f32,
    flying: bool,
    /// Where a `MOVE_FOLLOW` missile is, and its velocity.
    pos: Vec2,
    vel: Vec2,
    /// Optional companion layer (`AnimFileB2`) entity synced with the main sprite.
    back: Option<Entity>,
}

/// Selects the per-direction frame index for a flying missile sprite.
/// Supports `SubLoop`/`SubStart`/`SubStop` (e.g. Thiên Nhẫn `138` Thôi Sơn Điền Hải M55
/// and `379` Ma Viêm Tại Thiên M185): plays `0..sub_start` once, then loops `[sub_start, sub_stop]`.
pub(crate) fn select_fly_frame(
    flown: f32,
    def: &MissleDef,
    per_dir: usize,
    ticks: f32,
    new: &NewMissile,
) -> usize {
    if per_dir <= 1 {
        return 0;
    }
    if !def.loop_play {
        return new.frame_once(ticks, per_dir);
    }
    let step = (flown / def.fly_info.interval.max(1) as f32) as usize;
    if def.sub_loop && def.sub_stop >= def.sub_start && def.sub_start < per_dir {
        let end = def.sub_stop.min(per_dir - 1);
        if step < def.sub_start {
            step
        } else {
            let span = (end - def.sub_start) + 1;
            def.sub_start + (step - def.sub_start) % span
        }
    } else {
        step % per_dir
    }
}

impl ServerMissile {
    /// Flies `ticks` ticks towards `target`, or straight on without one.
    fn follow(&mut self, ticks: f32, target: Option<Vec2>) {
        let speed = self.new.vel.length();
        let mut step = speed * ticks;
        if let Some(to) = target.map(|t| t - self.pos).filter(|d| d.length() > 1.0) {
            self.vel = to.normalize() * speed;
            step = step.min(to.length());
        }
        self.pos += self.vel.normalize_or_zero() * step;
    }
}

/// Applies the queued lines in order, then moves and draws every live missile.
#[allow(clippy::too_many_arguments)]
pub(crate) fn tick_server_missiles(
    mut commands: Commands,
    time: Res<Time>,
    form: Res<Form>,
    files: Res<Files>,
    skills: Res<SkillCatalog>,
    missles: Res<MissleCatalog>,
    audio: Res<Audio>,
    mut remote: ResMut<RemotePlayers>,
    mut cache: ResMut<AnimCache>,
    mut images: ResMut<Assets<Image>>,
    mut map: Local<Option<i32>>,
    // By `mid`: the entity and its skill.
    mut live: Local<std::collections::HashMap<u32, (Entity, u16)>>,
    npcs: Query<&NpcMark>,
    player_q: Query<&crate::Player>,
    mut missiles: Query<(&mut Transform, &mut Sprite, &mut Visibility, &mut ServerMissile)>,
    mut back_layers: Query<(&mut Transform, &mut Sprite, &mut Visibility), Without<ServerMissile>>,
) {
    if !form.in_game {
        // Lines that come with the reply to `enter` wait here until the game starts.
        if map.take().is_some() {
            // The return to the login screen may have removed them already.
            for (_, (e, _)) in live.drain() {
                if let Ok((_, _, _, m)) = missiles.get(e) {
                    if let Some(b) = m.back {
                        commands.entity(b).try_despawn();
                    }
                }
                commands.entity(e).try_despawn();
            }
            remote.missile_ops.clear();
        }
        return;
    }
    if map.is_none() {
        *map = form.spawn.map(|s| s.0);
    }

    // Many missiles can start or hit in one frame (a trap blast has 16, or 3 wall missiles of
    // Phá Thiên Trảm `326` hitting the same target): one sound and one burst per cell is enough.
    let mut sounds = std::collections::BTreeSet::new();
    let mut impact_cells = std::collections::HashSet::<(&str, i32, i32)>::new();
    let burst_cell = |at: Vec2| ((at.x / 32.0).round() as i32, (at.y / 32.0).round() as i32);
    for op in std::mem::take(&mut remote.missile_ops) {
        match op {
            MissileOp::New(new) => {
                let mut back = None;
                if let Some(def) = missles.for_skill(&skills, new.skill_id) {
                    if !def.start_spr.is_empty() {
                        spawn_impact_burst(
                            &mut commands,
                            &files,
                            &def.start_spr,
                            def.start_info,
                            new.start,
                            def.height,
                        );
                    }
                    if !def.fly_b_spr.is_empty() {
                        back = Some(
                            commands
                                .spawn((
                                    Sprite::default(),
                                    bevy::sprite::Anchor::TOP_LEFT,
                                    Transform::default(),
                                    Visibility::Hidden,
                                ))
                                .id(),
                        );
                    }
                    sounds.insert(def.start_snd.as_str());
                }
                let e = commands
                    .spawn((
                        Sprite::default(),
                        bevy::sprite::Anchor::TOP_LEFT,
                        Transform::default(),
                        Visibility::Hidden,
                        ServerMissile { new, t: 0.0, flying: false, pos: new.start, vel: new.vel, back },
                    ))
                    .id();
                if let Some((old, _)) = live.insert(new.mid, (e, new.skill_id)) {
                    if let Ok((_, _, _, m)) = missiles.get(old) {
                        if let Some(b) = m.back {
                            commands.entity(b).try_despawn();
                        }
                    }
                    commands.entity(old).despawn();
                }
            }
            MissileOp::End { mid, at, reason } => {
                let Some((e, skill_id)) = live.remove(&mid) else { continue };
                let end_state = missiles.get(e).ok().map(|(_, _, _, m)| (m.new, m.t, m.back));
                if let Some((_, _, Some(b))) = end_state {
                    commands.entity(b).try_despawn();
                }
                commands.entity(e).despawn();
                let Some(def) = missles.for_skill(&skills, skill_id) else { continue };
                let end_height = end_state
                    .map(|(nm, t, _)| nm.height(t * GAME_FPS, def.height, def.z_speed, def.z_acc))
                    .unwrap_or(def.height);
                let effect = match reason {
                    EndReason::Gone => None,
                    EndReason::Hit => collide_effect(def).or_else(|| vanish_effect(def)),
                    // Original JX1 (`KMissle::OnVanish`): `AnimFile4` (`collide_spr`) only plays on
                    // actual hits (`EndReason::Hit` / `MissileOp::Pierce`), never on `Expire` when
                    // `AnimFile3` (`vanish_spr`) is empty (prevents 326 Đao 90 spawning 3 missed
                    // slashes or 327 Thương 90 doubling its hit burst on expire).
                    EndReason::Expire => vanish_effect(def),
                };
                if let Some((spr, info, snd)) = effect {
                    let (cx, cy) = burst_cell(at);
                    if impact_cells.insert((spr, cx, cy)) {
                        spawn_impact_burst(&mut commands, &files, spr, info, at, end_height);
                        if spr == def.vanish_spr.as_str() && !def.vanish_b_spr.is_empty() {
                            spawn_impact_burst(&mut commands, &files, &def.vanish_b_spr, info, at, end_height);
                        }
                    }
                    sounds.insert(snd);
                }
            }
            MissileOp::Pierce { skill_id, at } => {
                let Some(def) = missles.for_skill(&skills, skill_id) else { continue };
                if let Some((spr, info, _)) = collide_effect(def) {
                    let (cx, cy) = burst_cell(at);
                    if impact_cells.insert((spr, cx, cy)) {
                        spawn_impact_burst(&mut commands, &files, spr, info, at, def.height);
                    }
                }
                sounds.insert(&def.collide_snd);
            }
            MissileOp::Warp(to) => {
                if map.replace(to) != Some(to) {
                    for (_, (e, _)) in live.drain() {
                        if let Ok((_, _, _, m)) = missiles.get(e) {
                            if let Some(b) = m.back {
                                commands.entity(b).try_despawn();
                            }
                        }
                        commands.entity(e).despawn();
                    }
                }
            }
        }
    }

    let dt = time.delta_secs();
    live.retain(|_, (e, _)| {
        // An entity spawned in this frame is drawn from the next frame on.
        let Ok((mut tf, mut sp, mut vis, mut m)) = missiles.get_mut(*e) else { return true };
        m.t += dt;
        let ticks = m.t * GAME_FPS;
        let flown = ticks - m.new.delay;
        if flown < 0.0 {
            return true;
        }
        if flown > m.new.life + LOST_AFTER_SECS * GAME_FPS {
            if let Some(b) = m.back {
                commands.entity(b).try_despawn();
            }
            commands.entity(*e).despawn();
            return false;
        }
        if flown >= m.new.life {
            // Stop drawing once local flight time ends so a late `mend` never freezes the sprite
            // at the edge of its range; keep the entity briefly in case `mend` plays a burst.
            *vis = Visibility::Hidden;
            if let Some(b) = m.back {
                if let Ok((_, _, mut bvis)) = back_layers.get_mut(b) {
                    *bvis = Visibility::Hidden;
                }
            }
            return true;
        }
        let (mut at, mut heading) = (m.new.position(ticks), m.new.heading(ticks));
        if m.new.move_kind == MOVE_CIRCLE {
            let caster_pos = if m.new.arg > 0 {
                let cid = m.new.caster;
                if cid == crate::fnv1a_acct(&form.account) {
                    player_q.single().ok().map(|p| p.pos)
                } else {
                    remote
                        .render_positions
                        .get(&cid)
                        .or_else(|| remote.positions.get(&cid))
                        .copied()
                }
            } else {
                None
            };
            (at, heading) = m.new.orbit(ticks, caster_pos);
        } else if m.new.move_kind == MOVE_FOLLOW {
            let step = m.new.flown(ticks) - m.new.flown(ticks - dt * GAME_FPS);
            let id = m.new.arg;
            let target = if id > 0 {
                npcs.iter()
                    .find(|n| n.id as i64 == id && n.action != NpcAction::Dead)
                    .map(|n| n.render_pos)
            } else if id < 0 {
                let pid = (-id) as u32;
                if pid == crate::fnv1a_acct(&form.account) {
                    player_q.single().ok().map(|p| p.pos)
                } else if !remote.dead.contains(&pid) {
                    remote
                        .render_positions
                        .get(&pid)
                        .or_else(|| remote.positions.get(&pid))
                        .copied()
                } else {
                    None
                }
            } else {
                None
            };
            m.follow(step, target);
            (at, heading) = (m.pos, m.vel);
        }
        let Some(def) = missles.for_skill(&skills, m.new.skill_id) else { return true };
        if !m.flying {
            m.flying = true;
            sounds.insert(def.fly_snd.as_str());
        }
        let Some(spr) = files.spr(&def.fly_spr) else { return true };
        let dirs = (spr.directions as usize).max(1);
        let per_dir = (spr.frames.len() / dirs).max(1);
        let frame = select_fly_frame(flown, def, per_dir, ticks, &m.new);
        let dir = dir_from_screen(heading.x, heading.y * 0.5, dirs);
        let height = m.new.height(ticks, def.height, def.z_speed, def.z_acc);
        position_spr_effect(
            &files,
            &mut cache,
            &mut images,
            &def.fly_spr,
            dir * per_dir + frame,
            at,
            height,
            0.05,
            &mut tf,
            &mut sp,
            &mut vis,
        );
        if let Some(b) = m.back {
            if let Ok((mut btf, mut bsp, mut bvis)) = back_layers.get_mut(b) {
                position_spr_effect(
                    &files,
                    &mut cache,
                    &mut images,
                    &def.fly_b_spr,
                    dir * per_dir + frame,
                    at,
                    height,
                    0.04,
                    &mut btf,
                    &mut bsp,
                    &mut bvis,
                );
            }
        }
        true
    });
    for snd in sounds {
        audio.play_skill_sfx(snd);
    }
}

type Effect<'a> = (&'a str, AnimInfo, &'a str);

fn collide_effect(def: &MissleDef) -> Option<Effect<'_>> {
    (!def.collide_spr.is_empty())
        .then_some((def.collide_spr.as_str(), def.collide_info, def.collide_snd.as_str()))
}

/// A blast such as 352 names its own sprite here without frame data: that is no effect.
fn vanish_effect(def: &MissleDef) -> Option<Effect<'_>> {
    (!def.vanish_spr.is_empty() && def.vanish_info.total_frames > 0)
        .then_some((def.vanish_spr.as_str(), def.vanish_info, def.vanish_snd.as_str()))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn parse(line: &str) -> Option<MissileOp> {
        MissileOp::parse(&line.split_whitespace().collect::<Vec<_>>())
    }

    #[test]
    fn reads_mnew_and_mend_afwf() {
        let Some(MissileOp::New(m)) = parse("mnew 7 99 339 11 600 1040 29.50 -3.25 1 5 16 0") else {
            panic!("mnew");
        };
        assert_eq!((m.mid, m.skill_id, m.move_kind), (7, 339, 1));
        assert_eq!((m.start, m.vel), (Vec2::new(600.0, 1040.0), Vec2::new(29.5, -3.25)));
        assert_eq!((m.delay, m.life), (5.0, 16.0));
        for (word, reason) in
            [("hit", EndReason::Hit), ("expire", EndReason::Expire), ("gone", EndReason::Gone)]
        {
            let want = MissileOp::End { mid: 7, at: Vec2::new(10.0, 20.0), reason };
            assert_eq!(parse(&format!("mend 7 10 20 {word}")), Some(want));
        }
        let pierce = MissileOp::Pierce { skill_id: 339, at: Vec2::new(10.0, 20.0) };
        assert_eq!(parse("mhit 339 10 20 srv"), Some(pierce));
        assert_eq!(parse("mhit 141 10 20"), None, "other skills keep the old path");
        for bad in ["mnew 7 99 339", "mnew 7 99 339 11 600 1040 NaN 0 1 5 16 0", "mend 7 10 20 what"] {
            assert_eq!(parse(bad), None, "{bad}");
        }
    }

    #[test]
    fn a_straight_missile_moves_by_time_and_stops_at_its_life_afwf() {
        let Some(MissileOp::New(m)) = parse("mnew 7 99 339 11 600 1040 30 0 1 5 16 0") else {
            panic!("mnew");
        };
        assert_eq!(m.position(0.0), Vec2::new(600.0, 1040.0));
        assert_eq!(m.position(5.0), Vec2::new(600.0, 1040.0));
        assert_eq!(m.position(13.0), Vec2::new(840.0, 1040.0));
        assert_eq!(m.position(21.0), Vec2::new(1080.0, 1040.0));
        assert_eq!(m.position(40.0), Vec2::new(1080.0, 1040.0));
    }

    fn new(line: &str) -> NewMissile {
        let Some(MissileOp::New(m)) = parse(line) else { panic!("{line}") };
        m
    }

    #[test]
    fn a_rollback_missile_turns_halfway_and_comes_back_e93c() {
        let m = new("mnew 7 99 342 20 600 1040 32 0 100 5 32 0");
        assert_eq!(m.position(5.0), Vec2::new(600.0, 1040.0));
        assert_eq!(m.position(21.0), Vec2::new(600.0 + 16.0 * 32.0, 1040.0));
        assert_eq!(m.position(29.0), Vec2::new(600.0 + 8.0 * 32.0, 1040.0));
        assert_eq!(m.position(37.0), Vec2::new(600.0, 1040.0));
        assert_eq!((m.heading(20.0).x, m.heading(22.0).x), (32.0, -32.0));
    }

    #[test]
    fn an_arc_starts_low_peaks_halfway_and_lands_at_the_target_e93c() {
        // 400 px at speed 16 is 25 ticks: (25 - 1) * 5120 / 2.
        let m = new("mnew 7 99 45 20 600 1040 16 0 7 0 60 61440");
        assert_eq!(m.height(0.0, 10, 10240, 5120), 10);
        let peak = m.height(12.5, 10, 10240, 5120);
        assert!(peak > 300 && peak > m.height(6.0, 10, 10240, 5120) && peak > m.height(19.0, 10, 10240, 5120));
        assert_eq!(m.height(25.0, 10, 10240, 5120), 10);
        assert_eq!(m.position(25.0), Vec2::new(1000.0, 1040.0));
        assert_eq!(m.height(30.0, 10, 10240, 5120), 0, "never below the ground");
    }

    #[test]
    fn a_sky_drop_falls_to_the_ground_using_z_speed_and_z_acc() {
        // Thiên Ngoại Lưu Tinh (362, M171): MoveKind=0, Height=320, Zspeed=-40960, Zacc=1024, LifeTime=14.
        let m = new("mnew 9 99 362 20 600 1040 0 0 0 0 14 0");
        assert_eq!(m.height(0.0, 320, -40960, 1024), 320);
        let mid = m.height(4.0, 320, -40960, 1024);
        assert!(mid > 100 && mid < 200, "mid-fall height should be ~154, got {mid}");
        assert_eq!(m.height(8.0, 320, -40960, 1024), 0, "hits the ground before end of life");
        assert_eq!(m.height(14.0, 320, -40960, 1024), 0, "stays on ground at explode");
    }

    #[test]
    fn a_homing_missile_follows_its_target_e93c() {
        let new = new("mnew 7 99 58 20 0 0 16 0 5 0 36 3");
        let mut m = ServerMissile { new, t: 0.0, flying: true, pos: new.start, vel: new.vel, back: None };
        m.follow(2.0, Some(Vec2::new(0.0, 100.0)));
        assert_eq!(m.pos, Vec2::new(0.0, 32.0));
        m.follow(100.0, Some(Vec2::new(0.0, 100.0)));
        assert_eq!(m.pos, Vec2::new(0.0, 100.0), "does not fly past it");
        m.follow(1.0, None);
        assert_eq!(m.pos, Vec2::new(0.0, 116.0), "straight on without a target");
    }

    #[test]
    fn a_sprite_that_plays_once_uses_the_whole_flight_r5mj() {
        let m = new("mnew 7 99 54 20 600 1040 0 0 0 5 39 0");
        assert_eq!(m.frame_once(5.0, 40), 0);
        assert_eq!(m.frame_once(24.5, 40), 20);
        assert_eq!(m.frame_once(60.0, 40), 39);
    }

    #[test]
    fn a_homing_missile_parses_negative_player_target_and_follows() {
        let new = new("mnew 15 745 357 20 0 0 24 0 5 5 24 -123456");
        assert_eq!(new.move_kind, MOVE_FOLLOW);
        assert_eq!(new.arg, -123456);
        let mut m = ServerMissile { new, t: 0.0, flying: true, pos: new.start, vel: new.vel, back: None };
        m.follow(2.0, Some(Vec2::new(0.0, 120.0)));
        assert_eq!(m.pos, Vec2::new(0.0, 48.0));
        m.follow(10.0, Some(Vec2::new(0.0, 120.0)));
        assert_eq!(m.pos, Vec2::new(0.0, 120.0));
    }

    #[test]
    fn reads_cuiyan_linear_and_stationary_mnew_ue7r() {
        let m336 = new("mnew 11 99 336 20 600 1040 32.00 0.00 1 10 24 0");
        assert_eq!(m336.skill_id, 336);
        assert_eq!(m336.position(10.0), Vec2::new(600.0, 1040.0));
        assert_eq!(m336.position(15.0), Vec2::new(760.0, 1040.0));
        let m338 = new("mnew 12 99 338 11 700 1040 0.00 0.00 0 2 15 0");
        assert_eq!(m338.skill_id, 338);
        assert_eq!(m338.position(20.0), Vec2::new(700.0, 1040.0));
        assert_eq!(
            parse("mend 11 760 1040 hit"),
            Some(MissileOp::End { mid: 11, at: Vec2::new(760.0, 1040.0), reason: EndReason::Hit })
        );
    }

    #[test]
    fn a_circle_missile_orbits_live_caster_and_fixed_center() {
        // Ngũ Độc 384 (MoveKind=3, RelativePosType=2, M190 Speed=20 -> r=70):
        // fixed step = 2π/64 rad/tick, starts right at caster/anchor (no jump by r).
        let m = new("mnew 21 555 384 20 1000 1000 20.00 0.00 3 5 24 70");
        assert_eq!((m.caster, m.move_kind, m.arg), (555, MOVE_CIRCLE, 70));
        let (p0, _) = m.orbit(5.0, Some(Vec2::new(1000.0, 1000.0)));
        assert!((p0 - Vec2::new(1000.0, 1000.0)).length() < 1e-3, "starts at caster: {p0}");
        // Caster moves to (1200, 1100); after 16 ticks (1/4 turn = 90°), offset = (-70, +70).
        let moved = Vec2::new(1200.0, 1100.0);
        let (p16, h16) = m.orbit(21.0, Some(moved));
        assert!((p16 - (moved + Vec2::new(-70.0, 70.0))).length() < 1e-2, "1/4 turn arc from live caster: {p16}");
        assert!(h16.length() > 1.0);

        // Fixed-center circle (arg < 0): stays anchored at self.start regardless of caster movement.
        let fixed = new("mnew 22 555 384 20 1048 1000 20.00 0.00 3 0 24 -70");
        let (pf0, _) = fixed.orbit(0.0, Some(Vec2::new(9999.0, 9999.0)));
        assert!((pf0 - Vec2::new(1048.0, 1000.0)).length() < 1e-3);
        let (pf16, _) = fixed.orbit(16.0, Some(Vec2::new(9999.0, 9999.0)));
        assert!((pf16 - Vec2::new(978.0, 1070.0)).length() < 1e-2, "fixed anchor ignores caster move: {pf16}");
    }

    #[test]
    fn a_stand_missile_stays_at_start_even_with_nonzero_vel() {
        // Thiếu Lâm 14 (Hàng Long Bất Vũ, missile 66): MoveKind=0 with Speed=20 in missles.txt.
        let m = new("mnew 9 1 14 20 1000 1000 20.00 0.00 0 5 15 0");
        assert_eq!(m.move_kind, MOVE_STAND);
        assert_eq!(m.position(0.0), Vec2::new(1000.0, 1000.0));
        assert_eq!(m.position(10.0), Vec2::new(1000.0, 1000.0));
        assert_eq!(m.position(20.0), Vec2::new(1000.0, 1000.0));
    }

    #[test]
    fn a_helix_missile_spirals_outward_from_start() {
        // Vòng tròn hoa hồng (688-691, missiles 261/262): MoveKind=4.
        let m = new("mnew 30 1 688 1 1000 1000 10.00 0.00 4 0 100 0");
        assert_eq!(m.move_kind, MOVE_HELIX);
        let p0 = m.position(0.0);
        let p10 = m.position(10.0);
        let p20 = m.position(20.0);
        assert!(p10.distance(m.start) > p0.distance(m.start));
        assert!(p20.distance(m.start) > p10.distance(m.start));
    }

    #[test]
    fn reads_cuiyan_105_grid_skydrop_and_337_382_131() {
        // 105 Vũ Đả Lê Hoa: 4x4 CastZone grid spaced 32 px apart, sky-drop from height=450 with z_acc=1024.
        let mut grid = Vec::new();
        for row in 0..4 {
            for col in 0..4 {
                let mid = 100 + row * 4 + col;
                let x = 936 + col * 32;
                let y = 936 + row * 32;
                let line = format!("mnew {mid} 77 105 20 {x} {y} 0.00 0.00 1 0 30 0");
                let m = new(&line);
                assert_eq!(m.skill_id, 105);
                grid.push((m.start.x as i32, m.start.y as i32, m));
            }
        }
        assert_eq!(grid.len(), 16);
        let mut xs: Vec<i32> = grid.iter().map(|(x, _, _)| *x).collect();
        let mut ys: Vec<i32> = grid.iter().map(|(_, y, _)| *y).collect();
        xs.sort_unstable();
        xs.dedup();
        ys.sort_unstable();
        ys.dedup();
        assert_eq!(xs, vec![936, 968, 1000, 1032]);
        assert_eq!(ys, vec![936, 968, 1000, 1032]);
        let h0 = grid[0].2.height(0.0, 450, 0, 1024);
        let h15 = grid[0].2.height(15.0, 450, 0, 1024);
        let h30 = grid[0].2.height(30.0, 450, 0, 1024);
        let h31 = grid[0].2.height(31.0, 450, 0, 1024);
        assert_eq!(h0, 450);
        assert!(h15 < h0 && h15 > h30, "mid sky-drop height={h15}");
        assert_eq!(h30, 15, "450 - 30*29/2 = 15");
        assert_eq!(h31, h30, "flown clamps at life=30");

        // 337 Băng Tâm Tiên Tử (linear) + 382 Băng Tâm Tuyết Liên (stationary).
        let m337 = new("mnew 201 77 337 20 1000 1000 32.00 0.00 1 0 16 0");
        assert_eq!(m337.skill_id, 337);
        assert_eq!(m337.position(5.0), Vec2::new(1160.0, 1000.0));
        assert_eq!(
            parse("mend 201 1512 1000 expire"),
            Some(MissileOp::End { mid: 201, at: Vec2::new(1512.0, 1000.0), reason: EndReason::Expire })
        );
        let m382 = new("mnew 202 77 382 20 1160 1000 0.00 0.00 0 0 22 0");
        assert_eq!(m382.skill_id, 382);
        assert_eq!(m382.position(13.0), Vec2::new(1160.0, 1000.0));
        assert_eq!(
            parse("mend 202 1160 1000 expire"),
            Some(MissileOp::End { mid: 202, at: Vec2::new(1160.0, 1000.0), reason: EndReason::Expire })
        );
    }

    #[test]
    fn sub_loop_plays_intro_once_then_loops_range() {
        // Thiên Nhẫn 138 Thôi Sơn Điền Hải (M55): AnimFileInfo2=31,1,2, SubLoop=1, SubStart=20, SubStop=30.
        let def = MissleDef {
            loop_play: true,
            sub_loop: true,
            sub_start: 20,
            sub_stop: 30,
            fly_info: AnimInfo { total_frames: 31, dirs: 1, interval: 2 },
            ..Default::default()
        };
        let m = new("mnew 55 1 138 20 1000 1000 0 0 0 10 120 0");
        assert_eq!(select_fly_frame(0.0, &def, 31, 0.0, &m), 0);
        assert_eq!(select_fly_frame(38.0, &def, 31, 38.0, &m), 19);
        assert_eq!(select_fly_frame(40.0, &def, 31, 40.0, &m), 20);
        assert_eq!(select_fly_frame(60.0, &def, 31, 60.0, &m), 30);
        assert_eq!(select_fly_frame(62.0, &def, 31, 62.0, &m), 20);
        assert_eq!(select_fly_frame(64.0, &def, 31, 64.0, &m), 21);
    }
}
