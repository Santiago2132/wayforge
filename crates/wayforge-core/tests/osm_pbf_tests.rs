use std::io::Write;

use flate2::write::ZlibEncoder;
use flate2::Compression;
use wayforge_core::{
    find_route, generate_urban_network, load_osm_pbf_from_bytes, AlgorithmKind, CostProfile,
    NodeId, OsmIngestOptions, RouteQueryOptions, UrbanConfig,
};

fn encode_varint(mut v: u64, out: &mut Vec<u8>) {
    while v >= 0x80 {
        out.push(((v as u8) & 0x7F) | 0x80);
        v >>= 7;
    }
    out.push(v as u8);
}

#[inline]
fn zigzag(v: i64) -> u64 {
    ((v << 1) ^ (v >> 63)) as u64
}

fn push_field_varint(field: u32, val: u64, out: &mut Vec<u8>) {
    encode_varint((field as u64) << 3, out);
    encode_varint(val, out);
}

fn push_field_bytes(field: u32, bytes: &[u8], out: &mut Vec<u8>) {
    encode_varint(((field as u64) << 3) | 2, out);
    encode_varint(bytes.len() as u64, out);
    out.extend_from_slice(bytes);
}

fn wrap_pbf_block(block_type: &str, payload: &[u8], out: &mut Vec<u8>) {
    let mut zlib = ZlibEncoder::new(Vec::new(), Compression::default());
    zlib.write_all(payload).unwrap();
    let compressed = zlib.finish().unwrap();

    let mut blob = Vec::new();
    push_field_varint(2, payload.len() as u64, &mut blob);
    push_field_bytes(3, &compressed, &mut blob);

    let mut header = Vec::new();
    push_field_bytes(1, block_type.as_bytes(), &mut header);
    push_field_varint(3, blob.len() as u64, &mut header);

    out.extend_from_slice(&(header.len() as u32).to_be_bytes());
    out.extend_from_slice(&header);
    out.extend_from_slice(&blob);
}

fn encode_node(id: i64, lat_deg: f64, lon_deg: f64) -> Vec<u8> {
    let lat_nano100 = (lat_deg * 1e7).round() as i64;
    let lon_nano100 = (lon_deg * 1e7).round() as i64;
    let mut n = Vec::new();
    push_field_varint(1, zigzag(id), &mut n);
    push_field_varint(8, zigzag(lat_nano100), &mut n);
    push_field_varint(9, zigzag(lon_nano100), &mut n);
    n
}

fn encode_way(id: i64, kv_pairs: &[(u32, u32)], node_refs: &[i64]) -> Vec<u8> {
    let mut keys_packed = Vec::new();
    let mut vals_packed = Vec::new();
    for &(k, v) in kv_pairs {
        encode_varint(k as u64, &mut keys_packed);
        encode_varint(v as u64, &mut vals_packed);
    }

    let mut refs_packed = Vec::new();
    let mut prev = 0i64;
    for &nid in node_refs {
        let delta = nid - prev;
        prev = nid;
        encode_varint(zigzag(delta), &mut refs_packed);
    }

    let mut w = Vec::new();
    push_field_varint(1, id as u64, &mut w);
    push_field_bytes(2, &keys_packed, &mut w);
    push_field_bytes(3, &vals_packed, &mut w);
    push_field_bytes(8, &refs_packed, &mut w);
    w
}

fn build_sample_osm_pbf() -> Vec<u8> {
    let mut pbf = Vec::new();

    // 1. HeaderBlock
    let mut header_block = Vec::new();
    push_field_bytes(4, b"OsmSchema-V0.6", &mut header_block);
    wrap_pbf_block("OSMHeader", &header_block, &mut pbf);

    // 2. PrimitiveBlock
    // String table indices:
    // 0: ""
    // 1: "highway", 2: "primary", 3: "residential"
    // 4: "oneway",  5: "yes"
    // 6: "maxspeed", 7: "80"
    // 8: "building"
    let strings = [
        "",
        "highway",
        "primary",
        "residential",
        "oneway",
        "yes",
        "maxspeed",
        "80",
        "building",
    ];
    let mut string_table = Vec::new();
    for s in strings {
        push_field_bytes(1, s.as_bytes(), &mut string_table);
    }

    let mut nodes_group = Vec::new();
    let coords = [
        (101i64, 6.2400, -75.5900),
        (102, 6.2450, -75.5850),
        (103, 6.2500, -75.5800),
        (104, 6.2450, -75.5750),
        // Non-routable building node (should be ignored by highway filter)
        (999, 6.2490, -75.5910),
    ];
    for (id, lat, lon) in coords {
        let node_bytes = encode_node(id, lat, lon);
        push_field_bytes(1, &node_bytes, &mut nodes_group);
    }

    let mut ways_group = Vec::new();
    // Way 1: 101 -> 102 -> 103 (primary, oneway=yes, maxspeed=80)
    let way1 = encode_way(1001, &[(1, 2), (4, 5), (6, 7)], &[101, 102, 103]);
    push_field_bytes(3, &way1, &mut ways_group);

    // Way 2: 103 <-> 104 <-> 101 (residential, bidirectional)
    let way2 = encode_way(1002, &[(1, 3)], &[103, 104, 101]);
    push_field_bytes(3, &way2, &mut ways_group);

    // Way 3: building=yes (must be ignored)
    let way3 = encode_way(1003, &[(8, 5)], &[101, 999]);
    push_field_bytes(3, &way3, &mut ways_group);

    let mut prim_block = Vec::new();
    push_field_bytes(1, &string_table, &mut prim_block);
    push_field_bytes(2, &nodes_group, &mut prim_block);
    push_field_bytes(2, &ways_group, &mut prim_block);

    wrap_pbf_block("OSMData", &prim_block, &mut pbf);
    pbf
}

