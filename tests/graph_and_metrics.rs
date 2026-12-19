#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::collections::HashSet;
use std::path::PathBuf;
use std::time::SystemTime;

use ogive::db::{InstallReason, RawDatabase, RawPackage};
use ogive::graph::layout::compute_layouts;
use ogive::graph::metrics::compute_all;
use ogive::graph::whatif::{simulate, trace_explicit_paths};
use ogive::graph::{EdgeKind, Graph};

fn make_pkg(
    name: &str,
    size: u64,
    reason: InstallReason,
    depends: &[&str],
    optdepends: &[&str],
    provides: &[&str],
) -> RawPackage {
    RawPackage {
        name: name.to_owned(),
        version: "1.0-1".to_owned(),
        desc: format!("Package {name}"),
        size,
        reason,
        install_date: Some(1_700_000_000),
        groups: Vec::new(),
        depends: depends.iter().map(|s| (*s).to_owned()).collect(),
        optdepends: optdepends.iter().map(|s| (*s).to_owned()).collect(),
        provides: provides.iter().map(|s| (*s).to_owned()).collect(),
        repo: "extra".to_owned(),
    }
}

fn make_db(packages: Vec<RawPackage>) -> RawDatabase {
    RawDatabase {
        db_path: PathBuf::from("/synthetic"),
        local_mtime: SystemTime::UNIX_EPOCH,
        packages,
        warnings: Vec::new(),
    }
}

#[test]
fn virtual_optional_requirements_preserve_epoch_and_do_not_add_hard_edges() {
    let graph = Graph::from_db(&make_db(vec![
        make_pkg(
            "app",
            100,
            InstallReason::Explicit,
            &[],
            &["backend>=1:2: optional renderer"],
            &[],
        ),
        make_pkg(
            "driver",
            50,
            InstallReason::Dependency,
            &[],
            &[],
            &["backend=1:3"],
        ),
    ]));
    let dependency = &graph.virtual_dependencies[0];
    assert_eq!(dependency.kind, EdgeKind::Optdepends);
    assert_eq!(dependency.requirement, "backend>=1:2");
    assert_eq!(dependency.providers, graph.opt_deps[0]);
    assert_eq!(
        graph.requirements[0],
        Vec::<Vec<ogive::graph::PkgId>>::new()
    );
    assert_eq!(graph.hard_deps[0], Vec::<ogive::graph::PkgId>::new());
}

#[test]
fn removal_requires_losing_every_matching_provider() {
    #[derive(serde::Deserialize)]
    struct Case {
        version: String,
        providers: Vec<ogive::graph::PkgId>,
        targets: Vec<ogive::graph::PkgId>,
        cascade: bool,
        bytes: u64,
    }
    let cases: Vec<Case> = serde_json::from_str(include_str!("fixtures/providers.json")).unwrap();
    for case in cases {
        let graph = Graph::from_db(&make_db(vec![
            make_pkg(
                "app",
                10240,
                InstallReason::Explicit,
                &["virtual-sh>=5.0"],
                &[],
                &[],
            ),
            make_pkg(
                "bash-lite",
                2048,
                InstallReason::Dependency,
                &[],
                &[],
                &["virtual-sh=5.2"],
            ),
            make_pkg(
                "other",
                1024,
                InstallReason::Explicit,
                &[],
                &[],
                &[&format!("virtual-sh={}", case.version)],
            ),
        ]));
        assert_eq!(graph.virtual_dependencies[0].providers, case.providers);
        assert_eq!(graph.requirements[0], [case.providers]);
        let result = simulate(&graph, &case.targets, case.cascade);
        assert_eq!(result.total_reclaim_bytes, case.bytes);
        if case.targets.len() == 1 {
            let metrics = compute_all(&graph)[1];
            assert_eq!(
                if case.cascade {
                    metrics.cssize
                } else {
                    metrics.exclusive_size
                },
                case.bytes
            );
            assert_eq!(metrics.csize, metrics.cssize);
        }
    }
}

