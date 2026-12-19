# Ogive

[English](README.md) | [简体中文](README.zh-CN.md)

High-performance, read-only dependency graph, disk attribution, and removal simulator for Arch Linux (`pacman`).

Ogive parses `/var/lib/pacman` directly in parallel with Rust, precomputes multi-metric size attributions and graph layouts on the backend, and renders thousands of packages smoothly in a WebGL frontend (`Sigma.js` v3 + `Graphology` + Preact) embedded into a single binary.

## Quick start

```bash
pnpm --dir web install
pnpm --dir web build
cargo build --release --locked

# Launch local WebGL visualizer (read-only against /var/lib/pacman)
./target/release/ogive serve --open

# Terminal queries
./target/release/ogive size --by exclusive --top 20
./target/release/ogive why glibc
./target/release/ogive orphans
./target/release/ogive whatif firefox

# Single-file offline HTML report
./target/release/ogive export -o ogive-report.html
```

## Explore a removal

Press `/` to search and use the arrow keys and Enter to select a package. Choose **1 hop** or **2 hops** to inspect its dependencies and dependents. Double-click a node to center its immediate neighborhood. Escape returns to the overview. The **View** menu controls node size, coloring, layout and filters.

Choose **Repository clusters** or **Package groups** to compare packages by origin or group. Filter by group or topology level, or use **Hide node** in the package drawer to set a package aside. **View** restores individual nodes or the whole selection. These controls affect the drawing only.

Hover over a package to hold it still. Selecting a package pins it with a pulsing ring while nearby nodes keep moving. Markers travel from each dependent toward its dependency along direct links. The playback button next to the zoom controls turns motion on or off across sessions. Ogive also follows the system reduced-motion preference.

Open **View → Virtual dependencies** to search for a requirement and inspect the installed providers that satisfy its version constraint. Select a package on either side to see its details.

Select **+** in the ranking or Shift-click a node to start a simulation. Expand a package under **Kept by** to see how much more space its removal would reclaim. For example, run `ogive --no-sync --dbpath tests/fixtures/basic serve --open` from the repository. Selecting `app-a` reclaims 12 KiB. Adding `meta-pkg` also releases `lib-shared`, bringing the estimate to 16 KiB.

The estimate sums installed package sizes. Review affected applications before copying a command. Default commands preserve pacman's backup behavior. Enable **Skip configuration backups** or pass `whatif --nosave` only when you want `-n`. Ogive never runs the command.

## x86_64 distribution

Run `bash scripts/package-release.sh` after installing the locked frontend dependencies. The script builds the embedded binary, updates the version and checksum in `packaging/ogive-bin/PKGBUILD`, and writes a tarball, a SHA-256 checksum and `ogive-bin` metadata under `target/dist`. Verify and build the local Arch package without installing it.

```bash
cd target/dist
sha256sum -c ogive-*-linux.tar.gz.sha256
cp ogive-*-linux.tar.gz ogive-bin/
cd ogive-bin
makepkg --clean
```

The formal `PKGBUILD` and `.SRCINFO` live in `packaging/ogive-bin`. On a GitHub tag matching `v` plus the Cargo version, CI runs the checks and creates a draft release. The `*-aur.tar.gz` archive contains `PKGBUILD` and `.SRCINFO` pointing to that release. Publish the binary archive before submitting the metadata to the AUR.

## Key capabilities

- **Zero-FFI pure Rust parser:** Reads `/var/lib/pacman/local/*/desc`, `/etc/pacman.conf`, and multi-format `/var/lib/pacman/sync/*.db` (`gzip`, `zstd`, `xz`, uncompressed `tar`) without linking `libalpm.so`.
- **Multi-metric size attribution:** Computes `isize` (installed), `csize` (`-Rc` cascade), `cssize` (`-Rcs` recursive reclaim), `exclusive_size` (`-Rs` sole ownership), and `shared_apportioned_size`.
- **Backend-precomputed layouts:** The server computes hierarchical, force-directed, repository and group coordinates. The browser animates transitions without running a physics simulation.
- **What-if removal simulator:** Preview shared blockers, alternative providers, additional space per selection and a suggested `pacman` command.
- **CLI and offline HTML export:** Inspect size rankings, explicit-package trace paths (`why`), and removal simulations from the terminal, or export a self-contained HTML report for headless servers.

## Documentation

Start with [docs/README.md](docs/README.md) for the full documentation index:

- [System architecture](docs/architecture.md)
- [Subsystem references](docs/subsystems/README.md)
- [CLI and API reference](docs/reference/cli-and-api.md)

## License

Licensed under the [GNU General Public License v3.0 or later](LICENSE) (`GPL-3.0-or-later`).
