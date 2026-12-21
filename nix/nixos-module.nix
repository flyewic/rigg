{ self }:
{
  config,
  lib,
  pkgs,
  ...
}:
let
  inherit (lib)
    mkEnableOption
    mkIf
    mkOption
    types
    ;
  shared = import ./options.nix { inherit lib; };
  cfg = config.programs.rigg;

  gamescopePath =
    if config.programs.gamescope.enable then
      if config.programs.gamescope.capSysNice then
        "/run/wrappers/bin/gamescope"
      else
        "${pkgs.gamescope}/bin/gamescope"
    else
      null;

  tools = {
    systemd_run = "${pkgs.systemd}/bin/systemd-run";
    gamemoderun = lib.optionalString config.programs.gamemode.enable "${pkgs.gamemode}/bin/gamemoderun";
    gamescope = gamescopePath;
    mangohud = if cfg.mangohudPackage != null then "${cfg.mangohudPackage}/bin/mangohud" else null;
    umu_run = if cfg.umuPackage != null then "${cfg.umuPackage}/bin/umu-run" else null;
    winetricks =
      if cfg.winetricksPackage != null then "${cfg.winetricksPackage}/bin/winetricks" else null;
    fzf = if cfg.fzfPackage != null then "${cfg.fzfPackage}/bin/fzf" else null;
  };

  nonEmptyTools = lib.filterAttrs (_: v: v != null && v != "") tools;

  configFile = shared.mkValidatedConfig {
    inherit pkgs cfg;
    riggPkg = cfg.package;
    name = "rigg-system-config";
    tools = nonEmptyTools;
  };
in
{
  options.programs.rigg = shared.commonOptions // {
    enable = mkEnableOption "rigg composable NixOS game runner";

    package = mkOption {
      type = types.package;
      default = self.packages.${pkgs.stdenv.hostPlatform.system}.rigg;
      description = "The rigg package to install.";
    };

    wireSteamCompatTools = mkOption {
      type = types.bool;
      default = true;
      description = "Automatically add registered runners to programs.steam.extraCompatPackages.";
    };

    enableSteamCompatTool = mkOption {
      type = types.bool;
      default = true;
      description = "Register `rigg` itself as a Steam Play compatibility tool in programs.steam.extraCompatPackages.";
    };

    mangohudPackage = mkOption {
      type = types.nullOr types.package;
      default = null;
      description = "Optional mangohud package whose binary path is baked into /etc/rigg/config.json.";
    };

    umuPackage = mkOption {
      type = types.nullOr types.package;
      default = null;
      description = "Optional umu-launcher package whose `umu-run` binary path is baked into /etc/rigg/config.json.";
    };

    winetricksPackage = mkOption {
      type = types.nullOr types.package;
      default = null;
      description = "Optional winetricks package whose binary path is baked into /etc/rigg/config.json.";
    };

    fzfPackage = mkOption {
      type = types.nullOr types.package;
      default = pkgs.fzf;
      description = "fzf package used by interactive pickers like `rigg deps`.";
    };
  };

  config = mkIf cfg.enable {
    environment.systemPackages = [ cfg.package ];

    environment.etc."rigg/config.json".source = configFile;

    programs.steam.extraCompatPackages =
      (lib.optionals cfg.enableSteamCompatTool [
        self.packages.${pkgs.stdenv.hostPlatform.system}.rigg-compat
      ])
      ++ (lib.optionals cfg.wireSteamCompatTools (lib.mapAttrsToList (_: r: r.package) cfg.runners));
  };
}
