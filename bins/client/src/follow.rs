//! Local follow state. Positions and distances use scene coordinates.
use bevy::prelude::Vec2;

const STOP_DISTANCE: f32 = 140.0;
const RESUME_DISTANCE: f32 = 220.0;

#[derive(Default, Debug)]
pub struct Follow {
    target: Option<u32>,
    moving: bool,
}

impl Follow {
    pub fn start(&mut self, target: u32) {
        self.target = Some(target);
        self.moving = false;
    }

    pub fn target(&self) -> Option<u32> {
        self.target
    }

    pub fn cancel(&mut self) -> bool {
        let active = self.target.take().is_some();
        self.moving = false;
        active
    }

    /// Keep the current movement decision between the stop and resume distances.
    pub fn goal(&mut self, pos: Vec2, target_pos: Option<Vec2>, dead: bool) -> Option<Vec2> {
        let Some(goal) = target_pos.filter(|_| !dead && self.target.is_some()) else {
            self.cancel();
            return None;
        };
        let distance = pos.distance(goal);
        if distance <= STOP_DISTANCE {
            self.moving = false;
        } else if distance >= RESUME_DISTANCE {
            self.moving = true;
        }
        self.moving.then_some(goal)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn follows_stops_and_resumes_without_oscillating() {
        let mut follow = Follow::default();
        follow.start(7);
        let pos = Vec2::ZERO;
        assert_eq!(follow.goal(pos, Some(Vec2::new(250.0, 0.0)), false), Some(Vec2::new(250.0, 0.0)));
        assert!(follow.goal(pos, Some(Vec2::new(180.0, 0.0)), false).is_some());
        assert!(follow.goal(pos, Some(Vec2::new(140.0, 0.0)), false).is_none());
        assert!(follow.goal(pos, Some(Vec2::new(180.0, 0.0)), false).is_none());
        assert!(follow.goal(pos, Some(Vec2::new(220.0, 0.0)), false).is_some());
    }

    #[test]
    fn leaving_dying_and_manual_cancel_end_follow() {
        let mut follow = Follow::default();
        follow.start(7);
        assert!(follow.goal(Vec2::ZERO, None, false).is_none());
        assert_eq!(follow.target(), None);
        follow.start(8);
        assert!(follow.goal(Vec2::ZERO, Some(Vec2::ONE), true).is_none());
        assert_eq!(follow.target(), None);
        follow.start(9);
        assert!(follow.cancel());
        assert!(!follow.cancel());
    }
}
