import React, { useCallback, useEffect, useRef, useState } from "react";
import { Compass, Download, Maximize2, Minus, Plus } from "lucide-react";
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
  loadingArea: boolean;
  onMapClick: (coord: Coord) => void;
  onLoadAreaHere: (center: Coord) => void;
}

interface ViewTransform {
  centerLon: number;
  centerLat: number;
  /** Standard Web Mercator continuous zoom level (5 .. 18) */
  zoom: number;
}

interface CanvasPalette {
  bg: string;
  tileFilter: string;
  tileOverlay: string;
  zoneBorder: string;
  zoneLabelBg: string;
  zoneLabelText: string;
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
    tileFilter: "sepia(14%) saturate(82%) contrast(96%) brightness(102%)",
    tileOverlay: "rgba(245, 244, 239, 0.14)",
    zoneBorder: "rgba(13, 148, 136, 0.55)",
    zoneLabelBg: "rgba(250, 249, 245, 0.88)",
    zoneLabelText: "#0f766e",
    roads: {
      motorway: { stroke: "#0f766e", width: 1.9, alpha: 0.42 },
      trunk: { stroke: "#14b8a6", width: 1.5, alpha: 0.36 },
      primary: { stroke: "#4b5563", width: 1.15, alpha: 0.25 },
      secondary: { stroke: "#6b7280", width: 0.9, alpha: 0.18 },
      tertiary: { stroke: "#9ca3af", width: 0.7, alpha: 0.14 },
      residential: { stroke: "#9ca3af", width: 0.55, alpha: 0.1 },
      service: { stroke: "#9ca3af", width: 0.45, alpha: 0.08 },
    },
    trafficModerate: "#c97a2b",
    trafficHeavy: "#c2414b",
    exploredBuckets: [
      "rgba(13, 148, 136, 0.26)",
      "rgba(20, 184, 166, 0.38)",
      "rgba(6, 182, 212, 0.50)",
      "rgba(15, 118, 110, 0.65)",
    ],
    routeHalo: "rgba(13, 148, 136, 0.30)",
    routeCore: "#0d9488",
    startFill: "#0f8a6c",
    endFill: "#c2414b",
    pinStroke: "#faf9f5",
  },
  dark: {
    bg: "#161513",
    tileFilter: "invert(92%) hue-rotate(180deg) brightness(92%) contrast(88%) sepia(14%)",
    tileOverlay: "rgba(26, 25, 23, 0.18)",
    zoneBorder: "rgba(45, 212, 191, 0.52)",
    zoneLabelBg: "rgba(34, 33, 30, 0.88)",
    zoneLabelText: "#5eead4",
    roads: {
      motorway: { stroke: "#2dd4bf", width: 1.8, alpha: 0.42 },
      trunk: { stroke: "#14b8a6", width: 1.4, alpha: 0.32 },
      primary: { stroke: "#8a867b", width: 1.1, alpha: 0.24 },
      secondary: { stroke: "#6e6a61", width: 0.85, alpha: 0.18 },
      tertiary: { stroke: "#524f47", width: 0.7, alpha: 0.14 },
      residential: { stroke: "#46433c", width: 0.55, alpha: 0.11 },
      service: { stroke: "#36342f", width: 0.45, alpha: 0.08 },
    },
    trafficModerate: "#e09f5a",
    trafficHeavy: "#e56b73",
    exploredBuckets: [
      "rgba(20, 184, 166, 0.30)",
      "rgba(45, 212, 191, 0.42)",
      "rgba(34, 211, 238, 0.56)",
      "rgba(94, 234, 212, 0.76)",
    ],
    routeHalo: "rgba(45, 212, 191, 0.30)",
    routeCore: "#2dd4bf",
    startFill: "#34d399",
    endFill: "#e56b73",
    pinStroke: "#1a1917",
  },
};

const TILE_SIZE = 256;
const MAX_MERCATOR_LAT = 85.05112878;

function clampLat(lat: number): number {
  return Math.max(-MAX_MERCATOR_LAT, Math.min(MAX_MERCATOR_LAT, lat));
}

