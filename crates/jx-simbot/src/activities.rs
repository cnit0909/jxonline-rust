//! SHXT activity planners for Simbot (Tống Kim Sơ/Trung/Cao, Phong Lăng Độ, Săn Boss Hoàng Kim).

use crate::config::{GoldenBossConfig, PldConfig, TongKimConfig};

/// Tống Kim battlefield tiers (SHXT level brackets).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TongKimTier {
    /// Sơ cấp: levels 40..=59.
    So,
    /// Trung cấp: levels 60..=79.
    Trung,
    /// Cao cấp: levels 80+.
    Cao,
}

impl TongKimTier {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::So => "so",
            Self::Trung => "trung",
            Self::Cao => "cao",
        }
    }

    pub fn parse(s: &str) -> Option<Self> {
        match s.trim().to_ascii_lowercase().as_str() {
            "so" | "low" => Some(Self::So),
            "trung" | "mid" => Some(Self::Trung),
            "cao" | "high" => Some(Self::Cao),
            _ => None,
        }
    }

    pub fn matches_level(self, level: i32) -> bool {
        match self {
            Self::So => (40..=59).contains(&level),
            Self::Trung => (60..=79).contains(&level),
            Self::Cao => level >= 80,
        }
    }
}

/// Tống Kim faction assignment.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TongKimSide {
    Tong,
    Kim,
}

/// Assign eligible bots in `tier` to Tống/Kim sides.
///
/// When `cfg.auto_balance_vs_players` is `true`, each bot joins the side with fewer total
/// participants (real players + already assigned bots), maintaining `|tong - kim| <= 1`
/// whenever enough bots are available. Respects `cfg.max_bots_per_side`.
pub fn plan_tongkim_assignments(
    cfg: &TongKimConfig,
    real_tong: usize,
    real_kim: usize,
    eligible_bots: &[(String, i32)],
    tier: TongKimTier,
) -> Vec<(String, TongKimSide)> {
    if !cfg.enabled || !cfg.tiers.iter().any(|t| TongKimTier::parse(t) == Some(tier)) {
        return Vec::new();
    }
    let mut bots_tong = 0usize;
    let mut bots_kim = 0usize;
    let mut out = Vec::new();

    for (name, level) in eligible_bots {
        if !tier.matches_level(*level) {
            continue;
        }
        let tong_full = bots_tong >= cfg.max_bots_per_side;
        let kim_full = bots_kim >= cfg.max_bots_per_side;
        if tong_full && kim_full {
            break;
        }
        let side = if tong_full {
            TongKimSide::Kim
        } else if kim_full {
            TongKimSide::Tong
        } else if cfg.auto_balance_vs_players {
            let total_tong = real_tong + bots_tong;
            let total_kim = real_kim + bots_kim;
            if total_tong <= total_kim {
                TongKimSide::Tong
            } else {
                TongKimSide::Kim
            }
        } else if bots_tong <= bots_kim {
            TongKimSide::Tong
        } else {
            TongKimSide::Kim
        };
        match side {
            TongKimSide::Tong => bots_tong += 1,
            TongKimSide::Kim => bots_kim += 1,
        }
        out.push((name.clone(), side));
    }
    out
}

/// Select up to `cfg.max_bots` bots for a Phong Lăng Độ boat wave.
pub fn plan_pld_wave(cfg: &PldConfig, eligible_bots: &[String]) -> Vec<String> {
    if !cfg.enabled {
        return Vec::new();
    }
    eligible_bots.iter().take(cfg.max_bots).cloned().collect()
}

/// Group eligible bots into raid parties (size `cfg.party_size`) for Golden Boss hunting.
pub fn plan_boss_raid_parties(
    cfg: &GoldenBossConfig,
    is_major: bool,
    eligible_bots: &[String],
) -> Vec<Vec<String>> {
    if !cfg.enabled || (is_major && !cfg.major) || (!is_major && !cfg.minor) {
        return Vec::new();
    }
    let party_size = cfg.party_size.max(1);
    eligible_bots
        .chunks(party_size)
        .map(|chunk| chunk.to_vec())
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tongkim_tier_brackets() {
        assert!(TongKimTier::So.matches_level(40));
        assert!(TongKimTier::So.matches_level(59));
        assert!(!TongKimTier::So.matches_level(60));
        assert!(TongKimTier::Trung.matches_level(60));
        assert!(TongKimTier::Trung.matches_level(79));
        assert!(TongKimTier::Cao.matches_level(80));
        assert!(TongKimTier::Cao.matches_level(120));
    }

    #[test]
    fn tongkim_auto_balance_keeps_diff_at_most_one() {
        let cfg = TongKimConfig {
            enabled: true,
            tiers: vec!["so".into(), "trung".into(), "cao".into()],
            auto_balance_vs_players: true,
            max_bots_per_side: 10,
        };
        let bots: Vec<(String, i32)> = (0..8).map(|i| (format!("bot{i}"), 90)).collect();
        // Skewed real players: 5 Tong vs 1 Kim
        let plan = plan_tongkim_assignments(&cfg, 5, 1, &bots, TongKimTier::Cao);
        let b_tong = plan.iter().filter(|(_, s)| *s == TongKimSide::Tong).count();
        let b_kim = plan.iter().filter(|(_, s)| *s == TongKimSide::Kim).count();
        assert_eq!(b_tong, 2);
        assert_eq!(b_kim, 6);
        let diff = (5 + b_tong).abs_diff(1 + b_kim);
        assert!(diff <= 1, "diff={diff}");
    }

    #[test]
    fn tongkim_respects_max_bots_per_side_and_level_filter() {
        let cfg = TongKimConfig {
            enabled: true,
            tiers: vec!["so".into()],
            auto_balance_vs_players: true,
            max_bots_per_side: 2,
        };
        let bots = vec![
            ("b1".into(), 50),
            ("b2".into(), 55),
            ("high".into(), 95),
            ("b3".into(), 45),
            ("b4".into(), 48),
            ("b5".into(), 52),
        ];
        let plan = plan_tongkim_assignments(&cfg, 0, 0, &bots, TongKimTier::So);
        assert_eq!(plan.len(), 4);
        assert!(plan.iter().all(|(n, _)| n != "high"));
    }

    #[test]
    fn pld_and_golden_boss_planners() {
        let pld = PldConfig { enabled: true, max_bots: 3 };
        let bots: Vec<String> = (0..5).map(|i| format!("bot{i}")).collect();
        assert_eq!(plan_pld_wave(&pld, &bots).len(), 3);
        assert!(plan_pld_wave(&PldConfig { enabled: false, max_bots: 3 }, &bots).is_empty());

        let boss = GoldenBossConfig {
            enabled: true,
            minor: true,
            major: false,
            party_size: 2,
        };
        assert!(plan_boss_raid_parties(&boss, true, &bots).is_empty());
        let parties = plan_boss_raid_parties(&boss, false, &bots);
        assert_eq!(parties.len(), 3);
        assert_eq!(parties[0].len(), 2);
        assert_eq!(parties[2].len(), 1);
    }
}
