export type AlgorithmId = "dijkstra" | "astar" | "bidirectional";

export type ProfileId = "fastest_time" | "shortest_distance" | "simulated_traffic";

export type ThemeMode = "light" | "dark";

export interface Coord {
  lat: number;
  lon: number;
}

export interface BoundingBox {
  min_lat: number;
  min_lon: number;
  max_lat: number;
  max_lon: number;
}

export interface RegionDescriptor {
  id: string;
  country_code: string;
  country_name: string;
  city_name: string;
  subtitle: string;
  center: Coord;
  grid_size: number;
}

export interface RegionsResponse {
  active_region_id: string;
  regions: RegionDescriptor[];
}

export interface PresetRoute {
  id: string;
  name: string;
  description: string;
  source_node: number;
  target_node: number;
  start: Coord;
  end: Coord;
}

export interface AlgorithmDescriptor {
  id: AlgorithmId;
  name: string;
}

export interface StatsResponse {
  active_region_id: string;
  nodes: number;
  edges: number;
  estimated_memory_bytes: number;
  estimated_memory_human: string;
  graph_load_time_ms: number;
  graph_load_time_us: number;
  dataset_name: string;
  dataset_source: string;
  bounding_box: BoundingBox;
  active_algorithms: AlgorithmDescriptor[];
  cost_profiles: ProfileId[];
  presets: PresetRoute[];
}

export interface PreviewEdge {
  source: number;
  target: number;
  from: [number, number]; // [lon, lat]
  to: [number, number];   // [lon, lat]
  road_class: string;
  speed_kmh: number;
  traffic_factor: number;
  oneway: boolean;
}

export interface GraphPreviewResponse {
  bounding_box: BoundingBox;
  total_nodes: number;
  total_edges: number;
  sampled_edges: number;
  edges: PreviewEdge[];
  presets: PresetRoute[];
}

export interface SnappedEndpoint {
  node_id: number;
  coord: Coord;
  snap_distance_m: number;
}

export interface GeoJsonLineFeature {
  type: "Feature";
  properties: Record<string, unknown>;
  geometry: {
    type: "LineString";
    coordinates: [number, number][];
  };
}

export interface RouteResponse {
  algorithm: AlgorithmId;
  algorithm_label: string;
  profile: ProfileId;
  cost_unit: string;
  source: SnappedEndpoint;
  target: SnappedEndpoint;
  total_distance_m: number;
  estimated_time_s: number;
  total_cost: number;
  path_node_count: number;
  nodes_explored: number;
  explored_pct: number;
  latency_us: number;
  latency_ns: number;
  geojson: GeoJsonLineFeature;
  explored_coords: [number, number][];
}

export interface AlgorithmComparisonEntry {
  algorithm: AlgorithmId;
  algorithm_label: string;
  nodes_explored: number;
  explored_pct: number;
  explored_reduction_pct: number;
  latency_us: number;
  latency_ns: number;
  speedup_vs_dijkstra: number;
  total_cost: number;
  total_distance_m: number;
  estimated_time_s: number;
  explored_coords: [number, number][];
}

export interface CompareResponse {
  profile: ProfileId;
  cost_unit: string;
  source: SnappedEndpoint;
  target: SnappedEndpoint;
  optimal_cost_verified: boolean;
  total_distance_m: number;
  estimated_time_s: number;
  total_cost: number;
  path_node_count: number;
  geojson: GeoJsonLineFeature;
  comparisons: AlgorithmComparisonEntry[];
}

export interface TrafficConfig {
  congestion_multiplier: number;
  highway_penalty: number;
  residential_penalty: number;
}
