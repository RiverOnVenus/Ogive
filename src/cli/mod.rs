use std::io::{BufWriter, Write};
use std::path::PathBuf;
use std::process::ExitCode;

use clap::{Args, Parser, Subcommand, ValueEnum};
use serde::Serialize;

use crate::db::{self, DbLoadOptions, InstallReason};
use crate::graph::metrics::{
    PackageMetrics, compute_all, compute_cascade_for_ids, compute_exclusive_for_ids,
    compute_shared_only,
};
use crate::graph::whatif::{simulate_with_options, trace_explicit_paths};
use crate::graph::{Graph, PkgId};
use crate::server;
use crate::server::export::export_html;
use crate::server::snapshot::GraphSnapshot;

#[derive(Debug, Parser)]
#[command(
    name = "ogive",
    version,
    about = "Read-only Arch Linux pacman dependency graph, disk attribution, and removal simulator"
)]
pub struct Cli {
    #[arg(long, global = true, default_value = "/var/lib/pacman")]
    pub dbpath: PathBuf,

    #[arg(long, global = true, default_value = "/etc/pacman.conf")]
    pub config: PathBuf,

    #[arg(long, global = true, default_value_t = false)]
    pub no_sync: bool,

    #[arg(long, global = true, default_value_t = false)]
    pub json: bool,

    #[command(subcommand)]
    pub command: Commands,
}

#[derive(Debug, Subcommand)]
pub enum Commands {
    /// Start the local HTTP server with the embedded WebGL interface
    Serve(ServeArgs),
    /// Generate a self-contained offline HTML report
    Export(ExportArgs),
    /// List installed packages sorted by the selected size metric
    Size(SizeArgs),
    /// Trace shortest dependency paths from explicitly installed packages to PKG
    Why(WhyArgs),
    /// List dependency packages with no reverse dependents
    Orphans(OrphansArgs),
    /// Simulate removing one or more packages without modifying the system
    Whatif(WhatIfArgs),
}

#[derive(Debug, Args)]
pub struct ServeArgs {
    #[arg(long, default_value = "127.0.0.1")]
    pub host: String,

    #[arg(long, default_value_t = 8888)]
    pub port: u16,

    #[arg(long, default_value_t = false)]
    pub open: bool,
}

#[derive(Debug, Args)]
pub struct ExportArgs {
    #[arg(short, long)]
    pub output: PathBuf,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, ValueEnum)]
pub enum SizeMetric {
    Isize,
    Exclusive,
    Cssize,
    Csize,
    Shared,
}

impl SizeMetric {
    fn extract(self, metrics: &PackageMetrics) -> u64 {
        match self {
            Self::Isize => metrics.isize,
            Self::Exclusive => metrics.exclusive_size,
            Self::Cssize => metrics.cssize,
            Self::Csize => metrics.csize,
            Self::Shared => metrics.shared_apportioned_size,
        }
    }

    fn header(self) -> &'static str {
        match self {
            Self::Isize => "ISIZE",
            Self::Exclusive => "EXCLUSIVE",
            Self::Cssize => "CSSIZE",
            Self::Csize => "CSIZE",
            Self::Shared => "SHARED",
        }
    }
}

#[derive(Debug, Args)]
pub struct SizeArgs {
    #[arg(long, value_enum, default_value_t = SizeMetric::Exclusive)]
    pub by: SizeMetric,

    #[arg(long, default_value_t = 30)]
    pub top: usize,

    #[arg(long, default_value_t = false)]
    pub explicit_only: bool,

    #[arg(long)]
    pub repo: Option<String>,
}

#[derive(Debug, Args)]
pub struct WhyArgs {
    pub pkg: String,

    #[arg(long, default_value_t = false)]
    pub all: bool,

    #[arg(long, default_value_t = false)]
    pub include_opt: bool,
}

#[derive(Debug, Args)]
pub struct OrphansArgs {
    #[arg(long, hide = true, conflicts_with = "ignore_opt")]
    pub include_opt: bool,
    #[arg(long, help = "Include optional-only dependencies (pacman -Qdtt)")]
    pub ignore_opt: bool,
}

#[derive(Debug, Args)]
pub struct WhatIfArgs {
    #[arg(required = true)]
    pub pkgs: Vec<String>,

    #[arg(long, default_value_t = false)]
    pub cascade: bool,

    #[arg(long, help = "Include --nosave in the suggested removal command")]
    pub nosave: bool,
}

#[derive(Debug)]
pub enum CliError {
    Runtime(String),
    NotFound(String),
    BrokenPipe,
}

