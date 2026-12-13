<p align="center">
  <img src="./assets/wayforge-icon.svg" alt="Wayforge Icon" width="112" height="112" />
</p>

<h1 align="center">Wayforge</h1>

<p align="center">
  <strong>High-performance geospatial graph &amp; routing engine written in Rust, featuring A*, Bidirectional Dijkstra, real OpenStreetMap streets across 8 countries (featuring Colombia), Criterion benchmarks, and a warm-matte light/dark interactive web visualizer.</strong>
</p>

<p align="center">
  <a href="https://www.rust-lang.org/"><img src="https://img.shields.io/badge/Rust-1.88%2B-0d9488?logo=rust&logoColor=white" alt="Rust" /></a>
  <a href="https://github.com/tokio-rs/axum"><img src="https://img.shields.io/badge/Axum-0.8-14b8a6" alt="Axum" /></a>
  <a href="https://www.typescriptlang.org/"><img src="https://img.shields.io/badge/TypeScript-5.7-0f766e?logo=typescript&logoColor=white" alt="TypeScript" /></a>
  <a href="https://www.openstreetmap.org/"><img src="https://img.shields.io/badge/OpenStreetMap-Real%20Streets-2dd4bf?logo=openstreetmap&logoColor=1a1917" alt="OpenStreetMap" /></a>
  <a href="./LICENSE-MIT"><img src="https://img.shields.io/badge/License-MIT%20OR%20Apache--2.0-0f8a6c" alt="License" /></a>
</p>

---

## Interactive Experience & Highlights

- **Real OpenStreetMap Streets (1:1 Map Alignment)**: Automatically fetches real drivable roads (`motorway` through `residential`, `oneway` rules, roundabouts, and `maxspeed`) via Overpass API with in-memory caching and Tarjan SCC extraction—so every route follows real city streets, curves, and intersections (with instant synthetic fallback offline).
- **Multi-Country & City Selector (Colombia Featured)**: Hot-swap between live metropolitan road graphs directly from the UI:
  - **Colombia**: Medellín, Bogotá, Cali, Cartagena
  - **International**: New York (US), Madrid (ES), Ciudad de México (MX), São Paulo (BR), París (FR), Londres (GB), Tokio (JP)
- **Warm-Matte Light & Dark Design System**: Editorial light (`#F5F4EF` parchment) and dark (`#1A1917` charcoal) themes accented in matte aquamarine/cyan (`#0D9488` / `#2DD4BF`), paired with a zero-API-key Web Mercator OpenStreetMap basemap, A → B directional chevrons, wavefront replay, and full desktop/tablet/mobile responsiveness.

---

## Why Wayforge?

General-purpose graph libraries rely on pointer-heavy adjacency lists (`Vec<Vec<Edge>>` or `HashMap<NodeId, Vec<Edge>>`) that scatter vertex neighborhoods across the heap, stall CPU caches on every edge relaxation, and allocate fresh hash maps per shortest-path query.

**Wayforge** is engineered from the ground up around systems-level memory locality and predictable sub-millisecond tail latency:

- **Double-Ended Compressed Sparse Row (`CsrGraph`)**: Stores vertices, forward adjacency (`row_offsets` + `edges`), and reverse adjacency (`rev_row_offsets` + `rev_sources` + `rev_edge_indices`) in flat, cache-contiguous slices—achieving **~163 bytes/node** (~44 bytes/directed edge) including the spatial snap grid.
- **Zero-Allocation `SearchWorkspace`**: Uses `u32` generation epoch stamps (`gen_f`, `gen_b`, `settled_f`, `settled_b`) stored in a reusable thread-local scratchpad. Repeated route queries reset state in **O(1)** without clearing `O(V)` arrays or issuing heap allocations.
- **Provably Optimal & Admissible**: Across `ShortestDistance`, `FastestTime`, and `SimulatedTraffic` profiles, all three solvers (`Dijkstra`, `A*`, and `Bidirectional Dijkstra`) are verified to produce identical optimal costs (`Δ < 1e-6`). Time heuristics divide great-circle Haversine distance by `graph.max_speed_mps()`, preserving strict admissibility even with highway/congestion penalties.
- **Zero-Friction Quickstart + Real OSM PBF**: Boots in **~1.2 ms** with a self-contained ~5K-node / ~18K-edge realistic metropolitan road network (river bridges, beltway ring, parkway, alternating one-way streets, and congestion hotspots) or ingests real **OpenStreetMap `.osm.pbf`** extracts via streaming two-pass decoding.

