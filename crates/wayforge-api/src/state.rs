use std::collections::HashMap;
use std::sync::{Arc, RwLock};
use std::time::Instant;

use serde::Serialize;
use wayforge_core::{
    generate_urban_network, Coord, CsrGraph, IngestReport, PresetRoute, UrbanConfig,
};

use crate::overpass::fetch_osm_region_graph;

/// Metadata for a selectable country/city metropolitan graph.
#[derive(Debug, Clone, Serialize)]
pub struct RegionDescriptor {
    pub id: &'static str,
    pub country_code: &'static str,
    pub country_name: &'static str,
    pub city_name: &'static str,
    pub subtitle: &'static str,
    pub center: Coord,
    pub grid_size: usize,
    #[serde(skip_serializing)]
    pub seed: u64,
}

/// Returns the built-in catalog of selectable countries and cities, featuring Colombia first.
pub fn built_in_regions() -> Vec<RegionDescriptor> {
    vec![
        RegionDescriptor {
            id: "co-medellin",
            country_code: "CO",
            country_name: "Colombia",
            city_name: "Medellín",
            subtitle: "Valle de Aburrá · Red Metropolitana",
            center: Coord::new(6.2442, -75.5812),
            grid_size: 72,
            seed: 0x5741_5946_4F52_4745,
        },
        RegionDescriptor {
            id: "co-bogota",
            country_code: "CO",
            country_name: "Colombia",
            city_name: "Bogotá",
            subtitle: "Sabana de Bogotá · Red Capital",
            center: Coord::new(4.7110, -74.0721),
            grid_size: 76,
            seed: 0x434F_424F_474F_5441,
        },
        RegionDescriptor {
            id: "co-cali",
            country_code: "CO",
            country_name: "Colombia",
            city_name: "Cali",
            subtitle: "Valle del Cauca · Corredor Urbano",
            center: Coord::new(3.4516, -76.5320),
            grid_size: 68,
            seed: 0x434F_4341_4C49_0001,
        },
        RegionDescriptor {
            id: "co-cartagena",
            country_code: "CO",
            country_name: "Colombia",
            city_name: "Cartagena",
            subtitle: "Caribe Colombiano · Red Costera",
            center: Coord::new(10.3910, -75.4794),
            grid_size: 64,
            seed: 0x434F_4354_4700_0002,
        },
        RegionDescriptor {
            id: "us-nyc",
            country_code: "US",
            country_name: "Estados Unidos",
            city_name: "New York",
            subtitle: "Manhattan & Outer Boroughs",
            center: Coord::new(40.7128, -74.0060),
            grid_size: 74,
            seed: 0x5553_4E59_4300_0001,
        },
        RegionDescriptor {
            id: "es-madrid",
            country_code: "ES",
            country_name: "España",
            city_name: "Madrid",
            subtitle: "Comunidad de Madrid · M-30",
            center: Coord::new(40.4168, -3.7038),
            grid_size: 72,
            seed: 0x4553_4D41_4400_0001,
        },
        RegionDescriptor {
            id: "mx-cdmx",
            country_code: "MX",
            country_name: "México",
            city_name: "Ciudad de México",
            subtitle: "Valle de México · Periférico",
            center: Coord::new(19.4326, -99.1332),
            grid_size: 74,
            seed: 0x4D58_4344_4D58_0001,
        },
        RegionDescriptor {
            id: "br-saopaulo",
            country_code: "BR",
            country_name: "Brasil",
            city_name: "São Paulo",
            subtitle: "Região Metropolitana · Marginal",
            center: Coord::new(-23.5505, -46.6333),
            grid_size: 74,
            seed: 0x4252_5350_0000_0001,
        },
        RegionDescriptor {
            id: "fr-paris",
            country_code: "FR",
            country_name: "Francia",
            city_name: "París",
            subtitle: "Île-de-France · Périphérique",
            center: Coord::new(48.8566, 2.3522),
            grid_size: 70,
            seed: 0x4652_5041_5200_0001,
        },
        RegionDescriptor {
            id: "gb-london",
            country_code: "GB",
            country_name: "Reino Unido",
            city_name: "Londres",
            subtitle: "Greater London · Thames Corridor",
            center: Coord::new(51.5072, -0.1276),
            grid_size: 72,
            seed: 0x4742_4C4F_4E00_0001,
        },
        RegionDescriptor {
            id: "jp-tokyo",
            country_code: "JP",
            country_name: "Japón",
            city_name: "Tokio",
            subtitle: "Kanto · Shuto Expressway",
            center: Coord::new(35.6762, 139.6503),
            grid_size: 74,
            seed: 0x4A50_5459_4F00_0001,
        },
    ]
}