impl CliError {
    pub fn exit_code(&self) -> ExitCode {
        match self {
            Self::Runtime(_) => ExitCode::from(1),
            Self::NotFound(_) => ExitCode::from(2),
            Self::BrokenPipe => ExitCode::SUCCESS,
        }
    }

    pub fn message(&self) -> &str {
        match self {
            Self::Runtime(msg) | Self::NotFound(msg) => msg,
            Self::BrokenPipe => "",
        }
    }
}

pub fn run(cli: Cli) -> Result<(), CliError> {
    let options = DbLoadOptions {
        db_path: cli.dbpath,
        config_path: cli.config,
        load_sync: !cli.no_sync,
    };

    let mut stdout = BufWriter::new(std::io::stdout().lock());
    let mut stderr = std::io::stderr().lock();

    let res = match cli.command {
        Commands::Size(args) => run_size(&options, &args, cli.json, &mut stdout, &mut stderr),
        Commands::Why(args) => {
            // `why` neither filters by nor displays repository names, so skip sync archive scanning.
            let local_only = DbLoadOptions {
                load_sync: false,
                ..options
            };
            run_why(&local_only, &args, cli.json, &mut stdout, &mut stderr)
        }
        Commands::Orphans(args) => run_orphans(&options, &args, cli.json, &mut stdout, &mut stderr),
        Commands::Whatif(args) => {
            // `whatif` neither filters by nor displays repository names, so skip sync archive scanning.
            let local_only = DbLoadOptions {
                load_sync: false,
                ..options
            };
            run_whatif(&local_only, &args, cli.json, &mut stdout, &mut stderr)
        }
        Commands::Serve(args) => server::run_server(options, &args.host, args.port, args.open)
            .map_err(|err| CliError::Runtime(err.to_string())),
        Commands::Export(args) => run_export(&options, &args, &mut stderr),
    };

    if res.is_ok() {
        stdout.flush().map_err(|err| {
            if err.kind() == std::io::ErrorKind::BrokenPipe {
                CliError::BrokenPipe
            } else {
                CliError::Runtime(err.to_string())
            }
        })?;
    }
    res
}

fn run_export(
    options: &DbLoadOptions,
    args: &ExportArgs,
    stderr: &mut impl Write,
) -> Result<(), CliError> {
    let snapshot =
        GraphSnapshot::build(options).map_err(|err| CliError::Runtime(err.to_string()))?;
    for warning in &snapshot.payload.warnings {
        let _ = writeln!(stderr, "warning: {warning}");
    }
    export_html(&snapshot, &args.output).map_err(|err| CliError::Runtime(err.to_string()))?;
    let _ = writeln!(
        stderr,
        "exported {} packages to {}",
        snapshot.payload.summary.total_packages,
        args.output.display()
    );
    Ok(())
}

fn load_graph_only(
    options: &DbLoadOptions,
    stderr: &mut impl Write,
) -> Result<(Graph, Vec<String>), CliError> {
    let raw = db::load(options).map_err(|err| CliError::Runtime(err.to_string()))?;
    for warning in &raw.warnings {
        let _ = writeln!(stderr, "warning: {warning}");
    }
    let warnings = raw.warnings.clone();
    let graph = Graph::from_db(&raw);
    Ok((graph, warnings))
}

#[derive(Serialize)]
struct SizeJsonRow<'a> {
    name: &'a str,
    version: &'a str,
    repo: &'a str,
    reason: InstallReason,
    is_orphan: bool,
    metrics: PackageMetrics,
}

fn run_size(
    options: &DbLoadOptions,
    args: &SizeArgs,
    as_json: bool,
    stdout: &mut impl Write,
    stderr: &mut impl Write,
) -> Result<(), CliError> {
    let (graph, _) = load_graph_only(options, stderr)?;

    let mut indices: Vec<usize> = (0..graph.node_count())
        .filter(|&idx| {
            let node = &graph.nodes[idx];
            if args.explicit_only && node.reason != InstallReason::Explicit {
                return false;
            }
            if let Some(repo) = &args.repo
                && node.repo != *repo
            {
                return false;
            }
            true
        })
        .collect();

    if as_json {
        return write_size_json(&graph, &mut indices, args, stdout);
    }

    write_size_text(&graph, indices, args, stdout)
}

