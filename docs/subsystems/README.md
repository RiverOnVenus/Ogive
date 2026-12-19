# Subsystem design references

These documents describe each subsystem's current responsibilities, source of truth, runtime paths, constraints, and verification commands. Start with the reference relevant to your change, then verify the corresponding source code.

| Subsystem                                                                                                              | Reference                                    |
| ---------------------------------------------------------------------------------------------------------------------- | -------------------------------------------- |
| Local `desc` parsing, `pacman.conf`, multi-format `sync/*.db` repo lookup, `vercmp`, and `mtime` cache                 | [Pacman database parser](pacman-db.md)       |
| Dense dependency graph, Tarjan SCC, five size metrics, what-if removal simulator, trace paths, and precomputed layouts | [Graph and metrics engine](graph-engine.md)  |
| CLI subcommands, HTTP JSON server, `rust-embed` asset hosting, and single-file offline HTML export                     | [Server, CLI, and export](server-and-cli.md) |
| Preact UI, Sigma.js v3 WebGL canvas, semantic zoom, reducer-based highlighting, and offline interactive fallback       | [WebGL visualizer](web-visualizer.md)        |

A subsystem may span multiple source files or both Rust and TypeScript layers. Its reference describes the contracts those parts uphold together rather than listing every helper function.

## Maintain a reference

Update the owning reference in the same commit or PR when a change alters a documented responsibility, interface, state transition, runtime path, compatibility rule, or failure behavior. Internal refactors that preserve these contracts do not require prose changes.

Keep each fact in one reference and link to it from [the documentation index](../README.md) or other docs. Cite source files and symbol names rather than duplicating implementation details or line numbers. Explain field semantics and invariants that type signatures alone do not express.

For any new subsystem reference, include these five sections:

1. Responsibilities and boundaries
2. Source of truth
3. Runtime paths
4. Constraints and failure behavior
5. Verification

Document current implemented behavior. Unimplemented scope stays out of the subsystem references.

## Describe semantic changes

For each affected subsystem in a commit body or PR description, state the observable before/after behavior and its trigger. Note changes to JSON fields, CLI exit codes, compatibility, or error handling. Link the owning reference, implementation entry points, and executed verification commands. State explicitly when a refactor preserves documented behavior.

## Review a change

1. Identify every affected subsystem and trace the full runtime path (both live server and offline HTML export when touching shared data).
2. Compare the claimed before/after behavior against the base and head implementation, including callers and downstream consumers.
3. Verify that changed contracts are reflected in the owning subsystem reference and [CLI and API reference](../reference/cli-and-api.md), and that `bash scripts/check-docs.sh` passes.
4. Confirm that cited tests fail when the fix is reverted and pass with the fix restored. Explicitly list any checks that were not run.
