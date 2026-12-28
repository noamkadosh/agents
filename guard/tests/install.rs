//! `install-ephemeral` (ask) and `install-global` (deny), through the built binary.
#![expect(
    clippy::unwrap_used,
    clippy::expect_used,
    reason = "integration-test helpers sit outside #[test] fns, so clippy treats them as production; a failed setup should fail the test"
)]
#[expect(
    dead_code,
    reason = "helpers shared across test crates; not every crate uses all"
)]
mod common;
use common::Guard;

fn bash(guard: &Guard, command: &str) -> common::Output {
    guard.hook("Bash", serde_json::json!({ "command": command }), None)
}

#[test]
fn one_shot_runners_ask() {
    let guard = Guard::new();
    for command in [
        "npx create-foo",
        "bunx cowsay hi",
        "pnpm dlx create-foo",
        "rtk npx create-foo",
        "rtk run 'pnpm dlx create-foo'",
        "cd /x && npx tsc --init",
        "FOO=1 bunx foo | cat",
        "bash -c 'pnpm dlx foo'",
    ] {
        let out = bash(&guard, command);
        assert_eq!(out.decision().as_deref(), Some("ask"), "{command}");
        assert!(out.reason().contains("install-ephemeral"), "{command}");
    }
}

#[test]
fn every_fetch_and_run_spelling_asks_and_names_a_pinned_route() {
    let guard = Guard::new();
    for command in [
        "npm exec create-foo",
        "npm x create-foo",
        "yarn dlx create-foo",
        "bun x cowsay hi",
        "pnpx create-foo",
        "pnpm -C app dlx create-foo",
        "pnpm --filter app dlx create-foo",
        "pnpm --silent dlx create-foo",
        "pnpm --filter=app dlx create-foo",
        "npm --prefix app exec create-foo",
        "npm -w app x create-foo",
        "yarn --cwd app dlx create-foo",
        "bun --cwd app x cowsay",
        "cd /x && rtk npm exec -- create-foo",
    ] {
        let out = bash(&guard, command);
        assert_eq!(out.decision().as_deref(), Some("ask"), "{command}");
        assert!(out.reason().contains("install-ephemeral"), "{command}");
        assert!(out.reason().contains("`pnpm exec`"), "{command}");
        assert!(out.reason().contains("`--save-exact`"), "{command}");
    }
}

#[test]
fn pinned_runs_scaffolding_and_lockfile_installs_pass() {
    let guard = Guard::new();
    for command in [
        "pnpm exec tsc",
        "pnpm -C app exec tsc",
        "yarn exec tsc",
        "npm create vite",
        "npm init -y",
        "npm run x",
        "npm run dlx",
        "bun run x",
        "npm ci",
        "pnpm install --frozen-lockfile",
        "yarn install --immutable",
        "bun install",
        "pnpm --filter x run build",
        "pnpm -C dlx install",
    ] {
        let out = bash(&guard, command);
        assert!(out.is_allow(), "{command}: {}", out.stdout);
    }
    assert!(guard.log().is_empty());
}

#[test]
fn global_installs_are_denied_with_a_home_manager_pointer() {
    let guard = Guard::new();
    for command in [
        "npm i -g typescript",
        "npm install -g typescript",
        "npm install --global typescript",
        "npm install typescript -g",
        "pnpm add -g typescript",
        "pnpm add --global typescript",
        "yarn global add typescript",
        "brew install jq",
        "rtk brew install jq",
        "rtk proxy npm i -g foo",
        "sudo -n true; brew install jq",
        "cd /x && npm i -g foo",
    ] {
        let out = bash(&guard, command);
        assert_eq!(out.decision().as_deref(), Some("deny"), "{command}");
        assert!(out.reason().contains("home-manager"), "{command}");
        assert!(out.reason().contains("install-global"), "{command}");
    }
}

#[test]
fn local_installs_and_lockfile_runs_pass() {
    let guard = Guard::new();
    for command in [
        "pnpm install",
        "pnpm run x",
        "pnpm exec tsc",
        "pnpm add left-pad",
        "npm i",
        "npm install left-pad",
        "npm run build",
        "brew list",
        "echo npx is a runner",
        "git commit -m 'npm i -g x'",
        "rg dlx src",
    ] {
        let out = bash(&guard, command);
        assert!(out.is_allow(), "{command}");
    }
    assert!(guard.log().is_empty());
}