---

## Architecture

```mermaid
flowchart LR
    OSM["Overpass Real OSM / .osm.pbf"] --> Ingest["wayforge-core::ingest + overpass\n(Real Streets + Tarjan SCC)"]
    Ingest --> CSR["CsrGraph\nForward + Reverse CSR + SpatialGrid"]
    CSR --> Core["wayforge-core::algo\nDijkstra | A* | Bidirectional + SearchWorkspace"]
    Core --> API["wayforge-api (Axum + Tokio)\n/api/regions /api/stats /api/route /api/compare"]
    API -->|JSON + GeoJSON| Web["web/ (React + TypeScript + Vite)\nWarm-Matte OSM Basemap, A→B Chevrons & Wavefront"]
```

### Double-Ended CSR Memory Layout

```text
Forward CSR (Dijkstra / A* / Forward Sweep)
  row_offsets[u..u+2] ──▶ edges[start..end] : EdgeData { source, target, distance_m, max_speed_kmh, road_class, traffic_factor, oneway }

Reverse CSR (Bidirectional Backward Sweep)
  rev_row_offsets[v..v+2] ──▶ rev_sources[start..end] & rev_edge_indices[start..end] ──▶ edges[edge_idx]
```

### Workspace Layout

```text
wayforge/
├── crates/
│   ├── wayforge-core/        # CsrGraph, SpatialGrid, CostProfile, Dijkstra/A*/Bidirectional, OSM PBF + Metro generator
│   │   ├── benches/          # Criterion micro-benchmarks (graph_construction, routing_metro_5k, routing_metro_25k)
│   │   ├── examples/         # bench_metrics (deterministic search-space & RAM footprint reporter)
│   │   └── tests/            # 250-pair optimality equivalence suite & real binary .osm.pbf protobuf+zlib tests
│   └── wayforge-api/         # Axum 0.8 REST API, Overpass real-OSM loader + cache, multi-country regions
│       └── tests/            # End-to-end HTTP integration tests via tower::ServiceExt::oneshot
├── assets/                   # Vector app icon (wayforge-icon.svg)
├── web/                      # Warm-matte light/dark React + TypeScript + Vite OSM routing cockpit
├── scripts/                  # One-command full-stack launchers (dev.sh / dev.ps1)
├── Makefile                  # Unified developer targets (dev, build, test, bench, lint, fmt)
└── AGENTS.md                 # Engineering invariants, Git Flow conventions, and dev commands
```

---

## Algorithms & Complexity

| Algorithm | Time Complexity | Space Complexity | Stopping / Heuristic Invariant | Road Network Behavior |
| :--- | :--- | :--- | :--- | :--- |
| **Dijkstra** | `O((V + E) log V)` | `O(V)` workspace | Stops when target `t` is popped from min-heap (`d[t]` finalized) | Expands isotropically in cost-space; guaranteed optimal baseline, explores nearly all vertices on corner-to-corner runs. |
| **A\* (Haversine)** | `O((V + E) log V)` worst-case; sub-linear typical | `O(V)` workspace | `h(u, t) = d_haversine(u, t)` (distance) or `d_haversine(u, t) / v_max` (time). `h <= actual_cost` | Focuses frontier toward target `t`, pruning **20–35%+** of nodes even on full-diagonal worst-case routes (and **60–85%** on mid-corridor routes). |
| **Bidirectional Dijkstra** | `O((V + E) log V)` with halved search radius | `2 × O(V)` forward + reverse | Stops immediately when `top_f + top_b >= best_cost`, updating `best_cost` on frontier overlap | Meets in the middle across forward & reverse CSR arrays with zero trigonometric heuristic calls—fastest wall-clock solver on large 25K+ graphs. |

