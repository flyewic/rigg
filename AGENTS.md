# AGENTS.md

`rigg` is a composable, NixOS-native CLI game runner and NixOS/hjem module.

## Layout

- `crates/rigg-core`: Pure domain logic (config schema, JSON/TOML layer merging, validation, provenance tracking, deterministic wrapper pipeline planning). No I/O.
- `crates/rigg-engine`: Config file discovery, execution, and guaranteed pre/post hook lifecycle.
- `apps/rigg`: Thin CLI binary (hand-rolled arg parser, shell completions).
- `nix/`: NixOS (`nixos-module.nix`) and hjem (`hjem-module.nix`) modules with build-time `rigg validate` checks.
- `xtask`: Repo verification (`check`, `deps`).
- `docs/ideas.md`: Roadmap and future design ideas.

## Rules

- Run `cargo run -p xtask -- check` before committing. It checks `cargo fmt`, crate layering, `clippy --all-targets -- -D warnings`, and all workspace tests.
- Keep `rigg-core` free of I/O dependencies (enforced by `xtask/src/deps.rs`).
- Every crate must keep `[lints] workspace = true`.
- Suppress lints locally with `#[expect(lint, reason = "...")]`, not `#[allow]`.