#[test]
fn empty_and_single_node_graphs() {
    let empty_graph = Graph::from_db(&make_db(Vec::new()));
    assert_eq!(empty_graph.node_count(), 0);
    assert_eq!(
        compute_all(&empty_graph),
        Vec::<ogive::graph::metrics::PackageMetrics>::new()
    );

    let single_db = make_db(vec![make_pkg(
        "solo",
        1024,
        InstallReason::Explicit,
        &[],
        &[],
        &[],
    )]);
    let single_graph = Graph::from_db(&single_db);
    assert_eq!(single_graph.node_count(), 1);
    assert_eq!(single_graph.nodes[0].level, 0);
    assert!(!single_graph.nodes[0].is_orphan);

    let m = compute_all(&single_graph);
    assert_eq!(m[0].isize, 1024);
    assert_eq!(m[0].csize, 1024);
    assert_eq!(m[0].cssize, 1024);
    assert_eq!(m[0].exclusive_size, 1024);
    assert_eq!(m[0].shared_apportioned_size, 1024);
}

#[test]
fn cycles_two_and_three_nodes_scc_levels_and_safe_traversals() {
    // 2-cycle: cyc2-a <-> cyc2-b (both deps)
    // 3-cycle: cyc3-a -> cyc3-b -> cyc3-c -> cyc3-a (all deps)
    // explicit app -> cyc2-a -> cyc3-a -> base-leaf
    // standalone explicit tool (level 0)
    let db = make_db(vec![
        make_pkg("app", 100, InstallReason::Explicit, &["cyc2-a"], &[], &[]),
        make_pkg(
            "cyc2-a",
            200,
            InstallReason::Dependency,
            &["cyc2-b", "cyc3-a"],
            &[],
            &[],
        ),
        make_pkg(
            "cyc2-b",
            300,
            InstallReason::Dependency,
            &["cyc2-a"],
            &[],
            &[],
        ),
        make_pkg(
            "cyc3-a",
            400,
            InstallReason::Dependency,
            &["cyc3-b", "base-leaf"],
            &[],
            &[],
        ),
        make_pkg(
            "cyc3-b",
            500,
            InstallReason::Dependency,
            &["cyc3-c"],
            &[],
            &[],
        ),
        make_pkg(
            "cyc3-c",
            600,
            InstallReason::Dependency,
            &["cyc3-a"],
            &[],
            &[],
        ),
        make_pkg("base-leaf", 700, InstallReason::Dependency, &[], &[], &[]),
        make_pkg("standalone", 50, InstallReason::Explicit, &[], &[], &[]),
    ]);

    let g = Graph::from_db(&db);

    let id = |name: &str| g.lookup(name).expect("pkg exists");
    let node = |name: &str| &g.nodes[id(name).index()];

    // Verify SCC membership.
    assert_eq!(node("cyc2-a").scc_id, node("cyc2-b").scc_id);
    assert_eq!(node("cyc3-a").scc_id, node("cyc3-b").scc_id);
    assert_eq!(node("cyc3-b").scc_id, node("cyc3-c").scc_id);
    assert_ne!(node("cyc2-a").scc_id, node("cyc3-a").scc_id);

    // Verify cycle edge flags.
    let cycle_edges: HashSet<(&str, &str)> = g
        .edges
        .iter()
        .filter(|e| e.is_cycle)
        .map(|e| {
            (
                g.nodes[e.source.index()].name.as_str(),
                g.nodes[e.target.index()].name.as_str(),
            )
        })
        .collect();
    assert!(cycle_edges.contains(&("cyc2-a", "cyc2-b")));
    assert!(cycle_edges.contains(&("cyc2-b", "cyc2-a")));
    assert!(cycle_edges.contains(&("cyc3-a", "cyc3-b")));
    assert!(cycle_edges.contains(&("cyc3-b", "cyc3-c")));
    assert!(cycle_edges.contains(&("cyc3-c", "cyc3-a")));
    assert!(!cycle_edges.contains(&("app", "cyc2-a")));
    assert!(!cycle_edges.contains(&("cyc2-a", "cyc3-a")));

    // Verify condensation DAG levels: standalone=0, base-leaf=1, cyc3=2, cyc2=3, app=4.
    assert_eq!(node("standalone").level, 0);
    assert_eq!(node("base-leaf").level, 1);
    assert_eq!(node("cyc3-a").level, 2);
    assert_eq!(node("cyc3-c").level, 2);
    assert_eq!(node("cyc2-a").level, 3);
    assert_eq!(node("app").level, 4);

    // Verify metrics terminate cleanly on cycles.
    let metrics = compute_all(&g);
    let leaf_m = metrics[id("base-leaf").index()];
    // Cascade from base-leaf removes base-leaf + cyc3 (3) + cyc2 (2) + app = 2800.
    assert_eq!(leaf_m.csize, 100 + 200 + 300 + 400 + 500 + 600 + 700);
    assert_eq!(leaf_m.cssize, 2800);
    assert_eq!(leaf_m.exclusive_size, 0);

    // Trace from explicit packages to base-leaf must terminate and start at app.
    let trace = trace_explicit_paths(&g, id("base-leaf"), false, None);
    assert!(!trace.is_explicit);
    assert_eq!(trace.paths.len(), 1);
    assert_eq!(
        trace.paths[0],
        vec![id("app"), id("cyc2-a"), id("cyc3-a"), id("base-leaf")]
    );
}

