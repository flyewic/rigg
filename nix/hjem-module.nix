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

  configFile = shared.mkValidatedConfig {
    inherit pkgs cfg;
    riggPkg = cfg.package;
    name = "rigg-user-config";
  };
in
{
  options.programs.rigg = shared.commonOptions // {
    enable = mkEnableOption "rigg user configuration via hjem";

    package = mkOption {
      type = types.package;
      default = self.packages.${pkgs.stdenv.hostPlatform.system}.rigg;
      description = "The rigg package used for build-time config validation.";
    };

    linkSteamCompatTools = mkOption {
      type = types.bool;
      default = false;
      description = "Symlink registered runners into ~/.steam/root/compatibilitytools.d for Heroic/Lutris/Faugus.";
    };
  };

  config = mkIf cfg.enable {
    xdg.config.files."rigg/nix.json".source = configFile;

    files = mkIf cfg.linkSteamCompatTools (
      (lib.mapAttrs' (
        name: runner:
        lib.nameValuePair ".steam/root/compatibilitytools.d/${name}" {
          source = shared.runnerPath runner.package;
        }
      ) cfg.runners)
      // {
        ".steam/root/compatibilitytools.d/rigg".source =
          self.packages.${pkgs.stdenv.hostPlatform.system}.rigg-compat;
      }
    );
  };
}
