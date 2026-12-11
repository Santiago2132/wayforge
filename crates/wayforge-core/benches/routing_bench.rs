use std::hint::black_box;
use std::time::Duration;

use criterion::{criterion_group, criterion_main, Criterion};
use wayforge_core::{
    find_route_with_workspace, generate_urban_network, AlgorithmKind, CostProfile,
    RouteQueryOptions, SearchWorkspace, UrbanConfig,
};

fn bench_graph_construction(c: &mut Criterion) {
    let mut group = c.benchmark_group("graph_construction");
    group.sample_size(20);
    group.warm_up_time(Duration::from_millis(500));
    group.measurement_time(Duration::from_millis(1500));

    let quickstart_cfg = UrbanConfig::quickstart_metro();
    group.bench_function("quickstart_metro_5k", |b| {
        b.iter(|| black_box(generate_urban_network(black_box(&quickstart_cfg))))
    });

    let large_cfg = UrbanConfig::large_metro();
    group.bench_function("large_metro_25k", |b| {
        b.iter(|| black_box(generate_urban_network(black_box(&large_cfg))))
    });

    group.finish();
}

fn bench_routing_5k(c: &mut Criterion) {
    let (graph, _, presets) = generate_urban_network(&UrbanConfig::quickstart_metro());
    let diagonal = presets.last().expect("full_metro_diagonal preset");
    let opts = RouteQueryOptions {
        profile: CostProfile::FastestTime,
        collect_explored: false,
        max_explored_coords: 0,
    };

    let mut ws = SearchWorkspace::new();
    // Warm up internal workspace buffers outside the timed loop.
    let _ = find_route_with_workspace(
        &graph,
        diagonal.source_node,
        diagonal.target_node,
        AlgorithmKind::BidirectionalDijkstra,
        &opts,
        &mut ws,
    );

    let mut group = c.benchmark_group("routing_metro_5k");
    group.sample_size(60);
    group.warm_up_time(Duration::from_millis(600));
    group.measurement_time(Duration::from_millis(1800));

    group.bench_function("dijkstra", |b| {
        b.iter(|| {
            black_box(find_route_with_workspace(
                black_box(&graph),
                diagonal.source_node,
                diagonal.target_node,
                AlgorithmKind::Dijkstra,
                &opts,
                &mut ws,
            ))
        })
    });

    group.bench_function("astar_haversine", |b| {
        b.iter(|| {
            black_box(find_route_with_workspace(
                black_box(&graph),
                diagonal.source_node,
                diagonal.target_node,
                AlgorithmKind::AStar,
                &opts,
                &mut ws,
            ))
        })
    });

    group.bench_function("bidirectional_dijkstra", |b| {
        b.iter(|| {
            black_box(find_route_with_workspace(
                black_box(&graph),
                diagonal.source_node,
                diagonal.target_node,
                AlgorithmKind::BidirectionalDijkstra,
                &opts,
                &mut ws,
            ))
        })
    });

    group.finish();
}

fn bench_routing_25k(c: &mut Criterion) {
    let (graph, _, presets) = generate_urban_network(&UrbanConfig::large_metro());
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

    let mut group = c.benchmark_group("routing_metro_25k");
    group.sample_size(50);
    group.warm_up_time(Duration::from_millis(600));
    group.measurement_time(Duration::from_millis(1800));

    group.bench_function("dijkstra", |b| {
        b.iter(|| {
            black_box(find_route_with_workspace(
                black_box(&graph),
                diagonal.source_node,
                diagonal.target_node,
                AlgorithmKind::Dijkstra,
                &opts,
                &mut ws,
            ))
        })
    });

    group.bench_function("astar_haversine", |b| {
        b.iter(|| {
            black_box(find_route_with_workspace(
                black_box(&graph),
                diagonal.source_node,
                diagonal.target_node,
                AlgorithmKind::AStar,
                &opts,
                &mut ws,
            ))
        })
    });

    group.bench_function("bidirectional_dijkstra", |b| {
        b.iter(|| {
            black_box(find_route_with_workspace(
                black_box(&graph),
                diagonal.source_node,
                diagonal.target_node,
                AlgorithmKind::BidirectionalDijkstra,
                &opts,
                &mut ws,
            ))
        })
    });

    group.finish();
}

criterion_group!(
    benches,
    bench_graph_construction,
    bench_routing_5k,
    bench_routing_25k
);
criterion_main!(benches);
