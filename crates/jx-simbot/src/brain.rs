//! Decisions for bot PvP. The server remains responsible for validating every action.

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PkRole {
    Melee,
    Ranged,
    Support,
}

/// Lower scores are preferred. Support and injured enemies are valuable targets.
pub fn target_score(hp_percent: i64, support: bool, distance: f64) -> f64 {
    hp_percent.clamp(0, 100) as f64 + distance / 30.0 - if support { 25.0 } else { 0.0 }
}

/// Ranged fighters retreat when the enemy enters the inner half of their attack range.
pub fn should_kite(role: PkRole, distance: f64, range: f64) -> bool {
    role == PkRole::Ranged && range > 160.0 && distance < range * 0.5
}

/// Rotate curse, damage and aura, skipping unavailable or cooling-down actions.
pub fn next_phase(start: usize, available: [bool; 3]) -> Option<usize> {
    (0..3).map(|n| (start + n) % 3).find(|&i| available[i])
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn target_priority_and_kiting() {
        assert!(target_score(40, true, 100.0) < target_score(40, false, 100.0));
        assert!(target_score(10, false, 100.0) < target_score(90, false, 100.0));
        assert!(should_kite(PkRole::Ranged, 80.0, 300.0));
        assert!(!should_kite(PkRole::Melee, 80.0, 300.0));
        assert!(!should_kite(PkRole::Ranged, 180.0, 300.0));
    }

    #[test]
    fn rotation_skips_unavailable_skills() {
        assert_eq!(next_phase(0, [true, true, true]), Some(0));
        assert_eq!(next_phase(1, [true, false, true]), Some(2));
        assert_eq!(next_phase(2, [true, true, false]), Some(0));
        assert_eq!(next_phase(0, [false; 3]), None);
    }
}
