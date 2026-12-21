# Game Fixes Registry (`fixes/`)

This directory tracks known Linux/NixOS game fixes, launch tweaks, `winetricks` dependencies, and runner notes in git as one declarative TOML file per game (`fixes/<slug>.toml`).

These recipes are meant to complement (not replace) `umu-protonfixes`: focus on NixOS/Wayland/gamescope quirks, launcher-skip flags, native vs Proton notes, and common `winetricks` deps sourced from ProtonDB, Lutris, PCGamingWiki, and `umu-protonfixes`.

## Schema (`fixes/<slug>.toml`)

```toml
name = "Game Display Name"
steam_app_id = 123456        # optional, must be unique across fixes/
umu_id = "umu-123456"        # optional GAMEID for umu-protonfixes
runner = "ge"                # optional: "native", "ge", etc.
args = ["--skip-launcher"]   # optional default launch arguments
deps = ["vcrun2022"]         # optional winetricks verbs

notes = [
  "Short, factual note explaining why this fix is needed."
]

sources = [
  "https://www.protondb.com/app/123456",
  "https://www.pcgamingwiki.com/wiki/Game_Name"
]

[env]
PROTON_ENABLE_NVAPI = "1"
```

## Validation

Every file under `fixes/*.toml` is checked automatically by `cargo run -p xtask -- check` (or `cargo run -p xtask -- fixes`):
- Valid TOML with no unknown fields
- Non-empty `name` and at least one `https://` URL in `sources`
- Non-zero, unique `steam_app_id` across the entire registry
- Valid environment variable names
