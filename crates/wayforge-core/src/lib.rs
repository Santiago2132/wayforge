//! Wayforge core geospatial graph and routing engine.
//!
//! Provides a double-ended Compressed Sparse Row (`CsrGraph`), spatial bucket snapping,
//! generation-stamped zero-allocation `SearchWorkspace`, optimal routing via
//! Dijkstra, A* (admissible Haversine heuristic), and Bidirectional Dijkstra,
//! plus streaming OpenStreetMap `.osm.pbf` ingestion and a Quickstart Metro generator.

pub mod algo;
pub mod error;
pub mod geo;
pub mod graph;
pub mod ingest;
pub mod profile;
pub mod types;

pub use algo::workspace::{with_thread_workspace, SearchWorkspace};
pub use algo::{
    find_route, find_route_with_workspace, AlgorithmKind, RouteQueryOptions, RouteResult,
};
pub use error::WayforgeError;
pub use geo::{haversine_meters, EARTH_RADIUS_M};
pub use graph::{CsrGraph, GraphBuilder};
pub use ingest::{
    generate_urban_network, load_osm_pbf_from_bytes, load_osm_pbf_from_path, DatasetSource,
    IngestReport, OsmIngestOptions, UrbanConfig,
};
pub use profile::CostProfile;
pub use types::{BoundingBox, Coord, EdgeData, NodeId, NodeRecord, PresetRoute, RoadClass};
