{
  description = "rigg: composable NixOS-native game runner";

  inputs = {
    nixpkgs.url = "github:NixOS/nixpkgs/nixos-unstable";
    rust-overlay = {
      url = "github:oxalica/rust-overlay";
      inputs.nixpkgs.follows = "nixpkgs";
    };
    crane.url = "github:ipetkov/crane";
  };

  outputs =
    {
      self,
      nixpkgs,
      rust-overlay,
      crane,
    }:
    let
      supportedSystems = [
        "x86_64-linux"
        "aarch64-linux"
      ];

      forAllSystems =
        f:
        nixpkgs.lib.genAttrs supportedSystems (
          system:
          let
            pkgs = import nixpkgs {
              inherit system;
              overlays = [ (import rust-overlay) ];
            };
          in
          f { inherit pkgs system; }
        );

      toolchainChannel = (builtins.fromTOML (builtins.readFile ./rust-toolchain.toml)).toolchain.channel;
      workspaceVersion = (builtins.fromTOML (builtins.readFile ./Cargo.toml)).workspace.package.version;

      mkBuildRustToolchain = pkgs: pkgs.rust-bin.stable.${toolchainChannel}.minimal;
      mkDevRustToolchain = pkgs: pkgs.rust-bin.fromRustupToolchainFile ./rust-toolchain.toml;

      mkCrane =
        pkgs:
        let
          craneLib = (crane.mkLib pkgs).overrideToolchain mkBuildRustToolchain;
          devCraneLib = (crane.mkLib pkgs).overrideToolchain mkDevRustToolchain;
          src = pkgs.lib.cleanSourceWith {
            src = ./.;
            filter =
              path: type:
              (pkgs.lib.hasSuffix ".toml" path && pkgs.lib.hasInfix "/fixes/" path)
              || (craneLib.filterCargoSources path type);
          };
          commonArgs = {
            inherit src;
            pname = "rigg";
            version = workspaceVersion;
            strictDeps = true;
          };
          cargoArtifacts = craneLib.buildDepsOnly (commonArgs // { cargoExtraArgs = "-p rigg"; });
          devCargoArtifacts = devCraneLib.buildDepsOnly commonArgs;
        in
        {
          inherit
            craneLib
            devCraneLib
            commonArgs
            cargoArtifacts
            devCargoArtifacts
            ;
        };

      mkRigg =
        pkgs:
        let
          lib = pkgs.lib;
          c = mkCrane pkgs;
        in
        c.craneLib.buildPackage (
          c.commonArgs
          // {
            inherit (c) cargoArtifacts;
            cargoExtraArgs = "-p rigg";
            doCheck = false;
            nativeBuildInputs = [ pkgs.installShellFiles ];

            postInstall = lib.optionalString (pkgs.stdenv.buildPlatform.canExecute pkgs.stdenv.hostPlatform) ''
              installShellCompletion --cmd rigg \
                --bash <($out/bin/rigg completions bash) \
                --zsh <($out/bin/rigg completions zsh) \
                --fish <($out/bin/rigg completions fish)
            '';

            meta = {
              description = "Composable NixOS-native game runner";
              homepage = "https://github.com/flyewic/rigg";
              license = lib.licenses.asl20;
              mainProgram = "rigg";
              platforms = supportedSystems;
            };
          }
        );

      mkRiggCompat =
        pkgs: riggPkg:
        pkgs.stdenvNoCC.mkDerivation {
          pname = "rigg-steamcompattool";
          version = riggPkg.version or workspaceVersion;
          dontUnpack = true;
          outputs = [
            "out"
            "steamcompattool"
          ];

          installPhase = ''
            mkdir -p $out $steamcompattool
            cat > $steamcompattool/compatibilitytool.vdf <<'EOF'
            "compatibilitytools"
            {
              "compat_tools"
              {
                "rigg"
                {
                  "install_path" "."
                  "display_name" "rigg"
                  "from_oslist"  "windows"
                  "to_oslist"    "linux"
                }
              }
            }
            EOF
            cat > $steamcompattool/toolmanifest.vdf <<'EOF'
            "manifest"
            {
              "version" "2"
              "commandline" "/rigg-compat %verb%"
            }
            EOF
            cat > $steamcompattool/rigg-compat <<EOF
            #!${pkgs.runtimeShell}
            exec ${pkgs.lib.getExe riggPkg} steam-compat "\$@"
            EOF
            chmod +x $steamcompattool/rigg-compat
            ln -s $steamcompattool $out/steamcompattool
          '';

          meta = {
            description = "Steam Play compatibility tool wrapper for rigg";
            homepage = "https://github.com/flyewic/rigg";
            license = pkgs.lib.licenses.asl20;
            platforms = supportedSystems;
          };
        };
    in
    {
      packages = forAllSystems (
        { pkgs, ... }:
        let
          rigg = mkRigg pkgs;
          rigg-compat = mkRiggCompat pkgs rigg;
        in
        {
          inherit rigg rigg-compat;
          default = rigg;
        }
      );

      overlays.default = final: _prev: {
        rigg = self.packages.${final.stdenv.hostPlatform.system}.rigg;
        rigg-compat = self.packages.${final.stdenv.hostPlatform.system}.rigg-compat;
      };

      formatter = forAllSystems ({ pkgs, ... }: pkgs.nixfmt);

      nixosModules.default = import ./nix/nixos-module.nix { inherit self mkRiggCompat; };
      hjemModules.default = import ./nix/hjem-module.nix { inherit self mkRiggCompat; };

      checks = forAllSystems (
        { pkgs, system }:
        let
          c = mkCrane pkgs;
          rigg = self.packages.${system}.rigg;
          sampleConfig = pkgs.writeText "rigg-sample.json" (
            builtins.toJSON {
              version = 1;
              display = {
                width = 2560;
                height = 1440;
                refresh = 165;
                hdr = true;
              };
              default_profiles = [ "base" ];
              profiles = {
                base = {
                  systemd_scope = true;
                  gamemode = true;
                };
                hdr = {
                  gamescope = {
                    enabled = true;
                    hdr = true;
                  };
                };
              };
            }
          );
          nixosTest = nixpkgs.lib.nixosSystem {
            inherit system;
            modules = [
              self.nixosModules.default
              {
                fileSystems."/" = {
                  device = "/dev/null";
                  fsType = "ext4";
                };
                boot.loader.grub.device = "nodev";
                system.stateVersion = "25.05";
                programs.gamescope = {
                  enable = true;
                  capSysNice = false;
                };
                programs.rigg = {
                  enable = true;
                  enableBuiltInFixes = true;
                  savesDir = "/var/games/saves";
                  ludusaviPackage = pkgs.ludusavi;
                  display = {
                    width = 2560;
                    height = 1440;
                    refresh = 165;
                    hdr = false;
                  };
                  defaultProfiles = [ "base" ];
                  profiles.base.systemdScope = true;
                  games = {
                    cs2 = {
                      steamAppId = 730;
                      runner = "native";
                      profiles = [ "base" ];
                    };
                    # Partial override of a built-in fix must preserve built-in deps and saves.
                    elden-ring = {
                      profiles = [ "base" ];
                      saveBackup = true;
                    };
                  };
                };
              }
            ];
          };
          hjemEval = nixpkgs.lib.evalModules {
            class = "hjem";
            specialArgs = { inherit pkgs; };
            modules = [
              self.hjemModules.default
              {
                options.xdg.config.files = nixpkgs.lib.mkOption {
                  type = nixpkgs.lib.types.attrsOf nixpkgs.lib.types.anything;
                  default = { };
                };
                options.xdg.data.files = nixpkgs.lib.mkOption {
                  type = nixpkgs.lib.types.attrsOf nixpkgs.lib.types.anything;
                  default = { };
                };
                config.programs.rigg = {
                  enable = true;
                  linkSteamCompatTools = true;
                  # Cross-layer reference to a profile/runner defined in NixOS:
                  defaultProfiles = [ "base" ];
                  defaultRunner = "ge";
                  games.elden-ring = {
                    steamAppId = 1245620;
                    profiles = [ "hdr" ];
                    deps = [ "vcrun2022" ];
                    saves = [ "<appdata>/EldenRing" ];
                  };
                };
              }
            ];
          };
        in
        {
          validate-sample = pkgs.runCommand "rigg-validate-sample" { } ''
            ${pkgs.lib.getExe rigg} validate ${sampleConfig}
            touch $out
          '';
          nixos-module = pkgs.runCommand "rigg-nixos-module-check" { } ''
            cfg=${nixosTest.config.environment.etc."rigg/config.json".source}
            ${pkgs.lib.getExe pkgs.jq} -e '
              .saves_dir == "/var/games/saves"
              and (.tools.gamescope | type == "string" and endswith("/bin/gamescope"))
              and (.tools.ludusavi | type == "string" and endswith("/bin/ludusavi"))
              and (.games."elden-ring".deps | index("vcrun2022") != null)
              and (.games."elden-ring".saves | index("<appdata>/EldenRing") != null)
              and .games."elden-ring".save_backup == true
            ' "$cfg" > /dev/null
            cp "$cfg" $out
          '';
          hjem-module = hjemEval.config.xdg.config.files."rigg/nix.json".source;
          cargo-clippy = c.devCraneLib.cargoClippy (
            c.commonArgs
            // {
              cargoArtifacts = c.devCargoArtifacts;
              cargoClippyExtraArgs = "--workspace --all-targets -- -D warnings";
            }
          );
          cargo-test = c.devCraneLib.cargoTest (
            c.commonArgs
            // {
              cargoArtifacts = c.devCargoArtifacts;
              cargoTestExtraArgs = "--workspace";
            }
          );
          nixfmt = pkgs.runCommand "rigg-nixfmt-check" { } ''
            ${pkgs.lib.getExe pkgs.nixfmt} --check ${./flake.nix} ${./nix/options.nix} ${./nix/nixos-module.nix} ${./nix/hjem-module.nix}
            touch $out
          '';
        }
      );

      devShells = forAllSystems (
        { pkgs, ... }:
        {
          default = pkgs.mkShell {
            packages = [
              (mkDevRustToolchain pkgs)
              pkgs.nixfmt
            ];
          };
        }
      );
    };
}
