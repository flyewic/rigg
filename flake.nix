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

      mkRigg =
        pkgs:
        let
          lib = pkgs.lib;
          craneLib = (crane.mkLib pkgs).overrideToolchain mkBuildRustToolchain;
          src = craneLib.cleanCargoSource ./.;

          commonArgs = {
            inherit src;
            pname = "rigg";
            version = workspaceVersion;
            strictDeps = true;
            cargoExtraArgs = "-p rigg";
            doCheck = false;
          };

          cargoArtifacts = craneLib.buildDepsOnly commonArgs;
        in
        craneLib.buildPackage (
          commonArgs
          // {
            inherit cargoArtifacts;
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
        pkgs.runCommand "rigg-steamcompattool" { } ''
          mkdir -p $out
          cat > $out/compatibilitytool.vdf <<'EOF'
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
          cat > $out/toolmanifest.vdf <<'EOF'
          "manifest"
          {
            "version" "2"
            "commandline" "/rigg-compat %verb%"
          }
          EOF
          cat > $out/rigg-compat <<EOF
          #!${pkgs.runtimeShell}
          exec ${pkgs.lib.getExe riggPkg} steam-compat "\$@"
          EOF
          chmod +x $out/rigg-compat
        '';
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
      };

      nixosModules.default = import ./nix/nixos-module.nix { inherit self; };
      hjemModules.default = import ./nix/hjem-module.nix { inherit self; };

      checks = forAllSystems (
        { pkgs, system }:
        let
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
                  capSysNice = true;
                };
                programs.rigg = {
                  enable = true;
                  display = {
                    width = 2560;
                    height = 1440;
                    refresh = 165;
                    hdr = false;
                  };
                  defaultProfiles = [ "base" ];
                  profiles.base.systemdScope = true;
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
          nixos-module = nixosTest.config.environment.etc."rigg/config.json".source;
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
