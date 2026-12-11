use wayforge_core::{
    find_route, AlgorithmKind, Coord, CostProfile, CsrGraph, GraphBuilder, NodeId, RoadClass,
    RouteQueryOptions,
};

struct Xorshift64(u64);

impl Xorshift64 {
    fn next_u64(&mut self) -> u64 {
        let mut x = self.0;
        x ^= x << 13;
        x ^= x >> 7;
        x ^= x << 17;
        self.0 = x;
        x
    }

    fn next_usize(&mut self, bound: usize) -> usize {
        (self.next_u64() % (bound as u64)) as usize
    }
}

fn build_asymmetric_test_grid(rows: usize, cols: usize) -> CsrGraph {
    let mut builder = GraphBuilder::with_capacity(rows * cols, rows * cols * 4);
    let base_lat = 6.22;
    let base_lon = -75.60;
    let step = 0.0022;
    let mut rng = Xorshift64(0x9E37_79B9_7F4A_7C15);

    let mut ids = Vec::with_capacity(rows * cols);
    for r in 0..rows {
        for c in 0..cols {
            let jitter_lat = ((rng.next_u64() % 100) as f64 - 50.0) * 0.000004;
            let jitter_lon = ((rng.next_u64() % 100) as f64 - 50.0) * 0.000004;
            let coord = Coord::new(
                base_lat + (r as f64) * step + jitter_lat,
                base_lon + (c as f64) * step + jitter_lon,
            );
            ids.push(builder.add_node((r * cols + c + 1) as i64, coord));
        }
    }

    let idx = |r: usize, c: usize| ids[r * cols + c];

    for r in 0..rows {
        for c in 0..cols {
            if c + 1 < cols {
                let u = idx(r, c);
                let v = idx(r, c + 1);
                let is_arterial = r % 5 == 0;
                let class = if is_arterial {
                    RoadClass::Primary
                } else {
                    RoadClass::Residential
                };
                let speed = class.default_speed_kmh();
                let traffic = if r == rows / 2 { 2.2 } else { 1.0 };

                if r % 4 == 1 {
                    // Alternating one-way street Eastbound
                    builder.add_directed_edge(u, v, None, speed, class, traffic, true);
                } else if r % 4 == 3 {
                    // Alternating one-way street Westbound
                    builder.add_directed_edge(v, u, None, speed, class, traffic, true);
                } else {
                    builder.add_bidirectional_edge(u, v, None, speed, class, traffic);
                }
            }

            if r + 1 < rows {
                let u = idx(r, c);
                let v = idx(r + 1, c);
                let is_highway = c == cols / 2;
                let class = if is_highway {
                    RoadClass::Motorway
                } else if c % 6 == 0 {
                    RoadClass::Secondary
                } else {
                    RoadClass::Tertiary
                };
                let speed = class.default_speed_kmh();
                let traffic = if is_highway && r > 4 && r < rows - 4 {
                    1.85
                } else {
                    1.0
                };
                builder.add_bidirectional_edge(u, v, None, speed, class, traffic);
            }
        }
    }

    builder.build()
}

