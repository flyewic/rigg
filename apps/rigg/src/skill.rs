//! Agent skill manual emitted by `rigg --skill` (consumed by `nix-agents`).

/// Markdown manual printed by `rigg --skill`.
pub(crate) const SKILL_MANUAL: &str = "\
# rigg: Agent Skill Manual

`rigg` is a composable, NixOS-native game runner and Steam Play compatibility tool.

## Config Precedence

Layers merge in ascending precedence:
1. `/etc/rigg/config.json` (NixOS module; override via `RIGG_SYSTEM_CONFIG`)
2. `~/.config/rigg/nix.json` (Hjem user module; override dir via `RIGG_CONFIG_DIR`)
3. `~/.config/rigg/overrides.toml` (local mutable TOML for fast tweaks without NixOS rebuilds)
4. CLI flags (`+profile`, `-profile`, `--game <name>`, `--env KEY=VALUE`)

## Core Commands

- `rigg %command%`: Wrap Steam/Heroic/Lutris launches; auto-matches games by `SteamAppId` / `STEAM_COMPAT_APP_ID` or `match_exe` (stripping Steam `reaper`).
- `rigg [+profile] [-profile] [--game <name>] [--env K=V] -- <cmd> [args...]`: Wrap any command with explicit profile toggles.
- `rigg <game>`: Direct launch via `umu-run` (or natively when `runner = \"native\"`).
- `rigg [options] /path/to/app.exe [args...]`: One-off Windows `.exe`/`.bat`/`.msi` launch via `umu-run` using `default_runner` and a shared default prefix (`$XDG_DATA_HOME/rigg/prefixes/default`; override with `--env WINEPREFIX=...`).
- `rigg explain [--steam-compat] [options] [-- <cmd>]`: Print resolved argv, working_dir, env, deps, companions, hooks, and provenance for every setting.
- `rigg steam-compat <verb> [args...]`: Entry point used by Steam via `rigg-compat` (`compatibilitytools.d`). Selects Proton runner, wraps in `SteamLinuxRuntime_sniper`, initializes `pfx/` and auto-syncs missing `deps` (cached in `.rigg-deps`), and runs in-prefix companions via `proton runinprefix`. Games with `runner = \"native\"` (e.g. CS2) bypass Proton cleanly.
- `rigg shell <game> [options] [-- <cmd...>]`: Open `$SHELL` (or run a command) inside the game's resolved env, `WINEPREFIX`, `PROTONPATH`, and `working_dir`.
- `rigg exec <game> [--in-prefix|--native] [options] [--] <companion|exe> [args...]`: Spawn a declared companion (e.g. `mo2`) or arbitrary `.exe` (trainer/Cheat Engine) inside the game's prefix without `gamescope`/`mangohud`.
- `rigg deps [game] [--install]`: Interactive `fzf` multi-select picker for `winetricks` verbs; writes losslessly to `overrides.toml`.
- `rigg deps add|remove|list|sync|catalog`: Non-interactive `winetricks` verb management (runs inside `umu-run` when `PROTONPATH` is set or plain `winetricks`; refuses to run if `WINEPREFIX` is unset; `rigg steam-compat` auto-syncs missing `deps` via Sniper+Proton).
- `rigg fixes list|show|apply|lookup`: Browse/apply built-in `fixes/*.toml` recipes or query Lutris's public API on demand (`rigg fixes lookup <query> [--apply <game>]`).
- `rigg logs [game] [--list] [--path] [-n <lines>]`: Inspect per-run captured stdout/stderr logs in `$XDG_STATE_HOME/rigg/logs/<game>/` (auto-pruned to last 10 runs; sets `PROTON_LOG_DIR` when `PROTON_LOG=1`).
- `rigg saves list [game]` / `rigg saves link|snapshot|backup|restore <game>`: Manage external savegame symlinks outside prefixes (auto-injects `PRESSURE_VESSEL_FILESYSTEMS_RW`), take btrfs/CoW snapshots (`cp -a --reflink=auto`), and run `ludusavi` backup/restore (or auto-backup on exit when `save_backup = true`).
- `rigg export-nix [game] [--file <path>]`: Print a pasteable `programs.rigg` Nix snippet from `overrides.toml`.
- `rigg validate [--partial] [path]`: Validate merged config or a single JSON/TOML file (`--partial` skips cross-layer profile/runner checks for Hjem).
- `rigg profiles` / `rigg runners` / `rigg games` / `rigg ps` / `rigg kill <query>`: Inspect state and active `rigg-*.scope` systemd cgroups.

## Wrapper Pipeline Order

`systemd-run --user --scope --quiet --collect` -> `gamemoderun` -> `gamescope` -> `mangohud` -> `umu-run` (or Sniper + Proton) -> target command.

## Workflow Tips

- Debug launch issues with `rigg explain <game>` and `rigg logs <game>` before editing NixOS config.
- Iterate fast in `~/.config/rigg/overrides.toml` (or via `rigg deps` / `rigg fixes apply`), then promote working tweaks to NixOS/Hjem using `rigg export-nix <game>`.
- Never force Proton on native VAC games like CS2; keep `runner = \"native\"` and use `rigg %command%`.
";