function lonToWorldX(lon: number, zoom: number): number {
  return ((lon + 180) / 360) * TILE_SIZE * Math.pow(2, zoom);
}

function latToWorldY(lat: number, zoom: number): number {
  const sinLat = Math.sin((clampLat(lat) * Math.PI) / 180);
  const y = 0.5 - Math.log((1 + sinLat) / (1 - sinLat)) / (4 * Math.PI);
  return y * TILE_SIZE * Math.pow(2, zoom);
}

function worldXToLon(wx: number, zoom: number): number {
  return (wx / (TILE_SIZE * Math.pow(2, zoom))) * 360 - 180;
}

function worldYToLat(wy: number, zoom: number): number {
  const n = Math.PI - (2 * Math.PI * wy) / (TILE_SIZE * Math.pow(2, zoom));
  return (180 / Math.PI) * Math.atan(0.5 * (Math.exp(n) - Math.exp(-n)));
}

function tileUrl(z: number, x: number, y: number): string {
  return `https://tile.openstreetmap.org/${z}/${x}/${y}.png`;
}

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

function isInsideBbox(coord: Coord, bbox: BoundingBox): boolean {
  return (
    coord.lat >= bbox.min_lat &&
    coord.lat <= bbox.max_lat &&
    coord.lon >= bbox.min_lon &&
    coord.lon <= bbox.max_lon
  );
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
  loadingArea,
  onMapClick,
  onLoadAreaHere,
}) => {
  const containerRef = useRef<HTMLDivElement | null>(null);
  const canvasRef = useRef<HTMLCanvasElement | null>(null);
  const tileCacheRef = useRef<Map<string, HTMLImageElement | "loading">>(new Map());
  const [tileTick, setTileTick] = useState(0);

  const [size, setSize] = useState({ width: 960, height: 640 });
  const [view, setView] = useState<ViewTransform | null>(null);
  const viewRef = useRef<ViewTransform | null>(null);
  viewRef.current = view;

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
    origCenterWorldX: 0,
    origCenterWorldY: 0,
  });

  const computeFitZoom = useCallback((box: BoundingBox, w: number, h: number): number => {
    const spanX0 = Math.max(
      1e-6,
      Math.abs(lonToWorldX(box.max_lon, 0) - lonToWorldX(box.min_lon, 0)),
    );
    const spanY0 = Math.max(
      1e-6,
      Math.abs(latToWorldY(box.min_lat, 0) - latToWorldY(box.max_lat, 0)),
    );
    const pad = 0.82;
    const zx = Math.log2((w * pad) / spanX0);
    const zy = Math.log2((h * pad) / spanY0);
    return Math.max(6, Math.min(16.2, Math.min(zx, zy)));
  }, []);

  const resetView = useCallback(() => {
    if (!bbox) return;
    setView({
      centerLon: 0.5 * (bbox.min_lon + bbox.max_lon),
      centerLat: 0.5 * (bbox.min_lat + bbox.max_lat),
      zoom: computeFitZoom(bbox, size.width, size.height),
    });
  }, [bbox, computeFitZoom, size.width, size.height]);

  // Reset camera whenever the active region's bounding box changes
  useEffect(() => {
    if (bbox) {
      setView({
        centerLon: 0.5 * (bbox.min_lon + bbox.max_lon),
        centerLat: 0.5 * (bbox.min_lat + bbox.max_lat),
        zoom: computeFitZoom(bbox, size.width, size.height),
      });
    }
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [bbox?.min_lat, bbox?.min_lon, bbox?.max_lat, bbox?.max_lon]);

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

  // Non-passive wheel listener so zooming toward cursor works smoothly without scrolling the page
  useEffect(() => {
    const canvas = canvasRef.current;
    if (!canvas) return;
    const onWheel = (e: WheelEvent) => {
      e.preventDefault();
      const prev = viewRef.current;
      if (!prev) return;
      const rect = canvas.getBoundingClientRect();
      const mx = e.clientX - rect.left;
      const my = e.clientY - rect.top;

      const delta = e.deltaY < 0 ? 0.45 : -0.45;
      const nextZoom = Math.max(5, Math.min(18, prev.zoom + delta));
      if (nextZoom === prev.zoom) return;

      // Anchor zoom around the cursor position (Google Maps behavior)
      const oldCenterWX = lonToWorldX(prev.centerLon, prev.zoom);
      const oldCenterWY = latToWorldY(prev.centerLat, prev.zoom);
      const cursorLon = worldXToLon(oldCenterWX + (mx - rect.width * 0.5), prev.zoom);
      const cursorLat = worldYToLat(oldCenterWY + (my - rect.height * 0.5), prev.zoom);

      const newCursorWX = lonToWorldX(cursorLon, nextZoom);
      const newCursorWY = latToWorldY(cursorLat, nextZoom);
      const newCenterWX = newCursorWX - (mx - rect.width * 0.5);
      const newCenterWY = newCursorWY - (my - rect.height * 0.5);

      setView({
        centerLon: worldXToLon(newCenterWX, nextZoom),
        centerLat: worldYToLat(newCenterWY, nextZoom),
        zoom: nextZoom,
      });
    };
    canvas.addEventListener("wheel", onWheel, { passive: false });
    return () => canvas.removeEventListener("wheel", onWheel);
  }, []);

  const getProjection = useCallback(() => {
    if (!view) return null;
    const centerWX = lonToWorldX(view.centerLon, view.zoom);
    const centerWY = latToWorldY(view.centerLat, view.zoom);

    const toScreen = (lon: number, lat: number): [number, number] => {
      const x = size.width * 0.5 + (lonToWorldX(lon, view.zoom) - centerWX);
      const y = size.height * 0.5 + (latToWorldY(lat, view.zoom) - centerWY);
      return [x, y];
    };

    const toGeo = (x: number, y: number): Coord => {
      const wx = centerWX + (x - size.width * 0.5);
      const wy = centerWY + (y - size.height * 0.5);
      return {
        lat: worldYToLat(wy, view.zoom),
        lon: worldXToLon(wx, view.zoom),
      };
    };

    return { centerWX, centerWY, zoom: view.zoom, toScreen, toGeo };
  }, [view, size]);

  useEffect(() => {
    const proj = getProjection();
    if (!proj) return;
    const p1 = proj.toGeo(size.width * 0.5, size.height * 0.5);
    const p2 = proj.toGeo(size.width * 0.5 + 100, size.height * 0.5);
    const metersPer100Px = haversineMeters(p1, p2);
    const niceMeters = [50, 100, 200, 500, 1000, 2000, 5000, 10000, 25000, 50000, 100000];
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

    // 1. Matte Background
    ctx.fillStyle = palette.bg;
    ctx.fillRect(0, 0, size.width, size.height);

    // 2. Real-World Web Mercator Basemap Tiles (OpenStreetMap, zero API key)
    const tileZoom = Math.max(2, Math.min(18, Math.round(proj.zoom)));
    const scaleFactor = Math.pow(2, proj.zoom - tileZoom);
    const drawnTileSize = TILE_SIZE * scaleFactor;
    const maxTileIdx = Math.pow(2, tileZoom);

    const topLeftWX = proj.centerWX - size.width * 0.5;
    const topLeftWY = proj.centerWY - size.height * 0.5;
    const minTX = Math.floor(topLeftWX / drawnTileSize);
    const maxTX = Math.floor((topLeftWX + size.width) / drawnTileSize);
    const minTY = Math.max(0, Math.floor(topLeftWY / drawnTileSize));
    const maxTY = Math.min(maxTileIdx - 1, Math.floor((topLeftWY + size.height) / drawnTileSize));

    ctx.save();
    ctx.filter = palette.tileFilter;
    for (let ty = minTY; ty <= maxTY; ty++) {
      for (let tx = minTX; tx <= maxTX; tx++) {
        const wrappedX = ((tx % maxTileIdx) + maxTileIdx) % maxTileIdx;
        const key = `${tileZoom}:${wrappedX}:${ty}`;
        const cached = tileCacheRef.current.get(key);
        const dx = tx * drawnTileSize - topLeftWX;
        const dy = ty * drawnTileSize - topLeftWY;

        if (cached instanceof HTMLImageElement) {
          ctx.drawImage(cached, dx, dy, drawnTileSize + 0.5, drawnTileSize + 0.5);
        } else if (!cached) {
          tileCacheRef.current.set(key, "loading");
          const img = new Image();
          img.crossOrigin = "anonymous";
          img.onload = () => {
            tileCacheRef.current.set(key, img);
            setTileTick((t) => t + 1);
          };
          img.onerror = () => {
            // Allow retry later instead of permanently poisoning the tile cache
            setTimeout(() => {
              if (tileCacheRef.current.get(key) === "loading") {
                tileCacheRef.current.delete(key);
              }
            }, 3000);
          };
          img.src = tileUrl(tileZoom, wrappedX, ty);
        }
      }
    }
    ctx.restore();

    // Soft matte veil
    ctx.fillStyle = palette.tileOverlay;
    ctx.fillRect(0, 0, size.width, size.height);

    // 2.5 Active Routable Zone Boundary Frame (so user clearly sees loaded street coverage)
    if (bbox) {
      const [xMin, yTop] = proj.toScreen(bbox.min_lon, bbox.max_lat);
      const [xMax, yBot] = proj.toScreen(bbox.max_lon, bbox.min_lat);
      const bw = xMax - xMin;
      const bh = yBot - yTop;
      if (bw > 12 && bh > 12) {
        ctx.save();
        ctx.strokeStyle = palette.zoneBorder;
        ctx.lineWidth = 1.5;
        ctx.setLineDash([7, 5]);
        ctx.strokeRect(xMin, yTop, bw, bh);
        ctx.setLineDash([]);

        const tagText = "Zona vial cargada";
        ctx.font = "600 10px Inter, sans-serif";
        const tw = ctx.measureText(tagText).width + 12;
        const lx = Math.max(10, Math.min(size.width - tw - 10, xMin + 8));
        const ly = Math.max(52, Math.min(size.height - 54, yTop + 8));
        ctx.fillStyle = palette.zoneLabelBg;
        ctx.beginPath();
        ctx.roundRect(lx, ly, tw, 18, 5);
        ctx.fill();
        ctx.fillStyle = palette.zoneLabelText;
        ctx.textAlign = "left";
        ctx.textBaseline = "middle";
        ctx.fillText(tagText, lx + 6, ly + 9.5);
        ctx.restore();
      }
    }

    // 3. Graph Network Overlay (only drawn when Traffic Heatmap is active)
    const zoomWidthScale = Math.min(2.0, Math.max(0.7, (proj.zoom - 10) * 0.32));
    if (showTrafficOverlay && edges.length > 0) {
      const tiers = [
        "service",
        "residential",
        "tertiary",
        "secondary",
        "primary",
        "trunk",
        "motorway",
      ];
      const byTier = new Map<string, PreviewEdge[]>();
      for (const t of tiers) byTier.set(t, []);
      for (const e of edges) {
        const list = byTier.get(e.road_class) ?? byTier.get("residential")!;
        list.push(e);
      }

      ctx.lineCap = "round";
      const margin = 40;
      for (const tier of tiers) {
        const list = byTier.get(tier)!;
        if (list.length === 0) continue;
        const style = palette.roads[tier] ?? palette.roads.residential;

        const moderate: PreviewEdge[] = [];
        const heavy: PreviewEdge[] = [];
        for (const e of list) {
          if (e.traffic_factor >= 1.45) heavy.push(e);
          else if (e.traffic_factor >= 1.2) moderate.push(e);
        }

        const drawBatch = (batch: PreviewEdge[], color: string, alpha: number, wMul: number) => {
          if (batch.length === 0) return;
          ctx.strokeStyle = color;
          ctx.globalAlpha = alpha;
          ctx.lineWidth = Math.max(1.5, style.width * zoomWidthScale * wMul);
          ctx.beginPath();
          for (const e of batch) {
            const [x1, y1] = proj.toScreen(e.from[0], e.from[1]);
            const [x2, y2] = proj.toScreen(e.to[0], e.to[1]);
            if (
              (x1 < -margin && x2 < -margin) ||
              (x1 > size.width + margin && x2 > size.width + margin) ||
              (y1 < -margin && y2 < -margin) ||
              (y1 > size.height + margin && y2 > size.height + margin)
            ) {
              continue;
            }
            ctx.moveTo(x1, y1);
            ctx.lineTo(x2, y2);
          }
          ctx.stroke();
        };

        drawBatch(moderate, palette.trafficModerate, 0.78, 1.35);
        drawBatch(heavy, palette.trafficHeavy, 0.88, 1.65);
      }
      ctx.globalAlpha = 1;
    }

    // 4. Explored Search Frontier Cloud
    if (showExplored && exploredCoords.length > 0) {
      const limit = Math.max(
        1,
        Math.min(exploredCoords.length, Math.floor(exploredCoords.length * wavefrontProgress)),
      );
      const radius = Math.max(1.8, Math.min(3.8, 1.7 * zoomWidthScale));

      const buckets = [
        { color: palette.exploredBuckets[0], start: 0, end: Math.floor(limit * 0.35) },
        {
          color: palette.exploredBuckets[1],
          start: Math.floor(limit * 0.35),
          end: Math.floor(limit * 0.7),
        },
        {
          color: palette.exploredBuckets[2],
          start: Math.floor(limit * 0.7),
          end: Math.floor(limit * 0.94),
        },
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

    // 5. Optimal Route Polyline (Navigation Casing + Aquamarine Core + Direction Chevrons A -> B)
    if (routeCoords.length >= 2) {
      const screenPts: [number, number][] = routeCoords.map(([lon, lat]) =>
        proj.toScreen(lon, lat),
      );
      ctx.lineJoin = "round";
      ctx.lineCap = "round";

      ctx.strokeStyle = palette.routeHalo;
      ctx.lineWidth = 12 * Math.min(1.4, Math.max(0.85, zoomWidthScale));
      ctx.beginPath();
      for (let i = 0; i < screenPts.length; i++) {
        const [x, y] = screenPts[i];
        if (i === 0) ctx.moveTo(x, y);
        else ctx.lineTo(x, y);
      }
      ctx.stroke();

      ctx.strokeStyle = palette.pinStroke;
      ctx.lineWidth = 6.6 * Math.min(1.35, Math.max(0.9, zoomWidthScale));
      ctx.beginPath();
      for (let i = 0; i < screenPts.length; i++) {
        const [x, y] = screenPts[i];
        if (i === 0) ctx.moveTo(x, y);
        else ctx.lineTo(x, y);
      }
      ctx.stroke();

      ctx.strokeStyle = palette.routeCore;
      ctx.lineWidth = 4.2 * Math.min(1.35, Math.max(0.9, zoomWidthScale));
      ctx.beginPath();
      for (let i = 0; i < screenPts.length; i++) {
        const [x, y] = screenPts[i];
        if (i === 0) ctx.moveTo(x, y);
        else ctx.lineTo(x, y);
      }
      ctx.stroke();

      // Directional chevrons every ~54px along the path from A to B
      let distAccum = 28;
      const chevronSpacing = 54;
      ctx.strokeStyle = palette.pinStroke;
      ctx.lineWidth = 1.8;
      for (let i = 1; i < screenPts.length; i++) {
        const [x1, y1] = screenPts[i - 1];
        const [x2, y2] = screenPts[i];
        const segLen = Math.hypot(x2 - x1, y2 - y1);
        if (segLen < 1) continue;
        let offset = chevronSpacing - distAccum;
        while (offset <= segLen) {
          const t = offset / segLen;
          const cx = x1 + (x2 - x1) * t;
          const cy = y1 + (y2 - y1) * t;
          const angle = Math.atan2(y2 - y1, x2 - x1);
          const arm = 4.2;
          ctx.beginPath();
          ctx.moveTo(cx - arm * Math.cos(angle - 0.65), cy - arm * Math.sin(angle - 0.65));
          ctx.lineTo(cx, cy);
          ctx.lineTo(cx - arm * Math.cos(angle + 0.65), cy - arm * Math.sin(angle + 0.65));
          ctx.stroke();
          offset += chevronSpacing;
        }
        distAccum = (distAccum + segLen) % chevronSpacing;
      }
    }

    // 6. Start & End Markers
    const drawPin = (coord: Coord, fill: string, label: string) => {
      const [x, y] = proj.toScreen(coord.lon, coord.lat);
      ctx.beginPath();
      ctx.arc(x, y, 8.5, 0, Math.PI * 2);
      ctx.fillStyle = fill;
      ctx.fill();
      ctx.lineWidth = 2.4;
      ctx.strokeStyle = palette.pinStroke;
      ctx.stroke();

      ctx.font = "700 10px Inter, sans-serif";
      ctx.fillStyle = palette.pinStroke;
      ctx.textAlign = "center";
      ctx.textBaseline = "middle";
      ctx.fillText(label, x, y + 0.5);
    };

    if (startCoord) drawPin(startCoord, palette.startFill, "A");
    if (endCoord) drawPin(endCoord, palette.endFill, "B");

    ctx.restore();
  }, [
    bbox,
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
    tileTick,
    getProjection,
  ]);

  const handleMouseDown = (e: React.MouseEvent<HTMLCanvasElement>) => {
    if (!view) return;
    dragRef.current = {
      active: true,
      moved: false,
      startX: e.clientX,
      startY: e.clientY,
      origCenterWorldX: lonToWorldX(view.centerLon, view.zoom),
      origCenterWorldY: latToWorldY(view.centerLat, view.zoom),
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
      const nextWX = dragRef.current.origCenterWorldX - dx;
      const nextWY = dragRef.current.origCenterWorldY - dy;
      setView({
        ...view,
        centerLon: worldXToLon(nextWX, view.zoom),
        centerLat: worldYToLat(nextWY, view.zoom),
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

  const viewCenterOutsideBbox =
    view && bbox ? !isInsideBbox({ lat: view.centerLat, lon: view.centerLon }, bbox) : false;

  return (
    <div ref={containerRef} className="road-canvas-container">
      <canvas
        ref={canvasRef}
        className="road-canvas"
        onMouseDown={handleMouseDown}
        onMouseMove={handleMouseMove}
        onMouseUp={handleMouseUp}
        onMouseLeave={handleMouseLeave}
      />

      {/* Top Floating HUD */}
      <div className="canvas-hud-top">
        <div className="hud-left-stack">
          <div className="hud-pill">
            <span className={`mode-dot ${clickTargetMode}`} />
            <span>
              Clic dentro del recuadro para fijar{" "}
              <strong>{clickTargetMode === "start" ? "Origen (A)" : "Destino (B)"}</strong>
            </span>
          </div>

          {view && viewCenterOutsideBbox && (
            <button
              type="button"
              className="hud-load-area-btn"
              disabled={loadingArea}
              onClick={() => onLoadAreaHere({ lat: view.centerLat, lon: view.centerLon })}
            >
              <Download size={14} />
              <span>
                {loadingArea ? "Descargando calles reales..." : "Cargar calles reales aquí"}
              </span>
            </button>
          )}
        </div>

        <div className="canvas-controls">
          <button
            type="button"
            className="canvas-ctrl-btn"
            title="Acercar"
            onClick={() =>
              setView((v) => (v ? { ...v, zoom: Math.min(18, v.zoom + 0.7) } : v))
            }
          >
            <Plus size={15} />
          </button>
          <button
            type="button"
            className="canvas-ctrl-btn"
            title="Alejar"
            onClick={() =>
              setView((v) => (v ? { ...v, zoom: Math.max(5, v.zoom - 0.7) } : v))
            }
          >
            <Minus size={15} />
          </button>
          <button
            type="button"
            className="canvas-ctrl-btn"
            title="Centrar en zona vial activa"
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
          <span style={{ opacity: 0.55, marginLeft: 8 }}>© OpenStreetMap</span>
        </div>
      </div>
    </div>
  );
};
