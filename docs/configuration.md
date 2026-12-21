# Configuration Reference

`rigg` accepts identical schema structure in NixOS (`programs.rigg`), Hjem (`programs.rigg`), and local TOML (`~/.config/rigg/overrides.toml`). Nix options use `camelCase`; JSON/TOML files use `snake_case`.

## NixOS Module (`rigg.nixosModules.default`)

- Installs `programs.rigg.package` into `environment.systemPackages`.
- Generates and build-time validates `/etc/rigg/config.json`.
- Bakes Nix store paths for `systemd-run`, `gamemoderun` (when `programs.gamemode.enable = true`), `gamescope` (`${config.security.wrapperDir}/gamescope` when `capSysNice = true`, or `${config.programs.gamescope.package}/bin/gamescope` when `programs.gamescope.enable = true`), plus optional `mangohudPackage`, `umuPackage`, `winetricksPackage`, `fzfPackage`, and `ludusaviPackage`.
- Supports `savesDir` (base directory for external save symlinks, snapshots, and `ludusavi` backups) and `enableBuiltInFixes = true` (merges committed `fixes/*.toml` recipes as lowest-precedence defaults without wiping built-in `deps`/`saves` on partial user overrides).
- When `programs.steam.enable = true`, wires `rigg-compat` (`enableSteamCompatTool = true`) and Steam-compatible runners (`wireSteamCompatTools = true`) into `programs.steam.extraCompatPackages`.

## Hjem Module (`rigg.hjemModules.default`)

- Writes `~/.config/rigg/nix.json` validated with `rigg validate --partial`, allowing references to profiles and runners declared in NixOS.
- When `linkSteamCompatTools = true`, symlinks runners into `~/.local/share/Steam/compatibilitytools.d/` (via `xdg.data.files`, avoiding `~/.steam/root` symlink pitfalls) so Heroic, Lutris, and Faugus see them.
- Set `enableSteamCompatTool = true` only if you are not already wiring `rigg-compat` through the NixOS module.

## Profiles

Reusable launch layers defined under `profiles.<name>`:

| Nix Option | JSON/TOML Key | Description |
| --- | --- | --- |
| `systemdScope` | `systemd_scope` | Wrap in `systemd-run --user --scope --quiet --collect` |
| `gamemode` | `gamemode` | Wrap with `gamemoderun` |
| `mangohud` | `mangohud` | Wrap with `mangohud` |
| `mangohudConfig` | `mangohud_config` | Sets `MANGOHUD_CONFIG` when `mangohud = true` |
| `gamescope` | `gamescope` | `{ enabled, width, height, refresh, fullscreen, hdr, extraArgs }` |
| `env` | `env` | Attrset of environment variables to set |
| `unsetEnv` | `unset_env` | List of environment variables to unset |
| `deps` | `deps` | List of `winetricks` verbs (e.g. `vcrun2022`, `corefonts`) |
| `preHooks` / `postHooks` | `pre_hooks` / `post_hooks` | Shell commands run before launch / after exit |

## Games

Per-game rules under `games.<name>` accept all profile fields inline plus:

| Nix Option | JSON/TOML Key | Description |
| --- | --- | --- |
| `steamAppId` | `steam_app_id` | Match automatically via `SteamAppId` / `STEAM_COMPAT_APP_ID` |
| `matchExe` | `match_exe` | Case-insensitive substring matched against executable basename (strips Steam `reaper`) |
| `exe` / `args` | `exe` / `args` | Executable and default args for direct mode (`rigg <game>`) |
| `workingDir` | `working_dir` | Working directory (defaults to `exe`'s parent dir when absolute) |
| `runner` | `runner` | Named runner from `runners`, `"native"`, or absolute path |
| `prefix` | `prefix` | Explicit `WINEPREFIX` directory |
| `umuId` | `umu_id` | `GAMEID` for `umu-protonfixes` (e.g. `"umu-1245620"`) |
| `profiles` | `profiles` | Named profiles enabled for this game |
| `companions` | `companions` | Map of companion apps (`exe`, `args`, `workingDir`, `autoStart`, `inPrefix`, `delayMs`, `killOnExit`, `env`) |
| `saves` | `saves` | Prefix-relative savegame directories symlinked into `savesDir` (e.g. `["<appdata>/EldenRing"]`; `[]` clears lower layers) |
| `saveBackup` | `save_backup` | Automatically run `ludusavi backup` after the game exits |
| `ludusaviName` | `ludusavi_name` | Explicit game title passed to `ludusavi` (defaults to game key or built-in recipe `name`) |

## Fast Local Iteration (`overrides.toml` -> Nix)

Edit `~/.config/rigg/overrides.toml` (or use `rigg deps <game>`) to test settings without rebuilding NixOS:

```toml
[games.elden-ring]
profiles = ["hdr"]
deps = ["vcrun2022"]

[games.elden-ring.env]
PROTON_ENABLE_NVAPI = "1"
```

Once it works, export the exact Nix snippet:

```bash
rigg export-nix elden-ring
```