fn write_size_json(
    graph: &Graph,
    indices: &mut Vec<usize>,
    args: &SizeArgs,
    stdout: &mut impl Write,
) -> Result<(), CliError> {
    let metrics = compute_all(graph);
    indices.sort_by(|&a, &b| {
        let ma = args.by.extract(&metrics[a]);
        let mb = args.by.extract(&metrics[b]);
        mb.cmp(&ma).then_with(|| a.cmp(&b))
    });
    if args.top > 0 {
        indices.truncate(args.top);
    }
    let rows: Vec<SizeJsonRow<'_>> = indices
        .iter()
        .map(|&idx| {
            let node = &graph.nodes[idx];
            SizeJsonRow {
                name: &node.name,
                version: &node.version,
                repo: &node.repo,
                reason: node.reason,
                is_orphan: node.is_orphan,
                metrics: metrics[idx],
            }
        })
        .collect();
    write_json(stdout, &rows)
}

fn write_size_text(
    graph: &Graph,
    indices: Vec<usize>,
    args: &SizeArgs,
    stdout: &mut impl Write,
) -> Result<(), CliError> {
    // Text mode only needs the primary sort metric for filtered packages and `cssize` for the
    // final displayed rows.
    let ids: Vec<PkgId> = indices.iter().map(|&idx| PkgId::from_index(idx)).collect();
    let mut ranked: Vec<(usize, u64, Option<u64>)> = match args.by {
        SizeMetric::Isize => indices
            .iter()
            .map(|&idx| (idx, graph.nodes[idx].size, None))
            .collect(),
        SizeMetric::Exclusive => {
            let vals = compute_exclusive_for_ids(graph, &ids);
            indices
                .into_iter()
                .zip(vals)
                .map(|(idx, val)| (idx, val, None))
                .collect()
        }
        SizeMetric::Csize => {
            let vals = compute_cascade_for_ids(graph, &ids);
            indices
                .into_iter()
                .zip(vals)
                .map(|(idx, (casc_val, rec_val))| (idx, casc_val, Some(rec_val)))
                .collect()
        }
        SizeMetric::Cssize => {
            let vals = compute_cascade_for_ids(graph, &ids);
            indices
                .into_iter()
                .zip(vals)
                .map(|(idx, (_, rec_val))| (idx, rec_val, Some(rec_val)))
                .collect()
        }
        SizeMetric::Shared => {
            let shared = compute_shared_only(graph);
            indices
                .into_iter()
                .map(|idx| (idx, shared[idx], None))
                .collect()
        }
    };

    ranked.sort_unstable_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.cmp(&b.0)));
    if args.top > 0 {
        ranked.truncate(args.top);
    }

    let missing_cssize_ids: Vec<PkgId> = ranked
        .iter()
        .filter(|entry| entry.2.is_none())
        .map(|entry| PkgId::from_index(entry.0))
        .collect();
    let computed_cssize = if missing_cssize_ids.is_empty() {
        Vec::new()
    } else {
        compute_cascade_for_ids(graph, &missing_cssize_ids)
    };
    let mut cssize_iter = computed_cssize.into_iter();

    let primary_header = args.by.header();
    write_line(
        stdout,
        &format!(
            "{:<30} {:<16} {:<10} {:>11} {:>11} {:>11}",
            "PACKAGE", "REPO", "REASON", primary_header, "ISIZE", "CSSIZE"
        ),
    )?;

    for (idx, primary, maybe_cssize) in ranked {
        let node = &graph.nodes[idx];
        let cssize = maybe_cssize.unwrap_or_else(|| cssize_iter.next().map_or(0, |(_, cs)| cs));
        let reason_str = match node.reason {
            InstallReason::Explicit => "explicit",
            InstallReason::Dependency => "dependency",
        };
        write_line(
            stdout,
            &format!(
                "{:<30} {:<16} {:<10} {:>11} {:>11} {:>11}",
                node.name,
                node.repo,
                reason_str,
                format_bytes(primary),
                format_bytes(node.size),
                format_bytes(cssize),
            ),
        )?;
    }

    Ok(())
}

#[derive(Serialize)]
struct WhyJsonOutput<'a> {
    target: &'a str,
    target_id: PkgId,
    is_explicit: bool,
    paths: Vec<Vec<&'a str>>,
}

