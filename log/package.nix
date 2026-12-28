# `agent-log`: reads Claude Code session transcripts and keeps the PR scorecard. `cargo test` runs
# in the check phase. The installed `gh` comes first; the one here is for a bare environment.
{
  pkgs,
  lib ? pkgs.lib,
}:
pkgs.rustPlatform.buildRustPackage {
  pname = "agent-log";
  version = "0.1.0";
  src = lib.cleanSourceWith {
    src = ./.;
    name = "agent-log-source";
    filter = path: _: baseNameOf path != "target";
  };
  cargoLock.lockFile = ./Cargo.lock;
  nativeBuildInputs = [ pkgs.makeWrapper ];
  postInstall = "wrapProgram $out/bin/agent-log --suffix PATH : ${lib.makeBinPath [ pkgs.gh ]}";
  meta.mainProgram = "agent-log";
}
