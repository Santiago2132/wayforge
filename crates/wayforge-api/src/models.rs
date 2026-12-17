use serde::{Deserialize, Serialize};
use wayforge_core::{AlgorithmKind, BoundingBox, Coord, CostProfile, DatasetSource, PresetRoute};

#[derive(Debug, Serialize)]
pub struct HealthResponse {
    pub status: &'static str,
    pub service: &'static str,
    pub version: &'static str,
    pub uptime_seconds: u64,
}

#[derive(Debug, Serialize)]
pub struct AlgorithmDescriptor {
    pub id: &'static str,
    pub name: &'static str,
}

use crate::state::RegionDescriptor;

#[derive(Debug, Serialize)]
pub struct StatsResponse {
    pub active_region_id: String,
    pub nodes: usize,
    pub edges: usize,
    pub estimated_memory_bytes: usize,
    pub estimated_memory_human: String,
    pub graph_load_time_ms: f64,
    pub graph_load_time_us: u64,
    pub dataset_name: String,
    pub dataset_source: DatasetSource,
    pub bounding_box: BoundingBox,
    pub active_algorithms: Vec<AlgorithmDescriptor>,
    pub cost_profiles: Vec<&'static str>,
    pub presets: Vec<PresetRoute>,
}

#[derive(Debug, Serialize)]
pub struct RegionsResponse {
    pub active_region_id: String,
    pub regions: Vec<RegionDescriptor>,
}

#[derive(Debug, Deserialize)]
pub struct SelectRegionRequest {
    pub region_id: String,
}

#[derive(Debug, Deserialize)]
pub struct LoadAreaRequest {
    pub center: Coord,
    pub label: Option<String>,
}

#[derive(Debug, Deserialize)]
pub struct GraphPreviewQuery {
    pub max_edges: Option<usize>,
}

#[derive(Debug, Serialize)]
pub struct PreviewEdge {
    pub source: u32,
    pub target: u32,
    pub from: [f64; 2],
    pub to: [f64; 2],
    pub road_class: &'static str,
    pub speed_kmh: f32,
    pub traffic_factor: f32,
    pub oneway: bool,
}

#[derive(Debug, Serialize)]
pub struct GraphPreviewResponse {
    pub bounding_box: BoundingBox,
    pub total_nodes: usize,
    pub total_edges: usize,
    pub sampled_edges: usize,
    pub edges: Vec<PreviewEdge>,
    pub presets: Vec<PresetRoute>,
}

#[derive(Debug, Clone, Copy, Deserialize, Serialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum ProfileKind {
    ShortestDistance,
    #[default]
    FastestTime,
    SimulatedTraffic,
}

#[derive(Debug, Clone, Copy, Deserialize, Default)]
pub struct TrafficConfig {
    pub congestion_multiplier: Option<f64>,
    pub highway_penalty: Option<f64>,
    pub residential_penalty: Option<f64>,
}

impl TrafficConfig {
    pub fn into_profile(self, kind: ProfileKind) -> CostProfile {
        match kind {
            ProfileKind::ShortestDistance => CostProfile::ShortestDistance,
            ProfileKind::FastestTime => CostProfile::FastestTime,
            ProfileKind::SimulatedTraffic => CostProfile::SimulatedTraffic {
                congestion_multiplier: self.congestion_multiplier.unwrap_or(1.35).max(1.0),
                highway_penalty: self.highway_penalty.unwrap_or(1.25).max(1.0),
                residential_penalty: self.residential_penalty.unwrap_or(1.0).max(1.0),
            },
        }
    }
}

#[derive(Debug, Deserialize)]
pub struct RouteRequest {
    pub start: Option<Coord>,
    pub end: Option<Coord>,
    pub source_node: Option<u32>,
    pub target_node: Option<u32>,
    pub algorithm: Option<AlgorithmKind>,
    pub profile: Option<ProfileKind>,
    pub traffic_config: Option<TrafficConfig>,
    pub include_explored: Option<bool>,
}

#[derive(Debug, Deserialize)]
pub struct CompareRequest {
    pub start: Option<Coord>,
    pub end: Option<Coord>,
    pub source_node: Option<u32>,
    pub target_node: Option<u32>,
    pub profile: Option<ProfileKind>,
    pub traffic_config: Option<TrafficConfig>,
    pub include_explored: Option<bool>,
}

#[derive(Debug, Clone, Serialize)]
pub struct SnappedEndpoint {
    pub node_id: u32,
    pub coord: Coord,
    pub snap_distance_m: f64,
}

#[derive(Debug, Serialize)]
pub struct RouteResponse {
    pub algorithm: &'static str,
    pub algorithm_label: &'static str,
    pub profile: &'static str,
    pub cost_unit: &'static str,
    pub source: SnappedEndpoint,
    pub target: SnappedEndpoint,
    pub total_distance_m: f64,
    pub estimated_time_s: f64,
    pub total_cost: f64,
    pub path_node_count: usize,
    pub nodes_explored: usize,
    pub explored_pct: f64,
    pub latency_us: u64,
    pub latency_ns: u128,
    pub geojson: serde_json::Value,
    pub explored_coords: Vec<[f64; 2]>,
}

#[derive(Debug, Serialize)]
pub struct AlgorithmComparisonEntry {
    pub algorithm: &'static str,
    pub algorithm_label: &'static str,
    pub nodes_explored: usize,
    pub explored_pct: f64,
    pub explored_reduction_pct: f64,
    pub latency_us: u64,
    pub latency_ns: u128,
    pub speedup_vs_dijkstra: f64,
    pub total_cost: f64,
    pub total_distance_m: f64,
    pub estimated_time_s: f64,
    pub explored_coords: Vec<[f64; 2]>,
}

#[derive(Debug, Serialize)]
pub struct CompareResponse {
    pub profile: &'static str,
    pub cost_unit: &'static str,
    pub source: SnappedEndpoint,
    pub target: SnappedEndpoint,
    pub optimal_cost_verified: bool,
    pub total_distance_m: f64,
    pub estimated_time_s: f64,
    pub total_cost: f64,
    pub path_node_count: usize,
    pub geojson: serde_json::Value,
    pub comparisons: Vec<AlgorithmComparisonEntry>,
}