fn run_why(
    options: &DbLoadOptions,
    args: &WhyArgs,
    as_json: bool,
    stdout: &mut impl Write,
    stderr: &mut impl Write,
) -> Result<(), CliError> {
    let (graph, _) = load_graph_only(options, stderr)?;
    let target_id = graph
        .lookup(&args.pkg)
        .ok_or_else(|| CliError::NotFound(format!("package '{}' is not installed", args.pkg)))?;

    let limit = (!args.all).then_some(10);
    let trace = trace_explicit_paths(&graph, target_id, args.include_opt, limit);
    let target_name = &graph.nodes[target_id.index()].name;

    if as_json {
        let named_paths: Vec<Vec<&str>> = trace
            .paths
            .iter()
            .map(|path| {
                path.iter()
                    .map(|id| graph.nodes[id.index()].name.as_str())
                    .collect()
            })
            .collect();
        let output = WhyJsonOutput {
            target: target_name,
            target_id,
            is_explicit: trace.is_explicit,
            paths: named_paths,
        };
        write_json(stdout, &output)?;
        return Ok(());
    }

    let status = if trace.is_explicit {
        "explicit"
    } else {
        "dependency"
    };
    write_line(stdout, &format!("{target_name} ({status})"))?;
    if trace.paths.is_empty() {
        if trace.is_explicit {
            write_line(
                stdout,
                "  installed explicitly; no other explicit package depends on it",
            )?;
        } else {
            write_line(
                stdout,
                "  no matching path from an explicitly installed package",
            )?;
        }
        return Ok(());
    }

    for path in &trace.paths {
        let chain: Vec<&str> = path
            .iter()
            .map(|id| graph.nodes[id.index()].name.as_str())
            .collect();
        write_line(stdout, &format!("  {}", chain.join(" -> ")))?;
    }

    Ok(())
}

#[derive(Serialize)]
struct OrphanJsonRow<'a> {
    name: &'a str,
    version: &'a str,
    repo: &'a str,
    isize: u64,
    exclusive_size: u64,
    desc: &'a str,
}

fn run_orphans(
    options: &DbLoadOptions,
    args: &OrphansArgs,
    as_json: bool,
    stdout: &mut impl Write,
    stderr: &mut impl Write,
) -> Result<(), CliError> {
    let (graph, _) = load_graph_only(options, stderr)?;

    let orphan_ids: Vec<PkgId> = graph
        .nodes
        .iter()
        .filter(|node| graph.is_orphan(node.id, !args.ignore_opt))
        .map(|node| node.id)
        .collect();

    let excl_sizes = compute_exclusive_for_ids(&graph, &orphan_ids);
    let mut ranked: Vec<(PkgId, u64)> = orphan_ids.into_iter().zip(excl_sizes).collect();

    ranked.sort_unstable_by(|&(a, ea), &(b, eb)| eb.cmp(&ea).then_with(|| a.cmp(&b)));

    if as_json {
        let rows: Vec<OrphanJsonRow<'_>> = ranked
            .iter()
            .map(|&(id, exclusive_size)| {
                let node = &graph.nodes[id.index()];
                OrphanJsonRow {
                    name: &node.name,
                    version: &node.version,
                    repo: &node.repo,
                    isize: node.size,
                    exclusive_size,
                    desc: &node.desc,
                }
            })
            .collect();
        write_json(stdout, &rows)?;
        return Ok(());
    }

    if ranked.is_empty() {
        write_line(stdout, "no orphan packages found")?;
        return Ok(());
    }

    write_line(
        stdout,
        &format!(
            "{:<30} {:<16} {:>11} {:>11}",
            "PACKAGE", "REPO", "ISIZE", "EXCLUSIVE"
        ),
    )?;
    for (id, exclusive_size) in ranked {
        let node = &graph.nodes[id.index()];
        write_line(
            stdout,
            &format!(
                "{:<30} {:<16} {:>11} {:>11}",
                node.name,
                node.repo,
                format_bytes(node.size),
                format_bytes(exclusive_size),
            ),
        )?;
    }

    Ok(())
}

#[derive(Serialize)]
struct WhatIfBlockedDepJson<'a> {
    pkg: &'a str,
    blocked_by: Vec<&'a str>,
}

#[derive(Serialize)]
struct WhatIfJsonOutput<'a> {
    targets: Vec<&'a str>,
    cascade: bool,
    cascade_removed: Vec<&'a str>,
    reclaimed_deps: Vec<&'a str>,
    blocked_deps: Vec<WhatIfBlockedDepJson<'a>>,
    blocked_targets: Vec<&'a str>,
    total_reclaim_bytes: u64,
    suggested_command: String,
}