#[test]
fn diamond_metrics_and_shared_apportioned_conservation() {
    // Explicit app-1 (1000) -> only-1 (500), shared-lib (900)
    // Explicit app-2 (2000) -> only-2 (600), shared-lib (900)
    // Explicit app-3 (3000) -> shared-lib (900)
    // shared-lib (900) -> deep-common (1000)
    // orphan-dep (250) -> deep-common (1000) [not reachable from any explicit!]
    let db = make_db(vec![
        make_pkg(
            "app-1",
            1000,
            InstallReason::Explicit,
            &["only-1", "shared-lib"],
            &[],
            &[],
        ),
        make_pkg(
            "app-2",
            2000,
            InstallReason::Explicit,
            &["only-2", "shared-lib"],
            &[],
            &[],
        ),
        make_pkg(
            "app-3",
            3000,
            InstallReason::Explicit,
            &["shared-lib"],
            &[],
            &[],
        ),
        make_pkg("only-1", 500, InstallReason::Dependency, &[], &[], &[]),
        make_pkg("only-2", 600, InstallReason::Dependency, &[], &[], &[]),
        make_pkg(
            "shared-lib",
            900,
            InstallReason::Dependency,
            &["deep-common"],
            &[],
            &[],
        ),
        make_pkg(
            "deep-common",
            1000,
            InstallReason::Dependency,
            &[],
            &[],
            &[],
        ),
        make_pkg(
            "orphan-dep",
            250,
            InstallReason::Dependency,
            &["deep-common"],
            &[],
            &[],
        ),
    ]);

    let g = Graph::from_db(&db);
    let m = compute_all(&g);
    let id = |name: &str| g.lookup(name).expect("pkg");

    // exclusive_size: app-1 owns only-1 (1000 + 500), NOT shared-lib.
    assert_eq!(m[id("app-1").index()].exclusive_size, 1500);
    assert_eq!(m[id("app-2").index()].exclusive_size, 2600);
    assert_eq!(m[id("app-3").index()].exclusive_size, 3000);
    assert_eq!(m[id("shared-lib").index()].exclusive_size, 0);
    assert_eq!(m[id("orphan-dep").index()].exclusive_size, 250);

    // csize & cssize for shared-lib: removing shared-lib cascades to app-1, app-2, app-3
    // and reclaims only-1, only-2 (deep-common stays held by orphan-dep!).
    assert_eq!(m[id("shared-lib").index()].csize, 900 + 1000 + 2000 + 3000);
    assert_eq!(
        m[id("shared-lib").index()].cssize,
        900 + 1000 + 2000 + 3000 + 500 + 600
    );

    // shared_apportioned_size:
    // shared-lib (900) split 3 ways = 300 each; deep-common (1000) split 3 ways = 333.33 each.
    // app-1 = 1000 + 500 + 300 + 333.33 = 2133
    // app-2 = 2000 + 600 + 300 + 333.33 = 3233
    // app-3 = 3000 + 300 + 333.33 = 3633
    assert_eq!(m[id("app-1").index()].shared_apportioned_size, 2133);
    assert_eq!(m[id("app-2").index()].shared_apportioned_size, 3233);
    assert_eq!(m[id("app-3").index()].shared_apportioned_size, 3633);
    assert_eq!(m[id("shared-lib").index()].shared_apportioned_size, 0);
    assert_eq!(m[id("orphan-dep").index()].shared_apportioned_size, 0);

    // Conservation invariant: sum of shared_apportioned_size across all explicit packages
    // equals total size of explicit + reachable dependency packages (excluding orphan-dep) within <= N.
    let apportioned_sum: u64 = m.iter().map(|pm| pm.shared_apportioned_size).sum();
    let expected_reachable_total: u64 = 1000 + 2000 + 3000 + 500 + 600 + 900 + 1000;
    let diff = apportioned_sum.abs_diff(expected_reachable_total);
    assert!(
        diff <= g.node_count() as u64,
        "conservation diff {diff} exceeded N={}",
        g.node_count()
    );

    // Parity between metrics and whatif single-package simulations.
    for node in &g.nodes {
        let sim_no_cascade = simulate(&g, &[node.id], false);
        assert_eq!(
            sim_no_cascade.total_reclaim_bytes,
            m[node.id.index()].exclusive_size,
            "exclusive_size mismatch for {}",
            node.name
        );

        let sim_cascade = simulate(&g, &[node.id], true);
        assert_eq!(
            sim_cascade.total_reclaim_bytes,
            m[node.id.index()].cssize,
            "cssize mismatch for {}",
            node.name
        );
    }
}

