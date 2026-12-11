use std::sync::Arc;

use axum::body::to_bytes;
use axum::http::{Request, StatusCode};
use serde_json::{json, Value};
use tower::ServiceExt;
use wayforge_api::{build_router, AppState};
use wayforge_core::{generate_urban_network, UrbanConfig};

fn test_app() -> axum::Router {
    let (graph, report, presets) = generate_urban_network(&UrbanConfig::quickstart_metro());
    let state = Arc::new(AppState::new(graph, report, presets));
    build_router(state)
}

async fn read_json(resp: axum::response::Response) -> (StatusCode, Value) {
    let status = resp.status();
    let bytes = to_bytes(resp.into_body(), usize::MAX).await.unwrap();
    let json: Value = serde_json::from_slice(&bytes).unwrap();
    (status, json)
}

#[tokio::test]
async fn health_and_stats_endpoints_return_valid_metadata() {
    let app = test_app();

    let (status, health) = read_json(
        app.clone()
            .oneshot(
                Request::builder()
                    .uri("/health")
                    .body(axum::body::Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap(),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(health["status"], "ok");
    assert_eq!(health["service"], "wayforge-api");

    let (status, stats) = read_json(
        app.oneshot(
            Request::builder()
                .uri("/api/stats")
                .body(axum::body::Body::empty())
                .unwrap(),
        )
        .await
        .unwrap(),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert!(stats["nodes"].as_u64().unwrap() > 4_000);
    assert!(stats["edges"].as_u64().unwrap() > 14_000);
    assert_eq!(stats["active_algorithms"].as_array().unwrap().len(), 3);
    assert_eq!(stats["presets"].as_array().unwrap().len(), 5);
}

#[tokio::test]
async fn graph_preview_respects_max_edges_sampling() {
    let app = test_app();

    let (status, preview) = read_json(
        app.oneshot(
            Request::builder()
                .uri("/api/graph/preview?max_edges=500")
                .body(axum::body::Body::empty())
                .unwrap(),
        )
        .await
        .unwrap(),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(preview["sampled_edges"], 500);
    assert_eq!(preview["edges"].as_array().unwrap().len(), 500);
}

#[tokio::test]
async fn route_and_compare_endpoints_return_geojson_and_verified_optimality() {
    let app = test_app();

    let (_, stats) = read_json(
        app.clone()
            .oneshot(
                Request::builder()
                    .uri("/api/stats")
                    .body(axum::body::Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap(),
    )
    .await;
    let preset0 = &stats["presets"][0];
    let start = preset0["start"].clone();
    let end = preset0["end"].clone();

    let route_payload = json!({
        "start": start,
        "end": end,
        "algorithm": "astar",
        "profile": "fastest_time",
        "include_explored": true
    });

    let (status, route) = read_json(
        app.clone()
            .oneshot(
                Request::builder()
                    .method("POST")
                    .uri("/api/route")
                    .header("content-type", "application/json")
                    .body(axum::body::Body::from(route_payload.to_string()))
                    .unwrap(),
            )
            .await
            .unwrap(),
    )
    .await;

    assert_eq!(status, StatusCode::OK);
    assert_eq!(route["algorithm"], "astar");
    assert_eq!(route["geojson"]["type"], "Feature");
    assert_eq!(route["geojson"]["geometry"]["type"], "LineString");
    let explored = route["nodes_explored"].as_u64().unwrap();
    assert!(explored > 0);
    assert_eq!(
        route["explored_coords"].as_array().unwrap().len() as u64,
        explored
    );

    let compare_payload = json!({
        "start": start,
        "end": end,
        "profile": "simulated_traffic",
        "traffic_config": {
            "congestion_multiplier": 1.4,
            "highway_penalty": 1.3
        }
    });

    let (status, cmp) = read_json(
        app.oneshot(
            Request::builder()
                .method("POST")
                .uri("/api/compare")
                .header("content-type", "application/json")
                .body(axum::body::Body::from(compare_payload.to_string()))
                .unwrap(),
        )
        .await
        .unwrap(),
    )
    .await;

    assert_eq!(status, StatusCode::OK);
    assert_eq!(cmp["optimal_cost_verified"], true);
    assert_eq!(cmp["comparisons"].as_array().unwrap().len(), 3);
}

#[tokio::test]
async fn structured_json_errors_on_invalid_coordinates_and_oob_nodes() {
    let app = test_app();

    let bad_coord_payload = json!({
        "start": { "lat": 999.0, "lon": -75.58 },
        "end": { "lat": 6.24, "lon": -75.57 }
    });
    let (status, err1) = read_json(
        app.clone()
            .oneshot(
                Request::builder()
                    .method("POST")
                    .uri("/api/route")
                    .header("content-type", "application/json")
                    .body(axum::body::Body::from(bad_coord_payload.to_string()))
                    .unwrap(),
            )
            .await
            .unwrap(),
    )
    .await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(err1["error"]["code"], "INVALID_COORDINATES");

    let oob_payload = json!({
        "source_node": 999999,
        "target_node": 1
    });
    let (status, err2) = read_json(
        app.oneshot(
            Request::builder()
                .method("POST")
                .uri("/api/route")
                .header("content-type", "application/json")
                .body(axum::body::Body::from(oob_payload.to_string()))
                .unwrap(),
        )
        .await
        .unwrap(),
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    assert_eq!(err2["error"]["code"], "BAD_REQUEST");
}
