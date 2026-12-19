# System architecture

Ogive is a single-binary Arch Linux package analyzer combining a multi-threaded Rust core with an embedded WebGL frontend.

## Design goals

1. **Zero runtime C ABI fragility:** Parse `/var/lib/pacman` and `/etc/pacman.conf` directly in Rust without linking `libalpm.so`, preventing breakage across `pacman` major upgrades (such as `libalpm 15` to `16`).
2. **Sub-second cold start:** Complete local parsing, sync-repo mapping, size attribution, and layout precomputation in under 300 ms on a 1,500-package desktop system.
3. **60 fps interactive rendering:** Precompute layouts on the backend. WebGL (`Sigma.js` v3 + `Graphology`) renders the projected coordinates with optional display motion and no main-thread physics simulation.
4. **Actionable cleanup intelligence:** Go beyond static topology by attributing exclusive and shared disk footprints and simulating multi-package removals before the user runs `pacman`.

## High-level data flow

```text
/var/lib/pacman/local/*/desc   /etc/pacman.conf   /var/lib/pacman/sync/*.db
              \                        |                       /
               +-----------------------+----------------------+
                                       |
                                       v
                         [1] db layer (src/db/)
                   rayon parallel local parser, streaming
                  sync tar header scanner, pure Rust vercmp
                                       |
                                       v  RawDatabase (immutable snapshot)
                         [2] graph layer (src/graph/)
                  compact PkgId(u32) graph, Tarjan SCC, bitset
                 metrics (isize/csize/cssize/exclusive/shared),
                      whatif simulator, precomputed layouts
                                       |
                                       v  GraphSnapshot (cached by local mtime)
                       +---------------+---------------+
                       |                               |
                       v                               v
             [3a] CLI (src/cli/)            [3b] Server & Export (src/server/)
            size / why / orphans /           HTTP JSON API + rust-embed UI +
             whatif (--json)                  single-file offline HTML export
                                                       |
                                                       v
                                            [4] WebGL UI (web/src/)
                                           Preact + TypeScript + Vite
                                            Sigma.js v3 + Graphology
```

## Module boundaries and dependency direction

Ogive stays as a single Rust crate plus a `web/` frontend directory. Internal dependencies are strictly unidirectional:

```text
main.rs
 ├── cli/       ──> graph/, db/
 └── server/    ──> graph/, db/, embedded web/dist
       └── graph/ ──> db/ (data models only, no filesystem I/O)
             └── db/ (read-only filesystem parsing only)
```

Boundary rules:

- `src/db/` owns all filesystem I/O against pacman databases and configuration. It produces plain owned Rust structs and never imports `graph/`, `server/`, or `cli/`.
- `src/graph/` operates purely on in-memory data structures. It performs no filesystem or network I/O, making every algorithm deterministic and unit-testable with synthetic fixtures.
- `src/cli/` and `src/server/` are thin adapters over `src/db/` and `src/graph/`. They own argument parsing, formatting, HTTP routing, caching, and static asset embedding, without duplicating graph or size logic.
- `web/` communicates exclusively through the JSON contract documented in [CLI and API reference](reference/cli-and-api.md). Offline HTML export injects the same JSON payload into `window.__OGIVE_DATA__` and runs the same UI code path.

## Performance budget (1,500–3,000 packages)

| Stage | Target budget | Primary mechanism |
| --- | --- | --- |
| Local `desc` + `sync/*.db` parsing | < 50 ms | `rayon` parallel reads, streaming tar header scan skipping file bodies |
| Graph build + Tarjan SCC + all 5 size metrics | < 20 ms | Dense `PkgId(u32)` adjacency lists, L1-resident bitsets, `rayon` parallel sweeps |
| Hierarchical + Force-directed layout | < 150 ms | Layered barycenter pass + parallel Barnes-Hut quadtree force iterations |
| Cached `GET /api/graph` response | < 5 ms | Pre-serialized snapshot invalidated only when `local/` `mtime` changes |
| Frontend pan, zoom, and highlight | >= 60 fps | WebGL `Sigma.js` v3 static coordinates, dirty-state `nodeReducer` / `edgeReducer` |

## Frontend framework decision

The embedded UI uses **Preact + TypeScript + Vite** paired with **Sigma.js v3 + Graphology**:

- Preact provides familiar JSX component ergonomics at a fraction of React's bundle size, keeping the single-binary footprint and offline HTML export small.
- Sigma.js v3 handles WebGL instanced drawing, quadtree hit testing, camera interpolation, and collision-aware label rendering out of the box.

## Detailed subsystem designs

Each subsystem's responsibilities, source of truth, failure semantics, and verification commands live in [docs/subsystems/README.md](subsystems/README.md).
