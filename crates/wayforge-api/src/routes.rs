use std::sync::Arc;

use axum::extract::{Query, State};
use axum::routing::{get, post};
use axum::{Json, Router};
use serde_json::json;
use tower_http::cors::CorsLayer;
use tower_http::trace::TraceLayer;
use wayforge_core::{
    find_route, find_route_with_workspace, with_thread_workspace, AlgorithmKind, Coord, NodeId,
    RouteQueryOptions, RouteResult,
};

use crate::error::ApiError;
use crate::models::{
    AlgorithmComparisonEntry, AlgorithmDescriptor, CompareRequest, CompareResponse,
    GraphPreviewQuery, GraphPreviewResponse, HealthResponse, PreviewEdge, RouteRequest,
    RouteResponse, SnappedEndpoint, StatsResponse,
};
use crate::state::AppState;

/// Constructs the complete Axum router with CORS and HTTP request tracing.
pub fn build_router(state: Arc<AppState>) -> Router {
    Router::new()
        .route("/health", get(health))
        .route("/api/stats", get(stats))
        .route("/api/graph/preview", get(graph_preview))
        .route("/api/route", post(compute_route))
        .route("/api/compare", post(compare_algorithms))
        .layer(CorsLayer::permissive())
        .layer(TraceLayer::new_for_http())
        .with_state(state)
}

async fn health(State(state): State<Arc<AppState>>) -> Json<HealthResponse> {
    Json(HealthResponse {
        status: "ok",
        service: "wayforge-api",
        version: env!("CARGO_PKG_VERSION"),
        uptime_seconds: state.started_at.elapsed().as_secs(),
    })
}

async fn stats(State(state): State<Arc<AppState>>) -> Json<StatsResponse> {
    let mem_bytes = state.graph.estimated_memory_bytes();
    Json(StatsResponse {
        nodes: state.graph.node_count(),
        edges: state.graph.edge_count(),
        estimated_memory_bytes: mem_bytes,
        estimated_memory_human: format_bytes(mem_bytes),
        graph_load_time_ms: (state.report.load_time_us as f64) / 1_000.0,
        graph_load_time_us: state.report.load_time_us,
        dataset_name: state.report.dataset_name.clone(),
        dataset_source: state.report.source.clone(),
        bounding_box: state.graph.bounding_box(),
        active_algorithms: AlgorithmKind::ALL
            .iter()
            .map(|a| AlgorithmDescriptor {
                id: a.as_str(),
                name: a.display_name(),
            })
            .collect(),
        cost_profiles: vec!["fastest_time", "shortest_distance", "simulated_traffic"],
        presets: state.presets.clone(),
    })
}

async fn graph_preview(
    State(state): State<Arc<AppState>>,
    Query(query): Query<GraphPreviewQuery>,
) -> Json<GraphPreviewResponse> {
    let max_edges = query.max_edges.unwrap_or(18_000).clamp(100, 40_000);
    let all_edges = state.graph.edges();
    let total_edges = all_edges.len();

    let mut preview_edges = Vec::with_capacity(total_edges.min(max_edges));
    let mut visited_undirected =
        std::collections::HashSet::with_capacity(total_edges.min(max_edges));

    // When sampling huge OSM extracts, prioritize arterial road classes (Motorway..Residential)
    // and deduplicate bidirectional pairs visually to halve payload size while preserving full topology.
    for tier in 0..=6u8 {
        if preview_edges.len() >= max_edges {
            break;
        }
        for edge in all_edges {
            if edge.road_class.tier_rank() != tier {
                continue;
            }
            let key = if !edge.oneway {
                let a = edge.source.min(edge.target);
                let b = edge.source.max(edge.target);
                ((a as u64) << 32) | (b as u64)
            } else {
                ((edge.source as u64) << 32) | (edge.target as u64) | (1u64 << 63)
            };
            if !visited_undirected.insert(key) {
                continue;
            }

            let Some(src_node) = state.graph.node(NodeId(edge.source)) else {
                continue;
            };
            let Some(dst_node) = state.graph.node(NodeId(edge.target)) else {
                continue;
            };

            preview_edges.push(PreviewEdge {
                source: edge.source,
                target: edge.target,
                from: [src_node.coord.lon, src_node.coord.lat],
                to: [dst_node.coord.lon, dst_node.coord.lat],
                road_class: edge.road_class.as_str(),
                speed_kmh: edge.max_speed_kmh,
                traffic_factor: edge.traffic_factor,
                oneway: edge.oneway,
            });
            if preview_edges.len() >= max_edges {
                break;
            }
        }
    }

    Json(GraphPreviewResponse {
        bounding_box: state.graph.bounding_box(),
        total_nodes: state.graph.node_count(),
        total_edges,
        sampled_edges: preview_edges.len(),
        edges: preview_edges,
        presets: state.presets.clone(),
    })
}