#[test]
fn non_bash_tools_are_ignored() {
    let guard = Guard::new();
    let out = guard.hook("Read", serde_json::json!({ "file_path": "/tmp/npx" }), None);
    assert!(out.is_allow());
}

#[test]
fn heredoc_text_is_data_unless_a_shell_reads_it() {
    let guard = Guard::new();
    let text = "cat > /tmp/x <<'EOF'\nnpx create-foo\nbrew install jq\nEOF";
    assert!(bash(&guard, text).is_allow());
    for (command, decision) in [
        ("bash <<'EOF'\nbrew install jq\nEOF", "deny"),
        ("cat <<EOF | sh\nnpx create-foo\nEOF", "ask"),
    ] {
        let out = bash(&guard, command);
        assert_eq!(out.decision().as_deref(), Some(decision), "{command}");
    }
}

#[test]
fn heredoc_text_stays_data_when_a_title_or_nix_names_a_runner() {
    let guard = Guard::new();
    let captured = |then: &str| format!("BODY=$(cat <<'EOF'\nbrew install jq\nEOF\n)\n{then}");
    for command in [
        "gh issue create --title 'feat: eval gate for skills' --body-file - <<'EOF'\nbrew install jq\nEOF".to_string(),
        "gh issue create --title 'docs: one source of truth' --body-file - <<'EOF'\nbrew install jq\nEOF".to_string(),
        captured("rtk gh pr edit 1 --body \"$BODY\""),
        captured("rtk proxy gh pr edit 1 --body \"$BODY\""),
        "nix run nixpkgs#python3 -- - <<'EOF'\nbrew install jq\nEOF".to_string(),
    ] {
        let out = bash(&guard, &command);
        assert!(out.is_allow(), "{command}: {}", out.stdout);
    }
}

fn captured(then: &str) -> String {
    format!("s=$(cat <<'EOF'\nbrew install jq\nEOF\n)\n{then}")
}

fn fed(line: &str) -> String {
    format!("{line} <<'EOF'\nbrew install jq\nEOF")
}

#[test]
fn a_shell_started_by_nix_or_a_quoted_runner_reads_the_heredoc() {
    let guard = Guard::new();
    let commands = [
        "nix develop",
        "sudo nix develop",
        "nix --option sandbox false develop",
        "rtk run 'nix develop'",
        "rtk err 'nix develop'",
        "rtk run 'nix develop' 2>&1",
        "flock /tmp/l -c 'nix develop'",
        "env -S 'nix develop'",
        "nix develop -c nix shell nixpkgs#jq -c bash",
        "nix run nixpkgs#bash -- -s",
        "rtk nix run nixpkgs#bash -- -s",
        "rtk err 'eval \"$(cat)\"'",
    ]
    .map(fed);
    for command in commands {
        let out = bash(&guard, &command);
        assert_eq!(out.decision().as_deref(), Some("deny"), "{command}");
    }
}

#[test]
fn a_heredoc_stays_data_when_quoted_text_only_names_a_runner() {
    let guard = Guard::new();
    let mut commands: Vec<String> = [
        "gh issue create --title 'docs: explain nix develop' --body-file -",
        "gh issue create --title 'docs: document nix run nixpkgs#bash' --body-file -",
        "gh issue create --title 'docs: explain `nix develop`' --body-file -",
        "nix eval --json -f -",
        "git commit -m 'nix develop' -F -",
        "rtk nix eval --json -f -",
        "nix develop -c nix eval --json -f -",
        "gh pr edit 1 --title \"fix: parse; eval later\" --body-file -",
        "gh pr edit 1 --title \"a | eval b\" --body-file -",
        "gh pr edit 1 --title 'explain `eval` use' --body-file -",
        "gh pr edit 1 --title 'fix: drop `eval`' --body-file -",
        "gh pr edit 1 --title 'docs: explain `source`' --body-file -",
        "gh pr edit 1 --title 'fix: drop `parallel`' --body-file -",
    ]
    .map(fed)
    .to_vec();
    commands.extend(
        [
            "gh pr edit 1 --body \"$s\" --title \"fix: parse; eval later\"",
            "gh pr edit 1 --body \"$s\" --title \"docs: build && eval gate\"",
            "gh pr edit 1 --body \"$s\" --title \"a | eval b\"",
            "gh pr edit 1 --body \"$s\" --title 'explain `eval` use'",
            "trap 'rm -f \"$tmp\"' EXIT",
            "rtk test cargo test --manifest-path \"$PWD/Cargo.toml\"",
            "rtk run gh pr edit 1 --body \"$s\"",
        ]
        .map(captured),
    );
    for command in commands {
        let out = bash(&guard, &command);
        assert!(out.is_allow(), "{command}: {}", out.stdout);
    }
}

