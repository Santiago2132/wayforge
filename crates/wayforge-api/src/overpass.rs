use std::collections::HashMap;
use std::time::{Duration, Instant};

use serde_json::Value;
use wayforge_core::{
    Coord, CsrGraph, DatasetSource, GraphBuilder, IngestReport, NodeId, PresetRoute, RoadClass,
};

use crate::state::RegionDescriptor;

const OVERPASS_ENDPOINTS: &[&str] = &[
    "https://overpass-api.de/api/interpreter",
    "https://overpass.private.coffee/api/interpreter",
    "https://maps.mail.ru/osm/tools/overpass/api/interpreter",
];

fn highway_to_road_class(hw: &str) -> (RoadClass, f32) {
    match hw {
        "motorway" | "motorway_link" => (RoadClass::Motorway, 85.0),
        "trunk" | "trunk_link" => (RoadClass::Trunk, 70.0),
        "primary" | "primary_link" => (RoadClass::Primary, 55.0),
        "secondary" | "secondary_link" => (RoadClass::Secondary, 45.0),
        "tertiary" | "tertiary_link" => (RoadClass::Tertiary, 38.0),
        "residential" | "unclassified" | "living_street" => (RoadClass::Residential, 28.0),
        _ => (RoadClass::Service, 20.0),
    }
}

fn parse_maxspeed_kmh(tags: &HashMap<String, String>, default_kmh: f32) -> f32 {
    let Some(raw) = tags.get("maxspeed") else {
        return default_kmh;
    };
    let s = raw.trim().to_ascii_lowercase();
    if let Some(mph_str) = s.strip_suffix("mph") {
        if let Ok(v) = mph_str.trim().parse::<f32>() {
            return (v * 1.60934).clamp(10.0, 130.0);
        }
    }
    let digits: String = s.chars().take_while(|c| c.is_ascii_digit() || *c == '.').collect();
    if let Ok(v) = digits.parse::<f32>() {
        return v.clamp(10.0, 130.0);
    }
    default_kmh
}

/// Fetches real OpenStreetMap drivable roads around `region.center` via Overpass API
/// and builds a strongly connected [`CsrGraph`] that matches the OpenStreetMap basemap 1:1.
pub async fn fetch_osm_region_graph(
    region: &RegionDescriptor,
) -> Result<(CsrGraph, IngestReport, Vec<PresetRoute>), String> {
    let t0 = Instant::now();

    // ~3.3 km x 3.3 km metropolitan core around city center (fast Overpass response, full real streets)
    let half_lat = 0.015;
    let half_lon = half_lat / region.center.lat.to_radians().cos().abs().max(0.25);
    let south = region.center.lat - half_lat;
    let north = region.center.lat + half_lat;
    let west = region.center.lon - half_lon;
    let east = region.center.lon + half_lon;

    let query = format!(
        "[out:json][timeout:25];\
        (way[\"highway\"~\"^(motorway|trunk|primary|secondary|tertiary|unclassified|residential|living_street|motorway_link|trunk_link|primary_link|secondary_link)$\"]({south:.5},{west:.5},{north:.5},{east:.5}););\
        (._;>;);\
        out body qt;"
    );

    let client = reqwest::Client::builder()
        .timeout(Duration::from_secs(28))
        .user_agent("Wayforge/0.1 (https://github.com/Santiago2132/wayforge)")
        .build()
        .map_err(|e| format!("HTTP client error: {e}"))?;

    let mut last_err = String::from("No Overpass endpoint succeeded");
    let mut elements_val: Option<Vec<Value>> = None;

    for endpoint in OVERPASS_ENDPOINTS {
        match client.post(*endpoint).form(&[("data", &query)]).send().await {
            Ok(resp) if resp.status().is_success() => match resp.text().await {
                Ok(body) => match serde_json::from_str::<Value>(&body) {
                    Ok(json) => {
                        if let Some(arr) = json.get("elements").and_then(|v| v.as_array()) {
                            if !arr.is_empty() {
                                elements_val = Some(arr.clone());
                                break;
                            }
                        }
                        last_err = format!("Overpass returned empty elements from {endpoint}");
                    }
                    Err(e) => {
                        let snippet: String = body.chars().take(120).collect();
                        last_err = format!("Overpass JSON error ({endpoint}): {e} | body={snippet}");
                    }
                },
                Err(e) => {
                    last_err = format!("Overpass read error ({endpoint}): {e}");
                }
            },
            Ok(resp) => {
                last_err = format!("Overpass HTTP {} from {endpoint}", resp.status());
            }
            Err(e) => {
                last_err = format!("Overpass network error ({endpoint}): {e}");
            }
        }
    }

    let elements = elements_val.ok_or(last_err)?;

    let mut osm_nodes: HashMap<i64, Coord> = HashMap::new();
    let mut ways: Vec<(Vec<i64>, HashMap<String, String>)> = Vec::new();

    for el in elements {
        let Some(kind) = el.get("type").and_then(|v| v.as_str()) else {
            continue;
        };
        match kind {
            "node" => {
                if let (Some(id), Some(lat), Some(lon)) = (
                    el.get("id").and_then(|v| v.as_i64()),
                    el.get("lat").and_then(|v| v.as_f64()),
                    el.get("lon").and_then(|v| v.as_f64()),
                ) {
                    osm_nodes.insert(id, Coord::new(lat, lon));
                }
            }
            "way" => {
                let Some(node_arr) = el.get("nodes").and_then(|v| v.as_array()) else {
                    continue;
                };
                let node_ids: Vec<i64> = node_arr.iter().filter_map(|v| v.as_i64()).collect();
                if node_ids.len() < 2 {
                    continue;
                }
                let mut tags = HashMap::new();
                if let Some(obj) = el.get("tags").and_then(|v| v.as_object()) {
                    for (k, v) in obj {
                        if let Some(s) = v.as_str() {
                            tags.insert(k.clone(), s.to_string());
                        }
                    }
                }
                ways.push((node_ids, tags));
            }
            _ => {}
        }
    }

    if ways.is_empty() || osm_nodes.len() < 20 {
        return Err(format!(
            "Overpass returned insufficient road data for {} ({} nodes, {} ways)",
            region.city_name,
            osm_nodes.len(),
            ways.len()
        ));
    }

    let mut builder = GraphBuilder::with_capacity(osm_nodes.len(), ways.len() * 6);
    let mut osm_to_local: HashMap<i64, NodeId> = HashMap::with_capacity(osm_nodes.len());

    let mut get_or_insert = |osm_id: i64, builder: &mut GraphBuilder| -> Option<NodeId> {
        if let Some(&id) = osm_to_local.get(&osm_id) {
            return Some(id);
        }
        let coord = *osm_nodes.get(&osm_id)?;
        let id = builder.add_node(osm_id, coord);
        osm_to_local.insert(osm_id, id);
        Some(id)
    };

    for (node_refs, tags) in ways {
        let hw = tags.get("highway").map(String::as_str).unwrap_or("residential");
        let (road_class, default_speed) = highway_to_road_class(hw);
        let speed_kmh = parse_maxspeed_kmh(&tags, default_speed);

        let oneway_tag = tags.get("oneway").map(String::as_str).unwrap_or("");
        let is_roundabout = tags.get("junction").map(String::as_str) == Some("roundabout");
        let is_motorway = hw == "motorway" || hw == "motorway_link";

        let (forward_only, reverse_only) = match oneway_tag {
            "yes" | "1" | "true" => (true, false),
            "-1" | "reverse" => (false, true),
            "no" => (false, false),
            _ => (is_roundabout || is_motorway, false),
        };

        let traffic_factor = match road_class {
            RoadClass::Motorway | RoadClass::Trunk => 1.35,
            RoadClass::Primary => 1.45,
            RoadClass::Secondary => 1.25,
            _ => 1.05,
        };

        for pair in node_refs.windows(2) {
            let Some(u) = get_or_insert(pair[0], &mut builder) else {
                continue;
            };
            let Some(v) = get_or_insert(pair[1], &mut builder) else {
                continue;
            };
            if u == v {
                continue;
            }
            if forward_only {
                builder.add_directed_edge(u, v, None, speed_kmh, road_class, traffic_factor, true);
            } else if reverse_only {
                builder.add_directed_edge(v, u, None, speed_kmh, road_class, traffic_factor, true);
            } else {
                builder.add_bidirectional_edge(u, v, None, speed_kmh, road_class, traffic_factor);
            }
        }
    }

    let raw_graph = builder.build();
    let raw_nodes = raw_graph.node_count();
    let raw_edges = raw_graph.edge_count();
    let (graph, _) = raw_graph.largest_strongly_connected_component();

    if graph.node_count() < 20 {
        return Err("Extracted OSM strongly connected component too small".to_string());
    }

    let presets = build_city_presets(&graph, region);
    let report = IngestReport {
        dataset_name: format!("{}, {} (OpenStreetMap)", region.city_name, region.country_name),
        source: DatasetSource::OpenStreetMapPbf,
        raw_nodes,
        raw_edges,
        final_nodes: graph.node_count(),
        final_edges: graph.edge_count(),
        load_time_us: t0.elapsed().as_micros() as u64,
    };

    Ok((graph, report, presets))
}

