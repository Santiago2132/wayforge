use std::time::Instant;

use wayforge_core::{CsrGraph, IngestReport, PresetRoute};

/// Immutable shared routing engine state held across all Axum worker threads.
#[derive(Debug)]
pub struct AppState {
    pub graph: CsrGraph,
    pub report: IngestReport,
    pub presets: Vec<PresetRoute>,
    pub started_at: Instant,
}

impl AppState {
    /// Creates an [`AppState`] from a loaded graph, ingestion telemetry, and preset routes.
    pub fn new(graph: CsrGraph, report: IngestReport, presets: Vec<PresetRoute>) -> Self {
        Self {
            graph,
            report,
            presets,
            started_at: Instant::now(),
        }
    }
}
