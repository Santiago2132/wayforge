# AGENTS.md — Wayforge Engineering & Development Guide

This document defines the architecture, invariants, Git Flow workflow, and development commands for **Wayforge** (`Santiago2132/wayforge`).

## 1. Repository Architecture

Wayforge is structured as a modular Cargo workspace paired with a React + TypeScript interactive geospatial visualizer:

- `crates/wayforge-core/` — Pure Rust routing engine & geospatial graph library:
  - Double-ended Compressed Sparse Row (`CsrGraph`) storing contiguous forward (`row_offsets`, `edges`) and reverse (`rev_row_offsets`, `rev_sources`, `rev_edge_indices`) adjacency arrays for cache-local traversal and minimal RAM footprint.
  - Spatial bucket grid (`SpatialGrid`) for fast nearest-node snapping (`nearest_node`).
  - Thread-local & reusable `SearchWorkspace` using generation counters (`u32` epoch stamps) to achieve zero per-query heap allocations on repeated route queries.
  - Algorithms: `Dijkstra`, `A*` (admissible Haversine heuristic), and `Bidirectional Dijkstra` (exact `top_f + top_b >= best_cost` stopping criterion).
  - Cost profiles: `ShortestDistance`, `FastestTime`, and `SimulatedTraffic`.
  - Ingestion: streaming two-pass OpenStreetMap `.osm.pbf` loader (`osmpbf`) + deterministic realistic metropolitan road network generator (`UrbanConfig::quickstart_metro()` & `large_metro()`) with Tarjan SCC extraction.
  - Criterion benchmarks (`benches/routing_bench.rs`) and deterministic search-space metrics (`examples/bench_metrics.rs`).
- `crates/wayforge-api/` — Axum + Tokio REST API server (`GET /health`, `GET /api/stats`, `GET /api/graph/preview`, `POST /api/route`, `POST /api/compare`) with structured JSON error handling, CORS, and CLI/env configuration (`clap`).
- `web/` — Vite + React + TypeScript interactive dark-mode cockpit with high-DPI HTML5 Canvas road network rendering, wavefront exploration replay, GeoJSON export, and side-by-side 3-algorithm comparison.
- `scripts/` — One-command full-stack launchers (`dev.sh`, `dev.ps1`) and root `Makefile`.

## 2. Core Invariants

1. **Algorithmic Optimality**: For any non-negative edge cost profile (`ShortestDistance`, `FastestTime`, `SimulatedTraffic` with multipliers >= 1.0), `Dijkstra`, `A*`, and `Bidirectional Dijkstra` MUST produce identical optimal path costs (within floating-point tolerance `< 1e-6`).
2. **Admissible Heuristics**: `A*` time heuristics divide Haversine great-circle distance by `graph.max_speed_mps()` (the global maximum edge speed in m/s), ensuring `h(u, target) <= actual_cost(u, target)` on every edge.
3. **Zero Unclean Commits**: Never commit `target/`, `node_modules/`, `web/dist/`, `.env`, or large `.osm.pbf` extracts.

## 3. Git Flow & Commit Conventions

- `main`: Production release branch (tagged releases e.g. `v0.1.0`).
- `development`: Integration branch receiving `--no-ff` merges from topic branches:
  - `feat/*` — New capabilities (`feat/graph-core`, `feat/osm-ingestion`, `feat/axum-api`, `feat/web-visualizer`)
  - `perf/*` — Benchmarks and optimizations (`perf/benchmarks`)
  - `docs/*` — Architecture and documentation (`docs/readme-architecture`)
- **Commit Format**: Strictly follow **Conventional Commits** (`feat(core): ...`, `feat(api): ...`, `feat(web): ...`, `perf(core): ...`, `test(core): ...`, `docs: ...`, `chore: ...`).

## 4. Development Commands

```bash
# Format, lint, and test all Rust crates
cargo fmt --all -- --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace

# Run Criterion benchmarks & structural metrics
cargo bench --workspace
cargo run --release -p wayforge-core --example bench_metrics

# Start API server (Quickstart synthetic metro or custom OSM PBF)
cargo run --release -p wayforge-api
WAYFORGE_OSM_PBF=/path/to/city.osm.pbf cargo run --release -p wayforge-api

# Build frontend
npm --prefix web install
npm --prefix web run build

# Start full stack (API + Web UI)
./scripts/dev.sh        # Linux / macOS
.\scripts\dev.ps1       # Windows PowerShell
```