#[test]
fn whatif_blocked_targets_shared_blockers_and_optdepends_orphans() {
    let db = make_db(vec![
        make_pkg(
            "app-a",
            1000,
            InstallReason::Explicit,
            &["lib-a", "lib-shared"],
            &["opt-helper: optional helper"],
            &[],
        ),
        make_pkg(
            "app-b",
            2000,
            InstallReason::Explicit,
            &["lib-shared"],
            &[],
            &[],
        ),
        make_pkg("lib-a", 300, InstallReason::Dependency, &[], &[], &[]),
        make_pkg("lib-shared", 400, InstallReason::Dependency, &[], &[], &[]),
        make_pkg("opt-helper", 150, InstallReason::Dependency, &[], &[], &[]),
        make_pkg("true-orphan", 100, InstallReason::Dependency, &[], &[], &[]),
    ]);

    let g = Graph::from_db(&db);
    let id = |name: &str| g.lookup(name).expect("pkg");

    // Optdepends orphan distinction:
    // - opt-helper has 0 hard rev_deps, 1 opt rev_dep -> orphan under -Qdtt (include_opt=false),
    //   NOT orphan under -Qdt (include_opt=true).
    assert!(g.is_orphan(id("opt-helper"), false));
    assert!(!g.is_orphan(id("opt-helper"), true));
    assert!(!g.nodes[id("opt-helper").index()].is_orphan);
    assert!(g.nodes[id("true-orphan").index()].is_orphan);
    assert!(g.is_orphan(id("true-orphan"), false));
    assert!(g.is_orphan(id("true-orphan"), true));
    assert!(g.edges.iter().any(|e| {
        e.source == id("app-a") && e.target == id("opt-helper") && e.kind == EdgeKind::Optdepends
    }));

    // Single-target non-cascade removal of app-a reclaims lib-a, blocked on lib-shared by app-b.
    let res_a = simulate(&g, &[id("app-a")], false);
    assert_eq!(res_a.blocked_targets, Vec::new());
    assert_eq!(res_a.reclaimed_deps, vec![id("lib-a")]);
    assert_eq!(res_a.blocked_deps.len(), 1);
    assert_eq!(res_a.blocked_deps[0].pkg, id("lib-shared"));
    assert_eq!(res_a.blocked_deps[0].blocked_by, vec![id("app-b")]);
    assert_eq!(res_a.total_reclaim_bytes, 1300);
    assert_eq!(res_a.suggested_command, "pacman -Rs app-a");

    // Multi-target removal of app-a + app-b unlocks lib-shared!
    let res_ab = simulate(&g, &[id("app-a"), id("app-b")], false);
    assert_eq!(res_ab.blocked_targets, Vec::<ogive::graph::PkgId>::new());
    assert_eq!(
        res_ab.blocked_deps,
        Vec::<ogive::graph::whatif::BlockedDep>::new()
    );
    assert_eq!(res_ab.reclaimed_deps, vec![id("lib-a"), id("lib-shared")]);
    assert_eq!(res_ab.total_reclaim_bytes, 1000 + 2000 + 300 + 400);
    assert_eq!(res_ab.suggested_command, "pacman -Rs app-a app-b");

    // Non-cascade removal of lib-shared alone is blocked.
    let res_blocked = simulate(&g, &[id("lib-shared")], false);
    assert_eq!(res_blocked.blocked_targets, vec![id("lib-shared")]);
    assert_eq!(res_blocked.total_reclaim_bytes, 0);
    assert_eq!(res_blocked.suggested_command, "");

    // Cascade removal of lib-shared removes app-a, app-b, and reclaims lib-a.
    let res_cascade = simulate(&g, &[id("lib-shared")], true);
    assert_eq!(
        res_cascade.blocked_targets,
        Vec::<ogive::graph::PkgId>::new()
    );
    assert_eq!(res_cascade.cascade_removed, vec![id("app-a"), id("app-b")]);
    assert_eq!(res_cascade.reclaimed_deps, vec![id("lib-a")]);
    assert_eq!(res_cascade.total_reclaim_bytes, 1000 + 2000 + 300 + 400);
    assert_eq!(res_cascade.suggested_command, "pacman -Rcs lib-shared");

    // Trace opt-helper with include_opt = false vs true.
    let trace_hard = trace_explicit_paths(&g, id("opt-helper"), false, None);
    assert_eq!(trace_hard.paths, Vec::<Vec<ogive::graph::PkgId>>::new());
    let trace_opt = trace_explicit_paths(&g, id("opt-helper"), true, None);
    assert_eq!(trace_opt.paths, vec![vec![id("app-a"), id("opt-helper")]]);
}

