pub mod astar;
pub mod bidirectional;
pub mod dijkstra;
pub mod workspace;

use serde::{Deserialize, Serialize};

use crate::algo::astar::astar_with_workspace;
use crate::algo::bidirectional::bidirectional_dijkstra_with_workspace;
use crate::algo::dijkstra::dijkstra_with_workspace;
use crate::algo::workspace::{with_thread_workspace, SearchWorkspace};
use crate::graph::CsrGraph;
use crate::profile::CostProfile;
use crate::types::NodeId;

/// Shortest-path algorithm selector supported by Wayforge.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AlgorithmKind {
    Dijkstra,
    #[serde(rename = "astar")]
    AStar,
    #[serde(rename = "bidirectional")]
    BidirectionalDijkstra,
}

impl AlgorithmKind {
    /// Returns all supported routing algorithms in canonical comparison order.
    pub const ALL: [AlgorithmKind; 3] = [
        AlgorithmKind::Dijkstra,
        AlgorithmKind::AStar,
        AlgorithmKind::BidirectionalDijkstra,
    ];

    /// Canonical identifier string.
    #[inline]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Dijkstra => "dijkstra",
            Self::AStar => "astar",
            Self::BidirectionalDijkstra => "bidirectional",
        }
    }

    /// Human-readable display label.
    #[inline]
    pub const fn display_name(self) -> &'static str {
        match self {
            Self::Dijkstra => "Dijkstra",
            Self::AStar => "A* (Haversine)",
            Self::BidirectionalDijkstra => "Bidirectional Dijkstra",
        }
    }
}

/// Configuration flags for a single route computation.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct RouteQueryOptions {
    pub profile: CostProfile,
    pub collect_explored: bool,
    pub max_explored_coords: usize,
}

impl Default for RouteQueryOptions {
    fn default() -> Self {
        Self {
            profile: CostProfile::FastestTime,
            collect_explored: false,
            max_explored_coords: 50_000,
        }
    }
}

/// Detailed output returned by a shortest-path query.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct RouteResult {
    pub algorithm: AlgorithmKind,
    pub path_nodes: Vec<NodeId>,
    pub total_cost: f64,
    pub total_distance_m: f64,
    pub estimated_time_s: f64,
    pub nodes_explored: usize,
    pub explored_nodes: Vec<NodeId>,
    pub latency_us: u64,
    pub latency_ns: u128,
}

/// Computes an optimal route using the calling thread's zero-allocation [`SearchWorkspace`].
pub fn find_route(
    graph: &CsrGraph,
    source: NodeId,
    target: NodeId,
    algorithm: AlgorithmKind,
    options: &RouteQueryOptions,
) -> Option<RouteResult> {
    with_thread_workspace(|ws| {
        find_route_with_workspace(graph, source, target, algorithm, options, ws)
    })
}

/// Computes an optimal route using an explicit caller-provided [`SearchWorkspace`].
pub fn find_route_with_workspace(
    graph: &CsrGraph,
    source: NodeId,
    target: NodeId,
    algorithm: AlgorithmKind,
    options: &RouteQueryOptions,
    ws: &mut SearchWorkspace,
) -> Option<RouteResult> {
    match algorithm {
        AlgorithmKind::Dijkstra => dijkstra_with_workspace(graph, source, target, options, ws),
        AlgorithmKind::AStar => astar_with_workspace(graph, source, target, options, ws),
        AlgorithmKind::BidirectionalDijkstra => {
            bidirectional_dijkstra_with_workspace(graph, source, target, options, ws)
        }
    }
}
