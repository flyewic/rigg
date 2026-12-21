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
        type = types.nullOr types.ints.u32;
        default = null;
        description = "Output width (-W). Falls back to display.width.";
      };
      height = mkOption {
        type = types.nullOr types.ints.u32;
        default = null;
        description = "Output height (-H). Falls back to display.height.";
      };
      refresh = mkOption {
        type = types.nullOr types.ints.u32;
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
        type = types.nullOr types.str;
        default = null;
        description = "Executable path (Windows .exe or native Linux binary).";
      };
      args = mkOption {
        type = types.nullOr (types.listOf types.str);
        default = null;
        description = "Arguments passed to the companion executable.";
      };
      workingDir = mkOption {
        type = types.nullOr types.str;
        default = null;
        description = "Optional working directory (defaults to exe's parent directory when absolute).";
      };
      autoStart = mkOption {
        type = types.nullOr types.bool;
        default = null;
        description = "Launch automatically alongside the main game (defaults to true).";
      };
      inPrefix = mkOption {
        type = types.nullOr types.bool;
        default = null;
        description = "Run inside the game's Wine/Proton prefix via umu-run/proton (null = auto-detect).";
      };
      delayMs = mkOption {
        type = types.nullOr types.ints.unsigned;
        default = null;
        description = "Delay in milliseconds after the main game starts before launching.";
      };
      killOnExit = mkOption {
        type = types.nullOr types.bool;
        default = null;
        description = "Terminate the companion process group when the main game exits (defaults to true).";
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
        type = types.nullOr types.package;
        default = null;
        description = "Compatibility tool package (e.g. pkgs.proton-ge-bin).";
      };
      path = mkOption {
        type = types.nullOr types.str;
        default = null;
        description = "Explicit filesystem path to a runner directory (alternative to `package`).";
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

  builtinFixFiles = builtins.readDir ../fixes;
  builtinFixTomls = lib.filterAttrs (
    name: type: type == "regular" && lib.hasSuffix ".toml" name
  ) builtinFixFiles;
  builtinGames = lib.mapAttrs' (
    filename: _:
    let
      slug = lib.removeSuffix ".toml" filename;
      raw = builtins.fromTOML (builtins.readFile (../fixes + "/${filename}"));
      gameEntry = dropNulls {
        steam_app_id = raw.steam_app_id or null;
        umu_id = raw.umu_id or null;
        runner = raw.runner or null;
        args = raw.args or null;
        deps = raw.deps or null;
        saves = raw.saves or null;
        ludusavi_name = raw.name or null;
        env = raw.env or null;
      };
    in
    lib.nameValuePair slug gameEntry
  ) builtinFixTomls;

  runnerPath =
    runner:
    if runner.path != null then
      runner.path
    else if runner.package != null then
      if runner.package ? steamcompattool then
        "${runner.package.steamcompattool}"
      else
        "${runner.package}"
    else
      "";
