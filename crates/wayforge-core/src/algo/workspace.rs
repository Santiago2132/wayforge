use std::cell::RefCell;
use std::cmp::Ordering;
use std::collections::BinaryHeap;

use crate::types::NodeId;

/// Min-heap priority queue item ordered deterministically by `(cost, node)`.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct HeapEntry {
    pub cost: f64,
    pub node: u32,
}

impl Eq for HeapEntry {}

impl Ord for HeapEntry {
    #[inline]
    fn cmp(&self, other: &Self) -> Ordering {
        // Reverse ordering so Rust's max-heap BinaryHeap pops the smallest cost first.
        other
            .cost
            .total_cmp(&self.cost)
            .then_with(|| other.node.cmp(&self.node))
    }
}

impl PartialOrd for HeapEntry {
    #[inline]
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

/// Reusable, generation-stamped scratchpad enabling zero-allocation repeated route queries.
///
/// Instead of clearing `O(V)` arrays before every query, incrementing `cur_gen` invalidates
/// all previous distance/settled entries in `O(1)` time.
#[derive(Debug, Clone)]
pub struct SearchWorkspace {
    pub(crate) cur_gen: u32,
    pub(crate) gen_f: Vec<u32>,
    pub(crate) dist_f: Vec<f64>,
    pub(crate) settled_f: Vec<u32>,
    pub(crate) parent_edge_f: Vec<u32>,
    pub(crate) pq_f: BinaryHeap<HeapEntry>,

    pub(crate) gen_b: Vec<u32>,
    pub(crate) dist_b: Vec<f64>,
    pub(crate) settled_b: Vec<u32>,
    pub(crate) parent_edge_b: Vec<u32>,
    pub(crate) pq_b: BinaryHeap<HeapEntry>,
}

impl Default for SearchWorkspace {
    fn default() -> Self {
        Self::new()
    }
}

impl SearchWorkspace {
    /// Creates an empty workspace that automatically grows on first use.
    pub fn new() -> Self {
        Self {
            cur_gen: 0,
            gen_f: Vec::new(),
            dist_f: Vec::new(),
            settled_f: Vec::new(),
            parent_edge_f: Vec::new(),
            pq_f: BinaryHeap::with_capacity(512),
            gen_b: Vec::new(),
            dist_b: Vec::new(),
            settled_b: Vec::new(),
            parent_edge_b: Vec::new(),
            pq_b: BinaryHeap::with_capacity(512),
        }
    }

    /// Resets forward search state in `O(1)` using generation stamps (growing only if `n` increases).
    pub(crate) fn prepare_forward(&mut self, n: usize) -> u32 {
        self.advance_gen(n);
        self.pq_f.clear();
        self.cur_gen
    }

    /// Resets both forward and backward search states in `O(1)` using generation stamps.
    pub(crate) fn prepare_bidirectional(&mut self, n: usize) -> u32 {
        self.advance_gen(n);
        self.pq_f.clear();
        self.pq_b.clear();
        self.cur_gen
    }

    fn advance_gen(&mut self, n: usize) {
        if self.gen_f.len() < n {
            self.gen_f.resize(n, 0);
            self.dist_f.resize(n, f64::INFINITY);
            self.settled_f.resize(n, 0);
            self.parent_edge_f.resize(n, NodeId::INVALID);

            self.gen_b.resize(n, 0);
            self.dist_b.resize(n, f64::INFINITY);
            self.settled_b.resize(n, 0);
            self.parent_edge_b.resize(n, NodeId::INVALID);
        }

        if self.cur_gen == u32::MAX {
            self.gen_f.fill(0);
            self.settled_f.fill(0);
            self.gen_b.fill(0);
            self.settled_b.fill(0);
            self.cur_gen = 1;
        } else {
            self.cur_gen += 1;
        }
    }
}

thread_local! {
    static THREAD_WORKSPACE: RefCell<SearchWorkspace> = RefCell::new(SearchWorkspace::new());
}

/// Runs `f` with exclusive access to the calling thread's reusable [`SearchWorkspace`].
pub fn with_thread_workspace<R>(f: impl FnOnce(&mut SearchWorkspace) -> R) -> R {
    THREAD_WORKSPACE.with(|cell| {
        let mut ws = cell.borrow_mut();
        f(&mut ws)
    })
}
