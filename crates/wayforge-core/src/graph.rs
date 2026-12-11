use std::mem::size_of;

use crate::geo::haversine_meters;
use crate::types::{BoundingBox, Coord, EdgeData, NodeId, NodeRecord, RoadClass};

/// Uniform 2D spatial bucket grid accelerating nearest-node coordinate snapping.
#[derive(Debug, Clone)]
struct SpatialGrid {
    dims: usize,
    bbox: BoundingBox,
    lat_span: f64,
    lon_span: f64,
    cell_offsets: Vec<u32>,
    cell_nodes: Vec<u32>,
}

impl SpatialGrid {
    fn build(nodes: &[NodeRecord], bbox: BoundingBox) -> Self {
        let dims = 64usize;
        let num_cells = dims * dims;
        if nodes.is_empty() || !bbox.is_valid() {
            return Self {
                dims,
                bbox,
                lat_span: 0.0,
                lon_span: 0.0,
                cell_offsets: vec![0; num_cells + 1],
                cell_nodes: Vec::new(),
            };
        }

        let lat_span = (bbox.max_lat - bbox.min_lat).max(1e-9);
        let lon_span = (bbox.max_lon - bbox.min_lon).max(1e-9);

        let mut counts = vec![0u32; num_cells];
        for n in nodes {
            let idx = Self::cell_index_raw(dims, bbox, lat_span, lon_span, n.coord);
            counts[idx] += 1;
        }

        let mut cell_offsets = vec![0u32; num_cells + 1];
        for i in 0..num_cells {
            cell_offsets[i + 1] = cell_offsets[i] + counts[i];
        }

        let mut cursor = cell_offsets[..num_cells].to_vec();
        let mut cell_nodes = vec![0u32; nodes.len()];
        for n in nodes {
            let idx = Self::cell_index_raw(dims, bbox, lat_span, lon_span, n.coord);
            let pos = cursor[idx] as usize;
            cell_nodes[pos] = n.id.0;
            cursor[idx] += 1;
        }

        Self {
            dims,
            bbox,
            lat_span,
            lon_span,
            cell_offsets,
            cell_nodes,
        }
    }

    #[inline]
    fn cell_coords(
        dims: usize,
        bbox: BoundingBox,
        lat_span: f64,
        lon_span: f64,
        coord: Coord,
    ) -> (usize, usize) {
        let ny = ((coord.lat - bbox.min_lat) / lat_span).clamp(0.0, 0.999_999);
        let nx = ((coord.lon - bbox.min_lon) / lon_span).clamp(0.0, 0.999_999);
        let row = (ny * dims as f64) as usize;
        let col = (nx * dims as f64) as usize;
        (row.min(dims - 1), col.min(dims - 1))
    }

    #[inline]
    fn cell_index_raw(
        dims: usize,
        bbox: BoundingBox,
        lat_span: f64,
        lon_span: f64,
        coord: Coord,
    ) -> usize {
        let (r, c) = Self::cell_coords(dims, bbox, lat_span, lon_span, coord);
        r * dims + c
    }