---

## Real Benchmark Results

Measured on **Windows (`x86_64`)** compiled with `rustc 1.99.1` (`--release` / Criterion `bench` profile) using `cargo bench --workspace` and `cargo run --release -p wayforge-core --example bench_metrics`.

### 1. Graph Construction & CSR Memory Footprint

| Network | Vertices (`V`) | Directed Edges (`E`) | CSR + SpatialGrid RAM | Bytes / Node | Bytes / Edge | Criterion Build Time `[low mean high]` |
| :--- | ---: | ---: | ---: | ---: | ---: | :--- |
| **Quickstart Metro (`72×72`)** | `4,951` | `18,370` | `822,368 B` (`803.09 KiB`) | `166.1 B` | `44.8 B` | `[1.1389 ms  1.1776 ms  1.2164 ms]` |
| **Large Metro (`162×162`)** | `25,503` | `94,388` | `4,159,232 B` (`3.97 MiB`) | `163.1 B` | `44.1 B` | `[7.3203 ms  7.5044 ms  7.7763 ms]` |

### 2. Worst-Case Full-Diagonal Routing (`FastestTime` Profile)

Route: `Full Metro Diagonal` corner-to-corner (`22.86 km` on Quickstart Metro; `45.43 km` on Large Metro), `collect_explored: false`, warm `SearchWorkspace`:

| Dataset | Algorithm | Nodes Explored | % of Graph | Node Reduction vs Dijkstra | Criterion Mean `[low mean high]` |
| :--- | :--- | ---: | ---: | ---: | :--- |
| **Metro 5K** | Dijkstra | `4,823` | `97.4%` | Baseline | `[287.05 µs  299.94 µs  312.58 µs]` |
| **Metro 5K** | **A\* (Haversine)** | **`3,129`** | **`63.2%`** | **`-35.1%`** | `[298.68 µs  310.26 µs  323.52 µs]` |
| **Metro 5K** | Bidirectional Dijkstra | `3,860` | `78.0%` | `-20.0%` | `[546.99 µs  581.95 µs  619.48 µs]` |
| **Metro 25K** | Dijkstra | `25,258` | `99.0%` | Baseline | `[2.2534 ms  2.3784 ms  2.5140 ms]` |
| **Metro 25K** | **A\* (Haversine)** | **`20,012`** | **`78.5%`** | **`-20.8%`** | `[2.7291 ms  2.8431 ms  2.9605 ms]` |
| **Metro 25K** | **Bidirectional Dijkstra** | `20,044` | `78.6%` | `-20.6%` | **`[2.0094 ms  2.0735 ms  2.1402 ms]`** |

> **Engineering Note:** Under `FastestTime`, admissibility requires dividing Haversine distance by the global motorway maximum speed (`110 km/h`), whereas local streets run at `30 km/h`. Consequently, A\* evaluates spherical trigonometry (`sin`/`cos`/`asin`) on each relaxation to cut up to **35.1%** of explored nodes, while Bidirectional Dijkstra avoids trigonometry altogether and achieves the fastest wall-clock execution (`2.07 ms` vs `2.38 ms`) on the 25K-node metropolitan graph.

---

## Quickstart (< 2 Minutes)

### Prerequisites

