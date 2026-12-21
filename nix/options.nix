{ lib }:
let
  inherit (lib) mkOption types;

  dropNulls = lib.filterAttrs (_: v: v != null);

  gamescopeSubmodule = types.submodule {
    options = {
      enabled = mkOption {
        type = types.nullOr types.bool;
        default = null;
        description = "Enable or disable gamescope wrapping.";
      };
      width = mkOption {
        type = types.nullOr types.ints.unsigned;
        default = null;
        description = "Output width (-W). Falls back to display.width.";
      };
      height = mkOption {
        type = types.nullOr types.ints.unsigned;
        default = null;
        description = "Output height (-H). Falls back to display.height.";
      };
      refresh = mkOption {
        type = types.nullOr types.ints.unsigned;
        default = null;
        description = "Output refresh rate (-r). Falls back to display.refresh.";
      };
      fullscreen = mkOption {
        type = types.nullOr types.bool;
        default = null;
        description = "Run fullscreen (-f). Defaults to true when gamescope is enabled.";
      };
      hdr = mkOption {
        type = types.nullOr types.bool;
        default = null;
        description = "Enable HDR output (--hdr-enabled + ENABLE_HDR_WSI=1).";
      };
      extraArgs = mkOption {
        type = types.listOf types.str;
        default = [ ];
        description = "Extra arguments passed to gamescope before --.";
      };
    };
  };

  profileOptions = {
    env = mkOption {
      type = types.attrsOf types.str;
      default = { };
      description = "Environment variables to set.";
    };
    unsetEnv = mkOption {
      type = types.listOf types.str;
      default = [ ];
      description = "Environment variables to unset before launch.";
    };
    systemdScope = mkOption {
      type = types.nullOr types.bool;
      default = null;
      description = "Wrap the game in `systemd-run --user --scope`.";
    };
    gamemode = mkOption {
      type = types.nullOr types.bool;
      default = null;
      description = "Wrap the game with `gamemoderun`.";
    };
    mangohud = mkOption {
      type = types.nullOr types.bool;
      default = null;
      description = "Wrap the game with `mangohud`.";
    };
    mangohudConfig = mkOption {
      type = types.nullOr types.str;
      default = null;
      description = "Value for `MANGOHUD_CONFIG` when `mangohud` is enabled.";
    };
    gamescope = mkOption {
      type = types.nullOr gamescopeSubmodule;
      default = null;
      description = "Gamescope wrapper settings.";
    };
    deps = mkOption {
      type = types.listOf types.str;
      default = [ ];
      description = "Winetricks dependency verbs to install into the game's prefix (e.g. `vcrun2022`, `corefonts`).";
    };
    preHooks = mkOption {
      type = types.listOf types.str;
      default = [ ];
      description = "Shell commands executed before launch.";
    };
    postHooks = mkOption {
      type = types.listOf types.str;
      default = [ ];
      description = "Shell commands executed after exit.";
    };
  };

  companionSubmodule = types.submodule {
    options = {
      exe = mkOption {
        type = types.str;
        description = "Executable path (Windows .exe or native Linux binary).";
      };
      args = mkOption {
        type = types.listOf types.str;
        default = [ ];
        description = "Arguments passed to the companion executable.";
      };
      workingDir = mkOption {
        type = types.nullOr types.str;
        default = null;
        description = "Optional working directory (defaults to exe's parent directory).";
      };
      autoStart = mkOption {
        type = types.bool;
        default = true;
        description = "Launch automatically alongside the main game (false for on-demand tools like MO2).";
      };
      inPrefix = mkOption {
        type = types.nullOr types.bool;
        default = null;
        description = "Run inside the game's Wine/Proton prefix via umu-run (null = auto-detect).";
      };
      delayMs = mkOption {
        type = types.ints.unsigned;
        default = 0;
        description = "Delay in milliseconds after the main game starts before launching.";
      };
      killOnExit = mkOption {
        type = types.bool;
        default = true;
        description = "Terminate the companion when the main game exits.";
      };
      env = mkOption {
        type = types.attrsOf types.str;
        default = { };
        description = "Extra environment variables for this companion.";
      };
    };
  };

  serializeCompanion =
    c:
    dropNulls {
      inherit (c) exe args env;
      working_dir = c.workingDir;
      auto_start = c.autoStart;
      in_prefix = c.inPrefix;
      delay_ms = c.delayMs;
      kill_on_exit = c.killOnExit;
    };

  runnerSubmodule = types.submodule {
    options = {
      package = mkOption {
        type = types.package;
        description = "Compatibility tool package (e.g. pkgs.proton-ge-bin).";
      };
      description = mkOption {
        type = types.nullOr types.str;
        default = null;
        description = "Optional human-readable description.";
      };
    };
  };

  serializeGamescope =
    gs:
    if gs == null then
      null
    else
      dropNulls {
        inherit (gs)
          enabled
          width
          height
          refresh
          fullscreen
          hdr
          ;
        extra_args = gs.extraArgs;
      };

  serializeProfile =
    prof:
    dropNulls {
      inherit (prof)
        env
        gamemode
        mangohud
        deps
        ;
      unset_env = prof.unsetEnv;
      systemd_scope = prof.systemdScope;
      mangohud_config = prof.mangohudConfig;
      gamescope = serializeGamescope prof.gamescope;
      pre_hooks = prof.preHooks;
      post_hooks = prof.postHooks;
    };

  runnerPath = pkg: if pkg ? steamcompattool then "${pkg.steamcompattool}" else "${pkg}";