    fn nearest(&self, nodes: &[NodeRecord], target: Coord) -> Option<(NodeId, f64)> {
        if nodes.is_empty() {
            return None;
        }
        if !self.bbox.is_valid() || self.lat_span <= 0.0 || self.lon_span <= 0.0 {
            return Self::linear_scan(nodes, target);
        }

        let (center_r, center_c) =
            Self::cell_coords(self.dims, self.bbox, self.lat_span, self.lon_span, target);

        let mut best_id = None;
        let mut best_dist = f64::INFINITY;

        // Expand Chebyshev rings around the target cell until the best found distance is
        // guaranteed <= any possible point outside the inspected box [r_min..=r_max, c_min..=c_max].
        for radius in 0..self.dims {
            let r_min = center_r.saturating_sub(radius);
            let r_max = (center_r + radius).min(self.dims - 1);
            let c_min = center_c.saturating_sub(radius);
            let c_max = (center_c + radius).min(self.dims - 1);

            for r in r_min..=r_max {
                for c in c_min..=c_max {
                    if radius > 0 && r > r_min && r < r_max && c > c_min && c < c_max {
                        continue;
                    }
                    let cell = r * self.dims + c;
                    let start = self.cell_offsets[cell] as usize;
                    let end = self.cell_offsets[cell + 1] as usize;
                    for &raw_id in &self.cell_nodes[start..end] {
                        let node = &nodes[raw_id as usize];
                        let d = haversine_meters(target, node.coord);
                        if d < best_dist {
                            best_dist = d;
                            best_id = Some(node.id);
                        }
                    }
                }
            }

            if best_id.is_some() {
                let max_abs_lat = self
                    .bbox
                    .min_lat
                    .abs()
                    .max(self.bbox.max_lat.abs())
                    .max(target.lat.abs());
                let mut min_outside = f64::INFINITY;
                if r_min > 0 {
                    let edge_lat =
                        self.bbox.min_lat + (r_min as f64 / self.dims as f64) * self.lat_span;
                    min_outside =
                        min_outside.min(haversine_meters(target, Coord::new(edge_lat, target.lon)));
                }
                if r_max + 1 < self.dims {
                    let edge_lat =
                        self.bbox.min_lat + ((r_max + 1) as f64 / self.dims as f64) * self.lat_span;
                    min_outside =
                        min_outside.min(haversine_meters(target, Coord::new(edge_lat, target.lon)));
                }
                if c_min > 0 {
                    let edge_lon =
                        self.bbox.min_lon + (c_min as f64 / self.dims as f64) * self.lon_span;
                    let d_lon = haversine_meters(
                        Coord::new(max_abs_lat, target.lon),
                        Coord::new(max_abs_lat, edge_lon),
                    ) * 0.99;
                    min_outside = min_outside.min(d_lon);
                }
                if c_max + 1 < self.dims {
                    let edge_lon =
                        self.bbox.min_lon + ((c_max + 1) as f64 / self.dims as f64) * self.lon_span;
                    let d_lon = haversine_meters(
                        Coord::new(max_abs_lat, target.lon),
                        Coord::new(max_abs_lat, edge_lon),
                    ) * 0.99;
                    min_outside = min_outside.min(d_lon);
                }
                if best_dist <= min_outside {
                    break;
                }
            }
        }

        if let Some(id) = best_id {
            // If target sits outside the bounding box, check all nodes once to guarantee exactness.
            if target.lat < self.bbox.min_lat
                || target.lat > self.bbox.max_lat
                || target.lon < self.bbox.min_lon
                || target.lon > self.bbox.max_lon
            {
                return Self::linear_scan(nodes, target);
            }
            Some((id, best_dist))
        } else {
            Self::linear_scan(nodes, target)
        }
    }

    fn linear_scan(nodes: &[NodeRecord], target: Coord) -> Option<(NodeId, f64)> {
        let mut best: Option<(NodeId, f64)> = None;
        for n in nodes {
            let d = haversine_meters(target, n.coord);
            if best.is_none_or(|(_, bd)| d < bd) {
                best = Some((n.id, d));
            }
        }
        best
    }

    fn heap_bytes(&self) -> usize {
        self.cell_offsets.capacity() * size_of::<u32>()
            + self.cell_nodes.capacity() * size_of::<u32>()
    }
}

/// Incremental builder that collects vertices and directed edges before freezing into a [`CsrGraph`].
#[derive(Debug, Default, Clone)]
pub struct GraphBuilder {
    nodes: Vec<NodeRecord>,
    edges: Vec<EdgeData>,
}

impl GraphBuilder {
    /// Creates an empty graph builder.
    pub fn new() -> Self {
        Self::default()
    }

    /// Creates a graph builder with pre-allocated capacity for `node_cap` vertices and `edge_cap` directed edges.
    pub fn with_capacity(node_cap: usize, edge_cap: usize) -> Self {
        Self {
            nodes: Vec::with_capacity(node_cap),
            edges: Vec::with_capacity(edge_cap),
        }
    }

    /// Appends a vertex and returns its sequential [`NodeId`].
    pub fn add_node(&mut self, osm_id: i64, coord: Coord) -> NodeId {
        let id = NodeId(self.nodes.len() as u32);
        self.nodes.push(NodeRecord { id, osm_id, coord });
        id
    }

