use thiserror::Error;

/// Errors returned by graph construction, OpenStreetMap ingestion, or routing queries.
#[derive(Debug, Error)]
pub enum WayforgeError {
    /// I/O error while reading an OSM PBF file or stream.
    #[error("I/O error: {0}")]
    Io(#[from] std::io::Error),

    /// Error reported by the underlying `osmpbf` decoder.
    #[error("OSM PBF decode error: {0}")]
    OsmPbf(String),

    /// The graph contains no routable nodes or edges.
    #[error("Graph is empty or contains no routable edges: {0}")]
    EmptyGraph(String),

    /// Invalid configuration or query parameter.
    #[error("Invalid parameter: {0}")]
    InvalidInput(String),
}
