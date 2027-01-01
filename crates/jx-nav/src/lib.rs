//! Navigation primitives shared by client and server:
//! - `world_graph`: dimension-agnostic zone/portal routing and trip tracking.
//! - `grid2d` (feature `jx-region-grid`, default ON): JX 2D obstacle grid (`_region_c.dat`) & A*.

pub use glam;
pub mod world_graph;

#[cfg(feature = "jx-region-grid")]
pub mod grid2d;
#[cfg(feature = "jx-region-grid")]
pub use grid2d::{
    cell_center, scene_to_cell, ObstacleMap, LONG_PATH_BUDGET, LONG_PATH_DIST,
    LONG_PATH_H_WEIGHT_X10, SHORT_PATH_BUDGET,
};
