# CLI and API reference

This document is the source of truth for Ogive's command-line interface, exit codes, HTTP JSON endpoints, and offline HTML export payload.

## Global CLI options

| Flag | Default | Description |
| --- | --- | --- |
| `--dbpath <PATH>` | `/var/lib/pacman` | Override the pacman database root directory (read-only). |
| `--config <PATH>` | `/etc/pacman.conf` | Override the pacman configuration file used to discover sync repositories. |
| `--no-sync` | `false` | Skip reading `sync/*.db` archives and label all repositories as `unknown`. |
| `--json` | `false` | Emit machine-readable JSON on stdout (supported by query subcommands). |

## Subcommands

### `ogive serve`

Start the local HTTP server with the embedded WebGL interface.

| Flag | Default | Description |
| --- | --- | --- |
| `--host <ADDR>` | `127.0.0.1` | Bind address. Loopback by default. |
| `--port <PORT>` | `8888` | Listen port. Pass `0` to let the OS assign a free port. |
| `--open` | `false` | Open the served URL in the default browser after startup. |

### `ogive export`

Generate a self-contained offline HTML report with embedded graph data and assets.

| Flag | Default | Description |
| --- | --- | --- |
| `-o, --output <FILE>` | required | Target HTML file path. Parent directory must exist. |

### `ogive size`

List installed packages sorted by the selected size metric.

| Flag | Default | Description |
| --- | --- | --- |
| `--by <METRIC>` | `exclusive` | Sort key: `isize`, `exclusive`, `cssize`, `csize`, or `shared`. |
| `--top <N>` | `30` | Maximum number of rows (`0` prints all packages). |
| `--explicit-only` | `false` | Restrict output to explicitly installed packages. |
| `--repo <NAME>` | none | Filter by repository name (e.g., `extra`, `cachyos-znver4`, `local`). |

### `ogive why <PKG>`

Trace shortest dependency paths from explicitly installed packages to `<PKG>`.

| Flag | Default | Description |
| --- | --- | --- |
| `--all` | `false` | Return all shortest paths to every reaching explicit package instead of the top 10. |
| `--include-opt` | `false` | Include optional dependency edges in the trace. |

### `ogive orphans`

List packages installed as dependencies that no installed package requires or lists as optional (matching `pacman -Qdt`).

| Flag | Default | Description |
| --- | --- | --- |
| `--ignore-opt` | `false` | Also list packages referenced only as optional dependencies (matching `pacman -Qdtt`). |
| `--include-opt` | `false` | Compatibility flag for the default behavior. Conflicts with `--ignore-opt`. |

### `ogive whatif <PKG>...`

Simulate removing one or more packages without touching the system.

| Flag | Default | Description |
| --- | --- | --- |
| `--cascade` | `false` | Simulate `pacman -Rcs` (cascade removal of reverse dependents) instead of `pacman -Rs`. |
| `--nosave` | `false` | Add `-n` to the suggested command to skip configuration backups. The package set and size estimate stay the same. |

## Exit codes

| Code | Meaning |
| --- | --- |
| `0` | Success. |
| `1` | Runtime or I/O error (unreadable DB, corrupt archive, bind failure). |
| `2` | Invalid CLI usage or unknown package name. |

## HTTP JSON API

All endpoints return `application/json; charset=utf-8`. Errors return a structured JSON body:

```json
{
  "error": {
    "kind": "not_found",
    "message": "package 'foo' is not installed"
  }
}
```

### `GET /api/graph`

Returns the cached `GraphSnapshot` payload:

