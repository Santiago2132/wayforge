pub mod osm;
pub mod synthetic;

use serde::{Deserialize, Serialize};

pub use osm::{load_osm_pbf_from_bytes, load_osm_pbf_from_path, OsmIngestOptions};
pub use synthetic::{generate_urban_network, UrbanConfig};

/// Origin of the loaded road network graph.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DatasetSource {
    SyntheticMetro,
    OpenStreetMapPbf,
}

/// Summary telemetry produced when building or ingesting a graph.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct IngestReport {
    pub dataset_name: String,
    pub source: DatasetSource,
    pub raw_nodes: usize,
    pub raw_edges: usize,
    pub final_nodes: usize,
    pub final_edges: usize,
    pub load_time_us: u64,
}