in
{
  commonOptions = {
    display = {
      width = mkOption {
        type = types.nullOr types.ints.unsigned;
        default = null;
        description = "Host primary display width in pixels.";
      };
      height = mkOption {
        type = types.nullOr types.ints.unsigned;
        default = null;
        description = "Host primary display height in pixels.";
      };
      refresh = mkOption {
        type = types.nullOr types.ints.unsigned;
        default = null;
        description = "Host primary display refresh rate in Hz.";
      };
      hdr = mkOption {
        type = types.nullOr types.bool;
        default = null;
        description = "Whether the host primary display supports HDR.";
      };
    };

    defaultProfiles = mkOption {
      type = types.listOf types.str;
      default = [ ];
      description = "Profiles enabled automatically on this host.";
    };

    defaultRunner = mkOption {
      type = types.nullOr types.str;
      default = null;
      description = "Default runner name from `runners` (or absolute path) used by `rigg steam-compat`.";
    };

    runners = mkOption {
      type = types.attrsOf runnerSubmodule;
      default = { };
      description = "Registered Proton/Wine compatibility tool packages.";
    };

    profiles = mkOption {
      type = types.attrsOf (types.submodule { options = profileOptions; });
      default = { };
      description = "Named composable launch profiles.";
    };

    games = mkOption {
      type = types.attrsOf (
        types.submodule {
          options = profileOptions // {
            steamAppId = mkOption {
              type = types.nullOr types.ints.unsigned;
              default = null;
              description = "Steam AppID matched automatically when run as `rigg %command%`.";
            };
            matchExe = mkOption {
              type = types.nullOr types.str;
              default = null;
              description = "Case-insensitive substring matched against the executable basename.";
            };
            exe = mkOption {
              type = types.nullOr types.str;
              default = null;
              description = "Direct-mode executable path launched via `rigg <game>`.";
            };
            args = mkOption {
              type = types.listOf types.str;
              default = [ ];
              description = "Default arguments passed to `exe` in direct mode.";
            };
            workingDir = mkOption {
              type = types.nullOr types.str;
              default = null;
              description = "Working directory for the game process.";
            };
            runner = mkOption {
              type = types.nullOr types.str;
              default = null;
              description = "Named runner from `runners` (or absolute path) used with `umu-run`.";
            };
            prefix = mkOption {
              type = types.nullOr types.str;
              default = null;
              description = "Explicit WINEPREFIX directory for `umu-run`.";
            };
            umuId = mkOption {
              type = types.nullOr types.str;
              default = null;
              description = "GAMEID passed to `umu-run` for umu-protonfixes (e.g. `umu-1245620`).";
            };
            profiles = mkOption {
              type = types.listOf types.str;
              default = [ ];
              description = "Named profiles enabled for this game.";
            };
            companions = mkOption {
              type = types.attrsOf companionSubmodule;
              default = { };
              description = "Companion apps (trainers, mod managers, helpers) for this game.";
            };
          };
        }
      );
      default = { };
      description = "Per-game launch rules and overrides.";
    };
  };

  inherit runnerPath;

  mkValidatedConfig =
    {
      pkgs,
      riggPkg,
      name,
      cfg,
      tools ? { },
    }:
    let
      raw = {
        version = 1;
        tools = dropNulls tools;
        display = dropNulls {
          inherit (cfg.display)
            width
            height
            refresh
            hdr
            ;
        };
        default_profiles = cfg.defaultProfiles;
        default_runner = cfg.defaultRunner;
        runners = lib.mapAttrs (
          _: r:
          dropNulls {
            path = runnerPath r.package;
            inherit (r) description;
          }
        ) cfg.runners;
        profiles = lib.mapAttrs (_: serializeProfile) cfg.profiles;
        games = lib.mapAttrs (
          _: g:
          (serializeProfile g)
          // (dropNulls {
            steam_app_id = g.steamAppId;
            match_exe = g.matchExe;
            working_dir = g.workingDir;
            umu_id = g.umuId;
            inherit (g)
              exe
              args
              runner
              prefix
              profiles
              ;
            companions = lib.mapAttrs (_: serializeCompanion) g.companions;
          })
        ) cfg.games;
      };
      jsonFile = pkgs.writeText "${name}.json" (builtins.toJSON raw);
    in
    pkgs.runCommand "${name}-validated.json" { } ''
      ${lib.getExe riggPkg} validate ${jsonFile}
      cp ${jsonFile} $out
    '';
}