    /// Adds a directed edge `source -> target`.
    ///
    /// Self-loops (`source == target`) are ignored. If `distance_m` is `None`,
    /// great-circle Haversine distance between the endpoint coordinates is computed.
    #[allow(clippy::too_many_arguments)]
    pub fn add_directed_edge(
        &mut self,
        source: NodeId,
        target: NodeId,
        distance_m: Option<f32>,
        max_speed_kmh: f32,
        road_class: RoadClass,
        traffic_factor: f32,
        oneway: bool,
    ) {
        if source == target
            || source.index() >= self.nodes.len()
            || target.index() >= self.nodes.len()
        {
            return;
        }
        let dist = distance_m.unwrap_or_else(|| {
            haversine_meters(
                self.nodes[source.index()].coord,
                self.nodes[target.index()].coord,
            ) as f32
        });
        self.edges.push(EdgeData {
            source: source.0,
            target: target.0,
            distance_m: dist.max(0.01),
            max_speed_kmh: max_speed_kmh.max(1.0),
            road_class,
            traffic_factor: traffic_factor.max(1.0),
            oneway,
        });
    }

    /// Adds both `a -> b` and `b -> a` directed edges for a two-way street segment.
    pub fn add_bidirectional_edge(
        &mut self,
        a: NodeId,
        b: NodeId,
        distance_m: Option<f32>,
        max_speed_kmh: f32,
        road_class: RoadClass,
        traffic_factor: f32,
    ) {
        self.add_directed_edge(
            a,
            b,
            distance_m,
            max_speed_kmh,
            road_class,
            traffic_factor,
            false,
        );
        self.add_directed_edge(
            b,
            a,
            distance_m,
            max_speed_kmh,
            road_class,
            traffic_factor,
            false,
        );
    }

    /// Returns the current number of added vertices.
    #[inline]
    pub fn node_count(&self) -> usize {
        self.nodes.len()
    }

    /// Returns the current number of added directed edges.
    #[inline]
    pub fn edge_count(&self) -> usize {
        self.edges.len()
    }

    /// Freezes the accumulated nodes and edges into a cache-contiguous [`CsrGraph`].
    pub fn build(self) -> CsrGraph {
        CsrGraph::from_parts(self.nodes, self.edges)
    }
}

/// Double-ended Compressed Sparse Row (CSR) directed geospatial graph.
///
/// Memory layout:
/// - **Forward CSR**: `row_offsets[u]..row_offsets[u + 1]` slices contiguous outgoing edges
///   in `edges`.
/// - **Reverse CSR**: `rev_row_offsets[v]..rev_row_offsets[v + 1]` slices incoming neighbors in
///   `rev_sources` along with `rev_edge_indices` pointing directly into `edges`.
///
/// This dual layout allows both forward A*/Dijkstra and backward Bidirectional Dijkstra sweeps
/// to execute strictly sequential memory reads with zero pointer chasing.
#[derive(Debug, Clone)]
pub struct CsrGraph {
    nodes: Vec<NodeRecord>,
    row_offsets: Vec<u32>,
    edges: Vec<EdgeData>,
    rev_row_offsets: Vec<u32>,
    rev_sources: Vec<u32>,
    rev_edge_indices: Vec<u32>,
    bbox: BoundingBox,
    max_speed_mps: f64,
    spatial_grid: SpatialGrid,
}

impl CsrGraph {
    /// Creates an empty [`CsrGraph`].
    pub fn empty() -> Self {
        Self::from_parts(Vec::new(), Vec::new())
    }

    fn from_parts(mut nodes: Vec<NodeRecord>, mut raw_edges: Vec<EdgeData>) -> Self {
        let n = nodes.len();
        let mut bbox = BoundingBox::EMPTY;
        for (i, node) in nodes.iter_mut().enumerate() {
            node.id = NodeId(i as u32);
            bbox.expand(node.coord);
        }

        // Filter invalid vertex indices just in case.
        raw_edges
            .retain(|e| (e.source as usize) < n && (e.target as usize) < n && e.source != e.target);

        // Sort edges by (source, target) for optimal CSR cache locality.
        raw_edges.sort_unstable_by(|a, b| {
            a.source
                .cmp(&b.source)
                .then_with(|| a.target.cmp(&b.target))
                .then_with(|| a.distance_m.total_cmp(&b.distance_m))
        });

        let e_count = raw_edges.len();
        let mut row_offsets = vec![0u32; n + 1];
        for edge in &raw_edges {
            row_offsets[edge.source as usize + 1] += 1;
        }
        for i in 0..n {
            row_offsets[i + 1] += row_offsets[i];
        }

        // Build Reverse CSR (incoming edges per target vertex).
        let mut rev_row_offsets = vec![0u32; n + 1];
        for edge in &raw_edges {
            rev_row_offsets[edge.target as usize + 1] += 1;
        }
        for i in 0..n {
            rev_row_offsets[i + 1] += rev_row_offsets[i];
        }

        let mut rev_cursor = rev_row_offsets[..n].to_vec();
        let mut rev_sources = vec![0u32; e_count];
        let mut rev_edge_indices = vec![0u32; e_count];

        let mut max_speed_kmh: f64 = 0.0;
        for (edge_idx, edge) in raw_edges.iter().enumerate() {
            let speed = edge.max_speed_kmh as f64;
            if speed > max_speed_kmh {
                max_speed_kmh = speed;
            }
            let pos = rev_cursor[edge.target as usize] as usize;
            rev_sources[pos] = edge.source;
            rev_edge_indices[pos] = edge_idx as u32;
            rev_cursor[edge.target as usize] += 1;
        }

        let max_speed_mps = if max_speed_kmh > 0.0 {
            max_speed_kmh / 3.6
        } else {
            110.0 / 3.6
        };

        let spatial_grid = SpatialGrid::build(&nodes, bbox);

        Self {
            nodes,
            row_offsets,
            edges: raw_edges,
            rev_row_offsets,
            rev_sources,
            rev_edge_indices,
            bbox,
            max_speed_mps,
            spatial_grid,
        }
    }