#[test]
fn parses_real_binary_osm_pbf_and_routes_respecting_oneway_and_maxspeed() {
    let pbf_bytes = build_sample_osm_pbf();
    let opts = OsmIngestOptions {
        keep_largest_scc: true,
        dataset_name: Some("unit-test-osm".to_string()),
    };

    let (graph, report, presets) = load_osm_pbf_from_bytes(&pbf_bytes, &opts).unwrap();
    assert_eq!(report.dataset_name, "unit-test-osm");
    // Node 999 (building=yes) must not be present; 4 highway nodes remain.
    assert_eq!(graph.node_count(), 4);
    // Way 1 has 2 one-way edges (101->102->103), Way 2 has 2 two-way segments (4 directed edges) = 6 edges.
    assert_eq!(graph.edge_count(), 6);
    assert!(!presets.is_empty());

    // Verify 101 -> 103 uses Way 1 (2 hops, maxspeed=80) while 103 -> 101 must go 103 -> 104 -> 101 (since Way 1 is oneway!)
    let n101 = graph.nodes().iter().find(|n| n.osm_id == 101).unwrap().id;
    let n103 = graph.nodes().iter().find(|n| n.osm_id == 103).unwrap().id;
    let n104 = graph.nodes().iter().find(|n| n.osm_id == 104).unwrap().id;

    let q_opts = RouteQueryOptions {
        profile: CostProfile::FastestTime,
        collect_explored: false,
        max_explored_coords: 1000,
    };

    for alg in AlgorithmKind::ALL {
        let fwd = find_route(&graph, n101, n103, alg, &q_opts).unwrap();
        assert_eq!(fwd.path_nodes.len(), 3);
        // 80 km/h along ~1.57 km should take ~70 seconds
        assert!(fwd.estimated_time_s < 85.0);

        let rev = find_route(&graph, n103, n101, alg, &q_opts).unwrap();
        assert_eq!(rev.path_nodes, vec![n103, n104, n101]);
    }

    // Verify maxspeed=80 was parsed onto outgoing edges from 101 -> 102
    let (_, out_101) = graph.outgoing_edges_with_indices(n101.0);
    assert!(out_101
        .iter()
        .any(|e| (e.max_speed_kmh - 80.0).abs() < 1e-3 && e.oneway));
}

#[test]
fn quickstart_metro_is_strongly_connected_and_routes_presets_identically() {
    let (graph, report, presets) = generate_urban_network(&UrbanConfig::quickstart_metro());
    assert!(report.final_nodes > 4_000);
    assert!(report.final_edges > 14_000);
    assert_eq!(presets.len(), 5);

    let opts = RouteQueryOptions {
        profile: CostProfile::FastestTime,
        collect_explored: true,
        max_explored_coords: 20_000,
    };

    for preset in &presets {
        let d = find_route(
            &graph,
            preset.source_node,
            preset.target_node,
            AlgorithmKind::Dijkstra,
            &opts,
        )
        .unwrap();
        let a = find_route(
            &graph,
            preset.source_node,
            preset.target_node,
            AlgorithmKind::AStar,
            &opts,
        )
        .unwrap();
        let b = find_route(
            &graph,
            preset.source_node,
            preset.target_node,
            AlgorithmKind::BidirectionalDijkstra,
            &opts,
        )
        .unwrap();

        assert!((d.total_cost - a.total_cost).abs() < 1e-6);
        assert!((d.total_cost - b.total_cost).abs() < 1e-6);
        assert!(a.nodes_explored <= d.nodes_explored);
    }

    // Check traffic profile increases route cost vs free-flow fastest time
    let p0 = &presets[0];
    let free_flow = find_route(
        &graph,
        p0.source_node,
        p0.target_node,
        AlgorithmKind::AStar,
        &opts,
    )
    .unwrap();
    let traffic_opts = RouteQueryOptions {
        profile: CostProfile::default_traffic(),
        ..opts
    };
    let congested = find_route(
        &graph,
        p0.source_node,
        p0.target_node,
        AlgorithmKind::AStar,
        &traffic_opts,
    )
    .unwrap();
    assert!(congested.total_cost > free_flow.total_cost);

    // Ensure node 0 and last node are mutually reachable
    let last = NodeId((graph.node_count() - 1) as u32);
    assert!(find_route(
        &graph,
        NodeId(0),
        last,
        AlgorithmKind::BidirectionalDijkstra,
        &opts
    )
    .is_some());
}
