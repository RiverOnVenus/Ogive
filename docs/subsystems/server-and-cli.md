# Server, CLI, and export

User-facing Rust adapter layer providing terminal query subcommands, the local HTTP API server with `mtime`-invalidated snapshot caching, embedded WebGL asset hosting, and single-file offline HTML export.

## Responsibilities and boundaries

- Parse CLI flags and dispatch subcommands (`serve`, `export`, `size`, `why`, `orphans`, `whatif`) via `clap` (`src/main.rs`, `src/cli/`).
- Render aligned human-readable terminal output and deterministic `--json` output matching [CLI and API reference](../reference/cli-and-api.md).
- Host the HTTP JSON API and static `web/dist` assets embedded via `rust-embed` (`src/server/mod.rs`).
- Maintain an immutable `Arc<GraphSnapshot>` cache keyed by `<dbpath>/local` `mtime`, rebuilding outside the reader lock and swapping atomically.
- Assemble single-file offline HTML reports by inlining bundled JS/CSS assets and injecting `window.__OGIVE_DATA__` (`src/server/export.rs`).
- **Out of scope:** Parsing pacman files directly, implementing graph/metric algorithms, or binding to non-loopback interfaces by default.

## Source of truth

- CLI flags, exit codes, JSON payloads, and error kinds are governed by [CLI and API reference](../reference/cli-and-api.md).
- Embedded frontend assets originate strictly from `web/dist` built by `pnpm --dir web build`.

## Runtime paths

1. **CLI query path (`size`, `why`, `orphans`, `whatif`):**
   - Load `RawDatabase` from `--dbpath` and `--config`.
   - Build `Graph` and compute metrics (skipping layout computation when only CLI text/JSON queries run, saving ~150 ms per invocation).
   - Format table or serialize JSON to stdout and exit `0` (or `2` for unknown package names, `1` for I/O errors).
2. **Server path (`serve`):**
   - Build initial `GraphSnapshot` (including all layouts, virtual dependency records and pre-serialized `/api/graph` JSON bytes) before accepting traffic.
   - Bind to `127.0.0.1:<port>` by default. If `--open` is passed, launch the system browser (`xdg-open`) after the socket is bound.
   - On `GET /api/graph`: check `<dbpath>/local` `mtime` (cheap single `stat`). If unchanged, serve the pre-serialized JSON buffer directly. If changed, rebuild outside the lock and swap atomically.
   - `POST /api/whatif` and `GET /api/trace/:pkg` check the directory timestamp and use the same immutable snapshot for version validation and computation. A stale ID returns `409`. The [API reference](../reference/cli-and-api.md) describes version requirements.
3. **Offline export path (`export -o <file>`):**
   - Build `GraphSnapshot` and serialize the `/api/graph` payload.
   - Escape `</script>` sequences safely when embedding JSON into `<script>window.__OGIVE_DATA__ = ...;</script>`.
   - Write to a sibling temporary file and rename atomically onto `<file>` so partial exports never corrupt an existing report.

## Constraints and failure behavior

- **Skip layout on pure CLI commands:** `size`, `why`, `orphans`, and `whatif` must not pay layout computation cost.
- **Safe HTML JSON escaping:** `export` must escape `<` / `</script>` / U+2028 / U+2029 inside embedded JSON so package descriptions containing HTML tags cannot break the offline page.
- **No external network references in exports:** Exported HTML must render completely offline with zero CDN links or runtime `fetch` calls.
- **Loopback security default:** `serve` binds `127.0.0.1` by default and never exposes mutating endpoints (`POST /api/reload` only refreshes the read-only in-memory cache).
- **Explicit errors:** Unknown package names return HTTP `404` (`kind: "not_found"`) in server mode and exit code `2` in CLI mode. Invalid JSON bodies return HTTP `400` (`kind: "invalid_request"`).

## Verification

- Integration tests: `cargo test --test cli_and_api` covering:
  - All CLI subcommands (`size`, `why`, `orphans`, `whatif`) in both text and `--json` mode against synthetic fixtures
  - Exit codes (`0`, `1`, `2`) for valid queries, missing DB paths, and unknown package names
  - Ephemeral HTTP server (`--port 0`) tests for `/api/graph`, `/api/whatif`, `/api/trace/:pkg`, `404`/`400` error shapes, and `mtime`-triggered reload
  - Offline HTML export verification confirming valid script escaping (including `</script>` in a fixture package description) and zero external `http://`/`https://` asset tags
