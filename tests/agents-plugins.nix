{ pkgs, pkgsClaude }:

pkgs.runCommand "agents-plugins"
  {
    nativeBuildInputs = [
      pkgs.jq
      pkgsClaude.claude-code
    ];
  }
  ''
    cp -r ${../plugins} plugins
    chmod -R u+w plugins
    export HOME="$TMPDIR/home"
    mkdir "$HOME"
    sources=$(jq -r '.plugins[].source' plugins/.claude-plugin/marketplace.json)
    [ -n "$sources" ] || { echo "marketplace.json lists no plugins" >&2; exit 1; }
    for dir in plugins/*/; do
      grep -qxF "./$(basename "$dir")" <<<"$sources" || { echo "$dir is not listed in marketplace.json" >&2; exit 1; }
    done
    for source in $sources; do
      echo "== $source"
      claude plugin validate "plugins/$source"
      claude plugin test "plugins/$source"
    done
    # Memory-limit settings of consuming machines depend on these names. Claude Code ignores unknown variables,
    # so after a rename agent commands would run without a limit and nothing else would fail.
    for name in CLAUDE_CODE_TOOL_MEMORY_LIMIT CLAUDE_CODE_TOOL_MEMORY_CGROUP_EXCLUDE claude-code-bash; do
      grep -rqF "$name" ${pkgsClaude.claude-code}/bin || { echo "Claude Code no longer knows $name" >&2; exit 1; }
    done
    touch "$out"
  ''
