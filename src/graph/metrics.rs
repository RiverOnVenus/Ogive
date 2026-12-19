use rayon::prelude::*;
use serde::{Deserialize, Serialize};

use crate::db::InstallReason;

use super::{Graph, PkgId};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct PackageMetrics {
    pub isize: u64,
    pub csize: u64,
    pub cssize: u64,
    pub exclusive_size: u64,
    pub shared_apportioned_size: u64,
}

#[derive(Debug, Clone)]
pub(crate) struct BitSet {
    words: Vec<u64>,
}

impl BitSet {
    pub(crate) fn new(num_bits: usize) -> Self {
        Self {
            words: vec![0u64; num_bits.div_ceil(64)],
        }
    }

    #[inline]
    pub(crate) fn insert(&mut self, id: PkgId) -> bool {
        let idx = id.index();
        let word = idx / 64;
        let mask = 1u64 << (idx % 64);
        let existed = (self.words[word] & mask) != 0;
        self.words[word] |= mask;
        !existed
    }

    #[inline]
    pub(crate) fn contains(&self, id: PkgId) -> bool {
        let idx = id.index();
        (self.words[idx / 64] & (1u64 << (idx % 64))) != 0
    }
}

/// Reusable thread-local scratch buffers with O(1) generation-stamped clearing.
struct TraversalWorkspace {
    removed_gen: Vec<u32>,
    deg_gen: Vec<u32>,
    rem_deg: Vec<u32>,
    queue: Vec<PkgId>,
    cur_gen: u32,
}

impl TraversalWorkspace {
    fn new(n: usize) -> Self {
        Self {
            removed_gen: vec![0u32; n],
            deg_gen: vec![0u32; n],
            rem_deg: vec![0u32; n],
            queue: Vec::with_capacity(64),
            cur_gen: 0,
        }
    }

    #[inline]
    fn next_generation(&mut self) -> u32 {
        if self.cur_gen == u32::MAX {
            self.removed_gen.fill(0);
            self.deg_gen.fill(0);
            self.cur_gen = 1;
        } else {
            self.cur_gen += 1;
        }
        self.queue.clear();
        self.cur_gen
    }
}

struct CompactNodeMeta {
    sizes: Vec<u64>,
    /// `u32::MAX` marks explicitly installed packages; dependency packages store `hard_rev_deps[i].len()`.
    dep_rev_deg: Vec<u32>,
}

impl CompactNodeMeta {
    fn from_graph(graph: &Graph) -> Self {
        let n = graph.node_count();
        let mut sizes = Vec::with_capacity(n);
        let mut dep_rev_deg = Vec::with_capacity(n);
        for (idx, node) in graph.nodes.iter().enumerate() {
            sizes.push(node.size);
            if node.reason == InstallReason::Dependency {
                dep_rev_deg
                    .push(u32::try_from(graph.hard_rev_slice(idx).len()).unwrap_or(u32::MAX));
            } else {
                dep_rev_deg.push(u32::MAX);
            }
        }
        Self { sizes, dep_rev_deg }
    }
}

/// Bit-index permutation ordered by descending topological `level`.
/// Iterating zero bits of a cascade bitset in this order visits unremoved dependency candidates
/// strictly top-down without scanning already-removed packages.
struct LevelOrderLayout {
    /// `pos_to_node[bit_pos] = node_idx`
    pos_to_node: Vec<usize>,
    /// `node_to_pos[node_idx] = bit_pos`
    node_to_pos: Vec<usize>,
    /// Bitset of dependency packages with non-empty `hard_rev_deps` in `pos` coordinates.
    candidate_dep_mask: Vec<u64>,
    /// Bitset of dependency packages inside multi-node SCCs (`size >= 2`) in `pos` coordinates.
    cyclic_dep_positions: Vec<usize>,
    /// Flattened multi-provider requirements `(parent_pos, provider_positions)`.
    multi_reqs: Vec<(usize, Vec<usize>)>,
    /// Sizes indexed by `bit_pos`.
    sizes_by_pos: Vec<u64>,
    /// `hard_rev_deps` in `pos` coordinates (CSR).
    rev_pos_offsets: Vec<u32>,
    rev_pos_data: Vec<u32>,
    words: usize,
}

