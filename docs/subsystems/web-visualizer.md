# WebGL visualizer

Interactive browser frontend built with Preact, TypeScript, Vite, `Sigma.js` v3, and `Graphology`. Renders backend-precomputed dependency graphs at 60 fps and supports both live HTTP server mode and single-file offline HTML mode.

## Responsibilities and boundaries

- Load graph data either from `window.__OGIVE_DATA__` (offline export) or `GET /api/graph` (live server).
- Construct a single `Graphology` instance populated with node attributes, metrics, edges, and active layout coordinates, rendered through `Sigma.js` v3 WebGL (`web/src/graph/`).
- Provide interactive controls via Preact components (`web/src/components/`):
  - Header with keyboard search, simulation, theme and language controls. The View menu groups layout, metric, edge visibility, color and filters. Installation reason is the default color mode.
  - Left Explorer drawer: tabbed view combining Top Size rankings, Orphans list, and multi-select What-If removal simulator (`cascade` toggle, live canvas highlighting for `target`, `cascade_removed`, `reclaimed_dep`, `blocked_dep`, `blocked_target`, total reclaimable bytes, and copyable `pacman` command).
  - Right Package Detail drawer: metadata, all five size metrics, clickable dependencies and reverse dependents, and shortest explicit-package trace paths.
  - Orphans uses the [default CLI definition](../reference/cli-and-api.md#ogive-orphans). Separate expandable lists show optional-only dependencies and isolated cycles. A cycle qualifies when all members of a multi-package hard dependency component were installed as dependencies and no outside package references them through either edge type. Repository filters retain the whole group if any member matches.
  - Canvas overlays: floating hover tooltip with package size/degree summary, bottom-right zoom controls (`+`/`−`/fit), and automatic Canvas 2D fallback renderer when WebGL context creation is unavailable.
- **Out of scope:** Running continuous force-directed physics on the main thread, invoking system commands, or fetching remote fonts/icons/scripts from CDNs.

## Source of truth

- Data types in `web/src/types.ts` must strictly mirror the JSON contract in [CLI and API reference](../reference/cli-and-api.md).
- Visual state (selected node, hovered node, active search matches, filter mask, active what-if result) lives in a lightweight centralized state store and drives `Sigma` strictly through `nodeReducer` and `edgeReducer`.

## Runtime paths

1. **Initialization:**
   - Detect `window.__OGIVE_DATA__`. If absent, fetch `/api/graph`.
   - Build the `Graphology` directed graph once. The default view uses radial rings by topology level.
   - Instantiate `Sigma` with `renderEdgeLabels: false`, `hideEdgesOnMove: true` (configurable threshold), and collision-aware label thresholds (`labelRenderedSizeThreshold`).
2. **Layout switching:**
   - `graph/motion.ts` shares display positions and interruptible layout transitions between Sigma and Canvas 2D. Bounded offsets preserve ring radii and topology levels. Hover and selection hold individual nodes still. Other nodes ease toward progressively smaller offsets by dependency distance and return to overview motion after deselection. Search matches and simulation suspend motion. Without a focus, cycle filtering and dense all-edge views also pause motion.
   - In global and local views the selected package has a pulsing ring. Up to 24 moving markers rotate across visible direct links, following the source-to-target direction. Both renderers reuse the focused edge list during movement. The playback control persists the user preference. The system reduced-motion setting disables drift, selection effects and layout transitions.
   - `layouts::neighborhood` places one or two hops of dependencies and dependents around the selected package. Optional links follow the optional edge setting. Local layouts suspend global repository, cycle and explicit filters. Escape restores the overview before closing details.
   - The repository and group layouts use backend disk coordinates rotated for narrow portrait screens. Cluster headings use visible membership counts. Hierarchical views show a level scale along the dependency axis. Group filtering matches every membership. Inclusive level bounds, group and cycle filters apply to the overview and size ranking. Fit uses the visible package bounds. Hidden packages are tracked by name for the session and excluded from both graph views. Navigating to a hidden package restores it. Hiding does not change rankings, traces or simulation inputs.
   - `VirtualGraph` presents each exact requirement as a separate node between required or optional consumers and installed providers. It uses the full snapshot, supports search and links back to package details.
3. **Selection, tracing, and neighborhood highlight:**
   - Clicking a node or its drawn label opens details, computes or fetches explicit-package trace paths (`GET /api/trace/:pkg` in server mode, local BFS in offline mode) and updates highlight sets. Both renderers prioritize visible text over underlying dots and preserve the first target when a double-click opens the one-hop view across a drawer resize.
   - `graph/view.ts` computes visible IDs, two levels of emphasis, trace edges and simulation roles for both renderers. Above 100 reverse dependents by default, the overview suppresses background links to a hub. Selected direct links, traces, simulation links, cycles in cycle mode and local views retain their edges. A zero threshold disables suppression.
   - `nodeReducer` dims non-matching nodes and reveals labels for focused/connected nodes. `edgeReducer` hides dimmed edges and emphasizes direct/trace/cycle edges. Call `sigma.refresh({ skipIndexation: true })`.
4. **What-if simulation:**
   - Adding or removing packages from the simulation list calls `POST /api/whatif` (live mode) or runs the TypeScript mirror of `whatif::simulate` (offline mode).
   - Keep selections by name. Resolve names against the new snapshot on reload. A failed query or stale snapshot hides command suggestions until a successful retry. Revalidate the current simulation before copying a command.
   - `Increment` simulates adding one candidate to the current selection and shows the difference in total bytes and newly reclaimed dependencies. The result panel identifies explicitly installed cascade removals before the copy control. Skipping backups requires a separate opt-in.
   - Reducers color-code the graph by simulation role (`target`, `cascade_removed`, `reclaimed_dep`, `blocked_dep`, `blocked_target`) and dim unrelated nodes.

## Constraints and failure behavior

- **Zero per-frame graph rebuilds:** Never clear/re-import `Graphology` nodes on hover, click, filter, or metric switch. Update attributes in place or use reducers with `skipIndexation: true` when coordinates do not change.
- **Strict offline self-containment:** Vite build outputs bundled JS and CSS with no external font URLs or CDN imports so both `rust-embed` and `ogive export` work offline.
- **Keyboard ergonomics:** `/` focuses search, `Escape` clears selection and closes popovers, `Enter` focuses the top search match on the canvas.
- **Offline parity:** The TypeScript local fallback for `whatif` and `trace` must follow the exact same closure semantics as `src/graph/whatif.rs`.
- **Graceful API error display:** Network or API errors render an inline error banner with a retry button rather than leaving a blank canvas.

## Verification

- Type checking and build: `pnpm --dir web check` (`tsc --noEmit` + linter) and `pnpm --dir web build`.
- Offline simulator parity unit tests (`web/src/graph/whatif.test.ts` via Vitest or Node test runner) verifying identical results against fixtures shared with Rust `tests/fixtures/`.
- Real-host visual check against ~1,500 local packages verifying 60 fps pan/zoom, layout transitions, search focus, explicit trace highlighting, and offline exported HTML loading with network disabled.
