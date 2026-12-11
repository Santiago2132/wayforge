use std::hint::black_box;
use std::time::Instant;

use wayforge_core::{
    find_route_with_workspace, generate_urban_network, AlgorithmKind, CostProfile,
    RouteQueryOptions, SearchWorkspace, UrbanConfig,
};

fn report_dataset(cfg: &UrbanConfig) {
    let (graph, report, presets) = generate_urban_network(cfg);
    let mem = graph.estimated_memory_bytes();
    let n = graph.node_count();
    let e = graph.edge_count();

    println!("============================================================");
    println!("DATASET: {}", report.dataset_name);
    println!(
        "Nodes: {} | Directed Edges: {} | Build Time: {:.2} ms",
        n,
        e,
        report.load_time_us as f64 / 1000.0
    );
    println!(
        "CSR Memory: {} bytes ({:.2} KiB / {:.2} MiB) | {:.1} B/node | {:.1} B/edge",
        mem,
        mem as f64 / 1024.0,
        mem as f64 / 1_048_576.0,
        mem as f64 / n.max(1) as f64,
        mem as f64 / e.max(1) as f64
    );

    let diagonal = presets.last().expect("full_metro_diagonal preset");
    let opts = RouteQueryOptions {
        profile: CostProfile::FastestTime,
        collect_explored: false,
        max_explored_coords: 0,
    };

    let mut ws = SearchWorkspace::new();
    let _ = find_route_with_workspace(
        &graph,
        diagonal.source_node,
        diagonal.target_node,
        AlgorithmKind::BidirectionalDijkstra,
        &opts,
        &mut ws,
    );

    let mut baseline_explored = 1usize;
    let mut baseline_ns = 1.0f64;

    println!(
        "Route: {} ({:?} -> {:?})",
        diagonal.name, diagonal.source_node, diagonal.target_node
    );
    for alg in AlgorithmKind::ALL {
        let mut last = None;
        let iters = 200usize;
        let t0 = Instant::now();
        for _ in 0..iters {
            let res = find_route_with_workspace(
                &graph,
                diagonal.source_node,
                diagonal.target_node,
                alg,
                &opts,
                &mut ws,
            )
            .unwrap();
            last = Some(black_box(res));
        }
        let elapsed_ns = t0.elapsed().as_nanos() as f64 / iters as f64;
        let r = last.unwrap();

        if alg == AlgorithmKind::Dijkstra {
            baseline_explored = r.nodes_explored;
            baseline_ns = elapsed_ns;
        }
        let reduction = ((baseline_explored as f64 - r.nodes_explored as f64)
            / baseline_explored as f64)
            * 100.0;
        let speedup = baseline_ns / elapsed_ns.max(1.0);

        println!(
            "  {:<24} | explored: {:>6} ({:>5.1}% of graph, {:>+6.1}% vs Dij) | avg latency: {:>8.2} us ({:.2}x) | dist: {:.2} km | time: {:.1}s",
            alg.display_name(),
            r.nodes_explored,
            (r.nodes_explored as f64 / n as f64) * 100.0,
            -reduction,
            elapsed_ns / 1000.0,
            speedup,
            r.total_distance_m / 1000.0,
            r.estimated_time_s
        );
    }
}

fn main() {
    println!(
        "Arch: {} | OS: {}",
        std::env::consts::ARCH,
        std::env::consts::OS
    );
    report_dataset(&UrbanConfig::quickstart_metro());
    report_dataset(&UrbanConfig::large_metro());
}
