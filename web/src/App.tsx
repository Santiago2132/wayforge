import { useCallback, useEffect, useRef, useState } from "react";
import {
  Activity,
  Check,
  Copy,
  Flame,
  GitCompare,
  Layers,
  MapPin,
  Navigation,
  Play,
  Route as RouteIcon,
  Zap,
} from "lucide-react";
import { fetchGraphPreview, fetchStats, postCompare, postRoute } from "./api";
import { RoadCanvas } from "./components/RoadCanvas";
import type {
  AlgorithmId,
  CompareResponse,
  Coord,
  GraphPreviewResponse,
  ProfileId,
  RouteResponse,
  StatsResponse,
  TrafficConfig,
} from "./types";

const ALGORITHMS: { id: AlgorithmId; label: string; hint: string }[] = [
  { id: "dijkstra", label: "Dijkstra", hint: "Uninformed exhaustive baseline" },
  { id: "astar", label: "A* Haversine", hint: "Admissible great-circle heuristic" },
  { id: "bidirectional", label: "Bidirectional", hint: "Dual forward+reverse CSR frontiers" },
];

const PROFILES: { id: ProfileId; label: string }[] = [
  { id: "fastest_time", label: "Fastest Time" },
  { id: "shortest_distance", label: "Shortest Distance" },
  { id: "simulated_traffic", label: "Simulated Traffic" },
];

function formatDuration(seconds: number): string {
  if (!Number.isFinite(seconds)) return "--";
  const mins = Math.floor(seconds / 60);
  const secs = Math.round(seconds % 60);
  if (mins === 0) return `${secs}s`;
  return `${mins}m ${secs.toString().padStart(2, "0")}s`;
}