impl LevelOrderLayout {
    fn build(graph: &Graph) -> Self {
        let n = graph.node_count();
        let words = n.div_ceil(64);
        let max_level = graph.nodes.iter().map(|node| node.level).max().unwrap_or(0) as usize;
        let mut buckets: Vec<Vec<usize>> = vec![Vec::new(); max_level + 1];
        for (idx, node) in graph.nodes.iter().enumerate() {
            buckets[node.level as usize].push(idx);
        }

        let mut pos_to_node = Vec::with_capacity(n);
        for level in (0..=max_level).rev() {
            pos_to_node.extend_from_slice(&buckets[level]);
        }

        let mut node_to_pos = vec![0usize; n];
        let mut sizes_by_pos = vec![0u64; n];
        let mut candidate_dep_mask = vec![0u64; words];
        let mut cyclic_dep_positions = Vec::new();

        for (pos, &node_idx) in pos_to_node.iter().enumerate() {
            node_to_pos[node_idx] = pos;
            let node = &graph.nodes[node_idx];
            sizes_by_pos[pos] = node.size;
            if node.reason == InstallReason::Dependency
                && !graph.hard_rev_slice(node_idx).is_empty()
            {
                candidate_dep_mask[pos / 64] |= 1u64 << (pos % 64);
                if graph.scc_members[node.scc_id as usize].len() > 1 {
                    cyclic_dep_positions.push(pos);
                }
            }
        }

        let mut rev_pos_offsets = Vec::with_capacity(n + 1);
        let mut rev_pos_data = Vec::with_capacity(graph.hard_rev_data.len());
        rev_pos_offsets.push(0u32);
        for &node_idx in &pos_to_node {
            for &rev in graph.hard_rev_slice(node_idx) {
                rev_pos_data.push(u32::try_from(node_to_pos[rev.index()]).unwrap_or(u32::MAX));
            }
            rev_pos_offsets.push(u32::try_from(rev_pos_data.len()).unwrap_or(u32::MAX));
        }

        let mut multi_reqs = Vec::new();
        for (parent_idx, reqs) in graph.multi_requirements.iter().enumerate() {
            for providers in reqs {
                let prov_pos = providers.iter().map(|p| node_to_pos[p.index()]).collect();
                multi_reqs.push((node_to_pos[parent_idx], prov_pos));
            }
        }

        Self {
            pos_to_node,
            node_to_pos,
            candidate_dep_mask,
            cyclic_dep_positions,
            multi_reqs,
            sizes_by_pos,
            rev_pos_offsets,
            rev_pos_data,
            words,
        }
    }

    #[inline]
    fn rev_pos_slice(&self, pos: usize) -> &[u32] {
        let start = self.rev_pos_offsets[pos] as usize;
        let end = self.rev_pos_offsets[pos + 1] as usize;
        &self.rev_pos_data[start..end]
    }
}