- **Rust** (`1.88+`, stable toolchain via [rustup.rs](https://rustup.rs/))
- **Node.js** (`20+` LTS) & `npm`

### 1. Clone, Lint & Run Test Suite

```bash
git clone https://github.com/Santiago2132/wayforge.git
cd wayforge

cargo fmt --all -- --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
```

### 2. Launch Full-Stack App (API + Interactive Web UI)

**Linux / macOS:**

```bash
npm --prefix web install
./scripts/dev.sh
```

**Windows (PowerShell):**

```powershell
npm.cmd --prefix web install
.\scripts\dev.ps1
```

Open **`http://localhost:5173`** in your browser. Preset #1 computes automatically on launch—switch between `Dijkstra`, `A* Haversine`, and `Bidirectional`, toggle **Traffic Congestion Heatmap**, click **Replay Wavefront**, or run **Compare All 3 Algorithms** side-by-side.

### 3. Load a Real OpenStreetMap `.osm.pbf` Extract

Pass any Geofabrik `.osm.pbf` extract via CLI flag or `WAYFORGE_OSM_PBF` environment variable:

```bash
WAYFORGE_OSM_PBF=/path/to/city-extract.osm.pbf cargo run --release -p wayforge-api
```

### 4. Run Criterion Benchmarks & Structural Metrics

```bash
cargo run --release -p wayforge-core --example bench_metrics
cargo bench --workspace
```

---

## API Reference

Base URL: `http://127.0.0.1:3000`

### `GET /health`

```bash
curl -s http://127.0.0.1:3000/health
```

```json
{
  "status": "ok",
  "service": "wayforge-api",
  "version": "0.1.0",
  "uptime_seconds": 12
}
```

### `GET /api/stats`

```bash
curl -s http://127.0.0.1:3000/api/stats
```

Returns node/edge counts, exact `estimated_memory_bytes`, `graph_load_time_ms`, bounding box, supported algorithms/profiles, and preset routes.

### `GET /api/graph/preview?max_edges=18000`

Returns sampled road network segments (`from`, `to`, `road_class`, `speed_kmh`, `traffic_factor`, `oneway`) prioritized by arterial hierarchy for canvas rendering.

### `POST /api/route`

```bash
curl -s -X POST http://127.0.0.1:3000/api/route \
  -H "Content-Type: application/json" \
  -d '{
    "start": { "lat": 6.2068, "lon": -75.6171 },
    "end":   { "lat": 6.2816, "lon": -75.5453 },
    "algorithm": "astar",
    "profile": "fastest_time",
    "include_explored": true
  }'
```

```json
{
  "algorithm": "astar",
  "algorithm_label": "A* (Haversine)",
  "profile": "fastest_time",
  "cost_unit": "seconds",
  "total_distance_m": 15420.8,
  "estimated_time_s": 612.4,
  "total_cost": 612.4,
  "path_node_count": 114,
  "nodes_explored": 1842,
  "explored_pct": 37.2,
  "latency_us": 248,
  "geojson": {
    "type": "Feature",
    "geometry": { "type": "LineString", "coordinates": [[-75.6171, 6.2068], "..."] }
  }
}
```

### `POST /api/compare`

```bash
curl -s -X POST http://127.0.0.1:3000/api/compare \
  -H "Content-Type: application/json" \
  -d '{
    "start": { "lat": 6.2068, "lon": -75.6171 },
    "end":   { "lat": 6.2816, "lon": -75.5453 },
    "profile": "simulated_traffic",
    "traffic_config": { "congestion_multiplier": 1.4, "highway_penalty": 1.3 }
  }'
```

Runs `Dijkstra`, `A*`, and `Bidirectional Dijkstra` sequentially on the identical snapped endpoints, verifies `optimal_cost_verified: true`, and returns per-algorithm `nodes_explored`, `explored_reduction_pct`, `latency_us`, and `speedup_vs_dijkstra`.

---

## Roadmap

- [ ] **ALT / Landmarks & Contraction Hierarchies (CH)** preprocessing for continent-scale sub-100 µs queries
- [ ] **Turn Restrictions & OSM Relations** (`restriction=no_left_turn` / `only_straight_on`) via edge-expanded routing
- [ ] **WebAssembly (`wasm32-unknown-unknown`)** core compilation for offline client-side route computation
- [ ] **Isochrone Contours** (`GET /api/isochrone`) for reachability polygons within `N` travel minutes

---

## License

Dual-licensed under either of:

- **MIT License** ([LICENSE-MIT](./LICENSE-MIT))
- **Apache License, Version 2.0** ([LICENSE-APACHE](./LICENSE-APACHE))

at your option.
