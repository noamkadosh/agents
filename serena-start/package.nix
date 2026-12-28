# `serena-start`: the command Claude registers for Serena. Its behaviour is tested through that
# registration, in tests/serena-start.sh.
{
  pkgs,
  lib ? pkgs.lib,
}:
pkgs.rustPlatform.buildRustPackage {
  pname = "serena-start";
  version = "0.1.0";
  src = lib.cleanSourceWith {
    src = ./.;
    name = "serena-start-source";
    filter = path: _: baseNameOf path != "target";
  };
  cargoLock.lockFile = ./Cargo.lock;
  # Compiled in: Claude may start it with no git on PATH.
  env.SERENA_START_GIT = lib.getExe pkgs.git;
  meta.mainProgram = "serena-start";
}