#[test]
fn saturating_u64_arithmetic_prevents_overflow() {
    let db = make_db(vec![
        make_pkg(
            "giant-a",
            u64::MAX - 10,
            InstallReason::Explicit,
            &["giant-dep"],
            &[],
            &[],
        ),
        make_pkg("giant-dep", 100, InstallReason::Dependency, &[], &[], &[]),
    ]);

    let g = Graph::from_db(&db);
    let m = compute_all(&g);
    let id = g.lookup("giant-a").expect("giant-a");
    assert_eq!(m[id.index()].exclusive_size, u64::MAX);
    assert_eq!(m[id.index()].cssize, u64::MAX);
}

#[test]
fn dense_layouts_keep_packages_separated_and_clusters_round() {
    let packages = (0..360)
        .map(|index| {
            let mut package = make_pkg(
                &format!("app-{index:03}"),
                100,
                InstallReason::Explicit,
                &[],
                &[],
                &[],
            );
            package.groups = vec![format!("group-{}", index / 120)];
            package
        })
        .collect();
    let layouts = compute_layouts(&Graph::from_db(&make_db(packages)));
    let mut separation = f64::INFINITY;
    for (index, node) in layouts.iter().enumerate() {
        for other in &layouts[..index] {
            separation =
                separation.min((node.force.x - other.force.x).hypot(node.force.y - other.force.y));
        }
    }
    assert!(separation > 30.0, "force separation {separation}");
    for group in layouts.as_chunks::<120>().0 {
        let center = group[0].group;
        let radius = |index: usize| {
            let point = group[index].group;
            (point.x - center.x).hypot(point.y - center.y)
        };
        for index in 2..=6 {
            assert!((radius(index) - radius(1)).abs() < 1e-6);
        }
        assert!(radius(119) > 4.0 * radius(1));
    }
}

#[test]
fn layouts_are_finite_and_deterministic_across_edge_cases() {
    // Empty graph.
    let empty = Graph::from_db(&make_db(Vec::new()));
    assert_eq!(
        compute_layouts(&empty),
        Vec::<ogive::graph::layout::NodeLayout>::new()
    );

    // Single-node graph.
    let single = Graph::from_db(&make_db(vec![make_pkg(
        "solo",
        512,
        InstallReason::Explicit,
        &[],
        &[],
        &[],
    )]));
    let single_layouts = compute_layouts(&single);
    assert_eq!(single_layouts.len(), 1);
    assert!(single_layouts[0].hierarchical.x.is_finite());
    assert!(single_layouts[0].hierarchical.y.is_finite());
    assert!(single_layouts[0].force.x.is_finite());
    assert!(single_layouts[0].force.y.is_finite());

    // Disconnected + cyclic graph.
    let mixed = Graph::from_db(&make_db(vec![
        make_pkg("app", 1000, InstallReason::Explicit, &["cyc-a"], &[], &[]),
        make_pkg(
            "cyc-a",
            200,
            InstallReason::Dependency,
            &["cyc-b"],
            &[],
            &[],
        ),
        make_pkg(
            "cyc-b",
            300,
            InstallReason::Dependency,
            &["cyc-a"],
            &[],
            &[],
        ),
        make_pkg("island-1", 400, InstallReason::Explicit, &[], &[], &[]),
        make_pkg("island-2", 500, InstallReason::Explicit, &[], &[], &[]),
    ]));
    let first = compute_layouts(&mixed);
    let second = compute_layouts(&mixed);
    assert_eq!(first, second, "layouts must be strictly deterministic");
    for layout in &first {
        assert!(layout.hierarchical.x.is_finite() && layout.hierarchical.y.is_finite());
        assert!(layout.force.x.is_finite() && layout.force.y.is_finite());
        assert!(layout.repo.x.is_finite() && layout.repo.y.is_finite());
        assert!(layout.group.x.is_finite() && layout.group.y.is_finite());
    }
}

