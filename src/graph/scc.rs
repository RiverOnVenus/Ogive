use super::PkgId;

#[derive(Debug, Clone)]
pub struct SccResult {
    pub node_scc: Vec<u32>,
    pub members: Vec<Vec<PkgId>>,
}

/// Iterative Tarjan's strongly connected components algorithm to avoid stack overflow on deep graphs.
pub fn find_sccs(adj: &[Vec<PkgId>]) -> SccResult {
    let n = adj.len();
    let mut index_counter: u32 = 0;
    let mut disc = vec![u32::MAX; n];
    let mut low = vec![u32::MAX; n];
    let mut on_stack = vec![false; n];
    let mut tarjan_stack: Vec<usize> = Vec::with_capacity(n);
    let mut call_stack: Vec<(usize, usize)> = Vec::with_capacity(n);

    let mut raw_components: Vec<Vec<PkgId>> = Vec::new();

    for start in 0..n {
        if disc[start] != u32::MAX {
            continue;
        }

        disc[start] = index_counter;
        low[start] = index_counter;
        index_counter += 1;
        tarjan_stack.push(start);
        on_stack[start] = true;
        call_stack.push((start, 0));

        while let Some((u, edge_idx)) = call_stack.pop() {
            if edge_idx < adj[u].len() {
                call_stack.push((u, edge_idx + 1));
                let v = adj[u][edge_idx].index();
                if disc[v] == u32::MAX {
                    disc[v] = index_counter;
                    low[v] = index_counter;
                    index_counter += 1;
                    tarjan_stack.push(v);
                    on_stack[v] = true;
                    call_stack.push((v, 0));
                } else if on_stack[v] {
                    low[u] = low[u].min(disc[v]);
                }
            } else {
                if let Some(&(parent, _)) = call_stack.last() {
                    low[parent] = low[parent].min(low[u]);
                }
                if low[u] == disc[u] {
                    let mut comp = Vec::new();
                    while let Some(w) = tarjan_stack.pop() {
                        on_stack[w] = false;
                        comp.push(PkgId::from_index(w));
                        if w == u {
                            break;
                        }
                    }
                    comp.sort_unstable();
                    raw_components.push(comp);
                }
            }
        }
    }

    // Sort components deterministically by their lowest PkgId so scc_id assignment is stable.
    raw_components.sort_by_key(|comp| comp.first().copied().unwrap_or(PkgId(u32::MAX)));

    let mut node_scc = vec![0u32; n];
    for (scc_idx, comp) in raw_components.iter().enumerate() {
        let scc_id = u32::try_from(scc_idx).unwrap_or(u32::MAX);
        for &pkg in comp {
            node_scc[pkg.index()] = scc_id;
        }
    }

    SccResult {
        node_scc,
        members: raw_components,
    }
}

/// Computes hierarchical level per node using condensation DAG longest-path DP.
/// Standalone nodes (zero hard deps and zero hard rev-deps) get level 0;
/// connected leaf dependency SCCs start at level 1.
pub fn compute_levels(
    hard_deps: &[Vec<PkgId>],
    hard_rev_deps: &[Vec<PkgId>],
    scc: &SccResult,
) -> Vec<u32> {
    let n = hard_deps.len();
    let num_sccs = scc.members.len();
    if n == 0 {
        return Vec::new();
    }

    let mut dag_deps: Vec<Vec<usize>> = vec![Vec::new(); num_sccs];
    let mut dag_rev: Vec<Vec<usize>> = vec![Vec::new(); num_sccs];
    let mut out_degree = vec![0usize; num_sccs];

    for (u, deps) in hard_deps.iter().enumerate() {
        let su = scc.node_scc[u] as usize;
        for &v in deps {
            let sv = scc.node_scc[v.index()] as usize;
            if su != sv {
                dag_deps[su].push(sv);
            }
        }
    }

    for su in 0..num_sccs {
        dag_deps[su].sort_unstable();
        dag_deps[su].dedup();
        out_degree[su] = dag_deps[su].len();
        for &sv in &dag_deps[su] {
            dag_rev[sv].push(su);
        }
    }

    let mut scc_level = vec![0u32; num_sccs];
    let mut queue = Vec::new();
    for su in 0..num_sccs {
        if out_degree[su] == 0 {
            let is_standalone = scc.members[su].len() == 1 && {
                let node_idx = scc.members[su][0].index();
                hard_deps[node_idx].is_empty() && hard_rev_deps[node_idx].is_empty()
            };
            scc_level[su] = u32::from(!is_standalone);
            queue.push(su);
        }
    }

    let mut head = 0;
    while head < queue.len() {
        let sv = queue[head];
        head += 1;
        let next_level = scc_level[sv].saturating_add(1);
        for &su in &dag_rev[sv] {
            if next_level > scc_level[su] {
                scc_level[su] = next_level;
            }
            out_degree[su] = out_degree[su].saturating_sub(1);
            if out_degree[su] == 0 {
                queue.push(su);
            }
        }
    }

    let mut levels = vec![0u32; n];
    for idx in 0..n {
        levels[idx] = scc_level[scc.node_scc[idx] as usize];
    }
    levels
}
