import React, { useCallback, useEffect, useRef, useState } from "react";
import { Compass, Maximize2, Minus, Plus } from "lucide-react";
import type { BoundingBox, Coord, PreviewEdge } from "../types";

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
  onMapClick: (coord: Coord) => void;
}

interface ViewTransform {
  centerLon: number;
  centerLat: number;
  zoom: number;
}

const ROAD_COLORS: Record<string, { stroke: string; width: number; alpha: number }> = {
  motorway: { stroke: "#f59e0b", width: 2.1, alpha: 0.78 },
  trunk: { stroke: "#fb923c", width: 1.75, alpha: 0.72 },
  primary: { stroke: "#38bdf8", width: 1.35, alpha: 0.56 },
  secondary: { stroke: "#475569", width: 1.05, alpha: 0.52 },
  tertiary: { stroke: "#334155", width: 0.85, alpha: 0.45 },
  residential: { stroke: "#1e293b", width: 0.68, alpha: 0.58 },
  service: { stroke: "#172033", width: 0.55, alpha: 0.45 },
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

  const dragRef = useRef<{
    active: boolean;
    moved: boolean;
    startX: number;
    startY: number;
    origCenterLon: number;
    origCenterLat: number;
  }>({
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

  useEffect(() => {
    if (bbox && !view) {
      resetView();
    }
  }, [bbox, view, resetView]);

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

    const dpr = window.devicePixelRatio || 1;
    canvas.width = Math.floor(size.width * dpr);
    canvas.height = Math.floor(size.height * dpr);

    const ctx = canvas.getContext("2d");
    if (!ctx) return;

    ctx.save();
    ctx.scale(dpr, dpr);

    // 1. Obsidian Background & subtle engineering grid
    ctx.fillStyle = "#060a12";
    ctx.fillRect(0, 0, size.width, size.height);

    ctx.strokeStyle = "rgba(30, 41, 59, 0.25)";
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

    // 2. Road Network Edges grouped by tier for fast batched rendering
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
      const style = ROAD_COLORS[tier] ?? ROAD_COLORS.residential;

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
        // Split congested vs free-flow segments when Traffic Heatmap is active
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

        drawBatch(normal, style.stroke, style.alpha * 0.75, 1.0);
        drawBatch(moderate, "#f59e0b", 0.85, 1.3);
        drawBatch(heavy, "#f43f5e", 0.92, 1.55);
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

      // Draw in 4 color gradient buckets to preserve visitation order without per-point fillStyle switches
      const buckets = [
        { color: "rgba(99, 102, 241, 0.55)", start: 0, end: Math.floor(limit * 0.35) },
        { color: "rgba(56, 189, 248, 0.65)", start: Math.floor(limit * 0.35), end: Math.floor(limit * 0.7) },
        { color: "rgba(34, 211, 238, 0.80)", start: Math.floor(limit * 0.7), end: Math.floor(limit * 0.94) },
        { color: "rgba(167, 139, 250, 0.95)", start: Math.floor(limit * 0.94), end: limit },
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

    // 4. Optimal Route Polyline (Glowing Halo + Crisp Core)
    if (routeCoords.length >= 2) {
      ctx.lineJoin = "round";
      ctx.lineCap = "round";

      // Outer ambient glow
      ctx.strokeStyle = "rgba(34, 211, 238, 0.28)";
      ctx.lineWidth = 9 * Math.min(1.6, zoomWidthScale);
      ctx.beginPath();
      for (let i = 0; i < routeCoords.length; i++) {
        const [x, y] = proj.toScreen(routeCoords[i][0], routeCoords[i][1]);
        if (i === 0) ctx.moveTo(x, y);
        else ctx.lineTo(x, y);
      }
      ctx.stroke();

      // Inner vibrant cyan-emerald core
      ctx.strokeStyle = "#22d3ee";
      ctx.lineWidth = 3.2 * Math.min(1.5, zoomWidthScale);
      ctx.beginPath();
      for (let i = 0; i < routeCoords.length; i++) {
        const [x, y] = proj.toScreen(routeCoords[i][0], routeCoords[i][1]);
        if (i === 0) ctx.moveTo(x, y);
        else ctx.lineTo(x, y);
      }
      ctx.stroke();

      // Highlight core center line
      ctx.strokeStyle = "#ecfeff";
      ctx.lineWidth = 1.1;
      ctx.stroke();
    }

    // 5. Origin (A) & Destination (B) Pins
    const drawPin = (coord: Coord | null, label: string, color: string, ring: string) => {
      if (!coord) return;
      const [x, y] = proj.toScreen(coord.lon, coord.lat);

      ctx.fillStyle = ring;
      ctx.beginPath();
      ctx.arc(x, y, 13, 0, Math.PI * 2);
      ctx.fill();

      ctx.fillStyle = color;
      ctx.strokeStyle = "#060a12";
      ctx.lineWidth = 2;
      ctx.beginPath();
      ctx.arc(x, y, 8, 0, Math.PI * 2);
      ctx.fill();
      ctx.stroke();

      ctx.fillStyle = "#060a12";
      ctx.font = "700 10px 'JetBrains Mono', monospace";
      ctx.textAlign = "center";
      ctx.textBaseline = "middle";
      ctx.fillText(label, x, y + 0.5);
    };

    drawPin(startCoord, "A", "#10b981", "rgba(16, 185, 129, 0.25)");
    drawPin(endCoord, "B", "#f43f5e", "rgba(244, 63, 94, 0.25)");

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
    getProjection,
  ]);

  const handleWheel = (e: React.WheelEvent<HTMLCanvasElement>) => {
    e.preventDefault();
    const proj = getProjection();
    if (!proj || !view) return;
    const rect = e.currentTarget.getBoundingClientRect();
    const mx = e.clientX - rect.left;
    const my = e.clientY - rect.top;
    const before = proj.toGeo(mx, my);

    const factor = e.deltaY < 0 ? 1.18 : 1 / 1.18;
    const nextZoom = Math.min(18, Math.max(0.65, view.zoom * factor));
    const ratio = view.zoom / nextZoom;

    setView({
      centerLon: before.lon - (before.lon - view.centerLon) * ratio,
      centerLat: before.lat - (before.lat - view.centerLat) * ratio,
      zoom: nextZoom,
    });
  };

  const handlePointerDown = (e: React.PointerEvent<HTMLCanvasElement>) => {
    if (!view) return;
    e.currentTarget.setPointerCapture(e.pointerId);
    dragRef.current = {
      active: true,
      moved: false,
      startX: e.clientX,
      startY: e.clientY,
      origCenterLon: view.centerLon,
      origCenterLat: view.centerLat,
    };
  };

  const handlePointerMove = (e: React.PointerEvent<HTMLCanvasElement>) => {
    const rect = e.currentTarget.getBoundingClientRect();
    const mx = e.clientX - rect.left;
    const my = e.clientY - rect.top;
    const proj = getProjection();
    if (proj) {
      setHoverCoord(proj.toGeo(mx, my));
    }

    if (!dragRef.current.active || !proj || !view) return;
    const dx = e.clientX - dragRef.current.startX;
    const dy = e.clientY - dragRef.current.startY;
    if (Math.hypot(dx, dy) > 4) {
      dragRef.current.moved = true;
    }
    if (dragRef.current.moved) {
      const dLon = dx / (proj.cosLat * proj.scale);
      const dLat = dy / proj.scale;
      setView({
        ...view,
        centerLon: dragRef.current.origCenterLon - dLon,
        centerLat: dragRef.current.origCenterLat + dLat,
      });
    }
  };

  const handlePointerUp = (e: React.PointerEvent<HTMLCanvasElement>) => {
    const wasMoved = dragRef.current.moved;
    dragRef.current.active = false;
    if (!wasMoved) {
      const proj = getProjection();
      if (proj) {
        const rect = e.currentTarget.getBoundingClientRect();
        const geo = proj.toGeo(e.clientX - rect.left, e.clientY - rect.top);
        onMapClick(geo);
      }
    }
  };

  const zoomStep = (mul: number) => {
    if (!view) return;
    setView({
      ...view,
      zoom: Math.min(18, Math.max(0.65, view.zoom * mul)),
    });
  };

  return (
    <div ref={containerRef} className="canvas-stage">
      <canvas
        ref={canvasRef}
        className="road-canvas"
        onWheel={handleWheel}
        onPointerDown={handlePointerDown}
        onPointerMove={handlePointerMove}
        onPointerUp={handlePointerUp}
        onPointerLeave={() => setHoverCoord(null)}
      />

      {/* Top-Left Map Mode Pill */}
      <div className="canvas-hud-top-left">
        <span className={`mode-badge ${clickTargetMode === "start" ? "mode-start" : "mode-end"}`}>
          <Compass size={13} />
          Click map to place {clickTargetMode === "start" ? "Origin (A)" : "Destination (B)"}
        </span>
      </div>

      {/* Top-Right Zoom Controls */}
      <div className="canvas-controls">
        <button type="button" onClick={() => zoomStep(1.3)} title="Zoom in">
          <Plus size={15} />
        </button>
        <button type="button" onClick={() => zoomStep(1 / 1.3)} title="Zoom out">
          <Minus size={15} />
        </button>
        <button type="button" onClick={resetView} title="Fit network">
          <Maximize2 size={14} />
        </button>
      </div>

      {/* Bottom-Left Metric Scale & Legend */}
      <div className="canvas-hud-bottom-left">
        <div className="scale-bar">
          <div className="scale-line" style={{ width: `${scaleInfo.px}px` }} />
          <span>{scaleInfo.label}</span>
        </div>
        <div className="legend-row">
          <span className="legend-dot dot-motorway" /> Motorway
          <span className="legend-dot dot-primary" /> Primary
          <span className="legend-dot dot-explored" /> Explored
          <span className="legend-dot dot-route" /> Optimal Path
        </div>
      </div>

      {/* Bottom-Right Live Coordinate Readout */}
      <div className="canvas-hud-bottom-right">
        {hoverCoord
          ? `${hoverCoord.lat.toFixed(5)}°, ${hoverCoord.lon.toFixed(5)}°`
          : "Drag to pan · Scroll to zoom"}
      </div>
    </div>
  );
};
