# Architecture

`rigg` is split into three runtime crates plus `xtask` and Nix modules, with unidirectional crate layering enforced by `cargo run -p xtask -- deps`.

```text
apps/rigg (CLI binary)
   ├── rigg-engine (filesystem, process lifecycle, signals, fzf, Steam runtime)
   └── rigg-core   (pure domain: schema, merge, validation, planner, Nix exporter)
```

## Config Layering

Configuration is loaded and merged in ascending precedence order:

1. `/etc/rigg/config.json` (NixOS module; override path via `RIGG_SYSTEM_CONFIG`)
2. `~/.config/rigg/nix.json` (Hjem user module; override dir via `RIGG_CONFIG_DIR`)
3. `~/.config/rigg/overrides.toml` (local mutable TOML for fast iteration)
4. CLI flags (`+profile`, `-profile`, `--game`, `--env`)

Merge semantics:
- Maps (`runners`, `profiles`, `games`, `companions`, `env`) merge key-by-key so partial overlays never wipe unrelated fields.
- `env` and `unset_env` reconcile across layers: setting a variable in a higher layer clears it from `unset_env` and vice versa.
- Replaceable lists (`default_profiles`, `game.profiles`, `game.args`, `game.saves`, `companion.args`) use `Option<Vec<String>>` so setting `[]` explicitly clears lower layers while omitting the field inherits.
- Absent config files are skipped; dangling symlinks and permission errors fail loudly.

## Wrapper Pipeline Order

`rigg-core::plan` always constructs wrappers in a fixed order so tools never conflict:

```text
systemd-run --user --scope --quiet --collect
  -> gamemoderun
    -> gamescope -W -H -r -f [--hdr-enabled] --
      -> mangohud
        -> umu-run (direct mode) OR SteamLinuxRuntime_sniper -> proton (steam-compat)
          -> target command
```

## Process Lifecycle, Saves, Logs & Companions

When `rigg` launches a game:
1. In Steam compat mode, if the game has `deps` or `saves`, `ensure_proton_prefix_initialized` initializes `pfx/` and `sync_missing_prefix_deps` installs any missing verbs (cached in `.rigg-deps`).
2. External save mounts (`saves`) are synced from the prefix to `<saves_dir>/<slug>/` (migrating existing saves atomically or backing up conflicts, and merging `saves_dir` into `PRESSURE_VESSEL_FILESYSTEMS_RW`).
3. `pre_hooks` execute via `sh -c` with the game's resolved `env`, `unset_env`, and `working_dir`.
4. The main command spawns with stdout/stderr teed into `$XDG_STATE_HOME/rigg/logs/<scope_label>/<timestamp>-<pid>.log` (pruned to 10 runs; when `PROTON_LOG=1`, `PROTON_LOG_DIR` defaults to `<game>/proton/`).
5. `autoStart` companions spawn immediately (`delay_ms = 0`) or via a `Mutex` + `Condvar` waiter thread (eliminating TOCTOU races and waking immediately if the game exits early).
6. `kill_on_exit` companions are isolated into their own process group via `CommandExt::process_group(0)`.
7. `SIGTERM` and `SIGINT` are caught and forwarded to the main process so teardown still runs on Steam Stop or `Ctrl-C`.
8. On exit, `kill_on_exit` companion process groups receive `SIGTERM`, get a brief grace period, then escalate to `SIGKILL` (preventing orphaned `umu-run`/`sniper`/`wine`/`trainer.exe` trees), and log tee threads drain with a bounded grace timeout so detached grandchildren (`wineserver`) never block exit.
9. `post_hooks` always run, even if the main process failed to spawn or exited non-zero, followed by optional post-exit `ludusavi backup` when `save_backup = true`.
