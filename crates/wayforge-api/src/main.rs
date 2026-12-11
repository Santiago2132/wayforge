use std::net::SocketAddr;
use std::path::PathBuf;
use std::sync::Arc;

use clap::Parser;
use tracing_subscriber::{layer::SubscriberExt, util::SubscriberInitExt};
use wayforge_api::{build_router, AppState};
use wayforge_core::{
    generate_urban_network, load_osm_pbf_from_path, OsmIngestOptions, UrbanConfig,
};

#[derive(Debug, Parser)]
#[command(
    name = "wayforge-api",
    version,
    about = "Wayforge Geospatial Routing REST API"
)]
struct Cli {
    /// Interface address to bind
    #[arg(long, env = "WAYFORGE_HOST", default_value = "127.0.0.1")]
    host: String,

    /// TCP port to listen on
    #[arg(long, env = "WAYFORGE_PORT", default_value_t = 3000)]
    port: u16,

    /// Optional path to an OpenStreetMap .osm.pbf extract; uses Quickstart Metro when omitted
    #[arg(long, env = "WAYFORGE_OSM_PBF")]
    osm_pbf: Option<PathBuf>,
}

#[tokio::main]
async fn main() {
    tracing_subscriber::registry()
        .with(
            tracing_subscriber::EnvFilter::try_from_default_env()
                .unwrap_or_else(|_| "wayforge_api=info,tower_http=info".into()),
        )
        .with(tracing_subscriber::fmt::layer())
        .init();

    let cli = Cli::parse();

    let (graph, report, presets) = match cli.osm_pbf {
        Some(ref path) => {
            tracing::info!(path = %path.display(), "Ingesting OpenStreetMap PBF road network...");
            load_osm_pbf_from_path(path, &OsmIngestOptions::default())
                .expect("Failed to ingest .osm.pbf file")
        }
        None => {
            tracing::info!("Booting Quickstart Mode synthetic metropolitan road network...");
            generate_urban_network(&UrbanConfig::quickstart_metro())
        }
    };

    tracing::info!(
        dataset = %report.dataset_name,
        nodes = graph.node_count(),
        edges = graph.edge_count(),
        ram_bytes = graph.estimated_memory_bytes(),
        load_ms = (report.load_time_us as f64) / 1000.0,
        "Wayforge graph ready"
    );

    let state = Arc::new(AppState::new(graph, report, presets));
    let app = build_router(state);

    let addr: SocketAddr = format!("{}:{}", cli.host, cli.port)
        .parse()
        .expect("Invalid bind host/port");
    let listener = tokio::net::TcpListener::bind(addr)
        .await
        .expect("Failed to bind TCP listener");

    tracing::info!("Listening on http://{addr}");

    axum::serve(listener, app)
        .with_graceful_shutdown(shutdown_signal())
        .await
        .expect("Server terminated with error");
}

async fn shutdown_signal() {
    let _ = tokio::signal::ctrl_c().await;
    tracing::info!("Shutdown signal received, draining connections...");
}