    /// Number of vertices in the graph.
    #[inline]
    pub fn node_count(&self) -> usize {
        self.nodes.len()
    }

    /// Number of directed edges in the graph.
    #[inline]
    pub fn edge_count(&self) -> usize {
        self.edges.len()
    }

    /// Returns true if the graph contains zero vertices.
    #[inline]
    pub fn is_empty(&self) -> bool {
        self.nodes.is_empty()
    }

    /// Returns the geographic bounding box covering all vertices.
    #[inline]
    pub const fn bounding_box(&self) -> BoundingBox {
        self.bbox
    }

    /// Maximum edge speed in meters/second across the entire graph (used to keep time heuristics admissible).
    #[inline]
    pub const fn max_speed_mps(&self) -> f64 {
        self.max_speed_mps
    }

    /// Returns the full contiguous slice of vertex records.
    #[inline]
    pub fn nodes(&self) -> &[NodeRecord] {
        &self.nodes
    }

    /// Returns a vertex record by [`NodeId`], if in bounds.
    #[inline]
    pub fn node(&self, id: NodeId) -> Option<&NodeRecord> {
        self.nodes.get(id.index())
    }

    /// Returns the coordinate of vertex `idx`, panicking only if out of bounds.
    #[inline]
    pub(crate) fn coord_unchecked(&self, idx: u32) -> Coord {
        self.nodes[idx as usize].coord
    }

    /// Returns all outgoing edges from vertex `u` alongside their global CSR edge indices.
    #[inline]
    pub fn outgoing_edges_with_indices(&self, u: u32) -> (usize, &[EdgeData]) {
        let start = self.row_offsets[u as usize] as usize;
        let end = self.row_offsets[u as usize + 1] as usize;
        (start, &self.edges[start..end])
    }

    /// Returns incoming `(source_vertex, global_edge_idx)` slice for vertex `v`.
    #[inline]
    pub fn incoming_edges(&self, v: u32) -> (&[u32], &[u32]) {
        let start = self.rev_row_offsets[v as usize] as usize;
        let end = self.rev_row_offsets[v as usize + 1] as usize;
        (
            &self.rev_sources[start..end],
            &self.rev_edge_indices[start..end],
        )
    }

    /// Direct immutable access to an edge by global CSR edge index.
    #[inline]
    pub fn edge_by_index(&self, edge_idx: u32) -> &EdgeData {
        &self.edges[edge_idx as usize]
    }

    /// Returns the full slice of all forward CSR edges.
    #[inline]
    pub fn edges(&self) -> &[EdgeData] {
        &self.edges
    }

    /// Finds the nearest vertex to `coord` by great-circle Haversine distance, returning `(NodeId, distance_m)`.
    pub fn nearest_node(&self, coord: Coord) -> Option<(NodeId, f64)> {
        if !coord.is_valid() {
            return None;
        }
        self.spatial_grid.nearest(&self.nodes, coord)
    }

