# Steam Compatibility Tool (`rigg-compat`)

`rigg` ships a Steam Play compatibility tool derivation (`packages.<system>.rigg-compat`) with a standard `steamcompattool` output containing `compatibilitytool.vdf`, `toolmanifest.vdf`, and a `rigg-compat` wrapper script.

## Setup

1. Enable `programs.rigg.enable = true;` in NixOS (with `programs.steam.enable = true;`), register at least one Proton runner (e.g. `runners.ge.package = pkgs.proton-ge-bin;`), and set `defaultRunner = "ge";`.
2. Restart Steam.
3. Open **Steam -> Settings -> Compatibility** and set **Run other titles with** to **`rigg`**.

You no longer need to paste launch options into every Windows game in Steam.

## What Happens on Launch

1. Steam invokes `rigg-compat waitforexitandrun <game.exe> [args...]` on the host (outside `pressure-vessel`) with `SteamAppId`, `STEAM_COMPAT_DATA_PATH`, and `STEAM_COMPAT_CLIENT_INSTALL_PATH`.
2. `rigg` matches the game by `SteamAppId` (or `match_exe`), resolves the Proton runner (`game.runner` -> `default_runner` -> sole configured runner), and discovers `SteamLinuxRuntime_sniper/run` across Steam roots and `libraryfolders.vdf`.
3. If the game declares `deps` (`winetricks` verbs) not yet recorded in `$STEAM_COMPAT_DATA_PATH/.rigg-deps`:
   - On first launch (before `pfx/` exists), `rigg` initializes the Proton prefix first via `<sniper> -- <proton> runinprefix cmd /c exit`.
   - `rigg` runs `winetricks -q <missing...>` inside Sniper with `WINE`/`WINESERVER`/`PATH` pointing at the selected Proton's `files/bin`, then records the installed verbs in `.rigg-deps` so future launches skip `winetricks`.
4. `rigg` executes the host wrapper pipeline (`systemd-run`, `gamemode`, `gamescope`, `mangohud`, hooks) around `<sniper> -- <proton> waitforexitandrun <game.exe>`.
5. Any `autoStart` in-prefix companions launch via `<sniper> -- <proton> runinprefix <companion.exe>`, sharing Steam's exact wineserver and Windows process/memory space, and are cleaned up by process group when the game exits.

## Native Linux Games (CS2, Dota 2, Factorio)

Steam does not route native Linux games through Steam Play by default:
- Set the game's Steam Launch Options to `rigg %command%`.
- Configure the game in `rigg` with `steamAppId = 730;` and `runner = "native";`.
- Even if `rigg` is forced as the compatibility tool on a game with `runner = "native"`, `rigg steam-compat` bypasses Proton and Sniper completely while still applying your `gamescope` and profile pipeline (and treating non-launch verbs like `destroy` as safe no-ops).

## Previewing a Steam Launch Plan

```bash
SteamAppId=1245620 STEAM_COMPAT_DATA_PATH=/tmp/pfx rigg explain --steam-compat -- /steam/eldenring.exe
```
