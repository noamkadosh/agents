# `agent-guard`: the PreToolUse hook that enforces agent rules. `cargo test` runs in the check phase.
{
  pkgs,
  lib ? pkgs.lib,
  # The repo rules file tests/homelab_rules.rs judges; homelab passes its own.
  homelabRules ? null,
}:
pkgs.rustPlatform.buildRustPackage {
  pname = "agent-guard";
  version = "0.1.0";
  src = lib.cleanSourceWith {
    src = ./.;
    name = "agent-guard-source";
    filter = path: _: baseNameOf path != "target";
  };
  cargoLock.lockFile = ./Cargo.lock;
  nativeCheckInputs = [ pkgs.git ];
  env = lib.optionalAttrs (homelabRules != null) { HOMELAB_GUARD_RULES = "${homelabRules}"; };
  meta.mainProgram = "agent-guard";
}
