# rigg

Composable, NixOS-native game runner.

`rigg` replaces sprawling per-game Steam launch options with declarative host profiles, automatic per-game matching, clean `systemd-run --user --scope` lifecycle management, and a fast local override layer so you don't have to rebuild NixOS just to test a tweak.

## Usage

In Steam launch options:

```text
rigg %command%
rigg +hdr -mangohud -- %command%
```

Inspect what `rigg` will actually run (with provenance for every setting):

```bash
rigg explain +hdr -- /path/to/game
rigg validate
rigg profiles
rigg runners
```

## Config Layers

Loaded in order (later layers override earlier ones):

1. `/etc/rigg/config.json` (NixOS module)
2. `~/.config/rigg/nix.json` (hjem user module)
3. `~/.config/rigg/overrides.toml` (local mutable overrides for fast iteration)
4. CLI flags (`+profile`, `-profile`, `--game <name>`, `--env KEY=VALUE`)

## NixOS Example

```nix
{
  programs.rigg = {
    enable = true;
    display = {
      width = 3440;
      height = 1440;
      refresh = 165;
      hdr = true;
    };
    defaultProfiles = [ "base" ];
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
    };
    games.elden-ring = {
      steamAppId = 1245620;
      profiles = [ "hdr" ];
      env.PROTON_ENABLE_NVAPI = "1";
    };
  };
}
```

See [docs/ideas.md](docs/ideas.md) for planned features beyond v0.1.
