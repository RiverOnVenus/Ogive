# Pacman database parser

Pure Rust, strictly read-only reader for Arch Linux `pacman` local databases, `/etc/pacman.conf`, and sync repository archives (`sync/*.db`). Designed to avoid `libalpm.so` ABI coupling while matching `pacman` dependency-resolution semantics.

## Responsibilities and boundaries

- Parse every installed package metadata file under `<dbpath>/local/*/desc` concurrently via `rayon` (`src/db/local.rs`).
- Parse `<config>` (`/etc/pacman.conf` by default), expanding `Include` directives with glob support to obtain the ordered list of enabled sync repositories (`src/db/sync.rs`).
- Map each installed package to its owning repository by scanning `<dbpath>/sync/<repo>.db` archives in repository priority order. Packages not present in any enabled sync database are assigned `repo = "local"` (covering AUR and manually installed packages).
- Implement pure Rust ALPM version comparison (`vercmp`) and dependency constraint satisfaction (`<`, `<=`, `=`, `>=`, `>`) over both package names and `provides` entries (`src/db/vercmp.rs`).
- Detect database changes via `<dbpath>/local` directory `mtime` for snapshot invalidation (`src/db/mod.rs`).
- **Out of scope:** Modifying pacman databases, acquiring `/var/lib/pacman/db.lck`, downloading remote databases, resolving uninstalled remote dependencies, or parsing `local/*/files` (deferred post-MVP).

## Source of truth

| Input | Format & key fields |
| --- | --- |
| `<dbpath>/local/<name>-<ver>-<rel>/desc` | Section-delimited UTF-8 text (`%NAME%`, `%VERSION%`, `%DESC%`, `%SIZE%`, `%REASON%`, `%INSTALLDATE%`, `%GROUPS%`, `%DEPENDS%`, `%OPTDEPENDS%`, `%PROVIDES%`). Omitted `%REASON%` means explicit (`0`). `%REASON%` value `1` means installed as a dependency. |
| `/etc/pacman.conf` | INI-like sections (`[options]`, `[<repo>]`) with `Include = <glob>` expansion. Section order determines repository precedence. |
| `<dbpath>/sync/<repo>.db` | Compressed or uncompressed `tar` archive. Magic bytes determine codec: `1f 8b` (`gzip`), `28 b5 2f fd` (`zstd`), `fd 37 7a 58 5a 00` (`xz`), otherwise plain `tar`. |

Repository membership extraction reads only tar entry headers matching `<name>-<ver>-<rel>/` (or `<name>-<ver>-<rel>/desc`) and splits the last two `-` segments (`pkgrel`, `pkgver`) to recover `<name>` without decompressing and parsing full `desc` bodies.

## Runtime paths

1. **Snapshot load (`db::load`):**
   - Stat `<dbpath>/local` to record the directory `mtime` fingerprint.
   - Enumerate subdirectories under `<dbpath>/local`, skipping non-directory metadata files such as `ALPM_DB_VERSION`.
   - Read and parse each `desc` file in parallel into `RawPackage`.
   - Unless `--no-sync` is set, parse `<config>` for repository order, scan each existing `<dbpath>/sync/<repo>.db` in parallel to build `HashSet<String>` per repository, then assign each package the first matching repository in config order (falling back to `"local"`).
2. **Dependency satisfaction (`vercmp::satisfies`):**
   - Parse requirement string `<name>[<op><version>]` (for `optdepends`, split on the first `:` to strip the human description).
   - Direct match: check installed package name and version constraint.
   - Virtual match: look up `<name>` in the `provides` index and validate the provider's declared version via `alpm_pkg_vercmp`. Matching `libalpm`, an unversioned `provides` entry satisfies unversioned constraints only and does not satisfy a versioned dependency.

## Constraints and failure behavior

- **No silent zeroing:** An unreadable `<dbpath>/local` directory or malformed `desc` file (missing `%NAME%`/`%VERSION%`, non-numeric or empty `%SIZE%`, invalid `%REASON%`) returns a hard error. Never substitute `0` bytes or skip a corrupt local package silently. Zero-file metapackages (such as `base` and `base-devel`) legitimately omit the `%SIZE%` section in ALPM and evaluate to `0` bytes.
- **Sync database degradation is explicit:** If `<config>` references a repository whose `sync/<repo>.db` is missing or unreadable, emit a structured warning in `RawDatabase.warnings` and continue. If a `sync/<repo>.db` exists but fails decompression due to corruption, emit a warning naming the archive path and codec rather than silently treating the repo as empty.
- **No `unsafe` and no FFI:** All codecs and parsers use safe Rust crates with compatible permissive licenses.
- **`vercmp` parity:** Follow upstream `libalpm` `alpm_pkg_vercmp` rules for epoch (`epoch:ver-rel`), alphanumeric segment splitting, and `pkgrel` handling (absent `pkgrel` on one side skips `pkgrel` comparison).
- **Duplicate `provides`:** Multiple installed packages can provide the same virtual token (for example, `sh` or `vulkan-driver`). Resolution records deterministic satisfaction without fabricating circular self-edges unless the package explicitly depends on itself.

## Verification

- Offline fixture tests: `cargo test --test db_parsing` covering:
  - Missing `%REASON%` (explicit) vs `%REASON% = 1` (dependency)
  - Malformed `desc` failure propagation
  - `vercmp` edge cases (epochs, alpha/numeric boundaries, `pkgrel` omission)
  - Versioned `provides` satisfaction and `optdepends` description stripping
  - Mixed `gzip`, `zstd`, and plain `tar` sync `.db` scanning plus missing/corrupt archive warnings
- Real-host read-only parity check against `/var/lib/pacman`:
  - Total package count matches `pacman -Q | wc -l`
  - Explicit package count matches `pacman -Qe | wc -l`
  - Sync repo distribution matches `pacman -Sl` / `pacman -Qm`
