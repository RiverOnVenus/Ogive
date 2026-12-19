pub mod layout;
pub mod metrics;
pub mod scc;
pub mod whatif;

use std::collections::HashMap;
use std::hash::BuildHasherDefault;

use serde::{Deserialize, Serialize};

use crate::db::vercmp::{
    parse_dep, parse_provision, satisfies_direct, satisfies_provision, strip_optdep_description,
};
use crate::db::{FastMap, InstallReason, RawDatabase, RawPackage};

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(transparent)]
pub struct PkgId(pub u32);

impl PkgId {
    #[inline]
    pub fn index(self) -> usize {
        self.0 as usize
    }

    #[inline]
    pub fn from_index(index: usize) -> Self {
        Self(u32::try_from(index).unwrap_or(u32::MAX))
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum EdgeKind {
    Depends,
    Optdepends,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct GraphEdge {
    pub source: PkgId,
    pub target: PkgId,
    pub kind: EdgeKind,
    pub is_cycle: bool,
}

#[derive(Debug, Clone)]
pub struct PackageNode {
    pub id: PkgId,
    pub name: String,
    pub version: String,
    pub desc: String,
    pub repo: String,
    pub reason: InstallReason,
    pub is_orphan: bool,
    pub size: u64,
    pub groups: Vec<String>,
    pub provides: Vec<String>,
    pub install_date: Option<i64>,
    pub scc_id: u32,
    pub level: u32,
}

#[derive(Debug, Clone)]
pub struct Graph {
    pub nodes: Vec<PackageNode>,
    pub name_to_id: HashMap<String, PkgId>,
    pub hard_deps: Vec<Vec<PkgId>>,
    pub hard_rev_deps: Vec<Vec<PkgId>>,
    pub requirements: Vec<Vec<Vec<PkgId>>>,
    pub virtual_dependencies: Vec<VirtualDependency>,
    pub opt_deps: Vec<Vec<PkgId>>,
    pub opt_rev_deps: Vec<Vec<PkgId>>,
    pub edges: Vec<GraphEdge>,
    pub scc_count: u32,
    pub scc_members: Vec<Vec<PkgId>>,
    pub(crate) hard_deps_offsets: Vec<u32>,
    pub(crate) hard_deps_data: Vec<PkgId>,
    pub(crate) hard_rev_offsets: Vec<u32>,
    pub(crate) hard_rev_data: Vec<PkgId>,
    pub(crate) mandatory_rev_offsets: Vec<u32>,
    pub(crate) mandatory_rev_data: Vec<PkgId>,
    pub(crate) multi_rev_offsets: Vec<u32>,
    pub(crate) multi_rev_data: Vec<PkgId>,
    pub(crate) multi_requirements: Vec<Vec<Vec<PkgId>>>,
    pub(crate) is_single_blocked: Vec<bool>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct VirtualDependency {
    pub source: PkgId,
    pub requirement: String,
    pub providers: Vec<PkgId>,
    pub kind: EdgeKind,
}

impl Graph {
    pub fn from_db(db: &RawDatabase) -> Self {
        let mut sorted: Vec<&RawPackage> = db.packages.iter().collect();
        sorted.sort_unstable_by(|a, b| a.name.cmp(&b.name));

        let (name_to_id, fast_name_to_id, provides_index) = build_lookup_indices(&sorted);
        let mut requirements = vec![Vec::new(); sorted.len()];
        let mut virtual_dependencies = Vec::new();
        let (hard_deps, hard_rev_deps, opt_deps, opt_rev_deps) = build_adjacency_lists(
            &sorted,
            &fast_name_to_id,
            &provides_index,
            &mut requirements,
            &mut virtual_dependencies,
        );

        let scc_result = scc::find_sccs(&hard_deps);
        let levels = scc::compute_levels(&hard_deps, &hard_rev_deps, &scc_result);
        let nodes = build_nodes(
            &sorted,
            &hard_rev_deps,
            &opt_rev_deps,
            &scc_result.node_scc,
            &levels,
        );
        let edges = build_edges(&hard_deps, &opt_deps, &scc_result.node_scc);

        let (hard_deps_offsets, hard_deps_data) = flatten_csr(&hard_deps);
        let (hard_rev_offsets, hard_rev_data) = flatten_csr(&hard_rev_deps);
        let (
            mandatory_rev_offsets,
            mandatory_rev_data,
            multi_rev_offsets,
            multi_rev_data,
            multi_requirements,
            is_single_blocked,
        ) = build_provider_accel(sorted.len(), &hard_rev_deps, &requirements);

        Self {
            nodes,
            name_to_id,
            hard_deps,
            hard_rev_deps,
            requirements,
            virtual_dependencies,
            opt_deps,
            opt_rev_deps,
            edges,
            scc_count: u32::try_from(scc_result.members.len()).unwrap_or(u32::MAX),
            scc_members: scc_result.members,
            hard_deps_offsets,
            hard_deps_data,
            hard_rev_offsets,
            hard_rev_data,
            mandatory_rev_offsets,
            mandatory_rev_data,
            multi_rev_offsets,
            multi_rev_data,
            multi_requirements,
            is_single_blocked,
        }
    }

    #[inline]
    pub fn node_count(&self) -> usize {
        self.nodes.len()
    }

    #[inline]
    pub fn lookup(&self, name: &str) -> Option<PkgId> {
        self.name_to_id.get(name).copied()
    }

    #[inline]
    pub(crate) fn hard_deps_slice(&self, idx: usize) -> &[PkgId] {
        let start = self.hard_deps_offsets[idx] as usize;
        let end = self.hard_deps_offsets[idx + 1] as usize;
        &self.hard_deps_data[start..end]
    }

    #[inline]
    pub(crate) fn hard_rev_slice(&self, idx: usize) -> &[PkgId] {
        let start = self.hard_rev_offsets[idx] as usize;
        let end = self.hard_rev_offsets[idx + 1] as usize;
        &self.hard_rev_data[start..end]
    }

    #[inline]
    pub(crate) fn mandatory_rev_slice(&self, idx: usize) -> &[PkgId] {
        let start = self.mandatory_rev_offsets[idx] as usize;
        let end = self.mandatory_rev_offsets[idx + 1] as usize;
        &self.mandatory_rev_data[start..end]
    }

    #[inline]
    pub(crate) fn multi_rev_slice(&self, idx: usize) -> &[PkgId] {
        let start = self.multi_rev_offsets[idx] as usize;
        let end = self.multi_rev_offsets[idx + 1] as usize;
        &self.multi_rev_data[start..end]
    }

    #[inline]
    pub(crate) fn loses_multi_requirement_bitset(
        &self,
        parent: usize,
        target: PkgId,
        removed: &metrics::BitSet,
    ) -> bool {
        self.multi_requirements[parent].iter().any(|providers| {
            providers.contains(&target) && providers.iter().all(|&id| removed.contains(id))
        })
    }

    #[inline]
    pub(crate) fn loses_multi_requirement_gen(
        &self,
        parent: usize,
        target: PkgId,
        removed_gen: &[u32],
        cur_gen: u32,
    ) -> bool {
        self.multi_requirements[parent].iter().any(|providers| {
            providers.contains(&target)
                && providers
                    .iter()
                    .all(|&id| removed_gen[id.index()] == cur_gen)
        })
    }

    pub fn is_orphan(&self, id: PkgId, include_opt: bool) -> bool {
        let idx = id.index();
        if include_opt {
            return self.nodes[idx].is_orphan;
        }
        self.nodes[idx].reason == InstallReason::Dependency && self.hard_rev_deps[idx].is_empty()
    }
}

type ProvidesIndex<'a> = FastMap<&'a str, Vec<(PkgId, Option<&'a str>)>>;
type AdjacencyQuad = (
    Vec<Vec<PkgId>>,
    Vec<Vec<PkgId>>,
    Vec<Vec<PkgId>>,
    Vec<Vec<PkgId>>,
);

fn flatten_csr(lists: &[Vec<PkgId>]) -> (Vec<u32>, Vec<PkgId>) {
    let total: usize = lists.iter().map(Vec::len).sum();
    let mut offsets = Vec::with_capacity(lists.len() + 1);
    let mut data = Vec::with_capacity(total);
    offsets.push(0);
    for list in lists {
        data.extend_from_slice(list);
        offsets.push(u32::try_from(data.len()).unwrap_or(u32::MAX));
    }
    (offsets, data)
}

type ProviderAccel = (
    Vec<u32>,
    Vec<PkgId>,
    Vec<u32>,
    Vec<PkgId>,
    Vec<Vec<Vec<PkgId>>>,
    Vec<bool>,
);

fn build_provider_accel(
    n: usize,
    hard_rev_deps: &[Vec<PkgId>],
    requirements: &[Vec<Vec<PkgId>>],
) -> ProviderAccel {
    let mut multi_requirements = vec![Vec::new(); n];
    let mut mandatory_rev = vec![Vec::new(); n];
    let mut multi_rev = vec![Vec::new(); n];
    let mut has_any_multi = false;

    for (parent_idx, reqs) in requirements.iter().enumerate() {
        let parent = PkgId::from_index(parent_idx);
        let mut parent_has_multi = false;
        for providers in reqs {
            if providers.len() == 1 {
                mandatory_rev[providers[0].index()].push(parent);
            } else if providers.len() > 1 {
                parent_has_multi = true;
                has_any_multi = true;
                multi_requirements[parent_idx].push(providers.clone());
            }
        }
        if parent_has_multi {
            // Collect multi-only providers for this parent after mandatory_rev is populated.
            for providers in &multi_requirements[parent_idx] {
                for &prov in providers {
                    let mlist = &mandatory_rev[prov.index()];
                    if mlist.last().copied() != Some(parent) {
                        multi_rev[prov.index()].push(parent);
                    }
                }
            }
        }
    }

    // Deduplicate mandatory_rev (a parent could list the same single-provider dep twice).
    for list in &mut mandatory_rev {
        list.dedup();
    }

    if has_any_multi {
        for (target_idx, mlist) in multi_rev.iter_mut().enumerate() {
            if !mlist.is_empty() {
                mlist.dedup();
                let mand = &mandatory_rev[target_idx];
                if !mand.is_empty() {
                    mlist.retain(|parent| mand.binary_search(parent).is_err());
                }
            }
        }
    }

    let is_single_blocked: Vec<bool> = mandatory_rev.iter().map(|list| !list.is_empty()).collect();
    let _ = hard_rev_deps;
    let (mand_off, mand_data) = flatten_csr(&mandatory_rev);
    let (multi_off, multi_data) = flatten_csr(&multi_rev);
    (
        mand_off,
        mand_data,
        multi_off,
        multi_data,
        multi_requirements,
        is_single_blocked,
    )
}

fn build_lookup_indices<'a>(
    sorted: &[&'a RawPackage],
) -> (
    HashMap<String, PkgId>,
    FastMap<&'a str, PkgId>,
    ProvidesIndex<'a>,
) {
    let mut name_to_id = HashMap::with_capacity(sorted.len());
    let mut fast_name_to_id: FastMap<&'a str, PkgId> =
        FastMap::with_capacity_and_hasher(sorted.len(), BuildHasherDefault::default());
    let mut provides_index: ProvidesIndex<'a> =
        FastMap::with_capacity_and_hasher(sorted.len() / 2, BuildHasherDefault::default());

    for (idx, pkg) in sorted.iter().enumerate() {
        let id = PkgId::from_index(idx);
        name_to_id.insert(pkg.name.clone(), id);
        fast_name_to_id.insert(pkg.name.as_str(), id);
        for raw_prov in &pkg.provides {
            let prov = parse_provision(raw_prov);
            if !prov.name.is_empty() {
                provides_index
                    .entry(prov.name)
                    .or_default()
                    .push((id, prov.version));
            }
        }
    }

    (name_to_id, fast_name_to_id, provides_index)
}

fn build_adjacency_lists(
    sorted: &[&RawPackage],
    name_to_id: &FastMap<&str, PkgId>,
    provides_index: &ProvidesIndex<'_>,
    requirements: &mut [Vec<Vec<PkgId>>],
    virtual_dependencies: &mut Vec<VirtualDependency>,
) -> AdjacencyQuad {
    let n = sorted.len();
    let mut hard_deps = vec![Vec::new(); n];
    let mut hard_rev_deps = vec![Vec::new(); n];
    let mut opt_deps = vec![Vec::new(); n];
    let mut opt_rev_deps = vec![Vec::new(); n];
    let mut providers_buf = Vec::with_capacity(8);

    for (idx, pkg) in sorted.iter().enumerate() {
        let source = PkgId::from_index(idx);
        if !pkg.depends.is_empty() {
            hard_deps[idx].reserve(pkg.depends.len());
            requirements[idx].reserve(pkg.depends.len());
        }

        for (kind, specs) in [
            (EdgeKind::Depends, &pkg.depends),
            (EdgeKind::Optdepends, &pkg.optdepends),
        ] {
            for raw in specs {
                let spec = match kind {
                    EdgeKind::Depends => raw.trim(),
                    EdgeKind::Optdepends => strip_optdep_description(raw),
                };
                let dep = parse_dep(spec, false);
                resolve_dependency_into(
                    source,
                    &dep,
                    sorted,
                    name_to_id,
                    provides_index,
                    &mut providers_buf,
                );
                if providers_buf.is_empty() {
                    continue;
                }
                if providers_buf.len() > 1 {
                    providers_buf.sort_unstable();
                    providers_buf.dedup();
                }
                if providers_buf
                    .iter()
                    .any(|id| sorted[id.index()].name != dep.name)
                {
                    virtual_dependencies.push(VirtualDependency {
                        source,
                        requirement: spec.to_owned(),
                        providers: providers_buf.clone(),
                        kind,
                    });
                }
                if kind == EdgeKind::Depends {
                    hard_deps[idx].extend_from_slice(&providers_buf);
                    requirements[idx].push(providers_buf.clone());
                } else {
                    opt_deps[idx].extend_from_slice(&providers_buf);
                }
            }
        }
        hard_deps[idx].sort_unstable();
        hard_deps[idx].dedup();
        for &target in &hard_deps[idx] {
            hard_rev_deps[target.index()].push(source);
        }

        if !opt_deps[idx].is_empty() {
            opt_deps[idx].sort_unstable();
            opt_deps[idx].dedup();
            let hard_slice = &hard_deps[idx];
            opt_deps[idx].retain(|target| hard_slice.binary_search(target).is_err());
            for &target in &opt_deps[idx] {
                opt_rev_deps[target.index()].push(source);
            }
        }
    }

    // `source` iterates in strictly ascending order 0..n and each node's forward lists are
    // deduplicated, so `hard_rev_deps` and `opt_rev_deps` are already strictly sorted and unique.
    (hard_deps, hard_rev_deps, opt_deps, opt_rev_deps)
}

fn build_nodes(
    sorted: &[&RawPackage],
    hard_rev_deps: &[Vec<PkgId>],
    opt_rev_deps: &[Vec<PkgId>],
    node_scc: &[u32],
    levels: &[u32],
) -> Vec<PackageNode> {
    sorted
        .iter()
        .enumerate()
        .map(|(idx, pkg)| PackageNode {
            id: PkgId::from_index(idx),
            name: pkg.name.clone(),
            version: pkg.version.clone(),
            desc: pkg.desc.clone(),
            repo: pkg.repo.clone(),
            reason: pkg.reason,
            is_orphan: pkg.reason == InstallReason::Dependency
                && hard_rev_deps[idx].is_empty()
                && opt_rev_deps[idx].is_empty(),
            size: pkg.size,
            groups: pkg.groups.clone(),
            provides: pkg.provides.clone(),
            install_date: pkg.install_date,
            scc_id: node_scc[idx],
            level: levels[idx],
        })
        .collect()
}

fn build_edges(
    hard_deps: &[Vec<PkgId>],
    opt_deps: &[Vec<PkgId>],
    node_scc: &[u32],
) -> Vec<GraphEdge> {
    let total_edges: usize = hard_deps.iter().map(Vec::len).sum::<usize>()
        + opt_deps.iter().map(Vec::len).sum::<usize>();
    let mut edges = Vec::with_capacity(total_edges);
    for idx in 0..hard_deps.len() {
        let source = PkgId::from_index(idx);
        let source_scc = node_scc[idx];
        for &target in &hard_deps[idx] {
            edges.push(GraphEdge {
                source,
                target,
                kind: EdgeKind::Depends,
                is_cycle: source_scc == node_scc[target.index()],
            });
        }
        for &target in &opt_deps[idx] {
            edges.push(GraphEdge {
                source,
                target,
                kind: EdgeKind::Optdepends,
                is_cycle: false,
            });
        }
    }
    edges
}

fn resolve_dependency_into(
    source: PkgId,
    dep: &crate::db::vercmp::DepConstraint<'_>,
    sorted: &[&RawPackage],
    name_to_id: &FastMap<&str, PkgId>,
    provides_index: &ProvidesIndex<'_>,
    out: &mut Vec<PkgId>,
) {
    out.clear();
    if dep.name.is_empty() {
        return;
    }

    if let Some(&target) = name_to_id.get(dep.name) {
        let pkg = sorted[target.index()];
        if satisfies_direct(&pkg.name, &pkg.version, dep) {
            if target == source {
                return;
            }
            out.push(target);
        }
    }

    if let Some(providers) = provides_index.get(dep.name) {
        for &(provider_id, prov_ver) in providers {
            let prov = crate::db::vercmp::Provision {
                name: dep.name,
                version: prov_ver,
            };
            if satisfies_provision(&prov, dep) {
                if provider_id == source {
                    out.clear();
                    return;
                }
                out.push(provider_id);
            }
        }
    }
}