#[test]
fn optimality_equivalence_across_250_pairs_and_all_profiles() {
    let graph = build_asymmetric_test_grid(22, 22);
    let n = graph.node_count();
    assert_eq!(n, 484);

    let profiles = [
        CostProfile::ShortestDistance,
        CostProfile::FastestTime,
        CostProfile::default_traffic(),
    ];

    for profile in profiles {
        let opts = RouteQueryOptions {
            profile,
            collect_explored: true,
            max_explored_coords: 10_000,
        };
        let mut rng = Xorshift64(0xCAFE_BABE_1234_5678);
        let mut total_dij_explored = 0usize;
        let mut total_astar_explored = 0usize;
        let mut total_bidir_explored = 0usize;
        let mut reachable_pairs = 0usize;

        for _ in 0..250 {
            let src = NodeId(rng.next_usize(n) as u32);
            let dst = NodeId(rng.next_usize(n) as u32);

            let res_d = find_route(&graph, src, dst, AlgorithmKind::Dijkstra, &opts);
            let res_a = find_route(&graph, src, dst, AlgorithmKind::AStar, &opts);
            let res_b = find_route(
                &graph,
                src,
                dst,
                AlgorithmKind::BidirectionalDijkstra,
                &opts,
            );

            match (res_d, res_a, res_b) {
                (None, None, None) => {}
                (Some(d), Some(a), Some(b)) => {
                    assert!(
                        (d.total_cost - a.total_cost).abs() < 1e-6,
                        "A* cost mismatch for profile {:?}: dijkstra={} astar={}",
                        profile,
                        d.total_cost,
                        a.total_cost
                    );
                    assert!(
                        (d.total_cost - b.total_cost).abs() < 1e-6,
                        "Bidirectional cost mismatch for profile {:?}: dijkstra={} bidir={}",
                        profile,
                        d.total_cost,
                        b.total_cost
                    );
                    assert_eq!(d.path_nodes.first().copied(), Some(src));
                    assert_eq!(d.path_nodes.last().copied(), Some(dst));
                    assert_eq!(a.path_nodes.first().copied(), Some(src));
                    assert_eq!(a.path_nodes.last().copied(), Some(dst));
                    assert_eq!(b.path_nodes.first().copied(), Some(src));
                    assert_eq!(b.path_nodes.last().copied(), Some(dst));
                    assert_eq!(d.explored_nodes.len(), d.nodes_explored);

                    total_dij_explored += d.nodes_explored;
                    total_astar_explored += a.nodes_explored;
                    total_bidir_explored += b.nodes_explored;
                    reachable_pairs += 1;
                }
                (d, a, b) => panic!(
                    "Reachability mismatch for {:?} -> {:?}: d={}, a={}, b={}",
                    src,
                    dst,
                    d.is_some(),
                    a.is_some(),
                    b.is_some()
                ),
            }
        }

        assert!(reachable_pairs > 200);
        assert!(
            total_astar_explored < total_dij_explored,
            "Expected A* ({}) < Dijkstra ({}) on {:?}",
            total_astar_explored,
            total_dij_explored,
            profile
        );
        assert!(
            total_bidir_explored < total_dij_explored,
            "Expected Bidirectional ({}) < Dijkstra ({}) on {:?}",
            total_bidir_explored,
            total_dij_explored,
            profile
        );
    }
}

#[test]
fn handles_empty_single_oob_and_same_node_edge_cases() {
    let opts = RouteQueryOptions::default();

    let empty = CsrGraph::empty();
    assert!(empty.is_empty());
    assert!(empty.nearest_node(Coord::new(0.0, 0.0)).is_none());
    for alg in AlgorithmKind::ALL {
        assert!(find_route(&empty, NodeId(0), NodeId(0), alg, &opts).is_none());
    }

    let mut single_builder = GraphBuilder::new();
    let n0 = single_builder.add_node(1, Coord::new(6.25, -75.57));
    let single = single_builder.build();
    assert_eq!(single.node_count(), 1);
    assert_eq!(single.edge_count(), 0);
    for alg in AlgorithmKind::ALL {
        let same = find_route(&single, n0, n0, alg, &opts).expect("same node must succeed");
        assert_eq!(same.path_nodes, vec![n0]);
        assert_eq!(same.total_cost, 0.0);
        assert_eq!(same.total_distance_m, 0.0);
        assert_eq!(same.nodes_explored, 1);

        assert!(find_route(&single, n0, NodeId(99), alg, &opts).is_none());
        assert!(find_route(&single, NodeId(99), n0, alg, &opts).is_none());
    }
}

#[test]
fn disconnected_components_and_oneway_trap() {
    let mut b = GraphBuilder::new();
    let a0 = b.add_node(1, Coord::new(6.240, -75.590));
    let a1 = b.add_node(2, Coord::new(6.245, -75.585));
    let iso = b.add_node(3, Coord::new(6.260, -75.560));

    // One-way only from a0 -> a1; iso is completely disconnected.
    b.add_directed_edge(a0, a1, None, 50.0, RoadClass::Primary, 1.0, true);
    let g = b.build();
    let opts = RouteQueryOptions::default();

    for alg in AlgorithmKind::ALL {
        let fwd = find_route(&g, a0, a1, alg, &opts).expect("a0 -> a1 reachable");
        assert_eq!(fwd.path_nodes, vec![a0, a1]);
        assert!(
            find_route(&g, a1, a0, alg, &opts).is_none(),
            "a1 -> a0 must be unreachable due to oneway"
        );
        assert!(
            find_route(&g, a0, iso, alg, &opts).is_none(),
            "a0 -> iso must be unreachable"
        );
    }

    let (scc, _) = g.largest_strongly_connected_component();
    assert_eq!(scc.node_count(), 1);
}