async fn compute_route(
    State(state): State<Arc<AppState>>,
    Json(req): Json<RouteRequest>,
) -> Result<Json<RouteResponse>, ApiError> {
    let (source, target) =
        resolve_endpoints(&state, req.source_node, req.target_node, req.start, req.end)?;

    let algorithm = req.algorithm.unwrap_or(AlgorithmKind::AStar);
    let profile_kind = req.profile.unwrap_or_default();
    let profile = req
        .traffic_config
        .unwrap_or_default()
        .into_profile(profile_kind);
    let collect_explored = req.include_explored.unwrap_or(true);

    let options = RouteQueryOptions {
        profile,
        collect_explored,
        max_explored_coords: 50_000,
    };

    let result = find_route(
        &state.graph,
        NodeId(source.node_id),
        NodeId(target.node_id),
        algorithm,
        &options,
    )
    .ok_or_else(|| {
        ApiError::NotFound(format!(
            "No routable path found between node {} and node {}",
            source.node_id, target.node_id
        ))
    })?;

    let node_count = state.graph.node_count().max(1);
    let explored_pct = ((result.nodes_explored as f64) / (node_count as f64)) * 100.0;
    let geojson = build_geojson_feature(&state, &result, profile.as_str());
    let explored_coords = nodes_to_lon_lat(&state, &result.explored_nodes);

    Ok(Json(RouteResponse {
        algorithm: result.algorithm.as_str(),
        algorithm_label: result.algorithm.display_name(),
        profile: profile.as_str(),
        cost_unit: profile.cost_unit(),
        source,
        target,
        total_distance_m: result.total_distance_m,
        estimated_time_s: result.estimated_time_s,
        total_cost: result.total_cost,
        path_node_count: result.path_nodes.len(),
        nodes_explored: result.nodes_explored,
        explored_pct,
        latency_us: result.latency_us,
        latency_ns: result.latency_ns,
        geojson,
        explored_coords,
    }))
}

async fn compare_algorithms(
    State(state): State<Arc<AppState>>,
    Json(req): Json<CompareRequest>,
) -> Result<Json<CompareResponse>, ApiError> {
    let (source, target) =
        resolve_endpoints(&state, req.source_node, req.target_node, req.start, req.end)?;

    let profile_kind = req.profile.unwrap_or_default();
    let profile = req
        .traffic_config
        .unwrap_or_default()
        .into_profile(profile_kind);
    let collect_explored = req.include_explored.unwrap_or(true);

    let options = RouteQueryOptions {
        profile,
        collect_explored,
        max_explored_coords: 50_000,
    };

    // Pre-size thread-local workspace so first-call vector allocation doesn't skew Dijkstra.
    with_thread_workspace(|ws| {
        let _ = find_route_with_workspace(
            &state.graph,
            NodeId(source.node_id),
            NodeId(source.node_id),
            AlgorithmKind::BidirectionalDijkstra,
            &options,
            ws,
        );
    });

    let mut results = Vec::with_capacity(AlgorithmKind::ALL.len());
    for alg in AlgorithmKind::ALL {
        let res = find_route(
            &state.graph,
            NodeId(source.node_id),
            NodeId(target.node_id),
            alg,
            &options,
        )
        .ok_or_else(|| {
            ApiError::NotFound(format!(
                "No routable path found between node {} and node {}",
                source.node_id, target.node_id
            ))
        })?;
        results.push(res);
    }

    let baseline = &results[0];
    let baseline_explored = baseline.nodes_explored.max(1) as f64;
    let baseline_ns = baseline.latency_ns.max(1) as f64;
    let total_nodes = state.graph.node_count().max(1) as f64;

    let optimal_cost_verified = results
        .iter()
        .all(|r| (r.total_cost - baseline.total_cost).abs() < 1e-4);

    let comparisons = results
        .iter()
        .map(|r| {
            let explored_pct = ((r.nodes_explored as f64) / total_nodes) * 100.0;
            let reduction =
                ((baseline_explored - (r.nodes_explored as f64)) / baseline_explored) * 100.0;
            let speedup = baseline_ns / (r.latency_ns.max(1) as f64);
            AlgorithmComparisonEntry {
                algorithm: r.algorithm.as_str(),
                algorithm_label: r.algorithm.display_name(),
                nodes_explored: r.nodes_explored,
                explored_pct,
                explored_reduction_pct: reduction,
                latency_us: r.latency_us,
                latency_ns: r.latency_ns,
                speedup_vs_dijkstra: speedup,
                total_cost: r.total_cost,
                total_distance_m: r.total_distance_m,
                estimated_time_s: r.estimated_time_s,
                explored_coords: nodes_to_lon_lat(&state, &r.explored_nodes),
            }
        })
        .collect();

    // Use A* result (index 1) for canonical GeoJSON path.
    let canonical = &results[1];
    let geojson = build_geojson_feature(&state, canonical, profile.as_str());

    Ok(Json(CompareResponse {
        profile: profile.as_str(),
        cost_unit: profile.cost_unit(),
        source,
        target,
        optimal_cost_verified,
        total_distance_m: canonical.total_distance_m,
        estimated_time_s: canonical.estimated_time_s,
        total_cost: canonical.total_cost,
        path_node_count: canonical.path_nodes.len(),
        geojson,
        comparisons,
    }))
}