/// Computes mandatory cascade bitsets for all nodes in one bottom-up topological pass over
/// `mandatory_rev_deps` in `O((N + E) * N / 64)`.
fn compute_mandatory_cascade_bitsets(graph: &Graph, lo: &LevelOrderLayout) -> Vec<u64> {
    let n = graph.node_count();
    let words = lo.words;
    let mut reach = vec![0u64; n * words];

    // Seed each node with itself (in level-ordered bit coordinates).
    for pos in 0..n {
        reach[pos * words + (pos / 64)] |= 1u64 << (pos % 64);
    }

    // `pos = 0..n` is descending topological level, so `pos = 0` is highest level (top-level apps)
    // and `pos = n - 1` is lowest level (base leaves). Mandatory rev-deps point toward higher
    // levels (smaller `pos`), so scanning `pos` from `0` to `n - 1` propagates top-down in one pass.
    // Within multi-node SCCs, we run a quick local fixpoint over the SCC members.
    let mut pos = 0usize;
    while pos < n {
        let node_idx = lo.pos_to_node[pos];
        let level = graph.nodes[node_idx].level;
        let group_start = pos;
        while pos < n && graph.nodes[lo.pos_to_node[pos]].level == level {
            pos += 1;
        }
        let group_end = pos;

        // First absorb all strictly higher-level mandatory rev-deps (already finalized).
        let mut has_same_level_edge = false;
        for p in group_start..group_end {
            let u = lo.pos_to_node[p];
            let u_base = p * words;
            for &rev in graph.mandatory_rev_slice(u) {
                let rp = lo.node_to_pos[rev.index()];
                if rp >= group_start {
                    has_same_level_edge = true;
                }
                if rp != p {
                    let r_base = rp * words;
                    for w in 0..words {
                        reach[u_base + w] |= reach[r_base + w];
                    }
                }
            }
        }

        // Propagate inside cycles at this level until fixpoint (only ~13 tiny SCCs on Arch).
        if has_same_level_edge {
            let mut changed = true;
            while changed {
                changed = false;
                for p in group_start..group_end {
                    let u = lo.pos_to_node[p];
                    let u_base = p * words;
                    for &rev in graph.mandatory_rev_slice(u) {
                        let rp = lo.node_to_pos[rev.index()];
                        if rp >= group_start && rp < group_end && rp != p {
                            let r_base = rp * words;
                            for w in 0..words {
                                let before = reach[u_base + w];
                                let after = before | reach[r_base + w];
                                if after != before {
                                    reach[u_base + w] = after;
                                    changed = true;
                                }
                            }
                        }
                    }
                }
            }
        }
    }

    reach
}

#[inline]
fn bit_contains(words: &[u64], pos: usize) -> bool {
    (words[pos / 64] & (1u64 << (pos % 64))) != 0
}

#[inline]
fn bit_set(words: &mut [u64], pos: usize) {
    words[pos / 64] |= 1u64 << (pos % 64);
}

#[inline]
fn sum_bits_size(bits: &[u64], sizes_by_pos: &[u64]) -> (u64, u32) {
    let mut bytes = 0u64;
    let mut count = 0u32;
    for (w_idx, &word) in bits.iter().enumerate() {
        let mut w = word;
        count += w.count_ones();
        let base = w_idx * 64;
        while w != 0 {
            let tz = w.trailing_zeros() as usize;
            bytes = bytes.saturating_add(sizes_by_pos[base + tz]);
            w &= w - 1;
        }
    }
    (bytes, count)
}

pub fn compute_all(graph: &Graph) -> Vec<PackageMetrics> {
    let n = graph.node_count();
    if n == 0 {
        return Vec::new();
    }

    let (base_metrics, shared_sizes) = rayon::join(
        || compute_all_cascade_and_exclusive(graph),
        || compute_shared_apportioned(graph),
    );

    base_metrics
        .into_iter()
        .zip(shared_sizes)
        .map(
            |(
                (isize_val, cascade_bytes, recursive_bytes, exclusive_size),
                shared_apportioned_size,
            )| {
                PackageMetrics {
                    isize: isize_val,
                    csize: cascade_bytes,
                    cssize: recursive_bytes,
                    exclusive_size,
                    shared_apportioned_size,
                }
            },
        )
        .collect()
}

