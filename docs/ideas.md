# Ideas & Future Roadmap

v0.1 starts intentionally small: wrap mode (`rigg %command%`), layered Nix JSON + local TOML config, host-aware composable profiles, `systemd-run --user --scope` wrapping, pre/post hooks, `rigg explain`, `rigg validate`, and NixOS/hjem modules.

These are the larger NixOS-centric gaming ideas to explore once the core feels solid.

## 1. Direct Mode & Library Auto-Discovery (`umu-run`)
- Point `rigg` at library roots (e.g. `/var/games`) to auto-discover standalone/non-Steam games via drop-in `.rigg.toml` files or executable scanning.
- Run Windows games directly via `umu-run` (`pkgs.umu-launcher`) using runners registered in `config.runners` and `GAMEID` for automatic `umu-protonfixes`.
- `rigg list` to show discovered + declared games, `rigg <game>` to launch directly.

## 2. Prefix & Storage Superpowers
- **Btrfs CoW golden prefix:** Maintain a pre-warmed base Wine/Proton prefix (fonts, `vcrun2022`, DXVK) and create new game prefixes instantly via Linux `FICLONE` ioctl (falling back to regular copy on non-CoW filesystems).
- **Prefix snapshots:** `rigg snapshot <game>` / `rigg rollback <game>` before running `winetricks` or testing mods.
- **Disposable prefixes + separated saves:** Declaratively symlink Windows save paths inside a prefix out to `/var/games/saves/<game>` so `rigg reset-prefix <game>` is always safe.
- **OverlayFS mod layers:** Mount mod directories over a read-only game install at launch and unmount cleanly on exit.

## 3. Better Runtime & Session Integration
- **Reference-counted hooks:** Track active `rigg-*.scope` units so hooks (e.g. `klang` audio profile switch, compositor VRR/animation toggles, `powerprofilesctl`, idle inhibit) only revert when the *last* game closes.
- **Native D-Bus lifecycle:** Talk to systemd (`StartTransientUnit`), `org.freedesktop.portal.Inhibit`, and `net.hadess.PowerProfiles` directly over D-Bus instead of shelling out.
- **Dynamic Wayland display detection:** Query active output resolution/refresh/HDR from Wayland when `display.*` is not pinned in Nix.
- **CPU affinity & frame gen wrappers:** Built-in stages for dual-CCD X3D `taskset` pinning, `obs-vkcapture`, and `lsfg-vk`.

## 4. Fast-Iteration & Debugging DX
- `rigg shell <game>`: Drop into a shell with that game's exact `WINEPREFIX`, `PROTONPATH`, and resolved env vars for running `winetricks` or `winecfg`.
- `rigg logs <game>`: Capture per-run stdout/stderr and `PROTON_LOG` into a clean XDG state log directory.
- `rigg set <game> ...` + `rigg export-nix <game>`: Mutate `~/.config/rigg/overrides.toml` live while tuning a game, then print the minimal Nix attrset to paste into your NixOS config.
- `rigg ps` / `rigg kill <game>`: Inspect and terminate active `rigg-*.scope` cgroups.

## 5. Launcher Ecosystem Bridges (Without Mandatory GUI)
- `rigg sync-desktop`: Generate `.desktop` entries for discovered games so Fuzzel, Noctalia, or any app launcher sees them natively.
- Declarative Steam `shortcuts.vdf` sync for non-Steam games in `/var/games`.
- Post-exit `ludusavi` save backup/sync hook across desktop and laptop hosts.
- Optional thin TUI (`ratatui`) or native GUI frontend built directly on top of `rigg-core` and `rigg-engine`.