/// Active routing graph and telemetry stored inside [`AppState`].
#[derive(Debug)]
pub struct ActiveDataset {
    pub region_id: String,
    pub graph: CsrGraph,
    pub report: IngestReport,
    pub presets: Vec<PresetRoute>,
}

/// Shared routing engine state held across all Axum worker threads.
/// Supports hot-swapping between country/city road networks via [`AppState::select_region_async`],
/// fetching real OpenStreetMap roads from Overpass with in-memory caching and procedural fallback.
#[derive(Debug)]
pub struct AppState {
    pub dataset: RwLock<Arc<ActiveDataset>>,
    pub cache: RwLock<HashMap<String, Arc<ActiveDataset>>>,
    pub regions: Vec<RegionDescriptor>,
    pub started_at: Instant,
}

impl AppState {
    /// Creates an [`AppState`] from a loaded graph, ingestion telemetry, and preset routes.
    pub fn new(graph: CsrGraph, report: IngestReport, presets: Vec<PresetRoute>) -> Self {
        let initial = Arc::new(ActiveDataset {
            region_id: "co-medellin".to_string(),
            graph,
            report,
            presets,
        });
        let mut cache = HashMap::new();
        cache.insert("co-medellin".to_string(), Arc::clone(&initial));
        Self {
            dataset: RwLock::new(initial),
            cache: RwLock::new(cache),
            regions: built_in_regions(),
            started_at: Instant::now(),
        }
    }

    /// Switches the active road network to one of the built-in country/city regions.
    /// Fetches real OpenStreetMap streets via Overpass (cached in memory), falling back
    /// to the procedural generator only if Overpass is unreachable.
    pub async fn select_region_async(&self, region_id: &str) -> Result<(), String> {
        let region = self
            .regions
            .iter()
            .find(|r| r.id == region_id)
            .cloned()
            .ok_or_else(|| format!("Unknown region_id '{region_id}'"))?;

        // Fast path: return cached region immediately
        if let Ok(cache_guard) = self.cache.read() {
            if let Some(cached) = cache_guard.get(region_id) {
                let mut ds_guard = self
                    .dataset
                    .write()
                    .map_err(|_| "State lock poisoned".to_string())?;
                *ds_guard = Arc::clone(cached);
                return Ok(());
            }
        }

        // Fetch real OpenStreetMap road network from Overpass
        let (graph, report, presets) = match fetch_osm_region_graph(&region).await {
            Ok(osm_data) => {
                tracing::info!(
                    region = %region.id,
                    nodes = osm_data.0.node_count(),
                    edges = osm_data.0.edge_count(),
                    "Loaded real OpenStreetMap road network via Overpass"
                );
                osm_data
            }
            Err(err) => {
                tracing::warn!(
                    region = %region.id,
                    error = %err,
                    "Overpass fetch failed; falling back to synthetic metropolitan network"
                );
                let config = UrbanConfig {
                    grid_size: region.grid_size,
                    center: region.center,
                    seed: region.seed,
                    name: format!(
                        "{}, {} (Fallback {}x{})",
                        region.city_name, region.country_name, region.grid_size, region.grid_size
                    ),
                };
                generate_urban_network(&config)
            }
        };

        let next = Arc::new(ActiveDataset {
            region_id: region.id.to_string(),
            graph,
            report,
            presets,
        });

        if let Ok(mut cache_guard) = self.cache.write() {
            cache_guard.insert(region.id.to_string(), Arc::clone(&next));
        }

        let mut ds_guard = self
            .dataset
            .write()
            .map_err(|_| "State lock poisoned".to_string())?;
        *ds_guard = next;
        Ok(())
    }
}
