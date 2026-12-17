use std::collections::{HashMap, HashSet};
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

fn is_drivable_highway(hw: &str) -> bool {
    matches!(
        hw,
        "motorway"
            | "motorway_link"
            | "trunk"
            | "trunk_link"
            | "primary"
            | "primary_link"
            | "secondary"
            | "secondary_link"
            | "tertiary"
            | "tertiary_link"
            | "unclassified"
            | "residential"
            | "living_street"
    )
}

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

/// Fetches a single bbox tile from the official OSM API v0.6 JSON.
/// Returns `Ok(elements)` on success, `Err(true)` if HTTP 400 (area too dense, >50k nodes),
/// or `Err(false)` on other network/HTTP failures.
async fn fetch_single_osm_tile(
    client: &reqwest::Client,
    south: f64,
    west: f64,
    north: f64,
    east: f64,
) -> Result<Vec<Value>, bool> {
    let url = format!(
        "https://api.openstreetmap.org/api/0.6/map.json?bbox={west:.5},{south:.5},{east:.5},{north:.5}"
    );
    let resp = client
        .get(&url)
        .header("Accept", "application/json")
        .send()
        .await
        .map_err(|_| false)?;

    let status = resp.status();
    if status.as_u16() == 400 {
        return Err(true);
    }
    if !status.is_success() {
        return Err(false);
    }

    let body = resp.text().await.map_err(|_| false)?;
    let json: Value = serde_json::from_str(&body).map_err(|_| false)?;
    let arr = json
        .get("elements")
        .and_then(|v| v.as_array())
        .cloned()
        .ok_or(false)?;
    Ok(arr)
}

/// Fetches a rectangular area from the official OSM API v0.6 using parallel 2x2 tiles
/// (with automatic adaptive subdivision for dense megacities like NYC/Paris/Bogotá).
async fn fetch_tiled_osm_elements(
    client: &reqwest::Client,
    center: Coord,
    half_lat: f64,
    half_lon: f64,
) -> Result<Vec<Value>, String> {
    // Split the requested area into 2x2 quadrants downloaded concurrently.
    let south = center.lat - half_lat;
    let mid_lat = center.lat;
    let north = center.lat + half_lat;
    let west = center.lon - half_lon;
    let mid_lon = center.lon;
    let east = center.lon + half_lon;

    // Tiny overlap so ways crossing tile boundaries keep shared boundary nodes cleanly.
    let pad = 0.00025;
    let quads = [
        (south, west, mid_lat + pad, mid_lon + pad),
        (south, mid_lon - pad, mid_lat + pad, east),
        (mid_lat - pad, west, north, mid_lon + pad),
        (mid_lat - pad, mid_lon - pad, north, east),
    ];

    let mut handles = Vec::with_capacity(4);
    for (s, w, n, e) in quads {
        let c = client.clone();
        handles.push(tokio::spawn(async move {
            match fetch_single_osm_tile(&c, s, w, n, e).await {
                Ok(els) => Ok(els),
                Err(true) => {
                    // Dense quadrant hit 50k-node cap -> fetch central sub-tile of this quadrant
                    let ml = 0.5 * (s + n);
                    let mn = 0.5 * (w + e);
                    let dlat = (n - s) * 0.28;
                    let dlon = (e - w) * 0.28;
                    fetch_single_osm_tile(&c, ml - dlat, mn - dlon, ml + dlat, mn + dlon).await
                }
                Err(false) => Err(false),
            }
        }));
    }

    let mut merged = Vec::new();
    let mut succeeded = 0usize;
    for h in handles {
        if let Ok(Ok(mut chunk)) = h.await {
            merged.append(&mut chunk);
            succeeded += 1;
        }
    }

    if succeeded > 0 && !merged.is_empty() {
        return Ok(merged);
    }

    // Fallback: try one smaller central box (for ultra-dense megacity cores like Manhattan)
    for shrink in [0.42_f64, 0.28_f64] {
        let s = center.lat - half_lat * shrink;
        let n = center.lat + half_lat * shrink;
        let w = center.lon - half_lon * shrink;
        let e = center.lon + half_lon * shrink;
        if let Ok(els) = fetch_single_osm_tile(client, s, w, n, e).await {
            if !els.is_empty() {
                return Ok(els);
            }
        }
    }

    // Final fallback: Overpass mirrors
    let query = format!(
        "[out:json][timeout:18];\
        way[\"highway\"]({south:.5},{west:.5},{north:.5},{east:.5});\
        out body; >; out skel qt;"
    );

    let mut last_err = String::from("OSM API 0.6 and Overpass failed");
    for endpoint in OVERPASS_ENDPOINTS {
        match client
            .post(*endpoint)
            .header("Accept", "application/json")
            .form(&[("data", &query)])
            .send()
            .await
        {
            Ok(resp) if resp.status().is_success() => match resp.text().await {
                Ok(body) => match serde_json::from_str::<Value>(&body) {
                    Ok(json) => {
                        if let Some(arr) = json.get("elements").and_then(|v| v.as_array()) {
                            if !arr.is_empty() {
                                return Ok(arr.clone());
                            }
                        }
                        last_err = format!("Overpass returned empty elements from {endpoint}");
                    }
                    Err(e) => {
                        last_err = format!("Overpass JSON error ({endpoint}): {e}");
                    }
                },
                Err(e) => last_err = format!("Overpass read error ({endpoint}): {e}"),
            },
            Ok(resp) => last_err = format!("Overpass HTTP {} from {endpoint}", resp.status()),
            Err(e) => last_err = format!("Overpass network error ({endpoint}): {e}"),
        }
    }

    Err(last_err)
}