```json
{
  "schema_version": 2,
  "snapshot_id": "b12-18f2",
  "requirements": [[[12]]],
  "virtual_dependencies": [
    { "source": 0, "requirement": "virtual-sh>=5.0", "providers": [12], "kind": "depends" }
  ],
  "generated_at_unix": 1797132000,
  "db_path": "/var/lib/pacman",
  "warnings": [],
  "summary": {
    "total_packages": 1504,
    "explicit_packages": 210,
    "dependency_packages": 1294,
    "orphan_packages": 12,
    "total_installed_bytes": 12884901888,
    "repos": [
      { "name": "extra", "count": 980, "installed_bytes": 8500000000 }
    ]
  },
  "nodes": [
    {
      "id": 0,
      "name": "firefox",
      "version": "133.0-1",
      "desc": "Fast, Private & Safe Web Browser",
      "repo": "extra",
      "reason": "explicit",
      "is_orphan": false,
      "level": 6,
      "scc_id": 0,
      "groups": [],
      "provides": [],
      "install_date": 1739488712,
      "metrics": {
        "isize": 268435456,
        "csize": 268435456,
        "cssize": 310000000,
        "exclusive_size": 310000000,
        "shared_apportioned_size": 395000000
      },
      "layout": {
        "hierarchical": { "x": 120.5, "y": -480.0 },
        "force": { "x": 42.1, "y": 88.3 },
        "repo": { "x": -120.0, "y": 30.0 },
        "group": { "x": 220.0, "y": 10.0 }
      }
    }
  ],
  "edges": [
    {
      "source": 0,
      "target": 12,
      "kind": "depends",
      "is_cycle": false
    }
  ]
}
```

Field invariants:
- `schema_version`: Integer incremented on breaking JSON schema changes.
- `snapshot_id` identifies one graph build. Treat it as an opaque string. Numeric IDs belong to that snapshot only.
- `requirements[source]` lists hard requirements for each package. Each inner array contains all installed IDs satisfying one requirement. A single remaining provider satisfies the group. The example omits other nodes and their requirements.
- `virtual_dependencies` lists resolved requirements with at least one differently named provider. Each entry preserves the source package ID, requirement including the version constraint, edge kind and all satisfying package IDs. Optional descriptions are stripped. These records add no package IDs or disk usage.
- `layout.repo` and `layout.group` are precomputed display coordinates. The group layout places each package once using its first declared group, while `groups` retains every membership.
- `reason`: `"explicit"` or `"dependency"`.
- `is_orphan` uses the default `ogive orphans` rule. `summary.orphan_packages` counts these nodes regardless of graph display filters.
- `edges[].kind`: `"depends"` or `"optdepends"`. Edge direction is `source` (dependent) -> `target` (dependency).
- `warnings`: Non-fatal issues encountered during parsing (for example, a missing or unreadable optional `sync/<repo>.db` file).

### `POST /api/whatif`

Request:

```json
{
  "snapshot_id": "b12-18f2",
  "targets": [0, 14],
  "cascade": false,
  "nosave": false
}
```

Response:

```json
{
  "targets": [0, 14],
  "cascade_removed": [],
  "reclaimed_deps": [45, 78],
  "blocked_deps": [
    { "pkg": 12, "blocked_by": [3, 9] }
  ],
  "blocked_targets": [],
  "total_reclaim_bytes": 342100480,
  "suggested_command": "pacman -Rs firefox ..."
}
```

Schema 2 requires `snapshot_id` from the graph response. Missing IDs return `400`. A changed snapshot returns `409` with `kind` set to `stale_snapshot`. Fetch the graph again and resolve selected names against its IDs before retrying. `nosave` defaults to `false`.

With `cascade` disabled, `blocked_targets` lists selected packages whose removal would leave a requirement unsatisfied. The command covers only unblocked targets.

### `GET /api/trace/:pkg`

Returns shortest paths from explicit packages to `:pkg`. Optional parameters are `include_opt=true` and `snapshot_id`. Supplying an outdated snapshot ID returns the same `409` response as simulation.

```json
{
  "target": 12,
  "is_explicit": false,
  "paths": [
    [0, 5, 12],
    [14, 12]
  ]
}
```

### `POST /api/reload`

Forces a cache check and rebuild if needed, returning updated summary metadata and parse timing in milliseconds.

## Offline HTML export contract

`ogive export` writes a single HTML file embedding the built `web/dist` JS/CSS inline and setting `window.__OGIVE_DATA__` to the exact JSON object produced by `GET /api/graph`. When `window.__OGIVE_DATA__` is present, the frontend skips `fetch("/api/graph")` and executes `whatif` and `trace` locally in TypeScript against the loaded graph.
