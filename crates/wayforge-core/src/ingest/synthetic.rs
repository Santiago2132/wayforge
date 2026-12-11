use std::time::Instant;

use serde::{Deserialize, Serialize};

use crate::graph::{CsrGraph, GraphBuilder};
use crate::ingest::{DatasetSource, IngestReport};
use crate::types::{Coord, PresetRoute, RoadClass};

/// Parameters controlling the deterministic procedural metropolitan road network generator.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct UrbanConfig {
    pub grid_size: usize,
    pub center: Coord,
    pub seed: u64,
    pub name: String,
}

impl UrbanConfig {
    /// Quickstart metropolitan network (~4,800 nodes, ~14,500+ directed edges) that builds
    /// in milliseconds with zero external downloads.
    pub fn quickstart_metro() -> Self {
        Self {
            grid_size: 72,
            center: Coord::new(6.2442, -75.5812),
            seed: 0x5741_5946_4F52_4745,
            name: "Wayforge Metro Quickstart (72x72)".to_string(),
        }
    }

    /// High-density metropolitan network (~25,000 nodes, ~75,000+ directed edges) used for
    /// Criterion routing & graph construction benchmarks.
    pub fn large_metro() -> Self {
        Self {
            grid_size: 162,
            center: Coord::new(6.2442, -75.5812),
            seed: 0x5741_5946_4F52_4746,
            name: "Wayforge Large Metro (162x162)".to_string(),
        }
    }
}

struct Xorshift64(u64);

impl Xorshift64 {
    #[inline]
    fn next_u64(&mut self) -> u64 {
        let mut x = self.0;
        x ^= x << 13;
        x ^= x >> 7;
        x ^= x << 17;
        self.0 = x;
        x
    }

    #[inline]
    fn next_unit_f64(&mut self) -> f64 {
        ((self.next_u64() >> 11) as f64) / ((1u64 << 53) as f64)
    }
}

