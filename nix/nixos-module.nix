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

  tools = {
    systemd_run = "${pkgs.systemd}/bin/systemd-run";
    gamemoderun = lib.optionalString config.programs.gamemode.enable "${pkgs.gamemode}/bin/gamemoderun";
    gamescope = lib.optionalString config.programs.gamescope.enable "${pkgs.gamescope}/bin/gamescope";
    mangohud = if cfg.mangohudPackage != null then "${cfg.mangohudPackage}/bin/mangohud" else null;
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

    mangohudPackage = mkOption {
      type = types.nullOr types.package;
      default = null;
      description = "Optional mangohud package whose binary path is baked into /etc/rigg/config.json.";
    };
  };

  config = mkIf cfg.enable {
    environment.systemPackages = [ cfg.package ];

    environment.etc."rigg/config.json".source = configFile;

    programs.steam.extraCompatPackages = mkIf cfg.wireSteamCompatTools (
      lib.mapAttrsToList (_: r: r.package) cfg.runners
    );
  };
}
