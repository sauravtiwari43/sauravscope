//! One pass over the tree that applies the filter and gathers side-panel facts.
//! Runs on a worker thread and lets go of the lock often, so neither the scan
//! nor the interface waits for it.

use crate::category::{CATEGORY_COUNT, Category};
use crate::filter::Filter;
use crate::paint::{AGES, age};
use crate::tree::{Metric, NodeId, ROOT, Tree, flag};
use parking_lot::RwLock;
use std::cmp::Reverse;
use std::collections::BinaryHeap;

pub const TOP_FILES: usize = 100;
const TOP_EXTS: usize = 12;
const STEP: usize = 1 << 15;

#[derive(Clone, Copy, Default, Debug, PartialEq)]
pub struct Sum {
    pub bytes: u64,
    pub files: u64,
}

/// Matching bytes and files per node. Only made while a filter is active.
#[derive(Default)]
pub struct Weights {
    pub bytes: Vec<u64>,
    pub files: Vec<u32>,
}

#[derive(Default)]
pub struct Analysis {
    pub weights: Option<Weights>,
    /// Totals for the current view, after filtering.
    pub total: Sum,
    pub categories: [Sum; CATEGORY_COUNT],
    pub ages: [Sum; AGES],
    /// Largest first: name without dot, type, totals.
    pub extensions: Vec<(String, Category, Sum)>,
    pub largest: Vec<NodeId>,
}

const IN_VIEW: u32 = 1 << 30;
const REMOVED: u32 = 1 << 31;

pub fn analyse(tree: &RwLock<Tree>, filter: &Filter, view: NodeId, metric: Metric, now: u32) -> Analysis {
    let n = tree.read().nodes.len();
    let mut state = vec![0u32; n];
    let mut weights = (!filter.is_empty()).then(|| Weights { bytes: vec![0; n], files: vec![0; n] });
    let mut out = Analysis::default();
    let mut exts: Vec<Sum> = Vec::new();
    let mut top: BinaryHeap<Reverse<(u64, Reverse<NodeId>)>> = BinaryHeap::new();

    // Down: ids grow with depth, so each parent is settled before its children.
    for start in (0..n).step_by(STEP) {
        let t = tree.read();
        exts.resize(t.ext_count(), Sum::default());
        for i in start..(start + STEP).min(n) {
            let id = i as NodeId;
            let node = t.node(id);
            let mut st = if id == ROOT { 0 } else { state[node.parent as usize] };
            if id == view {
                st |= IN_VIEW;
            }
            if node.has(flag::REMOVED) {
                st |= REMOVED;
            }
            // The scanned folder's own name is not something to search for.
            if id != ROOT && !filter.terms.is_empty() {
                st |= filter.match_terms(t.name(id));
            }
            state[i] = st;
            if node.is_dir() || st & REMOVED != 0 {
                continue;
            }
            let bytes = node.bytes(metric);
            if let Some(w) = &mut weights {
                if !filter.terms_ok(st) || !filter.matches_file(node, t.ext_name(node.ext), bytes, now) {
                    continue;
                }
                w.bytes[i] = bytes;
                w.files[i] = 1;
            }
            if st & IN_VIEW == 0 {
                continue;
            }
            let old = &mut out.ages[age(node.mtime, now) as usize];
            for s in [&mut out.total, &mut out.categories[node.cat as usize], &mut exts[node.ext as usize], old] {
                s.bytes += bytes;
                s.files += 1;
            }
            if bytes > 0 && (top.len() < TOP_FILES || top.peek().is_some_and(|m| bytes > m.0.0)) {
                top.push(Reverse((bytes, Reverse(id))));
                if top.len() > TOP_FILES {
                    top.pop();
                }
            }
        }
    }

    // Up: add each node to its parent, last to first.
    if let Some(w) = &mut weights {
        let mut end = n;
        while end > 1 {
            let begin = end.saturating_sub(STEP).max(1);
            let t = tree.read();
            for i in (begin..end).rev() {
                let p = t.node(i as NodeId).parent as usize;
                w.bytes[p] += w.bytes[i];
                w.files[p] += w.files[i];
            }
            end = begin;
        }
    }

    let mut order: Vec<usize> = (0..exts.len()).filter(|&i| exts[i].bytes > 0).collect();
    order.sort_by_key(|&i| Reverse(exts[i].bytes));
    let t = tree.read();
    out.extensions = order
        .into_iter()
        .take(TOP_EXTS)
        .map(|i| {
            let name = t.ext_name(i as u16);
            (name.to_owned(), Category::from_ext(name), exts[i])
        })
        .collect();
    drop(t);
    let mut largest: Vec<_> = top.into_iter().map(|Reverse(k)| k).collect();
    largest.sort_by(|a, b| b.cmp(a));
    out.largest = largest.into_iter().map(|(_, Reverse(id))| id).collect();
    out.weights = weights;
    out
}