    /// Estimates the exact in-memory RAM footprint of this [`CsrGraph`] in bytes.
    pub fn estimated_memory_bytes(&self) -> usize {
        size_of::<Self>()
            + self.nodes.capacity() * size_of::<NodeRecord>()
            + self.row_offsets.capacity() * size_of::<u32>()
            + self.edges.capacity() * size_of::<EdgeData>()
            + self.rev_row_offsets.capacity() * size_of::<u32>()
            + self.rev_sources.capacity() * size_of::<u32>()
            + self.rev_edge_indices.capacity() * size_of::<u32>()
            + self.spatial_grid.heap_bytes()
    }

    /// Extracts the largest strongly connected component (SCC) using iterative Tarjan's algorithm.
    ///
    /// Retaining only the largest SCC guarantees that every vertex can reach every other vertex
    /// in real-world street extracts that contain disconnected driveways or boundary islands.
    /// Returns `(filtered_graph, old_to_new_node_map)`.
    pub fn largest_strongly_connected_component(&self) -> (Self, Vec<Option<NodeId>>) {
        let n = self.nodes.len();
        if n == 0 {
            return (Self::empty(), Vec::new());
        }

        const UNVISITED: u32 = u32::MAX;
        let mut index_of = vec![UNVISITED; n];
        let mut lowlink = vec![0u32; n];
        let mut on_stack = vec![false; n];
        let mut tarjan_stack: Vec<u32> = Vec::with_capacity(n.min(4096));
        let mut dfs_stack: Vec<(u32, usize)> = Vec::with_capacity(n.min(4096));

        let mut next_index = 0u32;
        let mut best_scc: Vec<u32> = Vec::new();

        for start in 0..n {
            if index_of[start] != UNVISITED {
                continue;
            }
            index_of[start] = next_index;
            lowlink[start] = next_index;
            next_index += 1;
            tarjan_stack.push(start as u32);
            on_stack[start] = true;
            dfs_stack.push((start as u32, self.row_offsets[start] as usize));

            while let Some((v, edge_cursor)) = dfs_stack.last_mut() {
                let v_usize = *v as usize;
                let row_end = self.row_offsets[v_usize + 1] as usize;
                if *edge_cursor < row_end {
                    let w = self.edges[*edge_cursor].target as usize;
                    *edge_cursor += 1;
                    if index_of[w] == UNVISITED {
                        index_of[w] = next_index;
                        lowlink[w] = next_index;
                        next_index += 1;
                        tarjan_stack.push(w as u32);
                        on_stack[w] = true;
                        dfs_stack.push((w as u32, self.row_offsets[w] as usize));
                    } else if on_stack[w] {
                        lowlink[v_usize] = lowlink[v_usize].min(index_of[w]);
                    }
                } else {
                    let finished = v_usize;
                    dfs_stack.pop();
                    if let Some(&(parent, _)) = dfs_stack.last() {
                        lowlink[parent as usize] = lowlink[parent as usize].min(lowlink[finished]);
                    }
                    if lowlink[finished] == index_of[finished] {
                        let mut scc = Vec::new();
                        while let Some(w) = tarjan_stack.pop() {
                            on_stack[w as usize] = false;
                            scc.push(w);
                            if w as usize == finished {
                                break;
                            }
                        }
                        if scc.len() > best_scc.len() {
                            best_scc = scc;
                        }
                    }
                }
            }
        }

        if best_scc.len() == n {
            let map = (0..n).map(|i| Some(NodeId(i as u32))).collect();
            return (self.clone(), map);
        }

        // Preserve original relative vertex ordering for deterministic IDs.
        best_scc.sort_unstable();
        let mut old_to_new: Vec<Option<NodeId>> = vec![None; n];
        let mut new_nodes = Vec::with_capacity(best_scc.len());
        for (new_idx, &old_raw) in best_scc.iter().enumerate() {
            let new_id = NodeId(new_idx as u32);
            old_to_new[old_raw as usize] = Some(new_id);
            let old_node = self.nodes[old_raw as usize];
            new_nodes.push(NodeRecord {
                id: new_id,
                osm_id: old_node.osm_id,
                coord: old_node.coord,
            });
        }

        let mut new_edges = Vec::new();
        for edge in &self.edges {
            if let (Some(src), Some(dst)) = (
                old_to_new[edge.source as usize],
                old_to_new[edge.target as usize],
            ) {
                let mut e = *edge;
                e.source = src.0;
                e.target = dst.0;
                new_edges.push(e);
            }
        }

        (Self::from_parts(new_nodes, new_edges), old_to_new)
    }
}