fn compute_all_cascade_and_exclusive(graph: &Graph) -> Vec<(u64, u64, u64, u64)> {
    let n = graph.node_count();
    let meta = CompactNodeMeta::from_graph(graph);
    let lo = LevelOrderLayout::build(graph);
    let mandatory_reach = compute_mandatory_cascade_bitsets(graph, &lo);
    let words = lo.words;

    (0..n)
        .into_par_iter()
        .map_init(
            || (TraversalWorkspace::new(n), vec![0u64; words]),
            |(ws, scratch_bits), idx| {
                let isize_val = meta.sizes[idx];

                if graph.hard_rev_slice(idx).is_empty() {
                    let reclaimed =
                        compute_reclaim_single_unblocked(graph, &meta, ws, idx, isize_val);
                    return (isize_val, isize_val, reclaimed, reclaimed);
                }

                let pos = lo.node_to_pos[idx];
                let base_slice = &mandatory_reach[pos * words..(pos + 1) * words];

                // Check whether any multi-provider requirement is fully triggered by this cascade.
                let mut triggered_multi = false;
                if !lo.multi_reqs.is_empty() {
                    for (parent_pos, providers) in &lo.multi_reqs {
                        if !bit_contains(base_slice, *parent_pos)
                            && providers.iter().all(|&pp| bit_contains(base_slice, pp))
                        {
                            triggered_multi = true;
                            break;
                        }
                    }
                }

                let (cascade_bytes, recursive_bytes) = if triggered_multi {
                    // Rare multi-provider fixpoint: expand bitset using precomputed mandatory_reach.
                    scratch_bits.copy_from_slice(base_slice);
                    let mut changed = true;
                    while changed {
                        changed = false;
                        for (parent_pos, providers) in &lo.multi_reqs {
                            if !bit_contains(scratch_bits, *parent_pos)
                                && providers.iter().all(|&pp| bit_contains(scratch_bits, pp))
                            {
                                let p_base = parent_pos * words;
                                for w in 0..words {
                                    scratch_bits[w] |= mandatory_reach[p_base + w];
                                }
                                changed = true;
                            }
                        }
                    }
                    let (casc_total, ccount) = sum_bits_size(scratch_bits, &lo.sizes_by_pos);
                    let rec_total = if (ccount as usize) * 6 >= n {
                        expand_reclaimed_bitset_complement(graph, &lo, scratch_bits, casc_total)
                    } else {
                        expand_reclaimed_from_bitset_kahn(
                            graph,
                            &meta,
                            &lo,
                            ws,
                            scratch_bits,
                            casc_total,
                        )
                    };
                    (casc_total, rec_total)
                } else {
                    let (casc_total, ccount) = sum_bits_size(base_slice, &lo.sizes_by_pos);
                    let rec_total = if (ccount as usize) * 6 >= n {
                        // Large cascade: bitwise complement scan over unremoved dep candidates in
                        // descending topological level order.
                        scratch_bits.copy_from_slice(base_slice);
                        expand_reclaimed_bitset_complement(graph, &lo, scratch_bits, casc_total)
                    } else {
                        // Small cascade: fast Kahn forward traversal seeded from the set bits.
                        expand_reclaimed_from_bitset_kahn(
                            graph, &meta, &lo, ws, base_slice, casc_total,
                        )
                    };
                    (casc_total, rec_total)
                };

                let exclusive_size = if graph.is_single_blocked[idx] {
                    0
                } else {
                    compute_reclaim_single_unblocked(graph, &meta, ws, idx, isize_val)
                };
                (isize_val, cascade_bytes, recursive_bytes, exclusive_size)
            },
        )
        .collect()
}