fn run_whatif(
    options: &DbLoadOptions,
    args: &WhatIfArgs,
    as_json: bool,
    stdout: &mut impl Write,
    stderr: &mut impl Write,
) -> Result<(), CliError> {
    let (graph, _) = load_graph_only(options, stderr)?;
    let mut target_ids = Vec::with_capacity(args.pkgs.len());
    for name in &args.pkgs {
        let id = graph
            .lookup(name)
            .ok_or_else(|| CliError::NotFound(format!("package '{name}' is not installed")))?;
        target_ids.push(id);
    }

    let result = simulate_with_options(&graph, &target_ids, args.cascade, args.nosave);
    let name_of = |id: PkgId| graph.nodes[id.index()].name.as_str();

    if as_json {
        let out = WhatIfJsonOutput {
            targets: result.targets.iter().copied().map(name_of).collect(),
            cascade: args.cascade,
            cascade_removed: result
                .cascade_removed
                .iter()
                .copied()
                .map(name_of)
                .collect(),
            reclaimed_deps: result.reclaimed_deps.iter().copied().map(name_of).collect(),
            blocked_deps: result
                .blocked_deps
                .iter()
                .map(|entry| WhatIfBlockedDepJson {
                    pkg: name_of(entry.pkg),
                    blocked_by: entry.blocked_by.iter().copied().map(name_of).collect(),
                })
                .collect(),
            blocked_targets: result
                .blocked_targets
                .iter()
                .copied()
                .map(name_of)
                .collect(),
            total_reclaim_bytes: result.total_reclaim_bytes,
            suggested_command: result.suggested_command,
        };
        write_json(stdout, &out)?;
        return Ok(());
    }

    render_whatif_text(&graph, &result, stdout)
}

fn render_whatif_text(
    graph: &Graph,
    result: &crate::graph::whatif::WhatIfResult,
    stdout: &mut impl Write,
) -> Result<(), CliError> {
    let join_names = |ids: &[PkgId]| -> String {
        ids.iter()
            .map(|id| graph.nodes[id.index()].name.as_str())
            .collect::<Vec<_>>()
            .join(", ")
    };

    write_line(stdout, &format!("Targets: {}", join_names(&result.targets)))?;

    if !result.blocked_targets.is_empty() {
        write_line(
            stdout,
            &format!(
                "Blocked targets (use --cascade to force): {}",
                join_names(&result.blocked_targets)
            ),
        )?;
    }

    if !result.cascade_removed.is_empty() {
        write_line(
            stdout,
            &format!(
                "Cascade removed ({}): {}",
                result.cascade_removed.len(),
                join_names(&result.cascade_removed)
            ),
        )?;
    }

    write_line(
        stdout,
        &format!(
            "Reclaimed dependencies ({}): {}",
            result.reclaimed_deps.len(),
            if result.reclaimed_deps.is_empty() {
                "none".to_owned()
            } else {
                join_names(&result.reclaimed_deps)
            }
        ),
    )?;

    if !result.blocked_deps.is_empty() {
        write_line(
            stdout,
            &format!("Blocked dependencies ({}):", result.blocked_deps.len()),
        )?;
        for entry in &result.blocked_deps {
            let blockers = if entry.blocked_by.is_empty() {
                "explicit".to_owned()
            } else if entry.blocked_by.len() > 8 {
                let preview = join_names(&entry.blocked_by[..8]);
                format!("{preview} (+{} more)", entry.blocked_by.len() - 8)
            } else {
                join_names(&entry.blocked_by)
            };
            write_line(
                stdout,
                &format!(
                    "  {} (kept by: {blockers})",
                    graph.nodes[entry.pkg.index()].name
                ),
            )?;
        }
    }

    write_line(
        stdout,
        &format!(
            "Total reclaimable: {} ({} bytes)",
            format_bytes(result.total_reclaim_bytes),
            result.total_reclaim_bytes
        ),
    )?;
    if !result.suggested_command.is_empty() {
        write_line(stdout, &format!("Command: {}", result.suggested_command))?;
    }

    Ok(())
}

#[allow(clippy::cast_precision_loss)]
pub fn format_bytes(bytes: u64) -> String {
    const KIB: f64 = 1024.0;
    const MIB: f64 = 1024.0 * 1024.0;
    const GIB: f64 = 1024.0 * 1024.0 * 1024.0;

    let val = bytes as f64;
    if val >= GIB {
        format!("{:.2} GiB", val / GIB)
    } else if val >= MIB {
        format!("{:.2} MiB", val / MIB)
    } else if val >= KIB {
        format!("{:.1} KiB", val / KIB)
    } else {
        format!("{bytes} B")
    }
}

fn write_json(stdout: &mut impl Write, value: &impl Serialize) -> Result<(), CliError> {
    let encoded =
        serde_json::to_string_pretty(value).map_err(|err| CliError::Runtime(err.to_string()))?;
    write_line(stdout, &encoded)
}

fn write_line(stdout: &mut impl Write, line: &str) -> Result<(), CliError> {
    writeln!(stdout, "{line}").map_err(|err| {
        if err.kind() == std::io::ErrorKind::BrokenPipe {
            CliError::BrokenPipe
        } else {
            CliError::Runtime(err.to_string())
        }
    })
}