fn resolve_endpoints(
    state: &AppState,
    source_node: Option<u32>,
    target_node: Option<u32>,
    start: Option<Coord>,
    end: Option<Coord>,
) -> Result<(SnappedEndpoint, SnappedEndpoint), ApiError> {
    let source = resolve_single_endpoint(state, source_node, start, "start")?;
    let target = resolve_single_endpoint(state, target_node, end, "end")?;
    Ok((source, target))
}

fn resolve_single_endpoint(
    state: &AppState,
    node_id: Option<u32>,
    coord: Option<Coord>,
    label: &str,
) -> Result<SnappedEndpoint, ApiError> {
    if let Some(id) = node_id {
        let rec = state.graph.node(NodeId(id)).ok_or_else(|| {
            ApiError::BadRequest(format!("{label} node_id {id} is out of graph bounds"))
        })?;
        return Ok(SnappedEndpoint {
            node_id: rec.id.0,
            coord: rec.coord,
            snap_distance_m: 0.0,
        });
    }

    let c = coord.ok_or_else(|| {
        ApiError::BadRequest(format!(
            "Missing {label} location: provide either `{label}: {{ lat, lon }}` or `{label}_node`"
        ))
    })?;

    if !c.is_valid() {
        return Err(ApiError::Unprocessable(format!(
            "Invalid WGS84 {label} coordinate: lat={}, lon={}",
            c.lat, c.lon
        )));
    }

    let (snapped_id, snap_distance_m) = state
        .graph
        .nearest_node(c)
        .ok_or_else(|| ApiError::NotFound("Loaded graph is empty".to_string()))?;

    let rec = state.graph.node(snapped_id).ok_or_else(|| {
        ApiError::Internal("Snapped node missing from CSR vertex table".to_string())
    })?;

    Ok(SnappedEndpoint {
        node_id: rec.id.0,
        coord: rec.coord,
        snap_distance_m,
    })
}

fn nodes_to_lon_lat(state: &AppState, nodes: &[NodeId]) -> Vec<[f64; 2]> {
    nodes
        .iter()
        .filter_map(|&id| state.graph.node(id).map(|n| [n.coord.lon, n.coord.lat]))
        .collect()
}

fn build_geojson_feature(
    state: &AppState,
    result: &RouteResult,
    profile_name: &str,
) -> serde_json::Value {
    let coordinates = nodes_to_lon_lat(state, &result.path_nodes);
    json!({
        "type": "Feature",
        "properties": {
            "algorithm": result.algorithm.as_str(),
            "profile": profile_name,
            "total_distance_m": result.total_distance_m,
            "estimated_time_s": result.estimated_time_s,
            "total_cost": result.total_cost,
            "nodes_explored": result.nodes_explored,
            "latency_us": result.latency_us
        },
        "geometry": {
            "type": "LineString",
            "coordinates": coordinates
        }
    })
}

fn format_bytes(bytes: usize) -> String {
    if bytes >= 1_048_576 {
        format!("{:.2} MiB", (bytes as f64) / 1_048_576.0)
    } else if bytes >= 1024 {
        format!("{:.1} KiB", (bytes as f64) / 1024.0)
    } else {
        format!("{bytes} B")
    }
}
