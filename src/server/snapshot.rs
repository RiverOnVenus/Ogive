use std::collections::BTreeMap;
use std::sync::Arc;
use std::time::{Instant, SystemTime, UNIX_EPOCH};

use serde::{Deserialize, Serialize};

use crate::db::sync::SyncRepoCache;
use crate::db::{self, DbError, DbLoadOptions, InstallReason};
use crate::graph::layout::{NodeLayout, compute_layouts};
use crate::graph::metrics::{PackageMetrics, compute_all};
use crate::graph::{Graph, GraphEdge, PkgId, VirtualDependency};

pub const SCHEMA_VERSION: u32 = 2;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RepoSummary {
    pub name: String,
    pub count: usize,
    pub installed_bytes: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct GraphSummary {
    pub total_packages: usize,
    pub explicit_packages: usize,
    pub dependency_packages: usize,
    pub orphan_packages: usize,
    pub total_installed_bytes: u64,
    pub repos: Vec<RepoSummary>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ApiNode {
    pub id: PkgId,
    pub name: String,
    pub version: String,
    pub desc: String,
    pub repo: String,
    pub reason: InstallReason,
    pub is_orphan: bool,
    pub level: u32,
    pub scc_id: u32,
    pub groups: Vec<String>,
    pub provides: Vec<String>,
    pub install_date: Option<i64>,
    pub metrics: PackageMetrics,
    pub layout: NodeLayout,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct GraphApiPayload {
    pub schema_version: u32,
    pub snapshot_id: String,
    pub requirements: Vec<Vec<Vec<PkgId>>>,
    pub virtual_dependencies: Vec<VirtualDependency>,
    pub generated_at_unix: u64,
    pub db_path: String,
    pub warnings: Vec<String>,
    pub summary: GraphSummary,
    pub nodes: Vec<ApiNode>,
    pub edges: Vec<GraphEdge>,
}

#[derive(Debug, Clone)]
pub struct GraphSnapshot {
    pub local_mtime: SystemTime,
    pub graph: Graph,
    pub metrics: Vec<PackageMetrics>,
    pub payload: GraphApiPayload,
    pub pre_serialized_json: Arc<[u8]>,
    pub build_ms: u64,
}

impl GraphSnapshot {
    pub fn build(options: &DbLoadOptions) -> Result<Self, DbError> {
        Self::build_with_sync_cache(options, None)
    }

    pub(crate) fn build_with_sync_cache(
        options: &DbLoadOptions,
        sync_cache: Option<&mut SyncRepoCache>,
    ) -> Result<Self, DbError> {
        let start = Instant::now();
        let raw = db::load_with_sync_cache(options, sync_cache)?;
        let local_mtime = raw.local_mtime;
        let warnings = raw.warnings.clone();
        let db_path = raw.db_path.to_string_lossy().into_owned();

        let graph = Graph::from_db(&raw);
        let (metrics, layouts) = rayon::join(|| compute_all(&graph), || compute_layouts(&graph));

        let summary = build_summary(&graph);
        let nodes = graph
            .nodes
            .iter()
            .enumerate()
            .map(|(idx, node)| ApiNode {
                id: node.id,
                name: node.name.clone(),
                version: node.version.clone(),
                desc: node.desc.clone(),
                repo: node.repo.clone(),
                reason: node.reason,
                is_orphan: node.is_orphan,
                level: node.level,
                scc_id: node.scc_id,
                groups: node.groups.clone(),
                provides: node.provides.clone(),
                install_date: node.install_date,
                metrics: metrics[idx],
                layout: layouts[idx],
            })
            .collect();

        let generated = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default();

        let payload = GraphApiPayload {
            schema_version: SCHEMA_VERSION,
            snapshot_id: format!("{:x}-{:x}", std::process::id(), generated.as_nanos()),
            requirements: graph.requirements.clone(),
            virtual_dependencies: graph.virtual_dependencies.clone(),
            generated_at_unix: generated.as_secs(),
            db_path,
            warnings,
            summary,
            nodes,
            edges: graph.edges.clone(),
        };

        let mut json_bytes = Vec::with_capacity(graph.node_count().saturating_mul(1100).max(1024));
        if serde_json::to_writer(&mut json_bytes, &payload).is_err() {
            json_bytes.clear();
            json_bytes.extend_from_slice(b"{}");
        }
        let build_ms = u64::try_from(start.elapsed().as_millis()).unwrap_or(u64::MAX);

        Ok(Self {
            local_mtime,
            graph,
            metrics,
            payload,
            pre_serialized_json: Arc::from(json_bytes),
            build_ms,
        })
    }
}

fn build_summary(graph: &Graph) -> GraphSummary {
    let mut explicit_packages = 0usize;
    let mut dependency_packages = 0usize;
    let mut orphan_packages = 0usize;
    let mut total_installed_bytes = 0u64;
    let mut repo_acc: BTreeMap<&str, (usize, u64)> = BTreeMap::new();

    for node in &graph.nodes {
        match node.reason {
            InstallReason::Explicit => explicit_packages += 1,
            InstallReason::Dependency => dependency_packages += 1,
        }
        if node.is_orphan {
            orphan_packages += 1;
        }
        total_installed_bytes = total_installed_bytes.saturating_add(node.size);
        let entry = repo_acc.entry(node.repo.as_str()).or_insert((0, 0));
        entry.0 += 1;
        entry.1 = entry.1.saturating_add(node.size);
    }

    let mut repos: Vec<RepoSummary> = repo_acc
        .into_iter()
        .map(|(name, (count, installed_bytes))| RepoSummary {
            name: name.to_owned(),
            count,
            installed_bytes,
        })
        .collect();
    repos.sort_by(|a, b| b.count.cmp(&a.count).then_with(|| a.name.cmp(&b.name)));

    GraphSummary {
        total_packages: graph.node_count(),
        explicit_packages,
        dependency_packages,
        orphan_packages,
        total_installed_bytes,
        repos,
    }
}
