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

  configFile = shared.mkValidatedConfig {
    inherit pkgs cfg;
    riggPkg = cfg.package;
    name = "rigg-user-config";
    partial = true;
  };

  runnerLinks = lib.mapAttrs' (
    name: runner:
    lib.nameValuePair "Steam/compatibilitytools.d/${name}" {
      source = shared.runnerPath runner;
    }
  ) cfg.runners;

  riggCompatLink = lib.optionalAttrs cfg.enableSteamCompatTool (
    assert lib.assertMsg (
      !(cfg.runners ? rigg)
    ) "programs.rigg: cannot define a runner named `rigg` while `enableSteamCompatTool = true`";
    {
      "Steam/compatibilitytools.d/rigg".source = cfg.compatPackage.steamcompattool;
    }
  );
in
{
  _class = "hjem";

  options.programs.rigg = shared.commonOptions // {
    enable = mkEnableOption "rigg user configuration via hjem";

    package = mkOption {
      type = types.package;
      default = self.packages.${pkgs.stdenv.hostPlatform.system}.rigg;
      description = "The rigg package used for build-time config validation and compat wrapping.";
    };

    compatPackage = mkOption {
      type = types.package;
      default = mkRiggCompat pkgs cfg.package;
      defaultText = lib.literalExpression "mkRiggCompat pkgs config.programs.rigg.package";
      description = "The rigg Steam compatibility tool package wrapping `programs.rigg.package`.";
    };

    linkSteamCompatTools = mkOption {
      type = types.bool;
      default = false;
      description = "Symlink registered runners into ~/.local/share/Steam/compatibilitytools.d for Steam/Heroic/Lutris/Faugus.";
    };

    enableSteamCompatTool = mkOption {
      type = types.bool;
      default = false;
      description = "Also symlink `rigg` itself into ~/.local/share/Steam/compatibilitytools.d/rigg (leave false if NixOS module already wires it).";
    };
  };

  config = mkIf cfg.enable {
    xdg.config.files."rigg/nix.json".source = configFile;

    xdg.data.files = mkIf (cfg.linkSteamCompatTools || cfg.enableSteamCompatTool) (
      (lib.optionalAttrs cfg.linkSteamCompatTools runnerLinks) // riggCompatLink
    );
  };
}