#[test]
#[ignore = "opt-in read-only parity check against live /var/lib/pacman"]
fn host_graph_orphans_and_whatif_parity() {
    use std::process::Command;
    use std::time::Instant;

    use ogive::db::{self, DbLoadOptions};

    let raw = db::load(&DbLoadOptions {
        db_path: PathBuf::from("/var/lib/pacman"),
        config_path: PathBuf::from("/etc/pacman.conf"),
        load_sync: true,
    })
    .expect("load host db");

    let start = Instant::now();
    let g = Graph::from_db(&raw);
    let metrics = compute_all(&g);
    let elapsed = start.elapsed();

    eprintln!(
        "host graph: nodes={}, edges={}, sccs={}, graph+metrics elapsed={:?}",
        g.node_count(),
        g.edges.len(),
        g.scc_count,
        elapsed
    );
    assert_eq!(metrics.len(), g.node_count());

    // Compare orphans against pacman -Qdttq (hard-only) and pacman -Qdtq (opt-aware).
    let hard_orphan_out = Command::new("pacman")
        .arg("-Qdttq")
        .output()
        .expect("pacman -Qdttq");
    let opt_orphan_out = Command::new("pacman")
        .arg("-Qdtq")
        .output()
        .expect("pacman -Qdtq");

    let mut host_hard_orphans: Vec<String> = String::from_utf8_lossy(&hard_orphan_out.stdout)
        .lines()
        .map(ToOwned::to_owned)
        .collect();
    host_hard_orphans.sort();

    let mut host_opt_orphans: Vec<String> = String::from_utf8_lossy(&opt_orphan_out.stdout)
        .lines()
        .map(ToOwned::to_owned)
        .collect();
    host_opt_orphans.sort();

    let our_hard_orphans: Vec<String> = g
        .nodes
        .iter()
        .filter(|n| g.is_orphan(n.id, false))
        .map(|n| n.name.clone())
        .collect();
    let our_opt_orphans: Vec<String> = g
        .nodes
        .iter()
        .filter(|n| g.is_orphan(n.id, true))
        .map(|n| n.name.clone())
        .collect();

    assert_eq!(
        our_hard_orphans, host_hard_orphans,
        "mismatch vs pacman -Qdttq"
    );
    assert_eq!(
        our_opt_orphans, host_opt_orphans,
        "mismatch vs pacman -Qdtq"
    );

    // Cross-check whatif against pacman -Rs --print --print-format %n on goverlay if installed.
    if let Some(pkg_id) = g.lookup("goverlay") {
        let out = Command::new("pacman")
            .args(["-Rs", "--print", "--print-format", "%n", "goverlay"])
            .output()
            .expect("pacman -Rs --print goverlay");
        if out.status.success() {
            let mut expected: Vec<String> = String::from_utf8_lossy(&out.stdout)
                .lines()
                .map(ToOwned::to_owned)
                .collect();
            expected.sort();

            let sim = simulate(&g, &[pkg_id], false);
            let mut actual: Vec<String> = sim
                .targets
                .iter()
                .chain(sim.reclaimed_deps.iter())
                .map(|id| g.nodes[id.index()].name.clone())
                .collect();
            actual.sort();
            assert_eq!(
                actual, expected,
                "whatif mismatch vs pacman -Rs --print goverlay"
            );
        }
    }
}
