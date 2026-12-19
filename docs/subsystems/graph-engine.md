# Graph and metrics engine

In-memory dependency graph builder, cycle detector, multi-metric disk attribution engine, multi-package removal simulator (`whatif`), explicit-package tracer (`why`), and backend layout engine. Operates purely on `RawDatabase` with zero filesystem or network I/O.

## Responsibilities and boundaries

- Convert `RawDatabase` into a dense integer-indexed graph (`PkgId(u32)`) with hard dependency edges (`depends`), optional dependency edges (`optdepends`), and reverse adjacency lists (`src/graph/mod.rs`).
- Identify strongly connected components (dependency cycles) via Tarjan's algorithm and mark cycle edges (`src/graph/scc.rs`).
- Compute five size metrics per package (`isize`, `csize`, `cssize`, `exclusive_size`, `shared_apportioned_size`) in `src/graph/metrics.rs` and orphan flags in `src/graph/mod.rs`.
- Simulate multi-package removals (`pacman -Rs` and `pacman -Rcs` semantics) and compute shortest explicit-package trace paths (`src/graph/whatif.rs`).
- Precompute deterministic `(x, y)` coordinates for hierarchical, Barnes-Hut force-directed, repository and package group layouts (`src/graph/layout.rs`).
- **Out of scope:** Reading pacman files, formatting terminal tables, HTTP routing, or executing removal commands.

## Source of truth

- Canonical node identity: `PkgId(u32)` assigned in deterministic lexicographical package-name order (`0..N`).
- Edge orientation: `source` (dependent package) -> `target` (required dependency). Reverse adjacency `rev_deps[u]` stores all packages that hard-depend on `u`.
- Size metric definitions:

| Metric | Definition |
| --- | --- |
| `isize` | Package's own `%SIZE%` in bytes. |
| `csize` | Sum of `isize` for `u` and every reverse dependent that loses its last matching provider during the cascade. |
| `cssize` | Sum of `isize` over the removal closure of `pacman -Rcs u`: remove `csize` set, then iteratively remove any dependency package (`reason == dependency`) whose hard `rev_deps` are all already in the removed set. |
| `exclusive_size` | Sum of `isize` for `u` plus dependencies reclaimed without cascading. Zero when removing `u` alone would leave another package with an unsatisfied requirement. |
| `shared_apportioned_size` | For an explicit package `e`, sum of `isize(d) / explicit_holders(d)` over all dependency packages `d` reachable from `e` (including `isize(e)` itself), where `explicit_holders(d)` is the count of explicit packages that can reach `d` via hard dependencies. For non-explicit packages, equals `0`. |

## Runtime paths

1. **Graph construction (`Graph::from_db`):**
   - Sort packages by name to assign stable `PkgId(u32)`.
   - Resolve `depends` and `optdepends` via `db::vercmp` against installed packages and `provides`. Preserve the matching IDs of each hard requirement as one group. Deduplicate parallel edges for graph traversal. Skip self-satisfied requirements.
   - Record the original constraint and matching IDs for virtual dependencies before deduplicating edges. This projection preserves the distinction between required and optional consumers for the [graph API](../reference/cli-and-api.md).
   - Set `is_orphan` for dependency-installed packages with neither hard nor optional reverse dependencies. The broader `Graph::is_orphan(id, false)` query ignores optional references.
2. **SCC and layering (`scc::find_sccs`, `layout::compute_levels`):**
   - Run Tarjan's algorithm over hard dependencies. Edges between two nodes in the same SCC (`scc_id[u] == scc_id[v]`) are flagged `is_cycle = true`.
   - Build the condensation DAG of SCCs and assign topological `level` via longest-path DP from leaf dependencies (`level = 0` for standalone packages with zero hard deps and zero hard rev-deps, `level >= 1` for layered components).
3. **Parallel metric sweep (`metrics::compute_all`):**
   - Represent node sets with compact fixed-length bitsets (`Vec<u64>`, ~24 words for 1,500 packages).
   - Compute `csize`, `cssize`, and `exclusive_size` in parallel across all `PkgId` using `rayon`.
   - Compute `explicit_holders(d)` via one reverse/forward reachability pass per explicit package, then accumulate `shared_apportioned_size` using `u64` checked arithmetic.
4. **What-if simulation (`whatif::simulate`):**
   - `Graph::loses_requirement` checks whether a target belongs to a requirement whose providers are all in the removal set. The metrics and simulation share this rule.
   - Cascade mode adds each dependent that loses a requirement and continues from that dependent. Ordinary mode excludes blocked targets repeatedly until all remaining packages retain their satisfied requirements.
   - Iteratively expand `removed` with non-explicit dependencies of removed nodes whose entire `rev_deps` set lies inside `removed` (`reclaimed_deps`).
   - Collect remaining direct/transitive dependencies of `removed` that are not reclaimed, attaching their external `rev_deps` as `blocked_by` (`blocked_deps`).
   - Format `suggested_command` with `-Rs` or `-Rcs`. `simulate_with_options` adds `-n` only on explicit request.
5. **Layout precomputation (`layout::compute_layouts`):**
   - **Repository and group:** `clustered` packs disks into columns by descending membership count. Within each repository or first group, concentric rings follow descending topological level. Ungrouped packages occupy their own disk.
   - **Hierarchical:** Group nodes by `level`, order each layer by `(repo, scc_id, name)`, then run 4 sweeps of barycenter sorting against adjacent layers to reduce edge crossings. Assign spaced `(x, y)` coordinates.
   - **Force-directed:** Initialize deterministic spirals by repository, then run fixed-iteration parallel Barnes-Hut repulsion and spring attraction along hard edges with a cooling schedule. After normalization, `spread_force_nodes` expands the center and separates close neighbors with more clearance for larger installed packages.

## Constraints and failure behavior

- **Cycle safety:** All traversals (`csize`, `cssize`, `whatif`, `why`, layering) must terminate cleanly on arbitrary dependency cycles (such as `mesa` / `libglvnd` or `gcc-libs` / `glibc` patterns).
- **Overflow safety:** All byte-size sums use `checked_add` / `saturating_add` on `u64`.
- **Finite coordinates invariant:** Layout outputs must never contain `NaN` or `Inf`, including for empty graphs (`N = 0`), single-node graphs (`N = 1`), and disconnected components.
- **Deterministic output:** Given identical `RawDatabase`, node IDs, metrics, and all layout coordinate sets are deterministic across runs.

## Verification

- Offline tests: `cargo test --test graph_and_metrics` covering:
  - 2-node and 3-node cycles (`scc_id`, `is_cycle`, cycle-safe `csize`/`cssize`/`why`)
  - Diamond dependency graphs verifying `exclusive_size` vs `shared_apportioned_size` conservation (sum of `shared_apportioned_size` across all explicit packages equals total size of explicit packages plus all dependencies reachable from at least one explicit package, within integer rounding error `<= N`)
  - `whatif` with `cascade = false` (blocked targets, shared blockers) and `cascade = true`
  - Finite, deterministic layout coordinates on empty, single-node, disconnected, and cyclic graphs
- Real-host parity check:
  - `ogive orphans` matches `pacman -Qdtq` and `ogive orphans --ignore-opt` matches `pacman -Qdttq`
  - `ogive whatif <explicit_pkg>` reclaimed set matches `pacman -Rs --print --print-format %n <explicit_pkg>`