/// Generates a realistic metropolitan street network with a circumferential motorway beltway,
/// diagonal river corridor crossed by arterial bridges, central parkway, alternating one-way
/// downtown streets, rush-hour congestion hotspots, and Tarjan SCC connectivity.
pub fn generate_urban_network(config: &UrbanConfig) -> (CsrGraph, IngestReport, Vec<PresetRoute>) {
    let t0 = Instant::now();
    let n_side = config.grid_size.max(12);
    let mut rng = Xorshift64(config.seed.max(1));

    // Span ~12 km x 12 km for quickstart, ~24 km x 24 km for large metro.
    let total_deg_lat = if n_side > 100 { 0.21 } else { 0.11 };
    let total_deg_lon = total_deg_lat / config.center.lat.to_radians().cos().abs().max(0.2);
    let step_lat = total_deg_lat / (n_side as f64);
    let step_lon = total_deg_lon / (n_side as f64);
    let origin_lat = config.center.lat - 0.5 * total_deg_lat;
    let origin_lon = config.center.lon - 0.5 * total_deg_lon;

    let mut active = vec![true; n_side * n_side];
    let mut is_bridge_row = vec![false; n_side];

    // Place 5 bridge corridors across the diagonal river channel.
    for frac in [0.16, 0.34, 0.50, 0.68, 0.85] {
        let r = ((n_side as f64) * frac).round() as usize;
        if r > 1 && r + 1 < n_side {
            is_bridge_row[r] = true;
        }
    }

    let park_r_min = (n_side as f64 * 0.60) as usize;
    let park_r_max = (n_side as f64 * 0.72) as usize;
    let park_c_min = (n_side as f64 * 0.18) as usize;
    let park_c_max = (n_side as f64 * 0.30) as usize;

    let belt_lo = 2usize;
    let belt_hi = n_side.saturating_sub(3);

    for (r, &is_bridge) in is_bridge_row.iter().enumerate() {
        for c in 0..n_side {
            let idx = r * n_side + c;

            // Keep outer beltway intact.
            if r == belt_lo || r == belt_hi || c == belt_lo || c == belt_hi {
                continue;
            }

            // Diagonal river running SW -> NE across the city.
            let river_center = (0.28 * n_side as f64) + (r as f64) * 0.45;
            let dist_to_river = ((c as f64) - river_center).abs();
            if dist_to_river < 1.35 && !is_bridge {
                active[idx] = false;
                continue;
            }

            // Central metropolitan park interior void (surrounded by parkway ring).
            if r > park_r_min && r < park_r_max && c > park_c_min && c < park_c_max {
                active[idx] = false;
            }
        }
    }

    let mut builder = GraphBuilder::with_capacity(n_side * n_side, n_side * n_side * 4);
    let mut grid_ids = vec![None; n_side * n_side];

    for r in 0..n_side {
        for c in 0..n_side {
            let idx = r * n_side + c;
            if !active[idx] {
                continue;
            }
            // Organic street curvature + micro-jitter so blocks feel natural.
            let wave_lat = ((c as f64) * 0.18).sin() * step_lat * 0.28;
            let wave_lon = ((r as f64) * 0.16).cos() * step_lon * 0.28;
            let j_lat = (rng.next_unit_f64() - 0.5) * step_lat * 0.26;
            let j_lon = (rng.next_unit_f64() - 0.5) * step_lon * 0.26;
            let lat = origin_lat + (r as f64) * step_lat + wave_lat + j_lat;
            let lon = origin_lon + (c as f64) * step_lon + wave_lon + j_lon;
            let osm_id = (idx as i64) + 100_000;
            grid_ids[idx] = Some(builder.add_node(osm_id, Coord::new(lat, lon)));
        }
    }

    let mid = n_side / 2;
    let cell_traffic = |r: usize, c: usize, class: RoadClass| -> f32 {
        let dr = (r as f64 - mid as f64) / (n_side as f64 * 0.25);
        let dc = (c as f64 - mid as f64) / (n_side as f64 * 0.25);
        let core_dist_sq = dr * dr + dc * dc;
        let river_center = (0.28 * n_side as f64) + (r as f64) * 0.45;
        let near_river = ((c as f64) - river_center).abs() < 3.5;

        if near_river && matches!(class, RoadClass::Primary | RoadClass::Trunk) {
            1.85
        } else if core_dist_sq < 0.65 {
            match class {
                RoadClass::Motorway | RoadClass::Trunk | RoadClass::Primary => 1.55,
                RoadClass::Secondary | RoadClass::Tertiary => 1.25,
                _ => 1.1,
            }
        } else {
            1.0
        }
    };

    // Horizontal & vertical edges
    for r in 0..n_side {
        for c in 0..n_side {
            let Some(u) = grid_ids[r * n_side + c] else {
                continue;
            };

            // East-West street
            if c + 1 < n_side {
                if let Some(v) = grid_ids[r * n_side + (c + 1)] {
                    let on_beltway = (r == belt_lo || r == belt_hi) && c >= belt_lo && c < belt_hi;
                    let class = if on_beltway {
                        RoadClass::Motorway
                    } else if is_bridge_row[r] {
                        if r == mid {
                            RoadClass::Trunk
                        } else {
                            RoadClass::Primary
                        }
                    } else if r % 8 == 0 {
                        RoadClass::Primary
                    } else if r % 4 == 0 {
                        RoadClass::Secondary
                    } else if r % 2 == 0 {
                        RoadClass::Tertiary
                    } else {
                        RoadClass::Residential
                    };

                    let speed = class.default_speed_kmh();
                    let traffic = cell_traffic(r, c, class);

                    // Realistic alternating one-way streets in residential inner blocks
                    let is_downtown =
                        r > belt_lo + 4 && r < belt_hi - 4 && c > belt_lo + 4 && c < belt_hi - 4;
                    if class == RoadClass::Residential && is_downtown && r % 6 == 1 {
                        builder.add_directed_edge(u, v, None, speed, class, traffic, true);
                    } else if class == RoadClass::Residential && is_downtown && r % 6 == 3 {
                        builder.add_directed_edge(v, u, None, speed, class, traffic, true);
                    } else {
                        builder.add_bidirectional_edge(u, v, None, speed, class, traffic);
                    }
                }
            }

            // North-South street
            if r + 1 < n_side {
                if let Some(v) = grid_ids[(r + 1) * n_side + c] {
                    let on_beltway = (c == belt_lo || c == belt_hi) && r >= belt_lo && r < belt_hi;
                    let river_expr_col = (n_side as f64 * 0.56) as usize;
                    let class = if on_beltway {
                        RoadClass::Motorway
                    } else if c == river_expr_col {
                        RoadClass::Trunk
                    } else if c % 8 == 0 {
                        RoadClass::Primary
                    } else if c % 4 == 0 {
                        RoadClass::Secondary
                    } else if c % 2 == 0 {
                        RoadClass::Tertiary
                    } else {
                        RoadClass::Residential
                    };

                    let speed = class.default_speed_kmh();
                    let traffic = cell_traffic(r, c, class);
                    builder.add_bidirectional_edge(u, v, None, speed, class, traffic);
                }
            }

            // Diagonal expressway feeders connecting beltway corners toward mid-town hubs
            if r + 1 < n_side && c + 1 < n_side && (r % 12 == 0 && c % 12 == 0) {
                if let Some(v) = grid_ids[(r + 1) * n_side + (c + 1)] {
                    builder.add_bidirectional_edge(
                        u,
                        v,
                        None,
                        RoadClass::Secondary.default_speed_kmh(),
                        RoadClass::Secondary,
                        1.05,
                    );
                }
            }
        }
    }

    let raw_nodes = builder.node_count();
    let raw_edges = builder.edge_count();
    let raw_graph = builder.build();
    let (graph, _) = raw_graph.largest_strongly_connected_component();

    let presets = build_default_presets(&graph);
    let report = IngestReport {
        dataset_name: config.name.clone(),
        source: DatasetSource::SyntheticMetro,
        raw_nodes,
        raw_edges,
        final_nodes: graph.node_count(),
        final_edges: graph.edge_count(),
        load_time_us: t0.elapsed().as_micros() as u64,
    };

    (graph, report, presets)
}

