import React, { useCallback, useEffect, useRef, useState } from "react";
import { Compass, Maximize2, Minus, Plus } from "lucide-react";
import type { BoundingBox, Coord, PreviewEdge, ThemeMode } from "../types";

interface RoadCanvasProps {
  bbox: BoundingBox | null;
  edges: PreviewEdge[];
  exploredCoords: [number, number][];
  routeCoords: [number, number][];
  startCoord: Coord | null;
  endCoord: Coord | null;
  showExplored: boolean;
  showTrafficOverlay: boolean;
  wavefrontProgress: number;
  clickTargetMode: "start" | "end";
  theme: ThemeMode;
  onMapClick: (coord: Coord) => void;
}

interface ViewTransform {
  centerLon: number;
  centerLat: number;
  zoom: number;
}

interface CanvasPalette {
  bg: string;
  grid: string;
  roads: Record<string, { stroke: string; width: number; alpha: number }>;
  trafficModerate: string;
  trafficHeavy: string;
  exploredBuckets: [string, string, string, string];
  routeHalo: string;
  routeCore: string;
  startFill: string;
  endFill: string;
  pinStroke: string;
}

const PALETTES: Record<ThemeMode, CanvasPalette> = {
  light: {
    bg: "#efede5",
    grid: "rgba(138, 134, 123, 0.16)",
    roads: {
      motorway: { stroke: "#0f766e", width: 2.1, alpha: 0.72 },
      trunk: { stroke: "#14b8a6", width: 1.7, alpha: 0.65 },
      primary: { stroke: "#6b7280", width: 1.3, alpha: 0.62 },
      secondary: { stroke: "#8a867b", width: 1.0, alpha: 0.55 },
      tertiary: { stroke: "#a8a397", width: 0.85, alpha: 0.52 },
      residential: { stroke: "#c4bfb2", width: 0.68, alpha: 0.68 },
      service: { stroke: "#d4d0c5", width: 0.55, alpha: 0.58 },
    },
    trafficModerate: "#c97a2b",
    trafficHeavy: "#c2414b",
    exploredBuckets: [
      "rgba(13, 148, 136, 0.24)",
      "rgba(20, 184, 166, 0.34)",
      "rgba(6, 182, 212, 0.44)",
      "rgba(15, 118, 110, 0.58)",
    ],
    routeHalo: "rgba(13, 148, 136, 0.25)",
    routeCore: "#0d9488",
    startFill: "#0f8a6c",
    endFill: "#c2414b",
    pinStroke: "#faf9f5",
  },
  dark: {
    bg: "#161513",
    grid: "rgba(164, 160, 149, 0.08)",
    roads: {
      motorway: { stroke: "#2dd4bf", width: 2.0, alpha: 0.62 },
      trunk: { stroke: "#14b8a6", width: 1.65, alpha: 0.54 },
      primary: { stroke: "#6e6a61", width: 1.3, alpha: 0.68 },
      secondary: { stroke: "#524f47", width: 1.0, alpha: 0.62 },
      tertiary: { stroke: "#3f3d37", width: 0.85, alpha: 0.58 },
      residential: { stroke: "#2d2b27", width: 0.68, alpha: 0.72 },
      service: { stroke: "#252320", width: 0.55, alpha: 0.6 },
    },
    trafficModerate: "#e09f5a",
    trafficHeavy: "#e56b73",
    exploredBuckets: [
      "rgba(20, 184, 166, 0.28)",
      "rgba(45, 212, 191, 0.38)",
      "rgba(34, 211, 238, 0.52)",
      "rgba(94, 234, 212, 0.72)",
    ],
    routeHalo: "rgba(45, 212, 191, 0.26)",
    routeCore: "#2dd4bf",
    startFill: "#34d399",
    endFill: "#e56b73",
    pinStroke: "#1a1917",
  },
};

