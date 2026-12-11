use crate::geo::haversine_meters;
use crate::graph::CsrGraph;
use crate::types::{Coord, EdgeData, RoadClass};
use serde::{Deserialize, Serialize};

/// Edge weighting strategy evaluated during shortest-path search.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize, Default)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum CostProfile {
    /// Minimizes physical path length in meters.
    ShortestDistance,
    /// Minimizes free-flow travel time in seconds (`distance_m / (max_speed_kmh / 3.6)`).
    #[default]
    FastestTime,
    /// Minimizes congested travel time in seconds using per-edge traffic factors and
    /// configurable corridor penalties (all multipliers clamped to `>= 1.0` to preserve
    /// heuristic admissibility).
    SimulatedTraffic {
        congestion_multiplier: f64,
        highway_penalty: f64,
        residential_penalty: f64,
    },
}

impl CostProfile {
    /// Default urban rush-hour traffic simulation profile.
    pub const fn default_traffic() -> Self {
        Self::SimulatedTraffic {
            congestion_multiplier: 1.35,
            highway_penalty: 1.25,
            residential_penalty: 1.0,
        }
    }

    /// Evaluates the non-negative traversal cost for `edge`.
    #[inline]
    pub fn edge_cost(&self, edge: &EdgeData) -> f64 {
        match *self {
            Self::ShortestDistance => edge.distance_m.max(0.0) as f64,
            Self::FastestTime => edge.free_flow_time_s(),
            Self::SimulatedTraffic {
                congestion_multiplier,
                highway_penalty,
                residential_penalty,
            } => {
                let base_s = edge.free_flow_time_s();
                let edge_traffic = (edge.traffic_factor as f64).max(1.0);
                let global_congestion = congestion_multiplier.max(1.0);
                let class_penalty = match edge.road_class {
                    RoadClass::Motorway | RoadClass::Trunk | RoadClass::Primary => {
                        highway_penalty.max(1.0)
                    }
                    RoadClass::Residential | RoadClass::Service => residential_penalty.max(1.0),
                    RoadClass::Secondary | RoadClass::Tertiary => 1.0,
                };
                base_s * edge_traffic * global_congestion * class_penalty
            }
        }
    }

    /// Admissible and consistent geometric heuristic `h(u, target)` in the unit of `self`.
    ///
    /// - For `ShortestDistance`: great-circle Haversine meters.
    /// - For time-based profiles: `haversine_meters(u, target) / graph.max_speed_mps()`.
    ///   Since every edge has `speed <= graph.max_speed_mps()` and traffic multipliers
    ///   are clamped `>= 1.0`, `h(u, target)` never overestimates true optimal cost.
    #[inline]
    pub fn heuristic(&self, graph: &CsrGraph, from: Coord, target: Coord) -> f64 {
        let dist_m = haversine_meters(from, target);
        match *self {
            Self::ShortestDistance => dist_m,
            Self::FastestTime | Self::SimulatedTraffic { .. } => dist_m / graph.max_speed_mps(),
        }
    }

    /// Human-readable unit label for returned total cost values.
    #[inline]
    pub const fn cost_unit(&self) -> &'static str {
        match self {
            Self::ShortestDistance => "meters",
            Self::FastestTime | Self::SimulatedTraffic { .. } => "seconds",
        }
    }

    /// Canonical profile identifier string.
    #[inline]
    pub const fn as_str(&self) -> &'static str {
        match self {
            Self::ShortestDistance => "shortest_distance",
            Self::FastestTime => "fastest_time",
            Self::SimulatedTraffic { .. } => "simulated_traffic",
        }
    }
}