#[test]
fn a_captured_heredoc_is_text_however_it_is_run_later() {
    let guard = Guard::new();
    for command in [
        "rtk run \"$s\"",
        "rtk proxy $s",
        "builtin eval \"$s\"",
        "out=\"$(eval \"$s\")\"",
        "echo $(eval \"$s\")",
        "true && eval \"$s\"",
        "\"$(cd /tmp && nix develop <<< \"$s\")\"",
        "out=\"$(cd /tmp && eval \"$s\")\"",
        "cat <(eval \"$s\")",
        "tee >(eval \"$s\")",
        "trap 'eval \"$s\"' EXIT",
        "trap \"$s\" EXIT",
        "trap -- 'if true; then $s; fi' EXIT",
        "rtk err \"$s\"",
        "rtk test \"$s\"",
        "rtk summary \"$s\"",
        "echo \"$( eval \"$s\")\"",
        "echo \"$(FOO=1 eval \"$s\")\"",
        "echo \"$(builtin eval \"$s\")\"",
        "echo \"$(if true; then eval \"$s\"; fi)\"",
    ]
    .map(captured)
    {
        let out = bash(&guard, &command);
        assert!(out.is_allow(), "{command}: {}", out.stdout);
    }
}

fn piped(rest: &str) -> String {
    format!("cat <<'EOF' | {rest}\nbrew install jq\nEOF")
}

#[test]
fn a_shell_after_a_piped_loop_group_or_subshell_reads_the_heredoc() {
    let guard = Guard::new();
    for command in [
        "while read -r l; do echo \"$l\"; done | bash",
        "while read -r l; do echo \"$l\"; done 2>/dev/null | sed s/a/b/ | bash",
        "{ cat; } | bash",
        "(cat) | bash",
        "(cat) 2>/dev/null | bash",
        "((cat); true) | bash",
        "if true; then cat; fi | sh",
        "while if read -r l; then true; fi; do echo \"$l\"; done | bash",
        "while read -r l; do case $l in a) echo b ;; *) echo \"$l\" ;; esac; done | bash",
        "{ (cat); } | { cat; } | bash",
        "\\\n  while read -r l; do echo \"$l\"; done | \\\n  bash",
        "(cat) \\\n  | bash",
        "{ time -p { cat; }; } | bash",
        "while read -r l; do n=$(for i in 1 2; do echo $i; done | wc -l); done | bash",
        "while read -r l; do n=$(for i in 1 2; do echo $i; done); done | bash",
        "while read -r l; do n=$( { echo 1; } ); done | bash",
        "tee >(while read -r l; do echo \"$l\"; done) | bash",
    ]
    .map(piped)
    {
        let out = bash(&guard, &command);
        assert_eq!(out.decision().as_deref(), Some("deny"), "{command}");
    }
}

#[test]
fn a_shell_outside_the_pipeline_of_a_loop_group_or_subshell_does_not() {
    let guard = Guard::new();
    for command in [
        "while read -r l; do echo \"$l\"; done; ls | bash",
        "{ cat; } > n.md; bash bin/check",
        "(cat) && ls | bash",
        "{ cat; ls | bash; }",
        "while read -r l; do ls | bash; done | cat",
    ]
    .map(piped)
    {
        let out = bash(&guard, &command);
        assert!(out.is_allow(), "{command}: {}", out.stdout);
    }
}

#[test]
fn comments_and_line_continuations_do_not_hide_a_command() {
    let guard = Guard::new();
    for command in [
        "cat <<'EOF' |\nbrew install jq\nEOF\n  # run it (if any)\n  bash",
        "cat <<'EOF' | # run it\nbrew install jq\nEOF\nbash",
        "ls # list\nbrew install jq",
        "echo a#b; brew install jq",
        "echo $#; brew install jq",
        "echo `ls # list`; brew install jq",
        "true && \\\nbrew install jq",
        "brew \\\n  install jq",
    ] {
        let out = bash(&guard, command);
        assert_eq!(out.decision().as_deref(), Some("deny"), "{command}");
    }
}