function haversineMeters(a: Coord, b: Coord): number {
  const R = 6371008.8;
  const lat1 = (a.lat * Math.PI) / 180;
  const lat2 = (b.lat * Math.PI) / 180;
  const dLat = lat2 - lat1;
  const dLon = ((b.lon - a.lon) * Math.PI) / 180;
  const s1 = Math.sin(dLat / 2);
  const s2 = Math.sin(dLon / 2);
  const h = s1 * s1 + Math.cos(lat1) * Math.cos(lat2) * s2 * s2;
  return 2 * R * Math.asin(Math.min(1, Math.sqrt(h)));
}

export const RoadCanvas: React.FC<RoadCanvasProps> = ({
  bbox,
  edges,
  exploredCoords,
  routeCoords,
  startCoord,
  endCoord,
  showExplored,
  showTrafficOverlay,
  wavefrontProgress,
  clickTargetMode,
  theme,
  onMapClick,
}) => {
  const containerRef = useRef<HTMLDivElement | null>(null);
  const canvasRef = useRef<HTMLCanvasElement | null>(null);
  const [size, setSize] = useState({ width: 960, height: 640 });
  const [view, setView] = useState<ViewTransform | null>(null);
  const [hoverCoord, setHoverCoord] = useState<Coord | null>(null);
  const [scaleInfo, setScaleInfo] = useState<{ label: string; px: number }>({
    label: "1 km",
    px: 80,
  });

  const dragRef = useRef({
    active: false,
    moved: false,
    startX: 0,
    startY: 0,
    origCenterLon: 0,
    origCenterLat: 0,
  });

  const resetView = useCallback(() => {
    if (!bbox) return;
    setView({
      centerLon: 0.5 * (bbox.min_lon + bbox.max_lon),
      centerLat: 0.5 * (bbox.min_lat + bbox.max_lat),
      zoom: 1.0,
    });
  }, [bbox]);

  // Reset camera whenever the active region's bounding box changes
  useEffect(() => {
    if (bbox) {
      resetView();
    }
  }, [bbox, resetView]);

  useEffect(() => {
    const el = containerRef.current;
    if (!el) return;
    const observer = new ResizeObserver((entries) => {
      for (const entry of entries) {
        const w = Math.max(320, Math.floor(entry.contentRect.width));
        const h = Math.max(320, Math.floor(entry.contentRect.height));
        setSize({ width: w, height: h });
      }
    });
    observer.observe(el);
    return () => observer.disconnect();
  }, []);

  const getProjection = useCallback(() => {
    if (!bbox || !view) return null;
    const cosLat = Math.max(0.2, Math.cos((view.centerLat * Math.PI) / 180));
    const spanLon = Math.max(1e-5, (bbox.max_lon - bbox.min_lon) * cosLat);
    const spanLat = Math.max(1e-5, bbox.max_lat - bbox.min_lat);
    const pad = 0.88;
    const baseScale = Math.min((size.width * pad) / spanLon, (size.height * pad) / spanLat);
    const scale = baseScale * view.zoom;

    const toScreen = (lon: number, lat: number): [number, number] => {
      const x = size.width * 0.5 + (lon - view.centerLon) * cosLat * scale;
      const y = size.height * 0.5 - (lat - view.centerLat) * scale;
      return [x, y];
    };

    const toGeo = (x: number, y: number): Coord => {
      const lon = view.centerLon + (x - size.width * 0.5) / (cosLat * scale);
      const lat = view.centerLat - (y - size.height * 0.5) / scale;
      return { lat, lon };
    };

    return { cosLat, scale, toScreen, toGeo };
  }, [bbox, view, size]);

  useEffect(() => {
    const proj = getProjection();
    if (!proj) return;
    const p1 = proj.toGeo(size.width * 0.5, size.height * 0.5);
    const p2 = proj.toGeo(size.width * 0.5 + 100, size.height * 0.5);
    const metersPer100Px = haversineMeters(p1, p2);
    const niceMeters = [100, 200, 500, 1000, 2000, 5000, 10000, 25000];
    let chosen = 1000;
    for (const m of niceMeters) {
      if (m <= metersPer100Px * 1.45) {
        chosen = m;
      }
    }
    const px = Math.max(32, Math.round((chosen / Math.max(1, metersPer100Px)) * 100));
    const label = chosen >= 1000 ? `${chosen / 1000} km` : `${chosen} m`;
    setScaleInfo({ label, px });
  }, [getProjection, size]);

  useEffect(() => {
    const canvas = canvasRef.current;
    const proj = getProjection();
    if (!canvas || !proj) return;

    const palette = PALETTES[theme];
    const dpr = window.devicePixelRatio || 1;
    canvas.width = Math.floor(size.width * dpr);
    canvas.height = Math.floor(size.height * dpr);

    const ctx = canvas.getContext("2d");
    if (!ctx) return;

    ctx.save();
    ctx.scale(dpr, dpr);

    // 1. Matte Background & subtle grid
    ctx.fillStyle = palette.bg;
    ctx.fillRect(0, 0, size.width, size.height);

    ctx.strokeStyle = palette.grid;
    ctx.lineWidth = 1;
    const gridSpacing = 64;
    ctx.beginPath();
    for (let x = 0; x < size.width; x += gridSpacing) {
      ctx.moveTo(x, 0);
      ctx.lineTo(x, size.height);
    }
    for (let y = 0; y < size.height; y += gridSpacing) {
      ctx.moveTo(0, y);
      ctx.lineTo(size.width, y);
    }
    ctx.stroke();

    // 2. Road Network Edges grouped by tier
    const zoomWidthScale = Math.min(2.2, Math.max(0.75, Math.sqrt(view?.zoom ?? 1)));
    const tiers = ["service", "residential", "tertiary", "secondary", "primary", "trunk", "motorway"];
    const byTier = new Map<string, PreviewEdge[]>();
    for (const t of tiers) byTier.set(t, []);
    for (const e of edges) {
      const list = byTier.get(e.road_class) ?? byTier.get("residential")!;
      list.push(e);
    }

    ctx.lineCap = "round";
    for (const tier of tiers) {
      const list = byTier.get(tier)!;
      if (list.length === 0) continue;
      const style = palette.roads[tier] ?? palette.roads.residential;

      if (!showTrafficOverlay) {
        ctx.strokeStyle = style.stroke;
        ctx.globalAlpha = style.alpha;
        ctx.lineWidth = style.width * zoomWidthScale;
        ctx.beginPath();
        for (const e of list) {
          const [x1, y1] = proj.toScreen(e.from[0], e.from[1]);
          const [x2, y2] = proj.toScreen(e.to[0], e.to[1]);
          ctx.moveTo(x1, y1);
          ctx.lineTo(x2, y2);
        }
        ctx.stroke();
      } else {
        const normal: PreviewEdge[] = [];
        const moderate: PreviewEdge[] = [];
        const heavy: PreviewEdge[] = [];
        for (const e of list) {
          if (e.traffic_factor >= 1.65) heavy.push(e);
          else if (e.traffic_factor >= 1.2) moderate.push(e);
          else normal.push(e);
        }

        const drawBatch = (batch: PreviewEdge[], color: string, alpha: number, wMul: number) => {
          if (batch.length === 0) return;
          ctx.strokeStyle = color;
          ctx.globalAlpha = alpha;
          ctx.lineWidth = style.width * zoomWidthScale * wMul;
          ctx.beginPath();
          for (const e of batch) {
            const [x1, y1] = proj.toScreen(e.from[0], e.from[1]);
            const [x2, y2] = proj.toScreen(e.to[0], e.to[1]);
            ctx.moveTo(x1, y1);
            ctx.lineTo(x2, y2);
          }
          ctx.stroke();
        };

        drawBatch(normal, style.stroke, style.alpha * 0.72, 1.0);
        drawBatch(moderate, palette.trafficModerate, 0.85, 1.3);
        drawBatch(heavy, palette.trafficHeavy, 0.92, 1.55);
      }
    }
    ctx.globalAlpha = 1;

    // 3. Explored Search Frontier Cloud
    if (showExplored && exploredCoords.length > 0) {
      const limit = Math.max(
        1,
        Math.min(exploredCoords.length, Math.floor(exploredCoords.length * wavefrontProgress)),
      );
      const radius = Math.max(1.5, Math.min(3.3, 1.9 * Math.sqrt(view?.zoom ?? 1)));

      const buckets = [
        { color: palette.exploredBuckets[0], start: 0, end: Math.floor(limit * 0.35) },
        { color: palette.exploredBuckets[1], start: Math.floor(limit * 0.35), end: Math.floor(limit * 0.7) },
        { color: palette.exploredBuckets[2], start: Math.floor(limit * 0.7), end: Math.floor(limit * 0.94) },
        { color: palette.exploredBuckets[3], start: Math.floor(limit * 0.94), end: limit },
      ];

      for (const b of buckets) {
        if (b.end <= b.start) continue;
        ctx.fillStyle = b.color;
        ctx.beginPath();
        for (let i = b.start; i < b.end; i++) {
          const [lon, lat] = exploredCoords[i];
          const [x, y] = proj.toScreen(lon, lat);
          ctx.moveTo(x + radius, y);
          ctx.arc(x, y, radius, 0, Math.PI * 2);
        }
        ctx.fill();
      }
    }

    // 4. Optimal Route Polyline (Aquamarine Halo + Crisp Core)
    if (routeCoords.length >= 2) {
      ctx.lineJoin = "round";
      ctx.lineCap = "round";

      ctx.strokeStyle = palette.routeHalo;
      ctx.lineWidth = 9 * Math.min(1.6, zoomWidthScale);
      ctx.beginPath();
      for (let i = 0; i < routeCoords.length; i++) {
        const [x, y] = proj.toScreen(routeCoords[i][0], routeCoords[i][1]);
        if (i === 0) ctx.moveTo(x, y);
        else ctx.lineTo(x, y);
      }
      ctx.stroke();

      ctx.strokeStyle = palette.routeCore;
      ctx.lineWidth = 3.2 * Math.min(1.5, zoomWidthScale);
      ctx.beginPath();
      for (let i = 0; i < routeCoords.length; i++) {
        const [x, y] = proj.toScreen(routeCoords[i][0], routeCoords[i][1]);
        if (i === 0) ctx.moveTo(x, y);
        else ctx.lineTo(x, y);
      }
      ctx.stroke();
    }

    // 5. Start & End Markers
    const drawPin = (coord: Coord, fill: string, label: string) => {
      const [x, y] = proj.toScreen(coord.lon, coord.lat);
      ctx.beginPath();
      ctx.arc(x, y, 7.5, 0, Math.PI * 2);
      ctx.fillStyle = fill;
      ctx.fill();
      ctx.lineWidth = 2.2;
      ctx.strokeStyle = palette.pinStroke;
      ctx.stroke();

      ctx.font = "600 10px Inter, sans-serif";
      ctx.fillStyle = palette.pinStroke;
      ctx.textAlign = "center";
      ctx.textBaseline = "middle";
      ctx.fillText(label, x, y + 0.5);
    };

    if (startCoord) drawPin(startCoord, palette.startFill, "A");
    if (endCoord) drawPin(endCoord, palette.endFill, "B");

    ctx.restore();
  }, [
    edges,
    exploredCoords,
    routeCoords,
    startCoord,
    endCoord,
    showExplored,
    showTrafficOverlay,
    wavefrontProgress,
    size,
    view,
    theme,
    getProjection,
  ]);

  const handleWheel = (e: React.WheelEvent<HTMLCanvasElement>) => {
    e.preventDefault();
    if (!view) return;
    const factor = e.deltaY < 0 ? 1.18 : 1 / 1.18;
    setView((prev) =>
      prev ? { ...prev, zoom: Math.max(0.45, Math.min(18, prev.zoom * factor)) } : prev,
    );
  };

  const handleMouseDown = (e: React.MouseEvent<HTMLCanvasElement>) => {
    if (!view) return;
    dragRef.current = {
      active: true,
      moved: false,
      startX: e.clientX,
      startY: e.clientY,
      origCenterLon: view.centerLon,
      origCenterLat: view.centerLat,
    };
  };

  const handleMouseMove = (e: React.MouseEvent<HTMLCanvasElement>) => {
    const canvas = canvasRef.current;
    const proj = getProjection();
    if (!canvas || !proj) return;

    const rect = canvas.getBoundingClientRect();
    const mx = e.clientX - rect.left;
    const my = e.clientY - rect.top;
    setHoverCoord(proj.toGeo(mx, my));

    if (!dragRef.current.active || !view) return;
    const dx = e.clientX - dragRef.current.startX;
    const dy = e.clientY - dragRef.current.startY;
    if (Math.hypot(dx, dy) > 4) {
      dragRef.current.moved = true;
    }
    if (dragRef.current.moved) {
      const dLon = -dx / (proj.cosLat * proj.scale);
      const dLat = dy / proj.scale;
      setView({
        ...view,
        centerLon: dragRef.current.origCenterLon + dLon,
        centerLat: dragRef.current.origCenterLat + dLat,
      });
    }
  };

  const handleMouseUp = (e: React.MouseEvent<HTMLCanvasElement>) => {
    const wasMoved = dragRef.current.moved;
    dragRef.current.active = false;
    dragRef.current.moved = false;

    if (!wasMoved) {
      const canvas = canvasRef.current;
      const proj = getProjection();
      if (!canvas || !proj) return;
      const rect = canvas.getBoundingClientRect();
      const coord = proj.toGeo(e.clientX - rect.left, e.clientY - rect.top);
      onMapClick(coord);
    }
  };

  const handleMouseLeave = () => {
    dragRef.current.active = false;
    setHoverCoord(null);
  };

  return (
    <div ref={containerRef} className="road-canvas-container">
      <canvas
        ref={canvasRef}
        className="road-canvas"
        onWheel={handleWheel}
        onMouseDown={handleMouseDown}
        onMouseMove={handleMouseMove}
        onMouseUp={handleMouseUp}
        onMouseLeave={handleMouseLeave}
      />

      {/* Top Floating HUD */}
      <div className="canvas-hud-top">
        <div className="hud-pill">
          <span className={`mode-dot ${clickTargetMode}`} />
          <span>
            Clic en el mapa para fijar{" "}
            <strong>{clickTargetMode === "start" ? "Origen (A)" : "Destino (B)"}</strong>
          </span>
        </div>

        <div className="canvas-controls">
          <button
            type="button"
            className="canvas-ctrl-btn"
            title="Acercar"
            onClick={() =>
              setView((v) => (v ? { ...v, zoom: Math.min(18, v.zoom * 1.35) } : v))
            }
          >
            <Plus size={15} />
          </button>
          <button
            type="button"
            className="canvas-ctrl-btn"
            title="Alejar"
            onClick={() =>
              setView((v) => (v ? { ...v, zoom: Math.max(0.45, v.zoom / 1.35) } : v))
            }
          >
            <Minus size={15} />
          </button>
          <button
            type="button"
            className="canvas-ctrl-btn"
            title="Centrar vista"
            onClick={resetView}
          >
            <Maximize2 size={14} />
          </button>
        </div>
      </div>

      {/* Bottom Floating HUD */}
      <div className="canvas-hud-bottom">
        <div className="scale-bar-box mono">
          <div className="scale-line" style={{ width: scaleInfo.px }} />
          <span>{scaleInfo.label}</span>
        </div>

        <div className="coord-readout mono">
          <Compass size={12} style={{ display: "inline", marginRight: 6, verticalAlign: -2 }} />
          {hoverCoord
            ? `${hoverCoord.lat.toFixed(5)}, ${hoverCoord.lon.toFixed(5)}`
            : "Mueve el cursor sobre el mapa"}
        </div>
      </div>
    </div>
  );
};
