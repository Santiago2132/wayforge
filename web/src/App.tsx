import { useCallback, useEffect, useMemo, useRef, useState } from "react";
import {
  Activity,
  Check,
  Copy,
  GitCompare,
  Globe,
  Layers,
  MapPin,
  Moon,
  Navigation,
  Play,
  Sun,
  Zap,
} from "lucide-react";
import {
  fetchGraphPreview,
  fetchRegions,
  fetchStats,
  loadCustomArea,
  postCompare,
  postRoute,
  selectRegion,
} from "./api";
import { RoadCanvas } from "./components/RoadCanvas";
import type {
  AlgorithmId,
  CompareResponse,
  Coord,
  GraphPreviewResponse,
  ProfileId,
  RegionDescriptor,
  RouteResponse,
  StatsResponse,
  ThemeMode,
  TrafficConfig,
} from "./types";

const ALGORITHMS: { id: AlgorithmId; label: string; hint: string }[] = [
  { id: "dijkstra", label: "Dijkstra", hint: "Línea base exhaustiva sin heurística" },
  { id: "astar", label: "A* Haversine", hint: "Heurística geodésica admisible" },
  { id: "bidirectional", label: "Bidireccional", hint: "Fronteras CSR directa + inversa" },
];

const PROFILES: { id: ProfileId; label: string }[] = [
  { id: "fastest_time", label: "Más rápido" },
  { id: "shortest_distance", label: "Más corto" },
  { id: "simulated_traffic", label: "Tráfico" },
];

function formatDuration(seconds: number): string {
  if (!Number.isFinite(seconds)) return "--";
  const mins = Math.floor(seconds / 60);
  const secs = Math.round(seconds % 60);
  if (mins === 0) return `${secs}s`;
  return `${mins}m ${secs.toString().padStart(2, "0")}s`;
}

function getInitialTheme(): ThemeMode {
  if (typeof window === "undefined") return "light";
  const saved = window.localStorage.getItem("wayforge-theme");
  if (saved === "light" || saved === "dark") return saved;
  return window.matchMedia("(prefers-color-scheme: dark)").matches ? "dark" : "light";
}