/// Scans ONLY the zero bits of `removed_bits` masked by `candidate_dep_mask`.
/// Because bit indices are ordered by descending topological `level`, a single forward scan
/// over `0..words` resolves all acyclic reclaimed dependencies in exact topological order.
#[inline]
fn expand_reclaimed_bitset_complement(
    graph: &Graph,
    lo: &LevelOrderLayout,
    removed_bits: &mut [u64],
    mut total_bytes: u64,
) -> u64 {
    let mut touched_cycle = false;
    for w_idx in 0..lo.words {
        let mut cand = (!removed_bits[w_idx]) & lo.candidate_dep_mask[w_idx];
        let base = w_idx * 64;
        while cand != 0 {
            let tz = cand.trailing_zeros() as usize;
            cand &= cand - 1;
            let pos = base + tz;
            if lo
                .rev_pos_slice(pos)
                .iter()
                .all(|&rp| bit_contains(removed_bits, rp as usize))
            {
                bit_set(removed_bits, pos);
                total_bytes = total_bytes.saturating_add(lo.sizes_by_pos[pos]);
                let node_idx = lo.pos_to_node[pos];
                if graph.scc_members[graph.nodes[node_idx].scc_id as usize].len() > 1 {
                    touched_cycle = true;
                }
            }
        }
    }

    if touched_cycle && !lo.cyclic_dep_positions.is_empty() {
        let mut changed = true;
        while changed {
            changed = false;
            for &pos in &lo.cyclic_dep_positions {
                if bit_contains(removed_bits, pos) {
                    continue;
                }
                if lo
                    .rev_pos_slice(pos)
                    .iter()
                    .all(|&rp| bit_contains(removed_bits, rp as usize))
                {
                    bit_set(removed_bits, pos);
                    total_bytes = total_bytes.saturating_add(lo.sizes_by_pos[pos]);
                    changed = true;
                }
            }
        }
        for w_idx in 0..lo.words {
            let mut cand = (!removed_bits[w_idx]) & lo.candidate_dep_mask[w_idx];
            let base = w_idx * 64;
            while cand != 0 {
                let tz = cand.trailing_zeros() as usize;
                cand &= cand - 1;
                let pos = base + tz;
                if lo
                    .rev_pos_slice(pos)
                    .iter()
                    .all(|&rp| bit_contains(removed_bits, rp as usize))
                {
                    bit_set(removed_bits, pos);
                    total_bytes = total_bytes.saturating_add(lo.sizes_by_pos[pos]);
                }
            }
        }
    }

    total_bytes
}

#[inline]
fn expand_reclaimed_from_bitset_kahn(
    graph: &Graph,
    meta: &CompactNodeMeta,
    lo: &LevelOrderLayout,
    ws: &mut TraversalWorkspace,
    removed_bits: &[u64],
    initial_bytes: u64,
) -> u64 {
    let epoch = ws.next_generation();
    for (w_idx, &word) in removed_bits.iter().enumerate() {
        let mut w = word;
        let base = w_idx * 64;
        while w != 0 {
            let tz = w.trailing_zeros() as usize;
            w &= w - 1;
            let node_idx = lo.pos_to_node[base + tz];
            ws.removed_gen[node_idx] = epoch;
            ws.queue.push(PkgId::from_index(node_idx));
        }
    }
    expand_reclaimed_fast(graph, meta, ws, epoch, initial_bytes)
}

pub(crate) fn compute_exclusive_for_ids(graph: &Graph, ids: &[PkgId]) -> Vec<u64> {
    let n = graph.node_count();
    if n == 0 || ids.is_empty() {
        return Vec::new();
    }
    let meta = CompactNodeMeta::from_graph(graph);
    if ids.len() < 64 {
        let mut ws = TraversalWorkspace::new(n);
        return ids
            .iter()
            .map(|&id| compute_exclusive_fast(graph, &meta, &mut ws, id.index()))
            .collect();
    }
    ids.par_iter()
        .map_init(
            || TraversalWorkspace::new(n),
            |ws, &id| compute_exclusive_fast(graph, &meta, ws, id.index()),
        )
        .collect()
}

pub(crate) fn compute_cascade_for_ids(graph: &Graph, ids: &[PkgId]) -> Vec<(u64, u64)> {
    let n = graph.node_count();
    if n == 0 || ids.is_empty() {
        return Vec::new();
    }
    if ids.len() * 2 >= n {
        let all = compute_all_cascade_and_exclusive(graph);
        return ids
            .iter()
            .map(|&id| {
                let (_, casc_bytes, rec_bytes, _) = all[id.index()];
                (casc_bytes, rec_bytes)
            })
            .collect();
    }
    let meta = CompactNodeMeta::from_graph(graph);
    if ids.len() < 64 {
        let mut ws = TraversalWorkspace::new(n);
        return ids
            .iter()
            .map(|&id| compute_cascade_fast(graph, &meta, &mut ws, id.index()))
            .collect();
    }
    ids.par_iter()
        .map_init(
            || TraversalWorkspace::new(n),
            |ws, &id| compute_cascade_fast(graph, &meta, ws, id.index()),
        )
        .collect()
}