export function App() {
  const [stats, setStats] = useState<StatsResponse | null>(null);
  const [preview, setPreview] = useState<GraphPreviewResponse | null>(null);
  const [route, setRoute] = useState<RouteResponse | null>(null);
  const [comparison, setComparison] = useState<CompareResponse | null>(null);

  const [algorithm, setAlgorithm] = useState<AlgorithmId>("astar");
  const [profile, setProfile] = useState<ProfileId>("fastest_time");
  const [trafficConfig, setTrafficConfig] = useState<TrafficConfig>({
    congestion_multiplier: 1.4,
    highway_penalty: 1.35,
    residential_penalty: 1.0,
  });

  const [startCoord, setStartCoord] = useState<Coord | null>(null);
  const [endCoord, setEndCoord] = useState<Coord | null>(null);
  const [activePresetId, setActivePresetId] = useState<string>("");
  const [clickMode, setClickMode] = useState<"start" | "end">("start");

  const [showExplored, setShowExplored] = useState(true);
  const [showTrafficOverlay, setShowTrafficOverlay] = useState(false);
  const [wavefrontProgress, setWavefrontProgress] = useState(1);
  const [copiedGeoJson, setCopiedGeoJson] = useState(false);
  const [loading, setLoading] = useState(false);
  const [comparing, setComparing] = useState(false);
  const [error, setError] = useState<string | null>(null);

  const animRef = useRef<number | null>(null);

  const triggerWavefrontAnimation = useCallback(() => {
    if (animRef.current !== null) {
      cancelAnimationFrame(animRef.current);
    }
    setWavefrontProgress(0.02);
    const t0 = performance.now();
    const durationMs = 1100;
    const step = (now: number) => {
      const p = Math.min(1, (now - t0) / durationMs);
      setWavefrontProgress(p);
      if (p < 1) {
        animRef.current = requestAnimationFrame(step);
      } else {
        animRef.current = null;
      }
    };
    animRef.current = requestAnimationFrame(step);
  }, []);

  useEffect(() => {
    return () => {
      if (animRef.current !== null) {
        cancelAnimationFrame(animRef.current);
      }
    };
  }, []);

  // Load initial stats, road network preview, and run Preset #1 immediately
  useEffect(() => {
    let cancelled = false;
    async function boot() {
      try {
        const [st, pv] = await Promise.all([fetchStats(), fetchGraphPreview(18000)]);
        if (cancelled) return;
        setStats(st);
        setPreview(pv);
        if (st.presets.length > 0) {
          const p0 = st.presets[0];
          setActivePresetId(p0.id);
          setStartCoord(p0.start);
          setEndCoord(p0.end);
        }
      } catch (err) {
        if (!cancelled) {
          setError(err instanceof Error ? err.message : "Failed to connect to Wayforge API");
        }
      }
    }
    void boot();
    return () => {
      cancelled = true;
    };
  }, []);

  // Recompute active route whenever endpoints, algorithm, or cost profile change
  useEffect(() => {
    if (!startCoord || !endCoord) return;
    let cancelled = false;
    async function compute() {
      setLoading(true);
      setError(null);
      try {
        const res = await postRoute({
          start: startCoord!,
          end: endCoord!,
          algorithm,
          profile,
          trafficConfig,
          includeExplored: true,
        });
        if (!cancelled) {
          setRoute(res);
          setWavefrontProgress(1);
        }
      } catch (err) {
        if (!cancelled) {
          setRoute(null);
          setError(err instanceof Error ? err.message : "Route calculation failed");
        }
      } finally {
        if (!cancelled) {
          setLoading(false);
        }
      }
    }
    void compute();
    return () => {
      cancelled = true;
    };
  }, [startCoord, endCoord, algorithm, profile, trafficConfig]);

  const handleMapClick = (coord: Coord) => {
    setActivePresetId("");
    setComparison(null);
    if (clickMode === "start") {
      setStartCoord(coord);
      setClickMode("end");
    } else {
      setEndCoord(coord);
      setClickMode("start");
    }
  };

  const handleSelectPreset = (id: string) => {
    const preset = stats?.presets.find((p) => p.id === id);
    if (!preset) return;
    setActivePresetId(preset.id);
    setComparison(null);
    setStartCoord(preset.start);
    setEndCoord(preset.end);
  };

  const handleCompareAll = async () => {
    if (!startCoord || !endCoord) return;
    setComparing(true);
    setError(null);
    try {
      const cmp = await postCompare({
        start: startCoord,
        end: endCoord,
        profile,
        trafficConfig,
        includeExplored: true,
      });
      setComparison(cmp);
    } catch (err) {
      setError(err instanceof Error ? err.message : "Comparison failed");
    } finally {
      setComparing(false);
    }
  };

  const handleCopyGeoJson = async () => {
    if (!route) return;
    await navigator.clipboard.writeText(JSON.stringify(route.geojson, null, 2));
    setCopiedGeoJson(true);
    setTimeout(() => setCopiedGeoJson(false), 1800);
  };

  // Allow clicking any row in comparison panel to preview that algorithm's explored cloud immediately
  const activeExploredCoords =
    comparison?.comparisons.find((c) => c.algorithm === algorithm)?.explored_coords ??
    route?.explored_coords ??
    [];

  const maxExploredInCompare = comparison
    ? Math.max(...comparison.comparisons.map((c) => c.nodes_explored), 1)
    : 1;

  return (
    <div className="app-shell">
      {/* Top Engine Telemetry Header */}
      <header className="topbar">
        <div className="brand-group">
          <div className="brand-mark">
            <Navigation size={18} />
          </div>
          <div>
            <div className="brand-title">WAYFORGE</div>
            <div className="brand-subtitle">Geospatial CSR Graph &amp; Routing Engine</div>
          </div>
        </div>

        <div className="engine-stats-bar">
          <div className="stat-pill">
            <span className="stat-label">DATASET</span>
            <span className="stat-value">{stats ? stats.dataset_name : "Connecting..."}</span>
          </div>
          <div className="stat-pill">
            <span className="stat-label">GRAPH</span>
            <span className="stat-value mono">
              {stats ? `${stats.nodes.toLocaleString()} N · ${stats.edges.toLocaleString()} E` : "--"}
            </span>
          </div>
          <div className="stat-pill">
            <span className="stat-label">CSR RAM</span>
            <span className="stat-value mono">{stats ? stats.estimated_memory_human : "--"}</span>
          </div>
          <div className="stat-pill">
            <span className="stat-label">BUILD</span>
            <span className="stat-value mono">
              {stats ? `${stats.graph_load_time_ms.toFixed(1)} ms` : "--"}
            </span>
          </div>
          <div className={`health-badge ${stats ? "online" : "offline"}`}>
            <span className="pulse-dot" />
            {stats ? "ENGINE READY" : "OFFLINE"}
          </div>
        </div>
      </header>

      {/* Main Split Workspace */}
      <main className="workspace-grid">
        {/* Left Control Sidebar */}
        <aside className="sidebar">
          <section className="panel">
            <div className="panel-header">
              <Zap size={14} />
              <span>Routing Algorithm</span>
            </div>
            <div className="algo-list">
              {ALGORITHMS.map((alg) => (
                <button
                  key={alg.id}
                  type="button"
                  className={`algo-btn ${algorithm === alg.id ? "active" : ""}`}
                  onClick={() => setAlgorithm(alg.id)}
                >
                  <div className="algo-btn-top">
                    <span>{alg.label}</span>
                    {algorithm === alg.id && <span className="active-chip">ACTIVE</span>}
                  </div>
                  <div className="algo-hint">{alg.hint}</div>
                </button>
              ))}
            </div>
          </section>

          <section className="panel">
            <div className="panel-header">
              <Activity size={14} />
              <span>Cost Profile</span>
            </div>
            <div className="segmented-control">
              {PROFILES.map((p) => (
                <button
                  key={p.id}
                  type="button"
                  className={profile === p.id ? "active" : ""}
                  onClick={() => {
                    setProfile(p.id);
                    setComparison(null);
                    if (p.id === "simulated_traffic") setShowTrafficOverlay(true);
                  }}
                >
                  {p.label}
                </button>
              ))}
            </div>

            {profile === "simulated_traffic" && (
              <div className="traffic-sliders">
                <label>
                  <span>
                    Global Congestion <strong>{trafficConfig.congestion_multiplier.toFixed(2)}x</strong>
                  </span>
                  <input
                    type="range"
                    min={1.0}
                    max={3.0}
                    step={0.05}
                    value={trafficConfig.congestion_multiplier}
                    onChange={(e) => {
                      setComparison(null);
                      setTrafficConfig((prev) => ({
                        ...prev,
                        congestion_multiplier: parseFloat(e.target.value),
                      }));
                    }}
                  />
                </label>
                <label>
                  <span>
                    Arterial Highway Penalty{" "}
                    <strong>{trafficConfig.highway_penalty.toFixed(2)}x</strong>
                  </span>
                  <input
                    type="range"
                    min={1.0}
                    max={2.5}
                    step={0.05}
                    value={trafficConfig.highway_penalty}
                    onChange={(e) => {
                      setComparison(null);
                      setTrafficConfig((prev) => ({
                        ...prev,
                        highway_penalty: parseFloat(e.target.value),
                      }));
                    }}
                  />
                </label>
              </div>
            )}
          </section>

          <section className="panel">
            <div className="panel-header">
              <MapPin size={14} />
              <span>Endpoints &amp; Presets</span>
            </div>

            <div className="pin-mode-row">
              <button
                type="button"
                className={`pin-btn ${clickMode === "start" ? "selected-start" : ""}`}
                onClick={() => setClickMode("start")}
              >
                <span className="pin-tag start">A</span>
                {startCoord ? `${startCoord.lat.toFixed(4)}, ${startCoord.lon.toFixed(4)}` : "Set Origin"}
              </button>
              <button
                type="button"
                className={`pin-btn ${clickMode === "end" ? "selected-end" : ""}`}
                onClick={() => setClickMode("end")}
              >
                <span className="pin-tag end">B</span>
                {endCoord ? `${endCoord.lat.toFixed(4)}, ${endCoord.lon.toFixed(4)}` : "Set Dest"}
              </button>
            </div>

            <div className="preset-list">
              {stats?.presets.map((p) => (
                <button
                  key={p.id}
                  type="button"
                  className={`preset-pill ${activePresetId === p.id ? "active" : ""}`}
                  onClick={() => handleSelectPreset(p.id)}
                  title={p.description}
                >
                  {p.name}
                </button>
              ))}
            </div>
          </section>

          <section className="panel">
            <div className="panel-header">
              <Layers size={14} />
              <span>Visualization Layers</span>
            </div>
            <div className="toggle-stack">
              <label className="switch-row">
                <span>Show Explored Frontier</span>
                <input
                  type="checkbox"
                  checked={showExplored}
                  onChange={(e) => setShowExplored(e.target.checked)}
                />
              </label>
              <label className="switch-row">
                <span>
                  <Flame size={13} className="inline-icon" /> Traffic Congestion Heatmap
                </span>
                <input
                  type="checkbox"
                  checked={showTrafficOverlay}
                  onChange={(e) => setShowTrafficOverlay(e.target.checked)}
                />
              </label>
            </div>
            <div className="action-row">
              <button
                type="button"
                className="secondary-btn"
                onClick={triggerWavefrontAnimation}
                disabled={!route || !showExplored}
              >
                <Play size={14} />
                Replay Wavefront
              </button>
              <button
                type="button"
                className="secondary-btn"
                onClick={handleCopyGeoJson}
                disabled={!route}
              >
                {copiedGeoJson ? <Check size={14} /> : <Copy size={14} />}
                {copiedGeoJson ? "Copied!" : "GeoJSON"}
              </button>
            </div>
          </section>

          <button
            type="button"
            className="primary-compare-btn"
            onClick={handleCompareAll}
            disabled={comparing || !startCoord || !endCoord}
          >
            <GitCompare size={16} />
            {comparing ? "Benchmarking 3 Algorithms..." : "Compare All 3 Algorithms"}
          </button>
        </aside>

        {/* Center Interactive Map + Bottom Telemetry Deck */}
        <section className="stage-column">
          {error && <div className="error-banner">{error}</div>}

          <RoadCanvas
            bbox={preview?.bounding_box ?? stats?.bounding_box ?? null}
            edges={preview?.edges ?? []}
            exploredCoords={activeExploredCoords}
            routeCoords={route?.geojson.geometry.coordinates ?? []}
            startCoord={route ? route.source.coord : startCoord}
            endCoord={route ? route.target.coord : endCoord}
            showExplored={showExplored}
            showTrafficOverlay={showTrafficOverlay}
            wavefrontProgress={wavefrontProgress}
            clickTargetMode={clickMode}
            onMapClick={handleMapClick}
          />

          {/* Bottom Telemetry & Comparison Deck */}
          <div className="telemetry-deck">
            <div className="metrics-grid">
              <div className="metric-card accent-cyan">
                <div className="metric-label">EXECUTION LATENCY</div>
                <div className="metric-value mono">
                  {route ? `${route.latency_us.toLocaleString()} µs` : loading ? "..." : "--"}
                </div>
                <div className="metric-sub mono">
                  {route ? `${(route.latency_ns / 1000).toFixed(2)} µs exact` : ""}
                </div>
              </div>

              <div className="metric-card accent-violet">
                <div className="metric-label">NODES EXPLORED</div>
                <div className="metric-value mono">
                  {route ? route.nodes_explored.toLocaleString() : "--"}
                </div>
                <div className="metric-sub mono">
                  {route ? `${route.explored_pct.toFixed(1)}% of graph` : ""}
                </div>
              </div>

              <div className="metric-card accent-emerald">
                <div className="metric-label">ROUTE DISTANCE</div>
                <div className="metric-value mono">
                  {route ? `${(route.total_distance_m / 1000).toFixed(2)} km` : "--"}
                </div>
                <div className="metric-sub mono">
                  {route ? `${route.path_node_count} CSR hops` : ""}
                </div>
              </div>

              <div className="metric-card accent-amber">
                <div className="metric-label">EST. TRAVEL TIME</div>
                <div className="metric-value mono">
                  {route
                    ? formatDuration(
                        route.profile === "simulated_traffic"
                          ? route.total_cost
                          : route.estimated_time_s,
                      )
                    : "--"}
                </div>
                <div className="metric-sub mono">
                  {route
                    ? route.profile === "simulated_traffic"
                      ? `Free-flow: ${formatDuration(route.estimated_time_s)}`
                      : `Cost: ${route.total_cost.toFixed(1)} ${route.cost_unit}`
                    : ""}
                </div>
              </div>
            </div>

            {comparison && (
              <div className="compare-panel">
                <div className="compare-header">
                  <div className="compare-title">
                    <RouteIcon size={15} />
                    <span>Side-by-Side Search Frontier Comparison</span>
                    <span className="verified-badge">
                      {comparison.optimal_cost_verified
                        ? "Optimal Cost Verified (Δ < 1e-4)"
                        : "Cost Mismatch"}
                    </span>
                  </div>
                  <span className="compare-tip">Click any row to inspect its frontier on map</span>
                </div>

                <div className="compare-rows">
                  {comparison.comparisons.map((entry) => {
                    const widthPct = Math.max(
                      4,
                      Math.round((entry.nodes_explored / maxExploredInCompare) * 100),
                    );
                    const isSelected = algorithm === entry.algorithm;
                    return (
                      <button
                        key={entry.algorithm}
                        type="button"
                        className={`compare-row ${isSelected ? "selected" : ""}`}
                        onClick={() => setAlgorithm(entry.algorithm)}
                      >
                        <div className="cmp-name">{entry.algorithm_label}</div>
                        <div className="cmp-bar-wrap">
                          <div
                            className={`cmp-bar bar-${entry.algorithm}`}
                            style={{ width: `${widthPct}%` }}
                          />
                        </div>
                        <div className="cmp-explored mono">
                          {entry.nodes_explored.toLocaleString()} nodes ({entry.explored_pct.toFixed(1)}%)
                        </div>
                        <div className="cmp-reduction mono">
                          {entry.algorithm === "dijkstra"
                            ? "Baseline"
                            : `-${entry.explored_reduction_pct.toFixed(1)}% nodes`}
                        </div>
                        <div className="cmp-latency mono">
                          {entry.latency_us} µs ({entry.speedup_vs_dijkstra.toFixed(2)}×)
                        </div>
                      </button>
                    );
                  })}
                </div>
              </div>
            )}
          </div>
        </section>
      </main>
    </div>
  );
}

export default App;
