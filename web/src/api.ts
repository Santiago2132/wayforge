import type {
  AlgorithmId,
  CompareResponse,
  Coord,
  GraphPreviewResponse,
  ProfileId,
  RegionsResponse,
  RouteResponse,
  StatsResponse,
  TrafficConfig,
} from "./types";

const API_BASE = (import.meta.env.VITE_API_URL as string | undefined) ?? "";

async function requestJson<T>(url: string, init?: RequestInit): Promise<T> {
  const res = await fetch(`${API_BASE}${url}`, init);
  if (!res.ok) {
    let message = `HTTP ${res.status}`;
    try {
      const payload = (await res.json()) as { error?: { message?: string } };
      if (payload.error?.message) {
        message = payload.error.message;
      }
    } catch {
      // Fallback to status text
    }
    throw new Error(message);
  }
  return (await res.json()) as T;
}

export function fetchStats(): Promise<StatsResponse> {
  return requestJson<StatsResponse>("/api/stats");
}

export function fetchRegions(): Promise<RegionsResponse> {
  return requestJson<RegionsResponse>("/api/regions");
}

export function selectRegion(regionId: string): Promise<StatsResponse> {
  return requestJson<StatsResponse>("/api/regions/select", {
    method: "POST",
    headers: { "Content-Type": "application/json" },
    body: JSON.stringify({ region_id: regionId }),
  });
}

export function loadCustomArea(center: Coord, label?: string): Promise<StatsResponse> {
  return requestJson<StatsResponse>("/api/regions/load-area", {
    method: "POST",
    headers: { "Content-Type": "application/json" },
    body: JSON.stringify({ center, label }),
  });
}

export function fetchGraphPreview(maxEdges = 18000): Promise<GraphPreviewResponse> {
  return requestJson<GraphPreviewResponse>(`/api/graph/preview?max_edges=${maxEdges}`);
}

export interface RouteQueryParams {
  start: Coord;
  end: Coord;
  algorithm: AlgorithmId;
  profile: ProfileId;
  trafficConfig?: TrafficConfig;
  includeExplored?: boolean;
}

export function postRoute(params: RouteQueryParams): Promise<RouteResponse> {
  return requestJson<RouteResponse>("/api/route", {
    method: "POST",
    headers: { "Content-Type": "application/json" },
    body: JSON.stringify({
      start: params.start,
      end: params.end,
      algorithm: params.algorithm,
      profile: params.profile,
      traffic_config: params.profile === "simulated_traffic" ? params.trafficConfig : undefined,
      include_explored: params.includeExplored ?? true,
    }),
  });
}

export interface CompareQueryParams {
  start: Coord;
  end: Coord;
  profile: ProfileId;
  trafficConfig?: TrafficConfig;
  includeExplored?: boolean;
}

export function postCompare(params: CompareQueryParams): Promise<CompareResponse> {
  return requestJson<CompareResponse>("/api/compare", {
    method: "POST",
    headers: { "Content-Type": "application/json" },
    body: JSON.stringify({
      start: params.start,
      end: params.end,
      profile: params.profile,
      traffic_config: params.profile === "simulated_traffic" ? params.trafficConfig : undefined,
      include_explored: params.includeExplored ?? true,
    }),
  });
}