fn build_city_presets(graph: &CsrGraph, region: &RegionDescriptor) -> Vec<PresetRoute> {
    let bb = graph.bounding_box();
    let lat_span = bb.max_lat - bb.min_lat;
    let lon_span = bb.max_lon - bb.min_lon;

    let pairs = [
        (
            "corridor-ns",
            format!("Corredor Norte – Sur ({})", region.city_name),
            "Ruta arterial real de extremo norte a sur",
            Coord::new(bb.min_lat + lat_span * 0.82, bb.min_lon + lon_span * 0.48),
            Coord::new(bb.min_lat + lat_span * 0.18, bb.min_lon + lon_span * 0.52),
        ),
        (
            "corridor-ew",
            format!("Cruce Occidente – Oriente ({})", region.city_name),
            "Travesía urbana real sobre vías principales",
            Coord::new(bb.min_lat + lat_span * 0.52, bb.min_lon + lon_span * 0.16),
            Coord::new(bb.min_lat + lat_span * 0.48, bb.min_lon + lon_span * 0.84),
        ),
        (
            "diagonal-core",
            format!("Diagonal Metropolitana ({})", region.city_name),
            "Recorrido largo ideal para comparar Dijkstra vs A*",
            Coord::new(bb.min_lat + lat_span * 0.20, bb.min_lon + lon_span * 0.22),
            Coord::new(bb.min_lat + lat_span * 0.80, bb.min_lon + lon_span * 0.78),
        ),
    ];

    let mut presets = Vec::new();
    for (id, name, desc, start_target, end_target) in pairs {
        let Some((src_id, _)) = graph.nearest_node(start_target) else {
            continue;
        };
        let Some((dst_id, _)) = graph.nearest_node(end_target) else {
            continue;
        };
        if src_id == dst_id {
            continue;
        }
        let Some(src_node) = graph.node(src_id) else {
            continue;
        };
        let Some(dst_node) = graph.node(dst_id) else {
            continue;
        };
        presets.push(PresetRoute {
            id: id.to_string(),
            name,
            description: desc.to_string(),
            source_node: src_id,
            target_node: dst_id,
            start: src_node.coord,
            end: dst_node.coord,
        });
    }
    presets
}