#[test]
fn parallel_edges_select_fastest_or_shortest_correctly() {
    let mut b = GraphBuilder::new();
    let u = b.add_node(1, Coord::new(6.240, -75.580));
    let v = b.add_node(2, Coord::new(6.250, -75.580));

    // Edge 1: Short distance (900 m), slow speed (20 km/h -> 162s)
    b.add_directed_edge(u, v, Some(900.0), 20.0, RoadClass::Residential, 1.0, false);
    // Edge 2: Longer distance (1400 m), motorway speed (110 km/h -> 45.8s)
    b.add_directed_edge(u, v, Some(1400.0), 110.0, RoadClass::Motorway, 1.0, false);
    let g = b.build();

    let dist_opts = RouteQueryOptions {
        profile: CostProfile::ShortestDistance,
        ..Default::default()
    };
    let time_opts = RouteQueryOptions {
        profile: CostProfile::FastestTime,
        ..Default::default()
    };

    for alg in AlgorithmKind::ALL {
        let r_dist = find_route(&g, u, v, alg, &dist_opts).unwrap();
        assert!((r_dist.total_distance_m - 900.0).abs() < 1e-3);

        let r_time = find_route(&g, u, v, alg, &time_opts).unwrap();
        assert!((r_time.total_distance_m - 1400.0).abs() < 1e-3);
        assert!(r_time.total_cost < 50.0);
    }
}

#[test]
fn spatial_nearest_node_snapping_matches_exact_minimum() {
    let graph = build_asymmetric_test_grid(12, 12);
    let target = Coord::new(6.231, -75.588);
    let (snapped, dist) = graph.nearest_node(target).unwrap();

    let mut exact_best = f64::INFINITY;
    for node in graph.nodes() {
        let d = wayforge_core::haversine_meters(target, node.coord);
        if d < exact_best {
            exact_best = d;
        }
    }
    assert!((dist - exact_best).abs() < 1e-6);
    assert!(graph.node(snapped).is_some());
    assert!(graph.estimated_memory_bytes() > graph.node_count() * 16);
}

#[test]
fn spatial_snapping_exact_across_metro_voids() {
    let (graph, _, _) =
        wayforge_core::generate_urban_network(&wayforge_core::UrbanConfig::quickstart_metro());
    let bbox = graph.bounding_box();
    let dlat = bbox.max_lat - bbox.min_lat;
    let dlon = bbox.max_lon - bbox.min_lon;
    let mut rng = Xorshift64(0x1234_5678_9ABC_DEF0);

    for i in 0..100 {
        // Sample across the whole bounding box (including river and central park voids).
        let f_lat = ((rng.next_u64() % 10_000) as f64) / 10_000.0;
        let f_lon = ((rng.next_u64() % 10_000) as f64) / 10_000.0;
        let query = if i < 10 {
            // Explicitly probe inside central park void (~0.66 lat frac, ~0.24 lon frac)
            Coord::new(
                bbox.min_lat + (0.62 + 0.008 * i as f64) * dlat,
                bbox.min_lon + (0.20 + 0.008 * i as f64) * dlon,
            )
        } else {
            Coord::new(bbox.min_lat + f_lat * dlat, bbox.min_lon + f_lon * dlon)
        };

        let (_, snapped_dist) = graph.nearest_node(query).unwrap();
        let mut exact_min = f64::INFINITY;
        for node in graph.nodes() {
            let d = wayforge_core::haversine_meters(query, node.coord);
            if d < exact_min {
                exact_min = d;
            }
        }
        assert!(
            (snapped_dist - exact_min).abs() < 1e-6,
            "Snapping mismatch at sample {i}: grid={snapped_dist} exact={exact_min}"
        );
    }
}
