# Ideas & Future Roadmap

Core runner features (wrap/direct/Steam-compat modes, layered Nix + TOML config, profiles, `systemd-run` scopes, companions, `fzf` `deps`, built-in fixes + Lutris lookup, `rigg logs`, external savegame symlinks + CoW snapshots + `ludusavi` backup/restore, and `rigg --skill`) are implemented.

These are the larger NixOS-centric gaming ideas still on the roadmap.

## 1. Library Auto-Discovery
- Point `rigg` at library roots (e.g. `/var/games`) to auto-discover standalone/non-Steam games via drop-in `.rigg.toml` files or executable scanning.
- `rigg list` to show discovered + declared games alongside manually declared ones.

## 2. Pre-Warmed Default Prefix & Storage Superpowers
- **Pre-warmed default prefix (CoW golden prefix):** Maintain a pre-warmed base Wine/Proton prefix per runner (initialized `drive_c`, common fonts, `vcrun2022`, `d3dcompiler_47`, DXVK/VKD3D) via a command like `rigg prefix warm [runner]`. When launching a new game or running `rigg reset-prefix <game>`, clone the golden prefix instantly via `cp -a --reflink=auto` / Linux `FICLONE` ioctl (falling back to regular copy on non-CoW filesystems) so first launches skip the slow prefix bootstrap and `winetricks` install.
- **Prefix snapshots & reset:** `rigg prefix snapshot <game>` / `rigg prefix rollback <game>` / `rigg prefix reset <game>` (safe now that saves live externally in `saves_dir`).
- **OverlayFS mod layers:** Mount mod directories over a read-only game install at launch and unmount cleanly on exit.

## 3. Better Runtime & Session Integration
- **Reference-counted hooks:** Track active `rigg-*.scope` units so hooks (e.g. `klang` audio profile switch, compositor VRR/animation toggles, `powerprofilesctl`, idle inhibit) only revert when the *last* game closes.
- **Native D-Bus lifecycle:** Talk to systemd (`StartTransientUnit`), `org.freedesktop.portal.Inhibit`, and `net.hadess.PowerProfiles` directly over D-Bus instead of shelling out.
- **Dynamic Wayland display detection:** Query active output resolution/refresh/HDR from Wayland when `display.*` is not pinned in Nix.
- **CPU affinity & frame gen wrappers:** Built-in stages for dual-CCD X3D `taskset` pinning, `obs-vkcapture`, and `lsfg-vk`.

## 4. Fast-Iteration DX
- `rigg set <game> ...`: Mutate `~/.config/rigg/overrides.toml` from the CLI while tuning a game (pairs with `rigg export-nix`).

## 5. Launcher Ecosystem Bridges (Without Mandatory GUI)
- `rigg sync-desktop`: Generate `.desktop` entries for discovered games so Fuzzel, Noctalia, or any app launcher sees them natively.
- Declarative Steam `shortcuts.vdf` sync for non-Steam games in `/var/games`.
- Cross-host save sync automation (pairing `saves_dir` / `ludusavi` backups with Syncthing or rclone between desktop and laptop).
- Optional thin TUI (`ratatui`) or native GUI frontend built directly on top of `rigg-core` and `rigg-engine`.