export function App() {
  const [theme, setTheme] = useState<ThemeMode>(getInitialTheme);

  const [regions, setRegions] = useState<RegionDescriptor[]>([]);
  const [activeRegionId, setActiveRegionId] = useState<string>("co-bucaramanga");
  const [selectedCountry, setSelectedCountry] = useState<string>("CO");
  const [switchingRegion, setSwitchingRegion] = useState(false);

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
  const [outOfZoneCoord, setOutOfZoneCoord] = useState<Coord | null>(null);

  const animRef = useRef<number | null>(null);
  const regionReqSeqRef = useRef<number>(0);

  // Sync theme attribute to <html>
  useEffect(() => {
    document.documentElement.setAttribute("data-theme", theme);
    window.localStorage.setItem("wayforge-theme", theme);
  }, [theme]);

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

  // Group regions by country for the selector
  const countries = useMemo(() => {
    const map = new Map<string, { code: string; name: string; cities: RegionDescriptor[] }>();
    for (const r of regions) {
      let entry = map.get(r.country_code);
      if (!entry) {
        entry = { code: r.country_code, name: r.country_name, cities: [] };
        map.set(r.country_code, entry);
      }
      entry.cities.push(r);
    }
    return Array.from(map.values());
  }, [regions]);

  const citiesInSelectedCountry = useMemo(() => {
    return countries.find((c) => c.code === selectedCountry)?.cities ?? [];
  }, [countries, selectedCountry]);

  // Initial load: regions, stats, preview, and Preset #1
  useEffect(() => {
    let cancelled = false;
    async function boot() {
      try {
        const [regRes, st, pv] = await Promise.all([
          fetchRegions(),
          fetchStats(),
          fetchGraphPreview(18000),
        ]);
        if (cancelled) return;
        setRegions(regRes.regions);
        setActiveRegionId(regRes.active_region_id);
        const currentReg = regRes.regions.find((r) => r.id === regRes.active_region_id);
        if (currentReg) {
          setSelectedCountry(currentReg.country_code);
        }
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
          setError(err instanceof Error ? err.message : "No se pudo conectar con Wayforge API");
        }
      }
    }
    void boot();
    return () => {
      cancelled = true;
    };
  }, []);

  // Apply newly loaded dataset stats + preview cleanly without stale routes
  const applyLoadedRegion = useCallback(async (newStats: StatsResponse, reqSeq: number) => {
    const newPreview = await fetchGraphPreview(18000);
    if (reqSeq !== regionReqSeqRef.current) return;
    setActiveRegionId(newStats.active_region_id);
    setStats(newStats);
    setPreview(newPreview);
    setOutOfZoneCoord(null);
    if (newStats.presets.length > 0) {
      const p0 = newStats.presets[0];
      setActivePresetId(p0.id);
      setStartCoord(p0.start);
      setEndCoord(p0.end);
    } else {
      setActivePresetId("");
      setStartCoord(null);
      setEndCoord(null);
      setRoute(null);
    }
  }, []);

  // Switch active city/region on the backend
  const handleSelectRegion = useCallback(
    async (regionId: string) => {
      if (regionId === activeRegionId) return;
      const reqSeq = ++regionReqSeqRef.current;
      setSwitchingRegion(true);
      setError(null);
      setOutOfZoneCoord(null);
      setComparison(null);
      setRoute(null);
      setStartCoord(null);
      setEndCoord(null);
      try {
        const newStats = await selectRegion(regionId);
        if (reqSeq !== regionReqSeqRef.current) return;
        await applyLoadedRegion(newStats, reqSeq);
      } catch (err) {
        if (reqSeq === regionReqSeqRef.current) {
          setError(err instanceof Error ? err.message : "No se pudo cambiar de región");
        }
      } finally {
        if (reqSeq === regionReqSeqRef.current) {
          setSwitchingRegion(false);
        }
      }
    },
    [activeRegionId, applyLoadedRegion],
  );

  // Dynamically load real OSM streets around any coordinate the user panned or clicked on
  const handleLoadAreaHere = useCallback(
    async (center: Coord) => {
      const reqSeq = ++regionReqSeqRef.current;
      setSwitchingRegion(true);
      setError(null);
      setOutOfZoneCoord(null);
      setComparison(null);
      setRoute(null);
      setStartCoord(null);
      setEndCoord(null);
      try {
        const newStats = await loadCustomArea(center);
        if (reqSeq !== regionReqSeqRef.current) return;
        await applyLoadedRegion(newStats, reqSeq);
      } catch (err) {
        if (reqSeq === regionReqSeqRef.current) {
          setError(
            err instanceof Error
              ? err.message
              : "No se pudieron cargar calles reales en esta zona",
          );
        }
      } finally {
        if (reqSeq === regionReqSeqRef.current) {
          setSwitchingRegion(false);
        }
      }
    },
    [applyLoadedRegion],
  );

  const handleCountryChange = (countryCode: string) => {
    setSelectedCountry(countryCode);
    const country = countries.find((c) => c.code === countryCode);
    if (country && country.cities.length > 0) {
      const alreadyInCountry = country.cities.some((c) => c.id === activeRegionId);
      if (!alreadyInCountry) {
        void handleSelectRegion(country.cities[0].id);
      }
    }
  };

  // Recompute route when endpoints, algorithm, or cost profile change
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
          setError(err instanceof Error ? err.message : "Error al calcular la ruta");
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
    if (switchingRegion) return;
    const bbox = preview?.bounding_box ?? stats?.bounding_box ?? null;
    if (bbox) {
      const margin = 0.0025;
      const inside =
        coord.lat >= bbox.min_lat - margin &&
        coord.lat <= bbox.max_lat + margin &&
        coord.lon >= bbox.min_lon - margin &&
        coord.lon <= bbox.max_lon + margin;
      if (!inside) {
        setOutOfZoneCoord(coord);
        return;
      }
    }
    setOutOfZoneCoord(null);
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
      setError(err instanceof Error ? err.message : "Error al comparar algoritmos");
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

  const activeExploredCoords =
    comparison?.comparisons.find((c) => c.algorithm === algorithm)?.explored_coords ??
    route?.explored_coords ??
    [];

  const maxExploredInCompare = comparison
    ? Math.max(...comparison.comparisons.map((c) => c.nodes_explored), 1)
    : 1;

  const activeRegion = regions.find((r) => r.id === activeRegionId);

  return (
    <div className="app-shell">
      {/* Top Bar */}
      <header className="topbar">
        <div className="brand-group">
          <div className="brand-mark">
            <Navigation size={17} />
          </div>
          <div>
            <div className="brand-title">Wayforge</div>
            <div className="brand-subtitle">
              {activeRegion
                ? `${activeRegion.city_name}, ${activeRegion.country_name} · Motor CSR`
                : "Motor Geoespacial de Enrutamiento"}
            </div>
          </div>
        </div>

        <div className="topbar-right">
          <div className="stat-pill">
            <span className="stat-label">Grafo</span>
            <span className="stat-value mono">
              {stats ? `${stats.nodes.toLocaleString()} N · ${stats.edges.toLocaleString()} E` : "--"}
            </span>
          </div>
          <div className="stat-pill">
            <span className="stat-label">RAM CSR</span>
            <span className="stat-value mono">{stats ? stats.estimated_memory_human : "--"}</span>
          </div>
          <div className="stat-pill">
            <span className="stat-label">Carga</span>
            <span className="stat-value mono">
              {stats ? `${stats.graph_load_time_ms.toFixed(1)} ms` : "--"}
            </span>
          </div>

          <div className={`health-badge ${stats ? "online" : "offline"}`}>
            <span className="pulse-dot" />
            {stats ? "En línea" : "Sin conexión"}
          </div>

          <button
            type="button"
            className="theme-toggle"
            onClick={() => setTheme((prev) => (prev === "light" ? "dark" : "light"))}
            title={theme === "light" ? "Cambiar a modo oscuro" : "Cambiar a modo claro"}
          >
            {theme === "light" ? <Moon size={14} /> : <Sun size={14} />}
            <span>{theme === "light" ? "Oscuro" : "Claro"}</span>
          </button>
        </div>
      </header>

      {/* Main Split Workspace */}
      <main className="workspace-grid">
        {/* Left Sidebar */}
        <aside className="sidebar">
          {/* Country & City Selector */}
          <section className="panel">
            <div className="panel-header">
              <div className="panel-header-left">
                <Globe size={14} />
                <span>País y Ciudad</span>
              </div>
              {activeRegion && <span className="mono">{activeRegion.country_code}</span>}
            </div>

            <div className="country-select-group">
              <div>
                <label className="field-label" htmlFor="country-select">
                  Seleccionar país
                </label>
                <select
                  id="country-select"
                  className="matte-select"
                  value={selectedCountry}
                  disabled={switchingRegion || countries.length === 0}
                  onChange={(e) => handleCountryChange(e.target.value)}
                >
                  {countries.map((c) => (
                    <option key={c.code} value={c.code}>
                      {c.name} ({c.cities.length})
                    </option>
                  ))}
                </select>
              </div>

              <div className="city-chips">
                {citiesInSelectedCountry.map((city) => (
                  <button
                    key={city.id}
                    type="button"
                    disabled={switchingRegion}
                    className={`city-chip ${activeRegionId === city.id ? "active" : ""}`}
                    onClick={() => void handleSelectRegion(city.id)}
                  >
                    <div className="city-chip-name">
                      <span>{city.city_name}</span>
                      {activeRegionId === city.id && <Check size={12} />}
                    </div>
                    <div className="city-chip-sub">{city.subtitle}</div>
                  </button>
                ))}
              </div>

              {switchingRegion && (
                <div className="region-loading-note">Generando red vial metropolitana...</div>
              )}
            </div>
          </section>

          {/* Algorithm Selector */}
          <section className="panel">
            <div className="panel-header">
              <div className="panel-header-left">
                <Zap size={14} />
                <span>Algoritmo</span>
              </div>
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
                    {algorithm === alg.id && <span className="active-chip">ACTIVO</span>}
                  </div>
                  <div className="algo-hint">{alg.hint}</div>
                </button>
              ))}
            </div>
          </section>

          {/* Cost Profile */}
          <section className="panel">
            <div className="panel-header">
              <div className="panel-header-left">
                <Activity size={14} />
                <span>Perfil de Costo</span>
              </div>
            </div>
            <div className="segmented-control">
              {PROFILES.map((p) => (
                <button
                  key={p.id}
                  type="button"
                  className={profile === p.id ? "active" : ""}
                  onClick={() => setProfile(p.id)}
                >
                  {p.label}
                </button>
              ))}
            </div>

            {profile === "simulated_traffic" && (
              <div className="traffic-sliders">
                <div className="slider-row">
                  <div className="slider-top">
                    <span>Congestión global</span>
                    <span className="mono">{trafficConfig.congestion_multiplier.toFixed(2)}x</span>
                  </div>
                  <input
                    type="range"
                    min={1}
                    max={3}
                    step={0.05}
                    value={trafficConfig.congestion_multiplier}
                    onChange={(e) =>
                      setTrafficConfig((prev) => ({
                        ...prev,
                        congestion_multiplier: Number(e.target.value),
                      }))
                    }
                  />
                </div>
                <div className="slider-row">
                  <div className="slider-top">
                    <span>Penalización autopistas</span>
                    <span className="mono">{trafficConfig.highway_penalty.toFixed(2)}x</span>
                  </div>
                  <input
                    type="range"
                    min={1}
                    max={3}
                    step={0.05}
                    value={trafficConfig.highway_penalty}
                    onChange={(e) =>
                      setTrafficConfig((prev) => ({
                        ...prev,
                        highway_penalty: Number(e.target.value),
                      }))
                    }
                  />
                </div>
              </div>
            )}
          </section>

          {/* Preset Routes */}
          {stats && stats.presets.length > 0 && (
            <section className="panel">
              <div className="panel-header">
                <div className="panel-header-left">
                  <MapPin size={14} />
                  <span>Rutas Sugeridas</span>
                </div>
              </div>
              <div className="preset-list">
                {stats.presets.map((preset) => (
                  <button
                    key={preset.id}
                    type="button"
                    className={`preset-btn ${activePresetId === preset.id ? "active" : ""}`}
                    onClick={() => handleSelectPreset(preset.id)}
                  >
                    <div className="preset-name">{preset.name}</div>
                    <div className="preset-desc">{preset.description}</div>
                  </button>
                ))}
              </div>
            </section>
          )}

          {/* Visualization & Actions */}
          <section className="panel">
            <div className="panel-header">
              <div className="panel-header-left">
                <Layers size={14} />
                <span>Visualización y Acciones</span>
              </div>
            </div>
            <div className="toggle-list">
              <label className="toggle-item">
                <span>Mostrar nodos explorados</span>
                <input
                  type="checkbox"
                  checked={showExplored}
                  onChange={(e) => setShowExplored(e.target.checked)}
                />
              </label>
              <label className="toggle-item">
                <span>Mapa de calor de tráfico</span>
                <input
                  type="checkbox"
                  checked={showTrafficOverlay}
                  onChange={(e) => setShowTrafficOverlay(e.target.checked)}
                />
              </label>
            </div>

            <div className="action-stack" style={{ marginTop: 12 }}>
              <button
                type="button"
                className="btn-primary"
                disabled={comparing || !startCoord || !endCoord}
                onClick={() => void handleCompareAll()}
              >
                <GitCompare size={15} />
                <span>{comparing ? "Comparando..." : "Comparar 3 algoritmos"}</span>
              </button>

              <button
                type="button"
                className="btn-secondary"
                disabled={!route || activeExploredCoords.length === 0}
                onClick={triggerWavefrontAnimation}
              >
                <Play size={14} />
                <span>Reproducir expansión</span>
              </button>

              <button
                type="button"
                className="btn-secondary"
                disabled={!route}
                onClick={() => void handleCopyGeoJson()}
              >
                {copiedGeoJson ? <Check size={14} /> : <Copy size={14} />}
                <span>{copiedGeoJson ? "GeoJSON copiado" : "Copiar GeoJSON"}</span>
              </button>
            </div>
          </section>
        </aside>

        {/* Right Stage: Map Canvas + Telemetry Dock */}
        <section className="stage-column">
          {error && <div className="error-banner">{error}</div>}
          {outOfZoneCoord && (
            <div className="info-banner">
              <span>
                Ese punto está fuera de la zona vial cargada actualmente.
              </span>
              <button
                type="button"
                className="info-banner-btn"
                disabled={switchingRegion}
                onClick={() => void handleLoadAreaHere(outOfZoneCoord)}
              >
                {switchingRegion ? "Cargando calles..." : "Cargar calles reales en ese punto"}
              </button>
            </div>
          )}

          <div className="canvas-wrapper">
            <RoadCanvas
              bbox={preview?.bounding_box ?? stats?.bounding_box ?? null}
              edges={preview?.edges ?? []}
              exploredCoords={activeExploredCoords}
              routeCoords={route?.geojson.geometry.coordinates ?? []}
              startCoord={route?.source.coord ?? startCoord}
              endCoord={route?.target.coord ?? endCoord}
              showExplored={showExplored}
              showTrafficOverlay={showTrafficOverlay}
              wavefrontProgress={wavefrontProgress}
              clickTargetMode={clickMode}
              theme={theme}
              loadingArea={switchingRegion}
              onMapClick={handleMapClick}
              onLoadAreaHere={(c) => void handleLoadAreaHere(c)}
            />
          </div>

          {/* Bottom Telemetry & Comparison */}
          <footer className="telemetry-dock">
            <div className="metrics-grid">
              <div className="metric-card">
                <div className="metric-label">Distancia</div>
                <div className="metric-value mono">
                  {route ? `${(route.total_distance_m / 1000).toFixed(2)} km` : "--"}
                </div>
                <div className="metric-sub">
                  {route ? `${route.path_node_count} nodos en ruta` : "Selecciona origen y destino"}
                </div>
              </div>

              <div className="metric-card">
                <div className="metric-label">Tiempo Estimado</div>
                <div className="metric-value mono">
                  {route ? formatDuration(route.estimated_time_s) : "--"}
                </div>
                <div className="metric-sub">
                  {route ? `Costo: ${route.total_cost.toFixed(1)} ${route.cost_unit}` : "--"}
                </div>
              </div>

              <div className="metric-card">
                <div className="metric-label">Latencia Motor</div>
                <div className="metric-value accent mono">
                  {loading ? "..." : route ? `${route.latency_us.toLocaleString()} µs` : "--"}
                </div>
                <div className="metric-sub">
                  {route ? route.algorithm_label : "En espera"}
                </div>
              </div>

              <div className="metric-card">
                <div className="metric-label">Nodos Explorados</div>
                <div className="metric-value mono">
                  {route ? route.nodes_explored.toLocaleString() : "--"}
                </div>
                <div className="metric-sub">
                  {route ? `${route.explored_pct.toFixed(1)}% del grafo` : "--"}
                </div>
              </div>

              <div className="metric-card">
                <div className="metric-label">Región Activa</div>
                <div className="metric-value" style={{ fontSize: "0.92rem" }}>
                  {activeRegion ? activeRegion.city_name : stats ? stats.dataset_name.split(",")[0] : "--"}
                </div>
                <div className="metric-sub">
                  {activeRegion ? activeRegion.country_name : "Zona personalizada OSM"}
                </div>
              </div>
            </div>

            {comparison && (
              <div className="compare-strip">
                <div className="compare-header">
                  <span>Comparativa en vivo (haz clic para inspeccionar su frontera)</span>
                  {comparison.optimal_cost_verified && (
                    <span className="verified-badge">
                      <Check size={12} />
                      Costo óptimo verificado
                    </span>
                  )}
                </div>

                <div className="compare-rows">
                  {comparison.comparisons.map((entry) => {
                    const widthPct = Math.max(
                      6,
                      Math.round((entry.nodes_explored / maxExploredInCompare) * 100),
                    );
                    return (
                      <button
                        key={entry.algorithm}
                        type="button"
                        className={`compare-card ${algorithm === entry.algorithm ? "active" : ""}`}
                        onClick={() => setAlgorithm(entry.algorithm)}
                      >
                        <div className="compare-card-top">
                          <span>{entry.algorithm_label}</span>
                          <span className="mono">{entry.latency_us.toLocaleString()} µs</span>
                        </div>
                        <div className="compare-bar-track">
                          <div className="compare-bar-fill" style={{ width: `${widthPct}%` }} />
                        </div>
                        <div className="compare-card-meta mono">
                          <span>{entry.nodes_explored.toLocaleString()} nodos</span>
                          <span>{entry.speedup_vs_dijkstra.toFixed(2)}x vs Dijkstra</span>
                        </div>
                      </button>
                    );
                  })}
                </div>
              </div>
            )}
          </footer>
        </section>
      </main>
    </div>
  );
}

export default App;
