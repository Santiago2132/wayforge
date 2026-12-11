use std::time::Instant;

use crate::algo::dijkstra::reconstruct_forward_path;
use crate::algo::workspace::{HeapEntry, SearchWorkspace};
use crate::algo::{AlgorithmKind, RouteQueryOptions, RouteResult};
use crate::graph::CsrGraph;
use crate::types::NodeId;

/// Executes A* search with an admissible great-circle Haversine heuristic on `graph`.
pub fn astar_with_workspace(
    graph: &CsrGraph,
    source: NodeId,
    target: NodeId,
    options: &RouteQueryOptions,
    ws: &mut SearchWorkspace,
) -> Option<RouteResult> {
    let t0 = Instant::now();
    let n = graph.node_count();
    let src = source.0;
    let dst = target.0;
    if n == 0 || (src as usize) >= n || (dst as usize) >= n {
        return None;
    }

    if src == dst {
        let elapsed = t0.elapsed();
        return Some(RouteResult {
            algorithm: AlgorithmKind::AStar,
            path_nodes: vec![source],
            total_cost: 0.0,
            total_distance_m: 0.0,
            estimated_time_s: 0.0,
            nodes_explored: 1,
            explored_nodes: if options.collect_explored {
                vec![source]
            } else {
                Vec::new()
            },
            latency_us: elapsed.as_micros() as u64,
            latency_ns: elapsed.as_nanos(),
        });
    }

    let g = ws.prepare_forward(n);
    let target_coord = graph.coord_unchecked(dst);
    let h0 = options
        .profile
        .heuristic(graph, graph.coord_unchecked(src), target_coord);

    ws.gen_f[src as usize] = g;
    ws.dist_f[src as usize] = 0.0;
    ws.parent_edge_f[src as usize] = NodeId::INVALID;
    ws.pq_f.push(HeapEntry {
        cost: h0,
        node: src,
    });

    let mut nodes_explored = 0usize;
    let mut explored_nodes = if options.collect_explored {
        Vec::with_capacity(options.max_explored_coords.min(4096))
    } else {
        Vec::new()
    };

    let mut found = false;
    while let Some(HeapEntry {
        cost: _f_u,
        node: u,
    }) = ws.pq_f.pop()
    {
        let u_idx = u as usize;
        if ws.settled_f[u_idx] == g {
            continue;
        }
        ws.settled_f[u_idx] = g;
        nodes_explored += 1;

        if options.collect_explored && explored_nodes.len() < options.max_explored_coords {
            explored_nodes.push(NodeId(u));
        }

        if u == dst {
            found = true;
            break;
        }

        let g_u = ws.dist_f[u_idx];
        let (base_edge_idx, edges) = graph.outgoing_edges_with_indices(u);
        for (offset, edge) in edges.iter().enumerate() {
            let v_idx = edge.target as usize;
            if ws.settled_f[v_idx] == g {
                continue;
            }
            let tentative_g = g_u + options.profile.edge_cost(edge);
            let old_g = if ws.gen_f[v_idx] == g {
                ws.dist_f[v_idx]
            } else {
                f64::INFINITY
            };
            if tentative_g < old_g {
                ws.gen_f[v_idx] = g;
                ws.dist_f[v_idx] = tentative_g;
                ws.parent_edge_f[v_idx] = (base_edge_idx + offset) as u32;
                let h_v = options.profile.heuristic(
                    graph,
                    graph.coord_unchecked(edge.target),
                    target_coord,
                );
                ws.pq_f.push(HeapEntry {
                    cost: tentative_g + h_v,
                    node: edge.target,
                });
            }
        }
    }

    if !found {
        return None;
    }

    let (path_nodes, total_distance_m, estimated_time_s) =
        reconstruct_forward_path(graph, ws, source, target);
    let total_cost = ws.dist_f[dst as usize];
    let elapsed = t0.elapsed();

    Some(RouteResult {
        algorithm: AlgorithmKind::AStar,
        path_nodes,
        total_cost,
        total_distance_m,
        estimated_time_s,
        nodes_explored,
        explored_nodes,
        latency_us: elapsed.as_micros() as u64,
        latency_ns: elapsed.as_nanos(),
    })
}
