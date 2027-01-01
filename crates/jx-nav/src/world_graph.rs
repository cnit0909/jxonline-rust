//! Cross-map travel graph shared between Auto (`#683`) and Simbot (`#661`).
//!
//! Represents map transitions as real player actions (walking into a trap, talking to Xa Phu
//! and selecting a destination, or using a Town Portal) with explicit silver budgets and
//! Dijkstra routing that never exceeds `max_silver`.

use std::cmp::Reverse;
use std::collections::{BinaryHeap, HashMap};

pub const MAX_BLOCKED_ATTEMPTS: u8 = 3;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum MapEdgeKind {
    /// Walk into a map transition trap on the current map.
    Trap { x: i32, y: i32 },
    /// Talk to Xa Phu NPC and select a destination dialogue option.
    XaPhu { npc_name: String, option_idx: u8 },
    /// Use a Town Portal (Thổ Địa Phù) to return to the bound town.
    Portal,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MapEdge {
    pub from: i32,
    pub to: i32,
    pub cost_silver: i32,
    /// Relative travel time/distance weight (lower is faster).
    pub hop_weight: u32,
    pub kind: MapEdgeKind,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WorldRoute {
    pub edges: Vec<MapEdge>,
    pub total_silver: i32,
    pub total_weight: u32,
}

#[derive(Clone, Debug, Default)]
pub struct WorldGraph {
    adj: HashMap<i32, Vec<MapEdge>>,
}

impl WorldGraph {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn add_edge(&mut self, edge: MapEdge) {
        self.adj.entry(edge.from).or_default().push(edge);
    }

    pub fn edges_from(&self, map_id: i32) -> &[MapEdge] {
        self.adj.get(&map_id).map(Vec::as_slice).unwrap_or(&[])
    }

    /// Finds the cheapest/fastest route from `from` to `to` whose total silver cost
    /// does not exceed `max_silver`. Minimizes `(total_weight, total_silver)` so fast
    /// Xa Phu routes are preferred when affordable, and free trap routes are picked when
    /// budget is tight.
    pub fn find_route(&self, from: i32, to: i32, max_silver: i32) -> Option<WorldRoute> {
        if from == to {
            return Some(WorldRoute {
                edges: Vec::new(),
                total_silver: 0,
                total_weight: 0,
            });
        }
        let budget = max_silver.max(0);
        // State: (weight, silver, map_id)
        let mut heap: BinaryHeap<Reverse<(u32, i32, i32)>> = BinaryHeap::new();
        let mut best: HashMap<(i32, i32), u32> = HashMap::new();
        let mut parent: HashMap<(i32, i32), (i32, i32, MapEdge)> = HashMap::new();

        heap.push(Reverse((0, 0, from)));
        best.insert((from, 0), 0);

        let mut goal_state: Option<(i32, i32, u32)> = None;

        while let Some(Reverse((w, silver, cur))) = heap.pop() {
            if cur == to {
                goal_state = Some((cur, silver, w));
                break;
            }
            if best.get(&(cur, silver)).is_some_and(|&bw| w > bw) {
                continue;
            }
            for edge in self.edges_from(cur) {
                let next_silver = silver.saturating_add(edge.cost_silver.max(0));
                if next_silver > budget {
                    continue;
                }
                let next_w = w.saturating_add(edge.hop_weight.max(1));
                let key = (edge.to, next_silver);
                if best.get(&key).is_none_or(|&bw| next_w < bw) {
                    best.insert(key, next_w);
                    parent.insert(key, (cur, silver, edge.clone()));
                    heap.push(Reverse((next_w, next_silver, edge.to)));
                }
            }
        }

        let (mut cur, mut silver, total_weight) = goal_state?;
        let total_silver = silver;
        let mut edges = Vec::new();
        while cur != from || silver != 0 {
            let (p_map, p_silver, edge) = parent.remove(&(cur, silver))?;
            edges.push(edge);
            cur = p_map;
            silver = p_silver;
        }
        edges.reverse();
        Some(WorldRoute {
            edges,
            total_silver,
            total_weight,
        })
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TripStatus {
    InProgress,
    Arrived,
    FailedBlocked,
    Cancelled,
}

/// Runtime tracker for an active cross-map trip.
#[derive(Clone, Debug)]
pub struct TripTracker {
    pub route: WorldRoute,
    pub leg_idx: usize,
    pub blocked_count: u8,
    pub status: TripStatus,
}

impl TripTracker {
    pub fn new(route: WorldRoute) -> Self {
        let status = if route.edges.is_empty() {
            TripStatus::Arrived
        } else {
            TripStatus::InProgress
        };
        Self {
            route,
            leg_idx: 0,
            blocked_count: 0,
            status,
        }
    }

    pub fn current_edge(&self) -> Option<&MapEdge> {
        if self.status != TripStatus::InProgress {
            return None;
        }
        self.route.edges.get(self.leg_idx)
    }

    /// Call whenever the player arrives on `map_id`.
    pub fn on_map_changed(&mut self, map_id: i32) -> TripStatus {
        if self.status != TripStatus::InProgress {
            return self.status;
        }
        if let Some(edge) = self.route.edges.get(self.leg_idx) {
            if edge.to == map_id {
                self.leg_idx += 1;
                self.blocked_count = 0;
                if self.leg_idx >= self.route.edges.len() {
                    self.status = TripStatus::Arrived;
                }
            }
        }
        self.status
    }

    /// Record a failed/blocked leg attempt. Stops after `MAX_BLOCKED_ATTEMPTS` (3).
    pub fn report_blocked(&mut self) -> TripStatus {
        if self.status != TripStatus::InProgress {
            return self.status;
        }
        self.blocked_count = self.blocked_count.saturating_add(1);
        if self.blocked_count >= MAX_BLOCKED_ATTEMPTS {
            self.status = TripStatus::FailedBlocked;
        }
        self.status
    }

    /// Cancel the active trip when the player manually moves.
    pub fn cancel_by_player(&mut self) -> TripStatus {
        self.status = TripStatus::Cancelled;
        self.status
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample_graph() -> WorldGraph {
        let mut g = WorldGraph::new();
        // Fast paid Xa Phu: 53 -> 1 (cost 500, weight 1)
        g.add_edge(MapEdge {
            from: 53,
            to: 1,
            cost_silver: 500,
            hop_weight: 1,
            kind: MapEdgeKind::XaPhu {
                npc_name: "Xa Phu".into(),
                option_idx: 0,
            },
        });
        // Slower free walk via traps: 53 -> 2 -> 1 (cost 0, weight 10)
        g.add_edge(MapEdge {
            from: 53,
            to: 2,
            cost_silver: 0,
            hop_weight: 5,
            kind: MapEdgeKind::Trap { x: 100, y: 200 },
        });
        g.add_edge(MapEdge {
            from: 2,
            to: 1,
            cost_silver: 0,
            hop_weight: 5,
            kind: MapEdgeKind::Trap { x: 300, y: 400 },
        });
        g
    }

    #[test]
    fn route_respects_silver_budget_and_prefers_faster_affordable_path() {
        let g = sample_graph();

        // Enough silver -> takes fast Xa Phu route
        let fast = g.find_route(53, 1, 1000).unwrap();
        assert_eq!(fast.total_silver, 500);
        assert_eq!(fast.edges.len(), 1);
        assert!(matches!(fast.edges[0].kind, MapEdgeKind::XaPhu { .. }));

        // Tight budget (200 < 500) -> automatically falls back to free trap route
        let free = g.find_route(53, 1, 200).unwrap();
        assert_eq!(free.total_silver, 0);
        assert_eq!(free.edges.len(), 2);
        assert_eq!(free.total_weight, 10);

        // Unreachable map -> None
        assert!(g.find_route(53, 999, 10_000).is_none());
    }

    #[test]
    fn trip_tracker_stops_after_3_blocks_advances_and_cancels() {
        let g = sample_graph();
        let route = g.find_route(53, 1, 0).unwrap();

        let mut trip = TripTracker::new(route.clone());
        assert_eq!(trip.report_blocked(), TripStatus::InProgress);
        assert_eq!(trip.report_blocked(), TripStatus::InProgress);
        assert_eq!(trip.report_blocked(), TripStatus::FailedBlocked);
        assert!(trip.current_edge().is_none());

        let mut trip2 = TripTracker::new(route.clone());
        assert_eq!(trip2.on_map_changed(2), TripStatus::InProgress);
        assert_eq!(trip2.on_map_changed(1), TripStatus::Arrived);

        let mut trip3 = TripTracker::new(route);
        assert_eq!(trip3.cancel_by_player(), TripStatus::Cancelled);
        assert!(trip3.current_edge().is_none());
    }
}
