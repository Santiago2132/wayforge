use std::collections::{HashMap, HashSet};
use std::io::Cursor;
use std::path::Path;
use std::time::Instant;

use osmpbf::{Element, ElementReader};

use crate::error::WayforgeError;
use crate::graph::{CsrGraph, GraphBuilder};
use crate::ingest::synthetic::build_default_presets;
use crate::ingest::{DatasetSource, IngestReport};
use crate::types::{Coord, NodeId, PresetRoute, RoadClass};

/// Configuration flags for OpenStreetMap `.osm.pbf` road network ingestion.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OsmIngestOptions {
    /// Retain only the largest strongly connected component (recommended for routing).
    pub keep_largest_scc: bool,
    /// Optional human-readable dataset label override.
    pub dataset_name: Option<String>,
}

impl Default for OsmIngestOptions {
    fn default() -> Self {
        Self {
            keep_largest_scc: true,
            dataset_name: None,
        }
    }
}

#[derive(Debug, Clone)]
struct ParsedWay {
    node_refs: Vec<i64>,
    road_class: RoadClass,
    max_speed_kmh: f32,
    direction: OnewayMode,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum OnewayMode {
    Bidirectional,
    ForwardOnly,
    ReverseOnly,
}

/// Streams a real OpenStreetMap `.osm.pbf` file from disk using two low-memory passes.
pub fn load_osm_pbf_from_path(
    path: impl AsRef<Path>,
    options: &OsmIngestOptions,
) -> Result<(CsrGraph, IngestReport, Vec<PresetRoute>), WayforgeError> {
    let path_ref = path.as_ref();
    let t0 = Instant::now();

    let reader1 =
        ElementReader::from_path(path_ref).map_err(|e| WayforgeError::OsmPbf(e.to_string()))?;
    let (ways, needed_nodes) = collect_ways_and_refs(reader1)?;

    let reader2 =
        ElementReader::from_path(path_ref).map_err(|e| WayforgeError::OsmPbf(e.to_string()))?;
    let coords = collect_node_coords(reader2, &needed_nodes)?;

    let name = options.dataset_name.clone().unwrap_or_else(|| {
        path_ref
            .file_name()
            .and_then(|s| s.to_str())
            .unwrap_or("osm-extract.osm.pbf")
            .to_string()
    });

    finalize_osm_graph(ways, coords, name, options.keep_largest_scc, t0)
}

/// Parses an OpenStreetMap `.osm.pbf` payload from an in-memory byte slice.
pub fn load_osm_pbf_from_bytes(
    bytes: &[u8],
    options: &OsmIngestOptions,
) -> Result<(CsrGraph, IngestReport, Vec<PresetRoute>), WayforgeError> {
    let t0 = Instant::now();

    let reader1 = ElementReader::new(Cursor::new(bytes));
    let (ways, needed_nodes) = collect_ways_and_refs(reader1)?;

    let reader2 = ElementReader::new(Cursor::new(bytes));
    let coords = collect_node_coords(reader2, &needed_nodes)?;

    let name = options
        .dataset_name
        .clone()
        .unwrap_or_else(|| "in-memory.osm.pbf".to_string());

    finalize_osm_graph(ways, coords, name, options.keep_largest_scc, t0)
}

fn collect_ways_and_refs<R: std::io::Read + Send>(
    reader: ElementReader<R>,
) -> Result<(Vec<ParsedWay>, HashSet<i64>), WayforgeError> {
    let mut ways = Vec::new();
    let mut needed_nodes = HashSet::new();

    reader
        .for_each(|element| {
            if let Element::Way(way) = element {
                let mut highway_val: Option<&str> = None;
                let mut oneway_val: Option<&str> = None;
                let mut junction_val: Option<&str> = None;
                let mut maxspeed_val: Option<&str> = None;

                for (k, v) in way.tags() {
                    match k {
                        "highway" => highway_val = Some(v),
                        "oneway" => oneway_val = Some(v),
                        "junction" => junction_val = Some(v),
                        "maxspeed" => maxspeed_val = Some(v),
                        _ => {}
                    }
                }

                let Some(hw) = highway_val else {
                    return;
                };
                let Some(road_class) = classify_highway(hw) else {
                    return;
                };

                let node_refs: Vec<i64> = way.refs().collect();
                if node_refs.len() < 2 {
                    return;
                }

                let direction = parse_oneway(oneway_val, junction_val, road_class);
                let max_speed_kmh = maxspeed_val
                    .and_then(parse_maxspeed_kmh)
                    .unwrap_or_else(|| road_class.default_speed_kmh());

                for &nid in &node_refs {
                    needed_nodes.insert(nid);
                }

                ways.push(ParsedWay {
                    node_refs,
                    road_class,
                    max_speed_kmh,
                    direction,
                });
            }
        })
        .map_err(|e| WayforgeError::OsmPbf(e.to_string()))?;

    Ok((ways, needed_nodes))
}

fn collect_node_coords<R: std::io::Read + Send>(
    reader: ElementReader<R>,
    needed_nodes: &HashSet<i64>,
) -> Result<HashMap<i64, Coord>, WayforgeError> {
    let mut coords = HashMap::with_capacity(needed_nodes.len());

    reader
        .for_each(|element| match element {
            Element::Node(node) if needed_nodes.contains(&node.id()) => {
                coords.insert(node.id(), Coord::new(node.lat(), node.lon()));
            }
            Element::DenseNode(node) if needed_nodes.contains(&node.id()) => {
                coords.insert(node.id(), Coord::new(node.lat(), node.lon()));
            }
            _ => {}
        })
        .map_err(|e| WayforgeError::OsmPbf(e.to_string()))?;

    Ok(coords)
}

fn finalize_osm_graph(
    ways: Vec<ParsedWay>,
    coords: HashMap<i64, Coord>,
    dataset_name: String,
    keep_largest_scc: bool,
    t0: Instant,
) -> Result<(CsrGraph, IngestReport, Vec<PresetRoute>), WayforgeError> {
    if ways.is_empty() || coords.is_empty() {
        return Err(WayforgeError::EmptyGraph(
            "No routable highway ways or referenced nodes found in OSM PBF".to_string(),
        ));
    }

    let mut builder = GraphBuilder::with_capacity(coords.len(), ways.len() * 3);
    let mut osm_to_node: HashMap<i64, NodeId> = HashMap::with_capacity(coords.len());

    // Deterministic node insertion order by OSM ID.
    let mut sorted_nodes: Vec<(i64, Coord)> = coords.into_iter().collect();
    sorted_nodes.sort_unstable_by_key(|(osm_id, _)| *osm_id);
    for (osm_id, coord) in sorted_nodes {
        if coord.is_valid() {
            let id = builder.add_node(osm_id, coord);
            osm_to_node.insert(osm_id, id);
        }
    }

    for way in ways {
        for pair in way.node_refs.windows(2) {
            let (Some(&u), Some(&v)) = (osm_to_node.get(&pair[0]), osm_to_node.get(&pair[1]))
            else {
                continue;
            };
            match way.direction {
                OnewayMode::ForwardOnly => {
                    builder.add_directed_edge(
                        u,
                        v,
                        None,
                        way.max_speed_kmh,
                        way.road_class,
                        1.0,
                        true,
                    );
                }
                OnewayMode::ReverseOnly => {
                    builder.add_directed_edge(
                        v,
                        u,
                        None,
                        way.max_speed_kmh,
                        way.road_class,
                        1.0,
                        true,
                    );
                }
                OnewayMode::Bidirectional => {
                    builder.add_bidirectional_edge(
                        u,
                        v,
                        None,
                        way.max_speed_kmh,
                        way.road_class,
                        1.0,
                    );
                }
            }
        }
    }

    let raw_nodes = builder.node_count();
    let raw_edges = builder.edge_count();
    if raw_edges == 0 {
        return Err(WayforgeError::EmptyGraph(
            "OSM PBF yielded zero valid road edges".to_string(),
        ));
    }

    let raw_graph = builder.build();
    let graph = if keep_largest_scc {
        raw_graph.largest_strongly_connected_component().0
    } else {
        raw_graph
    };

    let presets = build_default_presets(&graph);
    let report = IngestReport {
        dataset_name,
        source: DatasetSource::OpenStreetMapPbf,
        raw_nodes,
        raw_edges,
        final_nodes: graph.node_count(),
        final_edges: graph.edge_count(),
        load_time_us: t0.elapsed().as_micros() as u64,
    };

    Ok((graph, report, presets))
}

fn classify_highway(tag: &str) -> Option<RoadClass> {
    match tag {
        "motorway" | "motorway_link" => Some(RoadClass::Motorway),
        "trunk" | "trunk_link" => Some(RoadClass::Trunk),
        "primary" | "primary_link" => Some(RoadClass::Primary),
        "secondary" | "secondary_link" => Some(RoadClass::Secondary),
        "tertiary" | "tertiary_link" => Some(RoadClass::Tertiary),
        "residential" | "living_street" | "unclassified" => Some(RoadClass::Residential),
        "service" => Some(RoadClass::Service),
        _ => None,
    }
}

fn parse_oneway(oneway: Option<&str>, junction: Option<&str>, road_class: RoadClass) -> OnewayMode {
    if let Some(val) = oneway {
        match val.trim().to_ascii_lowercase().as_str() {
            "yes" | "true" | "1" => return OnewayMode::ForwardOnly,
            "-1" | "reverse" => return OnewayMode::ReverseOnly,
            "no" | "false" | "0" => return OnewayMode::Bidirectional,
            _ => {}
        }
    }
    if matches!(junction, Some("roundabout" | "circular")) || road_class == RoadClass::Motorway {
        return OnewayMode::ForwardOnly;
    }
    OnewayMode::Bidirectional
}

fn parse_maxspeed_kmh(raw: &str) -> Option<f32> {
    let trimmed = raw.trim().to_ascii_lowercase();
    if let Some(mph_str) = trimmed.strip_suffix("mph") {
        let val: f32 = mph_str.trim().parse().ok()?;
        return Some((val * 1.609_344).clamp(5.0, 150.0));
    }
    let cleaned = trimmed
        .trim_end_matches("km/h")
        .trim_end_matches("kmh")
        .trim();
    let val: f32 = cleaned.parse().ok()?;
    Some(val.clamp(5.0, 150.0))
}
