# AGENTS.md

`rigg` is a composable, NixOS-native CLI game runner, Steam Play compatibility tool, and NixOS/Hjem module.

## Layout

- `crates/rigg-core`: Pure domain logic (no I/O).
  - `config.rs`: Layered JSON/TOML config schema (`Config`, `ToolsConfig`, `DisplayConfig`, `RunnerConfig`, `Profile`, `CompanionConfig`, `GameConfig`) and lossless layer merging.
  - `validate.rs`: `Full` and `Partial` (cross-layer Hjem) config validation.
  - `plan.rs`: Profile/game resolution, provenance tracking, fixed-order wrapper pipeline (`systemd-run` -> `gamemoderun` -> `gamescope` -> `mangohud` -> `umu-run`), and `build_exec_plan` for on-demand in-prefix/native tools.
  - `steam_compat.rs`: Steam Play compatibility tool (`compatibilitytools.d`) planner supporting Sniper runtime, utility verbs (`runinprefix`, `getcompatpath`, `destroy`), and `runner = "native"`.
  - `deps.rs`: Curated winetricks verb catalog and lossless `toml_edit` helpers (`TableLike`) for `overrides.toml`.
  - `fixes.rs`: Embedded built-in `fixes/*.toml` recipes, lossless `apply_fix_toml`, and pure Lutris API JSON parsers.
  - `saves.rs`: Savegame placeholder expansion (`<appdata>`, `<documents>`, etc.), `sanitize_save_slug`, `plan_save_mounts`, and `PRESSURE_VESSEL_FILESYSTEMS_RW` wiring.
  - `export.rs`: Pure Nix attrset exporter (`rigg export-nix`) with camelCase Nix option names and reserved-keyword quoting.
- `crates/rigg-engine`: Filesystem and process orchestration.
  - `config_loader.rs`: XDG + env config discovery, dangling-symlink-safe layered loading.
  - `exec.rs`: Process execution, stdout/stderr log teeing (with bounded post-exit drain and isolated `PROTON_LOG_DIR`), `SIGTERM`/`SIGINT` forwarding, `Condvar`-synchronized delayed companion spawning, process-group (`CommandExt::process_group(0)` + `rustix` `SIGTERM` -> `SIGKILL`) teardown, hooks with resolved env, `rigg ps`/`kill`, and `rigg shell`.
  - `deps.rs`: `fzf` picker, atomic `overrides.toml` writes, and Proton-aware `winetricks` execution (`umu-run`, `ProtonSniper`, or `Plain`).
  - `fixes.rs`: Atomic `overrides.toml` fix application and live Lutris API lookups (`ureq` with `ring` + `PlatformVerifier`).
  - `logs.rs`: Per-run log file allocation, pruning (last 10 runs), and listing under `$XDG_STATE_HOME/rigg/logs/<slug>/`.
  - `saves.rs`: Safe external savegame symlink sync/migration (staged cross-FS copy + conflict backup), CoW snapshots (`cp -a --reflink=auto -T`), and `ludusavi` backup/restore.
  - `steam_compat.rs`: `SteamLinuxRuntime_sniper` and `compatdata/<appid>/pfx` discovery (via `libraryfolders.vdf`), first-launch Proton prefix initialization, and `.rigg-deps` marker caching.
- `apps/rigg`: Thin CLI binary (hand-rolled arg parser, Bash/Zsh/Fish completions, `rigg --skill` manual).
- `nix/`: NixOS (`nixos-module.nix`), Hjem (`hjem-module.nix`), and shared option definitions (`options.nix`).
- `fixes/`: Git-tracked declarative game fix recipes (`fixes/<slug>.toml`) with notes and upstream sources (ProtonDB, Lutris, PCGamingWiki, `umu-protonfixes`).
- `xtask`: Repo verification (`check`, `deps`, `fixes`).
- `docs/`: Architecture, configuration, Steam compat, and roadmap docs.

## Rules

- Run `cargo run -p xtask -- check` before committing. It runs `cargo fmt --check`, crate layering (`deps`), `fixes/` validation, `clippy --workspace --all-targets -- -D warnings`, and all workspace tests.
- Run `nix flake check` when touching `flake.nix`, `nix/*.nix`, or `Cargo.toml`/`Cargo.lock`. It verifies `validate-sample`, `nixos-module`, `hjem-module`, `cargo-clippy`, `cargo-test`, and `nixfmt`.
- Keep `rigg-core` free of I/O dependencies (enforced by `xtask/src/deps.rs`).
- Every workspace crate must keep `[lints] workspace = true`.
- Workspace lints forbid `unsafe_code` and deny `unwrap_used`, `expect_used`, `panic`, `dbg_macro`, `print_stdout`, `print_stderr`, `clone_on_ref_ptr`, `todo`, `unimplemented`. Suppress locally with `#[expect(lint, reason = "...")]`, never `#[allow]`.
- Keep `fixes/*.toml` strictly factual, cite upstream sources (ProtonDB, Lutris, PCGamingWiki, `umu-protonfixes`), and validate with `cargo run -p xtask -- fixes`.