in
{
  commonOptions = {
    display = {
      width = mkOption {
        type = types.nullOr types.ints.u32;
        default = null;
        description = "Host primary display width in pixels.";
      };
      height = mkOption {
        type = types.nullOr types.ints.u32;
        default = null;
        description = "Host primary display height in pixels.";
      };
      refresh = mkOption {
        type = types.nullOr types.ints.u32;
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
      type = types.nullOr (types.listOf types.str);
      default = null;
      description = "Profiles enabled automatically on this host (`[]` clears lower layers).";
    };

    defaultRunner = mkOption {
      type = types.nullOr types.str;
      default = null;
      description = "Default runner name from `runners` (or absolute path, or `\"native\"`) used by `rigg steam-compat`.";
    };

    enableBuiltInFixes = mkOption {
      type = types.bool;
      default = false;
      description = "Include rigg's committed `fixes/*.toml` game recipes as lowest-precedence defaults (user `games` entries always override them).";
    };

    savesDir = mkOption {
      type = types.nullOr types.str;
      default = null;
      description = "Base directory for external savegame symlinks, snapshots, and ludusavi backups (defaults to `$XDG_DATA_HOME/rigg/saves`).";
    };

    runners = mkOption {
      type = types.attrsOf runnerSubmodule;
      default = { };
      description = "Registered Proton/Wine compatibility tool packages or paths.";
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
              type = types.nullOr (types.listOf types.str);
              default = null;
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
              description = "Named runner from `runners`, `\"native\"`, or absolute path.";
            };
            prefix = mkOption {
              type = types.nullOr types.str;
              default = null;
              description = "Explicit WINEPREFIX directory for `umu-run` / `winetricks`.";
            };
            umuId = mkOption {
              type = types.nullOr types.str;
              default = null;
              description = "GAMEID passed to `umu-run` for umu-protonfixes (e.g. `umu-1245620`).";
            };
            profiles = mkOption {
              type = types.nullOr (types.listOf types.str);
              default = null;
              description = "Named profiles enabled for this game.";
            };
            companions = mkOption {
              type = types.attrsOf companionSubmodule;
              default = { };
              description = "Companion apps (trainers, mod managers, helpers) for this game.";
            };
            saves = mkOption {
              type = types.nullOr (types.listOf types.str);
              default = null;
              description = "Prefix-relative savegame paths symlinked outside the prefix under `savesDir` (`[]` clears built-in/lower-layer saves).";
            };
            saveBackup = mkOption {
              type = types.nullOr types.bool;
              default = null;
              description = "Automatically run `ludusavi backup` after this game exits.";
            };
            ludusaviName = mkOption {
              type = types.nullOr types.str;
              default = null;
              description = "Optional game title passed to `ludusavi` (defaults to the game key or built-in recipe name).";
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
      partial ? false,
    }:
    let
      raw = dropNulls {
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
        saves_dir = cfg.savesDir;
        runners = lib.mapAttrs (
          _: r:
          dropNulls {
            path = runnerPath r;
            inherit (r) description;
          }
        ) cfg.runners;
        profiles = lib.mapAttrs (_: serializeProfile) cfg.profiles;
        games =
          let
            userGames = lib.mapAttrs (
              _: g:
              (serializeProfile g)
              // (dropNulls {
                steam_app_id = g.steamAppId;
                match_exe = g.matchExe;
                working_dir = g.workingDir;
                umu_id = g.umuId;
                save_backup = g.saveBackup;
                ludusavi_name = g.ludusaviName;
                inherit (g)
                  exe
                  args
                  runner
                  prefix
                  profiles
                  saves
                  ;
                companions = lib.mapAttrs (_: serializeCompanion) g.companions;
              })
            ) cfg.games;
            mergeGame =
              base: overlay:
              let
                appendUnique = a: b: lib.unique (a ++ b);
                baseClean = base;
                overlayClean = lib.filterAttrs (
                  k: v:
                  !(
                    builtins.elem k [
                      "deps"
                      "unset_env"
                      "pre_hooks"
                      "post_hooks"
                    ]
                    && v == [ ]
                  )
                ) overlay;
              in
              (lib.recursiveUpdate baseClean overlayClean)
              // (lib.optionalAttrs (base ? deps && overlay ? deps && overlay.deps != [ ]) {
                deps = appendUnique base.deps overlay.deps;
              })
              // (lib.optionalAttrs (base ? unset_env && overlay ? unset_env && overlay.unset_env != [ ]) {
                unset_env = appendUnique base.unset_env overlay.unset_env;
              })
              // (lib.optionalAttrs (base ? pre_hooks && overlay ? pre_hooks && overlay.pre_hooks != [ ]) {
                pre_hooks = appendUnique base.pre_hooks overlay.pre_hooks;
              })
              // (lib.optionalAttrs (base ? post_hooks && overlay ? post_hooks && overlay.post_hooks != [ ]) {
                post_hooks = appendUnique base.post_hooks overlay.post_hooks;
              });
            mergedBuiltinAndUser =
              builtinGames
              // (lib.mapAttrs (
                name: userGame: if builtinGames ? ${name} then mergeGame builtinGames.${name} userGame else userGame
              ) userGames);
          in
          if cfg.enableBuiltInFixes then mergedBuiltinAndUser else userGames;
      };
      jsonFile = pkgs.writeText "${name}.json" (builtins.toJSON raw);
      validateArgs = lib.optionalString partial "--partial ";
    in
    pkgs.runCommand "${name}-validated.json" { } ''
      ${lib.getExe riggPkg} validate ${validateArgs}${jsonFile}
      cp ${jsonFile} $out
    '';
}