pub(crate) fn compute_shared_only(graph: &Graph) -> Vec<u64> {
    if graph.node_count() == 0 {
        return Vec::new();
    }
    compute_shared_apportioned(graph)
}

#[inline]
fn compute_exclusive_fast(
    graph: &Graph,
    meta: &CompactNodeMeta,
    ws: &mut TraversalWorkspace,
    idx: usize,
) -> u64 {
    if graph.is_single_blocked[idx] {
        return 0;
    }
    compute_reclaim_single_unblocked(graph, meta, ws, idx, meta.sizes[idx])
}

#[inline]
fn compute_reclaim_single_unblocked(
    graph: &Graph,
    meta: &CompactNodeMeta,
    ws: &mut TraversalWorkspace,
    idx: usize,
    isize_val: u64,
) -> u64 {
    let deps = graph.hard_deps_slice(idx);
    let mut has_sole_dep = false;
    for &dep in deps {
        if meta.dep_rev_deg[dep.index()] <= 1 {
            has_sole_dep = true;
            break;
        }
    }
    if !has_sole_dep {
        return isize_val;
    }

    let epoch = ws.next_generation();
    ws.removed_gen[idx] = epoch;
    ws.queue.push(PkgId::from_index(idx));
    expand_reclaimed_fast(graph, meta, ws, epoch, isize_val)
}

fn compute_cascade_fast(
    graph: &Graph,
    meta: &CompactNodeMeta,
    ws: &mut TraversalWorkspace,
    start_idx: usize,
) -> (u64, u64) {
    let isize_val = meta.sizes[start_idx];
    if graph.hard_rev_slice(start_idx).is_empty() {
        let reclaimed = compute_reclaim_single_unblocked(graph, meta, ws, start_idx, isize_val);
        return (isize_val, reclaimed);
    }

    let epoch = ws.next_generation();
    ws.removed_gen[start_idx] = epoch;
    ws.queue.push(PkgId::from_index(start_idx));

    let mut cascade_bytes = 0u64;
    let mut head = 0;
    while head < ws.queue.len() {
        let u_id = ws.queue[head];
        let u = u_id.index();
        head += 1;
        cascade_bytes = cascade_bytes.saturating_add(meta.sizes[u]);

        for &rev in graph.mandatory_rev_slice(u) {
            let r = rev.index();
            if ws.removed_gen[r] != epoch {
                ws.removed_gen[r] = epoch;
                ws.queue.push(rev);
            }
        }
        for &rev in graph.multi_rev_slice(u) {
            let r = rev.index();
            if ws.removed_gen[r] != epoch
                && graph.loses_multi_requirement_gen(r, u_id, &ws.removed_gen, epoch)
            {
                ws.removed_gen[r] = epoch;
                ws.queue.push(rev);
            }
        }
    }

    let recursive_bytes = expand_reclaimed_fast(graph, meta, ws, epoch, cascade_bytes);
    (cascade_bytes, recursive_bytes)
}

#[inline]
fn expand_reclaimed_fast(
    graph: &Graph,
    meta: &CompactNodeMeta,
    ws: &mut TraversalWorkspace,
    epoch: u32,
    mut total_bytes: u64,
) -> u64 {
    let mut head = 0;
    while head < ws.queue.len() {
        let u = ws.queue[head].index();
        head += 1;
        for &dep in graph.hard_deps_slice(u) {
            let d = dep.index();
            if ws.removed_gen[d] == epoch {
                continue;
            }
            let orig_deg = meta.dep_rev_deg[d];
            if orig_deg == u32::MAX {
                continue;
            }
            if orig_deg <= 1 {
                ws.removed_gen[d] = epoch;
                total_bytes = total_bytes.saturating_add(meta.sizes[d]);
                ws.queue.push(dep);
            } else {
                let rem = if ws.deg_gen[d] == epoch {
                    ws.rem_deg[d] - 1
                } else {
                    ws.deg_gen[d] = epoch;
                    orig_deg - 1
                };
                ws.rem_deg[d] = rem;
                if rem == 0 {
                    ws.removed_gen[d] = epoch;
                    total_bytes = total_bytes.saturating_add(meta.sizes[d]);
                    ws.queue.push(dep);
                }
            }
        }
    }
    total_bytes
}

