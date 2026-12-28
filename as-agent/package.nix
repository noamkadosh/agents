# `as-agent`: runs `gh` or `git` as one of the two agent GitHub Apps (ADR 18).
# `cargo test` runs in the check phase. The installed `gh` and `git` come first.
{
  pkgs,
  lib ? pkgs.lib,
}:
pkgs.rustPlatform.buildRustPackage {
  pname = "as-agent";
  version = "0.1.0";
  src = lib.cleanSourceWith {
    src = ./.;
    name = "as-agent-source";
    filter = path: _: baseNameOf path != "target";
  };
  cargoLock.lockFile = ./Cargo.lock;
  nativeBuildInputs = [ pkgs.makeWrapper ];
  nativeCheckInputs = [
    pkgs.git
    pkgs.openssl
  ];
  postInstall = "wrapProgram $out/bin/as-agent --suffix PATH : ${
    lib.makeBinPath [
      pkgs.gh
      pkgs.git
    ]
  }";
  meta.mainProgram = "as-agent";
}
