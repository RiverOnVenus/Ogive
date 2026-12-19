use serde::{Deserialize, Serialize};

use crate::db::InstallReason;

use super::metrics::BitSet;
use super::{Graph, PkgId};

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct BlockedDep {
    pub pkg: PkgId,
    pub blocked_by: Vec<PkgId>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct WhatIfResult {
    pub targets: Vec<PkgId>,
    pub cascade_removed: Vec<PkgId>,
    pub reclaimed_deps: Vec<PkgId>,
    pub blocked_deps: Vec<BlockedDep>,
    pub blocked_targets: Vec<PkgId>,
    pub total_reclaim_bytes: u64,
    pub suggested_command: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TraceResult {
    pub target: PkgId,
    pub is_explicit: bool,
    pub paths: Vec<Vec<PkgId>>,
}

pub fn simulate(graph: &Graph, raw_targets: &[PkgId], cascade: bool) -> WhatIfResult {
    simulate_with_options(graph, raw_targets, cascade, false)
}

pub fn simulate_with_options(
    graph: &Graph,
    raw_targets: &[PkgId],
    cascade: bool,
    nosave: bool,
) -> WhatIfResult {
    let n = graph.node_count();
    let mut targets: Vec<PkgId> = raw_targets
        .iter()
        .copied()
        .filter(|id| id.index() < n)
        .collect();
    targets.sort_unstable();
    targets.dedup();

    let (mut removed, mut seed_queue, cascade_removed, blocked_targets, command_targets) =
        if cascade {
            seed_cascade_targets(graph, &targets)
        } else {
            seed_non_cascade_targets(graph, &targets)
        };

    let reclaimed_deps = expand_reclaimed_deps(graph, &mut removed, &mut seed_queue);
    let blocked_deps = collect_blocked_frontier(graph, &removed, &seed_queue);
    let total_reclaim_bytes = seed_queue.iter().fold(0u64, |acc, &id| {
        acc.saturating_add(graph.nodes[id.index()].size)
    });
    let suggested_command = format_suggested_command(graph, &command_targets, cascade, nosave);

    WhatIfResult {
        targets,
        cascade_removed,
        reclaimed_deps,
        blocked_deps,
        blocked_targets,
        total_reclaim_bytes,
        suggested_command,
    }
}

type SeedOutcome = (BitSet, Vec<PkgId>, Vec<PkgId>, Vec<PkgId>, Vec<PkgId>);

fn seed_cascade_targets(graph: &Graph, targets: &[PkgId]) -> SeedOutcome {
    let n = graph.node_count();
    let mut removed = BitSet::new(n);
    let mut target_set = BitSet::new(n);
    let mut cascade_removed = Vec::new();
    let mut queue = Vec::with_capacity(targets.len().max(16));

    for &t in targets {
        target_set.insert(t);
        if removed.insert(t) {
            queue.push(t);
        }
    }

    let mut head = 0;
    while head < queue.len() {
        let u = queue[head];
        head += 1;
        let u_idx = u.index();

        for &rev in graph.mandatory_rev_slice(u_idx) {
            if removed.insert(rev) {
                queue.push(rev);
                if !target_set.contains(rev) {
                    cascade_removed.push(rev);
                }
            }
        }
        for &rev in graph.multi_rev_slice(u_idx) {
            if !removed.contains(rev)
                && graph.loses_multi_requirement_bitset(rev.index(), u, &removed)
                && removed.insert(rev)
            {
                queue.push(rev);
                if !target_set.contains(rev) {
                    cascade_removed.push(rev);
                }
            }
        }
    }
    cascade_removed.sort_unstable();
    (
        removed,
        queue,
        cascade_removed,
        Vec::new(),
        targets.to_vec(),
    )
}

fn seed_non_cascade_targets(graph: &Graph, targets: &[PkgId]) -> SeedOutcome {
    let n = graph.node_count();
    let mut active = targets.to_vec();
    let mut blocked_targets = Vec::new();

    loop {
        let mut active_set = BitSet::new(n);
        for &t in &active {
            active_set.insert(t);
        }

        let mut next_active = Vec::with_capacity(active.len());
        let mut changed = false;
        for &t in &active {
            let t_idx = t.index();
            let blocked_by_mandatory = graph
                .mandatory_rev_slice(t_idx)
                .iter()
                .any(|&rev| !active_set.contains(rev));
            let is_blocked = blocked_by_mandatory
                || graph.multi_rev_slice(t_idx).iter().any(|&rev| {
                    !active_set.contains(rev)
                        && graph.loses_multi_requirement_bitset(rev.index(), t, &active_set)
                });
            if is_blocked {
                blocked_targets.push(t);
                changed = true;
            } else {
                next_active.push(t);
            }
        }
        active = next_active;
        if !changed {
            break;
        }
    }

    blocked_targets.sort_unstable();
    let mut removed = BitSet::new(n);
    for &t in &active {
        removed.insert(t);
    }
    let queue = active.clone();
    (removed, queue, Vec::new(), blocked_targets, active)
}

fn expand_reclaimed_deps(
    graph: &Graph,
    removed: &mut BitSet,
    queue: &mut Vec<PkgId>,
) -> Vec<PkgId> {
    let n = graph.node_count();
    let mut rem_deg = vec![u32::MAX; n];
    let mut reclaimed_deps = Vec::new();

    let mut head = 0;
    while head < queue.len() {
        let u = queue[head].index();
        head += 1;
        for &dep in graph.hard_deps_slice(u) {
            if removed.contains(dep) {
                continue;
            }
            let d = dep.index();
            if graph.nodes[d].reason != InstallReason::Dependency {
                continue;
            }
            let rem = if rem_deg[d] == u32::MAX {
                let deg = u32::try_from(graph.hard_rev_slice(d).len()).unwrap_or(u32::MAX);
                deg.saturating_sub(1)
            } else {
                rem_deg[d].saturating_sub(1)
            };
            rem_deg[d] = rem;
            if rem == 0 {
                removed.insert(dep);
                reclaimed_deps.push(dep);
                queue.push(dep);
            }
        }
    }
    reclaimed_deps.sort_unstable();
    reclaimed_deps
}

fn collect_blocked_frontier(
    graph: &Graph,
    removed: &BitSet,
    removed_list: &[PkgId],
) -> Vec<BlockedDep> {
    let mut seen_blocked = BitSet::new(graph.node_count());
    let mut blocked_deps = Vec::new();
    for &u in removed_list {
        for &dep in graph.hard_deps_slice(u.index()) {
            if removed.contains(dep) || !seen_blocked.insert(dep) {
                continue;
            }
            let blocked_by: Vec<PkgId> = graph
                .hard_rev_slice(dep.index())
                .iter()
                .copied()
                .filter(|&rev| !removed.contains(rev))
                .collect();
            blocked_deps.push(BlockedDep {
                pkg: dep,
                blocked_by,
            });
        }
    }
    blocked_deps.sort_by_key(|entry| entry.pkg);
    blocked_deps
}

pub fn trace_explicit_paths(
    graph: &Graph,
    target: PkgId,
    include_opt: bool,
    limit: Option<usize>,
) -> TraceResult {
    let n = graph.node_count();
    let is_explicit = graph.nodes[target.index()].reason == InstallReason::Explicit;

    let mut dist = vec![u32::MAX; n];
    let mut next_toward_target = vec![PkgId(u32::MAX); n];
    let mut queue = Vec::with_capacity(64);

    dist[target.index()] = 0;
    queue.push(target);

    let mut head = 0;
    while head < queue.len() {
        let u = queue[head];
        head += 1;
        let next_dist = dist[u.index()].saturating_add(1);

        for &parent in graph.hard_rev_slice(u.index()) {
            let p = parent.index();
            if dist[p] == u32::MAX {
                dist[p] = next_dist;
                next_toward_target[p] = u;
                queue.push(parent);
            }
        }

        if include_opt {
            for &parent in &graph.opt_rev_deps[u.index()] {
                let p = parent.index();
                if dist[p] == u32::MAX {
                    dist[p] = next_dist;
                    next_toward_target[p] = u;
                    queue.push(parent);
                }
            }
        }
    }

    let mut paths = Vec::new();
    for (idx, node) in graph.nodes.iter().enumerate() {
        let id = node.id;
        if id == target || node.reason != InstallReason::Explicit || dist[idx] == u32::MAX {
            continue;
        }
        let mut path = Vec::with_capacity(dist[idx] as usize + 1);
        let mut curr = id;
        while curr.0 != u32::MAX {
            path.push(curr);
            if curr == target {
                break;
            }
            curr = next_toward_target[curr.index()];
        }
        paths.push(path);
    }

    paths.sort_by(|a, b| a.len().cmp(&b.len()).then_with(|| a.cmp(b)));
    if let Some(max_paths) = limit {
        paths.truncate(max_paths);
    }

    TraceResult {
        target,
        is_explicit,
        paths,
    }
}

fn format_suggested_command(
    graph: &Graph,
    command_targets: &[PkgId],
    cascade: bool,
    nosave: bool,
) -> String {
    if command_targets.is_empty() {
        return String::new();
    }
    let flags = match (cascade, nosave) {
        (false, false) => "-Rs",
        (false, true) => "-Rns",
        (true, false) => "-Rcs",
        (true, true) => "-Rcns",
    };
    let args: Vec<String> = command_targets
        .iter()
        .map(|id| shell_escape_pkg(&graph.nodes[id.index()].name))
        .collect();
    format!("pacman {flags} {}", args.join(" "))
}

fn shell_escape_pkg(name: &str) -> String {
    let is_safe = !name.is_empty()
        && name
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'@' | b'.' | b'_' | b'+' | b'-'));
    if is_safe {
        name.to_owned()
    } else {
        format!("'{}'", name.replace('\'', "'\\''"))
    }
}
