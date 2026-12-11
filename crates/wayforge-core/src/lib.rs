//! Wayforge core geospatial graph and routing engine.
//!
//! Provides a double-ended Compressed Sparse Row (`CsrGraph`), spatial bucket snapping,
//! generation-stamped zero-allocation `SearchWorkspace`, and optimal routing via
//! Dijkstra, A* (admissible Haversine heuristic), and Bidirectional Dijkstra.

pub mod algo;
pub mod error;
pub mod geo;
pub mod graph;
pub mod profile;
pub mod types;

pub use algo::workspace::{with_thread_workspace, SearchWorkspace};
pub use algo::{
    find_route, find_route_with_workspace, AlgorithmKind, RouteQueryOptions, RouteResult,
};
pub use error::WayforgeError;
pub use geo::{haversine_meters, EARTH_RADIUS_M};
pub use graph::{CsrGraph, GraphBuilder};
pub use profile::CostProfile;
pub use types::{BoundingBox, Coord, EdgeData, NodeId, NodeRecord, PresetRoute, RoadClass};
