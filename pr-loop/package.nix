# `pr-loop`: the review-and-fix loop of a PR (pr-review and address-pr-review loop mode), and the
# `carry`, `cut` and `auto-merge` commands other skills run.
# `cargo test` runs in the check phase. The installed `gh` and `git` come first.
{
  pkgs,
  lib ? pkgs.lib,
}:
pkgs.rustPlatform.buildRustPackage {
  pname = "pr-loop";
  version = "0.1.0";
  src = lib.cleanSourceWith {
    src = ./.;
    name = "pr-loop-source";
    filter = path: _: baseNameOf path != "target";
  };
  cargoLock.lockFile = ./Cargo.lock;
  nativeBuildInputs = [ pkgs.makeWrapper ];
  nativeCheckInputs = [ pkgs.git ];
  postInstall = "wrapProgram $out/bin/pr-loop --suffix PATH : ${
    lib.makeBinPath [
      pkgs.gh
      pkgs.git
    ]
  }";
  meta.mainProgram = "pr-loop";
}