/// Generates 5 representative spatial preset routes across any loaded [`CsrGraph`] bounding box.
pub(crate) fn build_default_presets(graph: &CsrGraph) -> Vec<PresetRoute> {
    let bbox = graph.bounding_box();
    if graph.is_empty() || !bbox.is_valid() {
        return Vec::new();
    }

    let dlat = bbox.max_lat - bbox.min_lat;
    let dlon = bbox.max_lon - bbox.min_lon;

    let specs = [
        (
            "cross_river_commute",
            "Cross-River Commute",
            "Southwest residential district across the river bridges to the Northeast business corridor",
            Coord::new(bbox.min_lat + 0.16 * dlat, bbox.min_lon + 0.18 * dlon),
            Coord::new(bbox.min_lat + 0.84 * dlat, bbox.min_lon + 0.82 * dlon),
        ),
        (
            "beltway_express",
            "Beltway Express vs. Core",
            "West-to-East corridor testing arterial highway preference under traffic penalties",
            Coord::new(bbox.min_lat + 0.48 * dlat, bbox.min_lon + 0.08 * dlon),
            Coord::new(bbox.min_lat + 0.52 * dlat, bbox.min_lon + 0.92 * dlon),
        ),
        (
            "north_south_spine",
            "North-South Expressway Spine",
            "Full metropolitan longitudinal run along the central riverfront trunk",
            Coord::new(bbox.min_lat + 0.08 * dlat, bbox.min_lon + 0.54 * dlon),
            Coord::new(bbox.min_lat + 0.92 * dlat, bbox.min_lon + 0.58 * dlon),
        ),
        (
            "parkside_cultural",
            "Parkside Cultural Loop",
            "Northwest park perimeter into the downtown civic core",
            Coord::new(bbox.min_lat + 0.78 * dlat, bbox.min_lon + 0.14 * dlon),
            Coord::new(bbox.min_lat + 0.42 * dlat, bbox.min_lon + 0.50 * dlon),
        ),
        (
            "full_metro_diagonal",
            "Full Metro Diagonal",
            "Corner-to-corner worst-case search frontier benchmark across the entire network",
            Coord::new(bbox.min_lat + 0.05 * dlat, bbox.min_lon + 0.05 * dlon),
            Coord::new(bbox.min_lat + 0.95 * dlat, bbox.min_lon + 0.95 * dlon),
        ),
    ];

    let mut presets = Vec::with_capacity(specs.len());
    for (id, name, desc, start_target, end_target) in specs {
        if let (Some((src_id, _)), Some((dst_id, _))) = (
            graph.nearest_node(start_target),
            graph.nearest_node(end_target),
        ) {
            if let (Some(src_rec), Some(dst_rec)) = (graph.node(src_id), graph.node(dst_id)) {
                presets.push(PresetRoute {
                    id: id.to_string(),
                    name: name.to_string(),
                    description: desc.to_string(),
                    source_node: src_id,
                    target_node: dst_id,
                    start: src_rec.coord,
                    end: dst_rec.coord,
                });
            }
        }
    }
    presets
}
