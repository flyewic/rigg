{ self, mkRiggCompat }:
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
        "${config.security.wrapperDir}/gamescope"
      else
        "${config.programs.gamescope.package}/bin/gamescope"
    else
      null;

  tools = {
    systemd_run = "${config.systemd.package}/bin/systemd-run";
    gamemoderun =
      if config.programs.gamemode.enable then
        "${config.programs.gamemode.package}/bin/gamemoderun"
      else
        null;
    gamescope = gamescopePath;
    mangohud = if cfg.mangohudPackage != null then "${cfg.mangohudPackage}/bin/mangohud" else null;
    umu_run = if cfg.umuPackage != null then "${cfg.umuPackage}/bin/umu-run" else null;
    winetricks =
      if cfg.winetricksPackage != null then "${cfg.winetricksPackage}/bin/winetricks" else null;
    fzf = if cfg.fzfPackage != null then "${cfg.fzfPackage}/bin/fzf" else null;
    ludusavi = if cfg.ludusaviPackage != null then "${cfg.ludusaviPackage}/bin/ludusavi" else null;
  };

  nonEmptyTools = lib.filterAttrs (_: v: v != null && v != "") tools;

  configFile = shared.mkValidatedConfig {
    inherit pkgs cfg;
    riggPkg = cfg.package;
    name = "rigg-system-config";
    tools = nonEmptyTools;
  };

  steamRunnerPackages = lib.filter (p: p != null && p ? steamcompattool) (
    lib.mapAttrsToList (_: r: r.package) cfg.runners
  );
in
{
  _class = "nixos";

  options.programs.rigg = shared.commonOptions // {
    enable = mkEnableOption "rigg composable NixOS game runner";

    package = mkOption {
      type = types.package;
      default = self.packages.${pkgs.stdenv.hostPlatform.system}.rigg;
      description = "The rigg package to install.";
    };

    compatPackage = mkOption {
      type = types.package;
      default = mkRiggCompat pkgs cfg.package;
      defaultText = lib.literalExpression "mkRiggCompat pkgs config.programs.rigg.package";
      description = "The rigg Steam compatibility tool package wrapping `programs.rigg.package`.";
    };

    wireSteamCompatTools = mkOption {
      type = types.bool;
      default = true;
      description = "Automatically add registered Steam-compatible runners to programs.steam.extraCompatPackages.";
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
      default = null;
      description = "Optional fzf package whose binary path is baked into /etc/rigg/config.json (falls back to `fzf` on PATH).";
    };

    ludusaviPackage = mkOption {
      type = types.nullOr types.package;
      default = null;
      description = "Optional ludusavi package whose binary path is baked into /etc/rigg/config.json (falls back to `ludusavi` on PATH).";
    };
  };

  config = mkIf cfg.enable {
    environment.systemPackages = [ cfg.package ];

    environment.etc."rigg/config.json".source = configFile;

    programs.steam.extraCompatPackages = mkIf config.programs.steam.enable (
      (lib.optionals cfg.enableSteamCompatTool [ cfg.compatPackage ])
      ++ (lib.optionals cfg.wireSteamCompatTools steamRunnerPackages)
    );
  };
}
