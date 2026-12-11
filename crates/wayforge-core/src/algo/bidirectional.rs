use std::time::Instant;

use crate::algo::workspace::{HeapEntry, SearchWorkspace};
use crate::algo::{AlgorithmKind, RouteQueryOptions, RouteResult};
use crate::graph::CsrGraph;
use crate::types::NodeId;

/// Executes Bidirectional Dijkstra using forward and reverse CSR arrays.
///
/// Terminates as soon as `top_f + top_b >= best_cost`, guaranteeing exact optimality
/// for all non-negative edge cost profiles.
pub fn bidirectional_dijkstra_with_workspace(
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
            algorithm: AlgorithmKind::BidirectionalDijkstra,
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

    let g = ws.prepare_bidirectional(n);

    ws.gen_f[src as usize] = g;
    ws.dist_f[src as usize] = 0.0;
    ws.parent_edge_f[src as usize] = NodeId::INVALID;
    ws.pq_f.push(HeapEntry {
        cost: 0.0,
        node: src,
    });

    ws.gen_b[dst as usize] = g;
    ws.dist_b[dst as usize] = 0.0;
    ws.parent_edge_b[dst as usize] = NodeId::INVALID;
    ws.pq_b.push(HeapEntry {
        cost: 0.0,
        node: dst,
    });

    let mut best_cost = f64::INFINITY;
    let mut meeting_node: Option<u32> = None;

    let mut nodes_explored = 0usize;
    let mut explored_nodes = if options.collect_explored {
        Vec::with_capacity(options.max_explored_coords.min(4096))
    } else {
        Vec::new()
    };

    loop {
        if ws.pq_f.is_empty() && ws.pq_b.is_empty() {
            break;
        }
        if best_cost.is_infinite() && (ws.pq_f.is_empty() || ws.pq_b.is_empty()) {
            break;
        }

        let top_f = ws.pq_f.peek().map_or(f64::INFINITY, |e| e.cost);
        let top_b = ws.pq_b.peek().map_or(f64::INFINITY, |e| e.cost);

        if top_f + top_b >= best_cost {
            break;
        }

        if top_f <= top_b {
            let Some(HeapEntry { cost: d_u, node: u }) = ws.pq_f.pop() else {
                continue;
            };
            let u_idx = u as usize;
            if ws.settled_f[u_idx] == g || d_u > ws.dist_f[u_idx] {
                continue;
            }
            ws.settled_f[u_idx] = g;
            nodes_explored += 1;
            if options.collect_explored && explored_nodes.len() < options.max_explored_coords {
                explored_nodes.push(NodeId(u));
            }

            if ws.gen_b[u_idx] == g {
                let candidate = d_u + ws.dist_b[u_idx];
                if candidate < best_cost {
                    best_cost = candidate;
                    meeting_node = Some(u);
                }
            }

            let (base_edge_idx, edges) = graph.outgoing_edges_with_indices(u);
            for (offset, edge) in edges.iter().enumerate() {
                let v_idx = edge.target as usize;
                if ws.settled_f[v_idx] == g {
                    continue;
                }
                let alt = d_u + options.profile.edge_cost(edge);
                let old_dist = if ws.gen_f[v_idx] == g {
                    ws.dist_f[v_idx]
                } else {
                    f64::INFINITY
                };
                if alt < old_dist {
                    ws.gen_f[v_idx] = g;
                    ws.dist_f[v_idx] = alt;
                    ws.parent_edge_f[v_idx] = (base_edge_idx + offset) as u32;
                    ws.pq_f.push(HeapEntry {
                        cost: alt,
                        node: edge.target,
                    });

                    if ws.gen_b[v_idx] == g {
                        let candidate = alt + ws.dist_b[v_idx];
                        if candidate < best_cost {
                            best_cost = candidate;
                            meeting_node = Some(edge.target);
                        }
                    }
                }
            }
        } else {
            let Some(HeapEntry { cost: d_v, node: v }) = ws.pq_b.pop() else {
                continue;
            };
            let v_idx = v as usize;
            if ws.settled_b[v_idx] == g || d_v > ws.dist_b[v_idx] {
                continue;
            }
            ws.settled_b[v_idx] = g;
            nodes_explored += 1;
            if options.collect_explored && explored_nodes.len() < options.max_explored_coords {
                explored_nodes.push(NodeId(v));
            }

            if ws.gen_f[v_idx] == g {
                let candidate = ws.dist_f[v_idx] + d_v;
                if candidate < best_cost {
                    best_cost = candidate;
                    meeting_node = Some(v);
                }
            }

            let (sources, edge_indices) = graph.incoming_edges(v);
            for (&u, &edge_idx) in sources.iter().zip(edge_indices.iter()) {
                let u_idx = u as usize;
                if ws.settled_b[u_idx] == g {
                    continue;
                }
                let edge = graph.edge_by_index(edge_idx);
                let alt = d_v + options.profile.edge_cost(edge);
                let old_dist = if ws.gen_b[u_idx] == g {
                    ws.dist_b[u_idx]
                } else {
                    f64::INFINITY
                };
                if alt < old_dist {
                    ws.gen_b[u_idx] = g;
                    ws.dist_b[u_idx] = alt;
                    ws.parent_edge_b[u_idx] = edge_idx;
                    ws.pq_b.push(HeapEntry { cost: alt, node: u });

                    if ws.gen_f[u_idx] == g {
                        let candidate = ws.dist_f[u_idx] + alt;
                        if candidate < best_cost {
                            best_cost = candidate;
                            meeting_node = Some(u);
                        }
                    }
                }
            }
        }
    }

    let meet = meeting_node?;
    let (path_nodes, total_distance_m, estimated_time_s) =
        reconstruct_bidirectional_path(graph, ws, source, target, meet);
    let elapsed = t0.elapsed();

    Some(RouteResult {
        algorithm: AlgorithmKind::BidirectionalDijkstra,
        path_nodes,
        total_cost: best_cost,
        total_distance_m,
        estimated_time_s,
        nodes_explored,
        explored_nodes,
        latency_us: elapsed.as_micros() as u64,
        latency_ns: elapsed.as_nanos(),
    })
}

fn reconstruct_bidirectional_path(
    graph: &CsrGraph,
    ws: &SearchWorkspace,
    source: NodeId,
    target: NodeId,
    meet: u32,
) -> (Vec<NodeId>, f64, f64) {
    let mut total_distance_m = 0.0;
    let mut estimated_time_s = 0.0;

    // Forward half: source -> ... -> meet
    let mut forward_rev = Vec::new();
    let mut cur = meet;
    forward_rev.push(NodeId(cur));
    while cur != source.0 {
        let edge_idx = ws.parent_edge_f[cur as usize];
        debug_assert_ne!(edge_idx, NodeId::INVALID);
        let edge = graph.edge_by_index(edge_idx);
        total_distance_m += edge.distance_m as f64;
        estimated_time_s += edge.free_flow_time_s();
        cur = edge.source;
        forward_rev.push(NodeId(cur));
    }
    forward_rev.reverse();

    // Backward half: meet -> ... -> target
    let mut cur = meet;
    while cur != target.0 {
        let edge_idx = ws.parent_edge_b[cur as usize];
        debug_assert_ne!(edge_idx, NodeId::INVALID);
        let edge = graph.edge_by_index(edge_idx);
        total_distance_m += edge.distance_m as f64;
        estimated_time_s += edge.free_flow_time_s();
        cur = edge.target;
        forward_rev.push(NodeId(cur));
    }

    (forward_rev, total_distance_m, estimated_time_s)
}