/// Top-down condensation DAG bitset DP over explicit-package holder sets.
#[allow(
    clippy::cast_precision_loss,
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss
)]
fn compute_shared_apportioned(graph: &Graph) -> Vec<u64> {
    let n = graph.node_count();
    let explicit_ids: Vec<PkgId> = graph
        .nodes
        .iter()
        .filter(|node| node.reason == InstallReason::Explicit)
        .map(|node| node.id)
        .collect();

    let num_explicit = explicit_ids.len();
    if num_explicit == 0 {
        return vec![0u64; n];
    }

    let num_sccs = graph.scc_members.len();
    let words = num_explicit.div_ceil(64);
    let mut holders = vec![0u64; num_sccs * words];

    for (e_idx, &exp_id) in explicit_ids.iter().enumerate() {
        let scc_id = graph.nodes[exp_id.index()].scc_id as usize;
        holders[scc_id * words + (e_idx / 64)] |= 1u64 << (e_idx % 64);
    }

    let max_level = graph.nodes.iter().map(|node| node.level).max().unwrap_or(0) as usize;
    let mut level_buckets: Vec<Vec<usize>> = vec![Vec::new(); max_level + 1];
    for (scc_id, members) in graph.scc_members.iter().enumerate() {
        if let Some(&first) = members.first() {
            level_buckets[graph.nodes[first.index()].level as usize].push(scc_id);
        }
    }

    for level in (1..=max_level).rev() {
        for &su in &level_buckets[level] {
            let src_base = su * words;
            if holders[src_base..src_base + words].iter().all(|&w| w == 0) {
                continue;
            }
            for &u in &graph.scc_members[su] {
                for &dep in graph.hard_deps_slice(u.index()) {
                    let sv = graph.nodes[dep.index()].scc_id as usize;
                    if sv != su {
                        let dst_base = sv * words;
                        for w in 0..words {
                            holders[dst_base + w] |= holders[src_base + w];
                        }
                    }
                }
            }
        }
    }

    let mut scc_holder_count = vec![0u32; num_sccs];
    for (scc_id, slot) in scc_holder_count.iter_mut().enumerate() {
        let base = scc_id * words;
        *slot = holders[base..base + words]
            .iter()
            .map(|w| w.count_ones())
            .sum();
    }

    let mut scc_dep_share = vec![0.0f64; num_sccs];
    for node in &graph.nodes {
        if node.reason == InstallReason::Dependency {
            let scc_id = node.scc_id as usize;
            let count = scc_holder_count[scc_id];
            if count > 0 {
                scc_dep_share[scc_id] += (node.size as f64) / f64::from(count);
            }
        }
    }

    let mut explicit_dep_bytes = vec![0.0f64; num_explicit];
    for (scc_id, &share) in scc_dep_share.iter().enumerate() {
        if share == 0.0 {
            continue;
        }
        let base = scc_id * words;
        for w_idx in 0..words {
            let mut word = holders[base + w_idx];
            let bit_base = w_idx * 64;
            while word != 0 {
                let tz = word.trailing_zeros() as usize;
                explicit_dep_bytes[bit_base + tz] += share;
                word &= word - 1;
            }
        }
    }

    let mut result = vec![0u64; n];
    for (e_idx, &exp_id) in explicit_ids.iter().enumerate() {
        let rounded_deps = explicit_dep_bytes[e_idx].round() as u64;
        result[exp_id.index()] = graph.nodes[exp_id.index()]
            .size
            .saturating_add(rounded_deps);
    }

    result
}
