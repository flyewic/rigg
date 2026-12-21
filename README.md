# rigg

Composable, NixOS-native game runner and Steam Play compatibility tool.

`rigg` replaces sprawling per-game launch strings with declarative host profiles, automatic game matching, clean `systemd-run --user --scope` teardown, Proton-aware `winetricks` dependency management, companion apps (trainers/mod managers), and a fast local override layer so you never wait on a NixOS rebuild just to test a tweak.

## Highlights

- **Layered config:** NixOS (`/etc/rigg/config.json`) -> Hjem (`~/.config/rigg/nix.json`) -> local mutable overrides (`~/.config/rigg/overrides.toml`) -> CLI flags.
- **Steam Play compatibility tool (`rigg-compat`):** Select **`rigg`** once as Steam's default Steam Play tool to handle Proton runner selection, Sniper runtime, auto-synced `deps`, and `runinprefix` companions per game.
- **Native Linux games:** Games like CS2 (`runner = "native"`, `rigg %command%`) bypass Proton/`umu-run` completely while still applying `gamescope`, `gamemode`, `mangohud`, env vars, and hooks.
- **Direct mode (`umu-run`):** Launch non-Steam Windows or native games directly with `rigg <game>`.
- **Companions & in-prefix exec:** Auto-launch trainers/overlays alongside the game (with delay and process-group teardown on exit) or spawn tools like MO2/Cheat Engine on demand via `rigg exec <game> <tool>`.
- **Interactive deps (`fzf`):** Pick common `winetricks` verbs (`vcrun2022`, `corefonts`, `d3dcompiler_47`, etc.) with `rigg deps <game>`, sync them inside Proton's runtime, and export tweaks back to Nix via `rigg export-nix`.
- **Built-in fixes & Lutris lookup:** Browse/apply committed game fix recipes (`fixes/*.toml`) or query Lutris's public API on demand via `rigg fixes`.
- **External savegames & `ludusavi`:** Symlink Windows save directories out of disposable Wine/Proton prefixes into `saves_dir` (auto-injecting `PRESSURE_VESSEL_FILESYSTEMS_RW`), take CoW snapshots (`rigg saves snapshot`), and run `ludusavi` backups/restores manually or automatically on game exit (`save_backup = true`).
- **Per-run logs & agent skill:** Tee game stdout/stderr to `$XDG_STATE_HOME/rigg/logs/<game>/` (`rigg logs`), keep `PROTON_LOG=1` isolated under `proton/`, and emit a self-contained agent manual via `rigg --skill`.

## Quick Start (NixOS)

Add `rigg` as a flake input and import `rigg.nixosModules.default`:

```nix
{ pkgs, ... }:
{
  programs.rigg = {
    enable = true;
    mangohudPackage = pkgs.mangohud;
    umuPackage = pkgs.umu-launcher;
    winetricksPackage = pkgs.winetricks;
    ludusaviPackage = pkgs.ludusavi;
    savesDir = "/var/games/saves";
    enableBuiltInFixes = true;

    display = {
      width = 3440;
      height = 1440;
      refresh = 165;
      hdr = true;
    };

    defaultProfiles = [ "base" ];
    defaultRunner = "ge";

    runners.ge.package = pkgs.proton-ge-bin;

    profiles = {
      base = {
        systemdScope = true;
        gamemode = true;
      };
      hdr.gamescope = {
        enabled = true;
        hdr = true;
      };
      competitive = {
        env.SDL_VIDEODRIVER = "wayland";
        gamescope = {
          enabled = true;
          extraArgs = [ "--immediate-flips" ];
        };
      };
    };

    games = {
      elden-ring = {
        steamAppId = 1245620;
        profiles = [ "hdr" ];
        deps = [ "vcrun2022" ];
        env.PROTON_ENABLE_NVAPI = "1";
      };
      cs2 = {
        steamAppId = 730;
        runner = "native";
        profiles = [ "competitive" ];
      };
    };
  };
}
```

Then in Steam:
- **Windows games:** Settings -> Compatibility -> Run other titles with **`rigg`** (registered automatically via `programs.steam.extraCompatPackages`).
- **Native Linux games (like CS2):** Set Launch Options to `rigg %command%`.

## CLI Cheat Sheet

```bash
rigg %command%                         # Wrap Steam/Heroic/Lutris command
rigg +hdr -mangohud -- %command%       # Toggle profiles for one launch
rigg cyberpunk                         # Direct launch via umu-run (or native)
rigg /path/to/setup.exe                # One-off .exe via umu-run in default prefix
rigg explain +hdr -- /path/to/game     # Inspect resolved argv, env, provenance
rigg explain --steam-compat --game cs2 # Preview Steam compat launch plan
rigg shell cyberpunk                   # Open $SHELL with game env & WINEPREFIX
rigg exec skyrim mo2                   # Run named companion or .exe in prefix
rigg deps skyrim                       # Multi-select winetricks verbs via fzf
rigg deps add skyrim vcrun2022         # Add verbs directly to overrides.toml
rigg deps sync skyrim                  # Install resolved deps into prefix
rigg fixes list / show / apply / lookup # Browse built-in fixes or query Lutris
rigg logs [elden-ring] [-n 50]         # Inspect per-run captured game logs
rigg saves list / link / snapshot <g>  # Manage external save symlinks & CoW snapshots
rigg saves backup / restore <game>     # Run ludusavi backup or restore
rigg export-nix skyrim                 # Print pasteable Nix snippet from overrides
rigg ps / rigg kill <query>            # Inspect or stop active rigg scopes
rigg validate [--partial] [PATH]       # Validate merged config or a single file
rigg --skill                           # Print agent skill manual (for nix-agents)
```

## Documentation

- [Architecture](docs/architecture.md)
- [Configuration Reference](docs/configuration.md)
- [Steam Compatibility Tool Guide](docs/steam-compat.md)
- [Game Fixes Registry](fixes/README.md)
- [Roadmap & Ideas](docs/ideas.md)