#[test]
fn comment_text_is_not_a_command() {
    let guard = Guard::new();
    for command in [
        "ls # then; brew install jq",
        "ls # `then`; brew install jq",
        "# don't; brew install jq\nls",
        "cat > n.md <<'EOF' # not | bash\nbrew install jq\nEOF",
    ] {
        let out = bash(&guard, command);
        assert!(out.is_allow(), "{command}: {}", out.stdout);
    }
}

#[test]
fn a_runner_that_ends_a_substitution_reads_the_heredoc() {
    let guard = Guard::new();
    for command in [
        "x=$(cat <<'EOF' |\nbrew install jq\nEOF\nparallel)",
        "x=`cat <<'EOF' |\nbrew install jq\nEOF\nparallel`",
    ] {
        let out = bash(&guard, command);
        assert_eq!(out.decision().as_deref(), Some("deny"), "{command}");
    }
}

#[test]
fn an_unlisted_option_or_a_redirect_does_not_hide_the_runner() {
    let guard = Guard::new();
    for command in [
        "npm --package foo exec foo",
        "npm --omit dev exec foo",
        "npm --omit dev x foo",
        "pnpm --package foo dlx foo",
        "pnpm --registry x dlx foo",
        "yarn --mutex network dlx foo",
        "bun --port 3 x cowsay",
        "npm 2>/dev/null exec foo",
        "npm > log exec foo",
        "npm >& log x foo",
        "pnpm 2>&1 dlx foo",
        "pnpm < in dlx foo",
        "bun &>/dev/null x cowsay",
        "yarn >| log dlx foo",
    ] {
        let out = bash(&guard, command);
        assert_eq!(out.decision().as_deref(), Some("ask"), "{command}");
        assert!(out.reason().contains("install-ephemeral"), "{command}");
    }
}

#[test]
fn a_subcommand_behind_an_option_or_a_redirect_passes() {
    let guard = Guard::new();
    for command in [
        "pnpm --filter x run dlx",
        "pnpm --silent run dlx",
        "pnpm --package foo run dlx",
        "pnpm --silent exec dlx",
        "yarn --silent exec dlx",
        "npm --omit dev ci",
        "npm --omit dev run x",
        "npm --silent create x",
        "npm --silent init x",
        "bun --silent run x",
        "pnpm --silent install --frozen-lockfile",
        "npm --no-audit --silent install",
        "pnpm -C app build dlx",
        "npm 2>/dev/null run x",
        "npm run x 2>/dev/null",
        "pnpm > dlx install",
    ] {
        let out = bash(&guard, command);
        assert!(out.is_allow(), "{command}: {}", out.stdout);
    }
}

#[test]
fn sudo_or_a_redirect_does_not_hide_an_install() {
    let guard = Guard::new();
    for (command, decision) in [
        ("sudo npx foo", "ask"),
        ("sudo -u me pnpm dlx foo", "ask"),
        ("2>/dev/null sudo -n npm exec foo", "ask"),
        ("sudo brew install jq", "deny"),
        ("sudo -- brew install jq", "deny"),
        ("sudo X=1 npm i -g foo", "deny"),
        ("sudo --user=me yarn global add foo", "deny"),
        ("brew 2>/dev/null install jq", "deny"),
        ("yarn 2>/dev/null global add foo", "deny"),
    ] {
        let out = bash(&guard, command);
        assert_eq!(out.decision().as_deref(), Some(decision), "{command}");
    }
    for command in [
        "sudo brew list",
        "sudo pnpm exec tsc",
        "sudo npm i left-pad",
        "sudo -u npx whoami",
        "2>/dev/null pnpm install",
    ] {
        assert!(bash(&guard, command).is_allow(), "{command}");
    }
}

#[test]
fn a_long_row_of_sudos_is_read_once() {
    let guard = Guard::new();
    let command = format!("{}brew install jq", "sudo ".repeat(8000));
    let out = bash(&guard, &command);
    assert!(out.reason().contains("install-global"), "{}", out.reason());
}
