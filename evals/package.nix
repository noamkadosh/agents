{ pkgs }:

let
  inherit (pkgs) lib;
  runner = lib.fileset.toSource {
    root = ./.;
    fileset = lib.fileset.fileFilter (
      file: file.hasExt "mjs" && !lib.hasSuffix ".test.mjs" file.name
    ) ./.;
  };
in
# `claude` is deliberately not an input: the sessions run the one the user has installed.
pkgs.writeShellApplication {
  name = "skill-evals";
  # The sessions and fixtures inherit PATH, so the project's own tools must come first: node is
  # called by store path and git is only a fallback.
  text = ''
    export PATH="''${PATH:+$PATH:}${lib.makeBinPath [ pkgs.git ]}"
    exec ${lib.getExe pkgs.nodejs} ${runner}/run.mjs --project "$@"
  '';
}
