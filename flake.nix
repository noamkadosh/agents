{
  description = "Shared agent setup: global AGENTS.md, skills, subagents and harness settings";

  inputs = {
    # For this flake's packages and checks. The module uses the consumer's pkgs.
    nixpkgs.url = "github:NixOS/nixpkgs/nixos-26.11";
    # Claude Code alone, for the plugin check: master gets its version bumps first.
    nixpkgs-claude.url = "github:NixOS/nixpkgs/master";
    # For the module's check only.
    home-manager = {
      url = "github:nix-community/home-manager/release-26.11";
      inputs.nixpkgs.follows = "nixpkgs";
    };
    mattpocock-skills = {
      url = "github:mattpocock/skills";
      flake = false;
    };
    eli5 = {
      url = "github:DreambigOu/ELI5";
      flake = false;
    };
    # Not in nixpkgs; upstream builds it with uv2nix against its own pinned nixpkgs.
    serena.url = "github:oraios/serena";
  };

  outputs =
    {
      self,
      nixpkgs,
      nixpkgs-claude,
      home-manager,
      mattpocock-skills,
      eli5,
      serena,
    }:
    let
      inherit (nixpkgs) lib;
      forSystems =
        systems: f:
        lib.genAttrs systems (
          system:
          f (
            import nixpkgs {
              inherit system;
              config.allowUnfree = true;
            }
          )
        );
      crates = pkgs: {
        agent-guard = import ./guard/package.nix { inherit pkgs; };
        agent-log = import ./log/package.nix { inherit pkgs; };
        as-agent = import ./as-agent/package.nix { inherit pkgs; };
        pr-loop = import ./pr-loop/package.nix { inherit pkgs; };
      };
    in
    {
      homeManagerModules.default = import ./module.nix {
        mattpocockSkills = mattpocock-skills;
        eli5Src = eli5;
        serenaPackages = serena.packages;
      };

      packages = forSystems [ "x86_64-linux" "aarch64-linux" "aarch64-darwin" ] (
        pkgs:
        crates pkgs
        // {
          skill-evals = import ./evals/package.nix { inherit pkgs; };

          # Pinned tools for bin/check-fast; it builds this once and roots it in the worktree's git dir.
          check-fast-tools = pkgs.buildEnv {
            name = "check-fast-tools";
            paths = with pkgs; [
              nixfmt
              statix
              actionlint
              ast-grep
              esbuild
              jq
              shellcheck
            ];
          };

          # The skill scripts and the eval runner are node, and their tests drive git.
          agents-tools = pkgs.buildEnv {
            name = "agents-tools";
            paths = with pkgs; [
              nodejs
              git
            ];
          };

          # jq and ripgrep serve check-exact-versions.sh; gcc links proc-macro and build-script crates.
          clippy-tools = pkgs.buildEnv {
            name = "clippy-tools";
            paths = with pkgs; [
              cargo
              clippy
              rustfmt
              rustc
              gcc
              jq
              ripgrep
            ];
          };
        }
      );

      formatter = forSystems [ "x86_64-linux" "aarch64-linux" "aarch64-darwin" ] (pkgs: pkgs.nixfmt);

      # Each crate's check phase runs its tests.
      checks = forSystems [ "x86_64-linux" ] (
        pkgs:
        crates pkgs
        // {
          agents-module = import ./tests/agents-module.nix {
            inherit pkgs home-manager;
            agentsHomeModule = self.homeManagerModules.default;
          };
          agents-plugins = import ./tests/agents-plugins.nix {
            inherit pkgs;
            pkgsClaude = import nixpkgs-claude {
              inherit (pkgs.stdenv.hostPlatform) system;
              config.allowUnfree = true;
            };
          };
        }
      );
    };
}