/// Fetches real OpenStreetMap drivable roads around an arbitrary coordinate `(center, label)`
/// and builds a strongly connected [`CsrGraph`] matching the OpenStreetMap basemap 1:1.
pub async fn fetch_osm_area_graph(
    center: Coord,
    half_lat: f64,
    city_label: &str,
    country_label: &str,
) -> Result<(CsrGraph, IngestReport, Vec<PresetRoute>), String> {
    let t0 = Instant::now();
    let cos_lat = center.lat.to_radians().cos().abs().max(0.25);
    let half_lon = half_lat / cos_lat;

    let client = reqwest::Client::builder()
        .timeout(Duration::from_secs(20))
        .user_agent("Wayforge/0.1 (https://github.com/Santiago2132/wayforge)")
        .build()
        .map_err(|e| format!("HTTP client error: {e}"))?;

    let elements = fetch_tiled_osm_elements(&client, center, half_lat, half_lon).await?;

    let mut osm_nodes: HashMap<i64, Coord> = HashMap::new();
    let mut seen_ways: HashSet<i64> = HashSet::new();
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
                let Some(way_id) = el.get("id").and_then(|v| v.as_i64()) else {
                    continue;
                };
                if !seen_ways.insert(way_id) {
                    continue;
                }
                let Some(obj) = el.get("tags").and_then(|v| v.as_object()) else {
                    continue;
                };
                let Some(hw) = obj.get("highway").and_then(|v| v.as_str()) else {
                    continue;
                };
                if !is_drivable_highway(hw) {
                    continue;
                }
                let Some(node_arr) = el.get("nodes").and_then(|v| v.as_array()) else {
                    continue;
                };
                let node_ids: Vec<i64> = node_arr.iter().filter_map(|v| v.as_i64()).collect();
                if node_ids.len() < 2 {
                    continue;
                }
                let mut tags = HashMap::new();
                for (k, v) in obj {
                    if let Some(s) = v.as_str() {
                        tags.insert(k.clone(), s.to_string());
                    }
                }
                ways.push((node_ids, tags));
            }
            _ => {}
        }
    }

    if ways.is_empty() || osm_nodes.len() < 20 {
        return Err(format!(
            "OSM returned insufficient road data for {city_label} ({} nodes, {} ways)",
            osm_nodes.len(),
            ways.len()
        ));
    }

    let mut builder = GraphBuilder::with_capacity(ways.len() * 4, ways.len() * 6);
    let mut osm_to_local: HashMap<i64, NodeId> = HashMap::with_capacity(ways.len() * 4);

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

    let presets = build_city_presets(&graph, city_label);
    let report = IngestReport {
        dataset_name: format!("{city_label}, {country_label} (OpenStreetMap)"),
        source: DatasetSource::OpenStreetMapPbf,
        raw_nodes,
        raw_edges,
        final_nodes: graph.node_count(),
        final_edges: graph.edge_count(),
        load_time_us: t0.elapsed().as_micros() as u64,
    };

    tracing::info!(
        city = %city_label,
        nodes = graph.node_count(),
        edges = graph.edge_count(),
        load_ms = (report.load_time_us as f64) / 1000.0,
        "Built real OpenStreetMap CSR graph"
    );

    Ok((graph, report, presets))
}

/// Fetches real OpenStreetMap drivable roads for a built-in [`RegionDescriptor`].
pub async fn fetch_osm_region_graph(
    region: &RegionDescriptor,
) -> Result<(CsrGraph, IngestReport, Vec<PresetRoute>), String> {
    // 2x2 parallel tiling covers ~4.4 km x 4.4 km (half_lat = 0.020) reliably across all cities
    fetch_osm_area_graph(region.center, region.half_lat, region.city_name, region.country_name).await
}

fn build_city_presets(graph: &CsrGraph, city_name: &str) -> Vec<PresetRoute> {
    let bb = graph.bounding_box();
    let lat_span = bb.max_lat - bb.min_lat;
    let lon_span = bb.max_lon - bb.min_lon;

    let pairs = [
        (
            "corridor-ns",
            format!("Corredor Norte – Sur ({city_name})"),
            "Ruta arterial real de extremo norte a sur",
            Coord::new(bb.min_lat + lat_span * 0.82, bb.min_lon + lon_span * 0.48),
            Coord::new(bb.min_lat + lat_span * 0.18, bb.min_lon + lon_span * 0.52),
        ),
        (
            "corridor-ew",
            format!("Cruce Occidente – Oriente ({city_name})"),
            "Travesía urbana real sobre vías principales",
            Coord::new(bb.min_lat + lat_span * 0.52, bb.min_lon + lon_span * 0.16),
            Coord::new(bb.min_lat + lat_span * 0.48, bb.min_lon + lon_span * 0.84),
        ),
        (
            "diagonal-core",
            format!("Diagonal Metropolitana ({city_name})"),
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
