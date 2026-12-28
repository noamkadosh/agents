//! Read-only agents may not change state inside the repo through Bash.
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
use common::{unique, Guard};

const READ_ONLY: &[&str] = &[
    "reviewer",
    "scout",
    "researcher",
    "secretary",
    "verifier",
    "Explore",
    "Plan",
];

struct Repo(std::path::PathBuf);

impl Repo {
    fn new() -> Self {
        let dir = std::env::temp_dir().join(format!("agent-guard-repo-{}", unique()));
        // A linked worktree, as agents use: in a root checkout the git rules fire first.
        let root = root_of(&dir);
        let git = |args: &[&str]| {
            let status = std::process::Command::new("git")
                .args(["-c", "user.name=t", "-c", "user.email=t@t"])
                .args(args)
                .status()
                .unwrap();
            assert!(status.success(), "git {args:?}");
        };
        let root_str = root.to_str().unwrap();
        git(&["init", "-q", root_str]);
        git(&[
            "-C",
            root_str,
            "commit",
            "-q",
            "--allow-empty",
            "-m",
            "init",
        ]);
        git(&[
            "-C",
            root_str,
            "worktree",
            "add",
            "-q",
            "-b",
            "wt",
            dir.to_str().unwrap(),
        ]);
        Self(dir)
    }

    fn bash(&self, guard: &Guard, command: &str, agent: &str) -> common::Output {
        self.bash_in(guard, command, agent, &self.0)
    }

    fn bash_in(
        &self,
        guard: &Guard,
        command: &str,
        agent: &str,
        cwd: &std::path::Path,
    ) -> common::Output {
        let event = serde_json::json!({
            "tool_name": "Bash",
            "tool_input": { "command": command },
            "cwd": cwd,
            "agent_type": agent,
            "session_id": "s",
        });
        guard.run(&["pre-tool-use"], &event.to_string())
    }
}

impl Drop for Repo {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
        let _ = std::fs::remove_dir_all(root_of(&self.0));
    }
}

fn root_of(dir: &std::path::Path) -> std::path::PathBuf {
    dir.with_extension("root")
}

const BLOCKED: &[&str] = &[
    "pr-loop push --result /tmp/r --checkout .",
    "pr-loop post --result /tmp/r --review /tmp/v",
    "pr-loop reply --result /tmp/r --id f1 --body-file /tmp/t",
    "pr-loop record --result /tmp/r",
    "pr-loop comments --result /tmp/r",
    "pr-loop mark --result /tmp/r --id f1",
    "pr-loop decide --result /tmp/r --id f1",
    "pr-loop new-series --result /tmp/r",
    "pr-loop cut --repo o/r --pr 7 --onto origin/main",
    "rtk run '/usr/bin/pr-loop push --result /tmp/r'",
    "git commit -m x",
    "git push origin HEAD",
    "git add .",
    "git -c core.pager=cat reset --hard",
    "git checkout main",
    "git stash",
    "git branch -D old",
    "git worktree add ../w",
    "gh pr create --fill",
    "gh pr merge 5",
    "as-agent author git push origin HEAD",
    "as-agent reviewer gh pr review 5 --comment -b hi",
    "as-agent reviewer gh api -X POST repos/o/r/check-runs",
    "as-agent author -- gh pr merge 5",
    "rtk run 'as-agent author gh pr create --fill'",
    "env -u X /usr/bin/as-agent author gh issue comment 3 -b hi",
    "as-agent gh pr merge 5",
    "as-agent \"$ROLE\" gh pr merge 5",
    "as-agent whoami > out.txt",
    "gh issue comment 3 -b hi",
    "gh api -X POST repos/o/r/issues",
    "rm file.txt",
    "rm -rf src",
    "mv a.txt b.txt",
    "cp a.txt b.txt",
    "sed -i 's/a/b/' file.txt",
    "sed -i.bak -e 's/a/b/' file.txt",
    "echo hi | tee out.txt",
    "echo hi > out.txt",
    "echo hi >> out.txt",
    "echo hi >out.txt",
    "make 2>err.log",
    "cd sub && echo hi > out.txt",
    "bash -c 'echo hi > out.txt'",
    "rtk git commit -m x",
    "git diff > change.patch",
    "git diff >> NOTES.md",
    "gh pr view 1 > notes.md",
    "gh workflow run ci",
    "gh secret set X",
    "gh run rerun 1",
    // The redirect or command on a heredoc's own line, and after its terminator.
    "cat > out.txt <<'EOF'\nhi\nEOF",
    "cat <<EOF > out.txt\nhi\nEOF",
    "tee out.txt <<EOF\nhi\nEOF",
    "cat <<EOF && rm file.txt\nhi\nEOF",
    "cat > /tmp/x <<'EOF'\nhi\nEOF\nrm file.txt",
    "cat <<-EOF\n\thi\n\tEOF\nrm file.txt",
    "cat <<A <<'B'\none\nA\ntwo\nB\nrm file.txt",
    // A body that feeds a shell is a script.
    "bash <<EOF\nrm file.txt\nEOF",
    "sh -s <<'EOF'\necho hi > out.txt\nEOF",
    "bash<<EOF\nrm file.txt\nEOF",
    "cat <<'EOF' | bash\nrm file.txt\nEOF",
    "cat <<'EOF' | tee /tmp/x | sh\nrm file.txt\nEOF",
    "cat <<'EOF' |\nrm file.txt\nEOF\nbash",
    "{ cat; } <<'EOF' | bash\nrm file.txt\nEOF",
    "env FOO=1 bash <<EOF\nrm file.txt\nEOF",
    "sudo bash <<EOF\nrm file.txt\nEOF",
    "sudo -s <<EOF\nrm file.txt\nEOF",
    "sudo -Es <<EOF\nrm file.txt\nEOF",
    "sudo --login <<EOF\nrm file.txt\nEOF",
    "rtk proxy zsh <<EOF\nrm file.txt\nEOF",
    "rtk run 'bash' <<EOF\nrm file.txt\nEOF",
    "x=$(bash <<EOF\nrm file.txt\nEOF\n)",
    "bash -c \"$(cat <<'EOF'\nrm file.txt\nEOF\n)\"",
    "cd sub && bash <<EOF\necho hi > out.txt\nEOF",
    "bash <<EOF\necho \"$(rm file.txt)\"\nEOF",
    // An unquoted body still runs its substitutions.
    "cat > /tmp/x <<EOF\n$(rm file.txt)\nEOF",
    "cat > /tmp/x <<EOF\nit's `rm file.txt`\nEOF",
    "cat > /tmp/x <<EOF\n$((1 + $(rm file.txt)))\nEOF",
    // Not a heredoc, or one with no end: the lines after it are still commands.
    "cat <<EOF\nrm file.txt",
    "echo $((1<<n))\nrm file.txt\nn",
    "((x<<=n))\nrm file.txt\n=n",
    "ls # <<EOF\nrm file.txt\nEOF",
    "echo '<<EOF'\nrm file.txt\nEOF",
    "cat <<< EOF\nrm file.txt\nEOF",
    // A heredoc inside `$(…)` does not derail what follows it.
    "echo \"$(cat <<'EOF'\nit's \"quoted )\nEOF\n)\" && rm file.txt",
    // A shell behind a wrapper, a variable or a second quoting layer.
    "rtk run 'bash -s' <<'EOF'\nrm file.txt\nEOF",
    "nix develop <<'EOF'\nrm file.txt\nEOF",
    "nix-shell <<'EOF'\nrm file.txt\nEOF",
    "nix shell nixpkgs#jq <<'EOF'\nrm file.txt\nEOF",
    "${SHELL:-bash} <<'EOF'\nrm file.txt\nEOF",
    "\"$BASH\" <<'EOF'\nrm file.txt\nEOF",
    "command . /dev/stdin <<'EOF'\nrm file.txt\nEOF",
    "rtk run '. /dev/stdin' <<'EOF'\nrm file.txt\nEOF",
    "parallel <<'EOF'\nrm file.txt\nEOF",
    "cat <<'EOF' | rtk run 'bash -s'\nrm file.txt\nEOF",
    "cat <<'EOF' | nix develop\nrm file.txt\nEOF",
    "cat <<'EOF' | parallel\nrm file.txt\nEOF",
    "bash <<E'O'F\nrm file.txt\nEOF",
    // `$((` that does not close with `))` is a substitution holding a subshell.
    "cat > /tmp/x <<EOF\n$((rm file.txt); true)\nEOF",
    // A here-string takes no body, so the next line is a command.
    "bash <<< 'ls'\nrm file.txt",
    // The `)` that closes a substitution on its own line ends there.
    "x=$(date\n)\nrm file.txt",
    // Commands that start a shell on their input without naming one.
    "at now <<'EOF'\nrm file.txt\nEOF",
    "batch <<'EOF'\nrm file.txt\nEOF",
    "script -q /dev/null <<'EOF'\nrm file.txt\nEOF",
    "sudo chroot /mnt <<'EOF'\nrm file.txt\nEOF",
    "doas -s <<'EOF'\nrm file.txt\nEOF",
    "tcsh <<'EOF'\nrm file.txt\nEOF",
    "nix develop -c bash <<'EOF'\nrm file.txt\nEOF",
    "nix develop -c $SHELL <<'EOF'\nrm file.txt\nEOF",
    "sudo parallel <<'EOF'\nrm file.txt\nEOF",
    "rtk parallel <<'EOF'\nrm file.txt\nEOF",
    "rtk run 'source /dev/stdin' <<'EOF'\nrm file.txt\nEOF",
    "f() { bash <<'EOF'\nrm file.txt\nEOF\n}; f",
    "case x in x) bash <<'EOF'\nrm file.txt\nEOF\n;; esac",
    // A shell later in the pipeline reads it, whatever the heredoc is on.
    "while read -r l; do echo \"$l\"; done <<'EOF' | bash\nrm file.txt\nEOF",
    "(cat) <<'EOF' 2>&1 | bash\nrm file.txt\nEOF",
    // A variable that names the command, also at the start of its path.
    "$cmd <<'EOF'\nrm file.txt\nEOF",
    "$HOME/$cmd <<'EOF'\nrm file.txt\nEOF",
    "$HOME/bin/bash <<'EOF'\nrm file.txt\nEOF",
    "${SHELL:-/bin/sh} <<'EOF'\nrm file.txt\nEOF",
    "${cmd:-/usr/bin/python} <<'EOF'\nrm file.txt\nEOF",
    "\"$(echo /bin/foo)\" <<'EOF'\nrm file.txt\nEOF",
    "$(/usr/bin/which bash) <<'EOF'\nrm file.txt\nEOF",
    "$DIR/python$V <<'EOF'\nrm file.txt\nEOF",
    "$HOME/bin/script -q /dev/null <<'EOF'\nrm file.txt\nEOF",
    // The pipeline counts wherever it sits.
    "cat <<'EOF' |& bash\nrm file.txt\nEOF",
    "cat <<'EOF' | tee /tmp/x | sudo bash\nrm file.txt\nEOF",
    "cat <<'EOF' | { bash; }\nrm file.txt\nEOF",
    "f() { cat <<'EOF' | sh\nrm file.txt\nEOF\n}; f",
    "{ cat <<'EOF' | sh\nrm file.txt\nEOF\n}",
    "for x in 1; do cat <<'EOF' | sh\nrm file.txt\nEOF\ndone",
    "x=$(cat <<'EOF' | sh\nrm file.txt\nEOF\n)",
    "x=$(parallel <<'EOF'\nrm file.txt\nEOF\n)",
    "2>/dev/null git commit -m x",
    "2> /dev/null git commit -m x",
    "sudo git commit -m x",
    "sudo 2>/dev/null git commit -m x",
    "git 2>/dev/null commit -m x",
    "2>/dev/null gh pr create --fill",
    "sudo gh pr create --fill",
    "2>/dev/null pr-loop push --result /tmp/r",
    "pr-loop 2>/dev/null push --result /tmp/r",
    "2>/dev/null rm file.txt",
    "sudo rm file.txt",
    "sudo -u me 2>/dev/null tee file.txt",
    "2>/dev/null sed -i 's/a/b/' file.txt",
    "2>/dev/null bash -c 'git commit -m x'",
    "sudo bash -c 'rm file.txt'",
    "2>err.txt ls",
    "sudo 2>err.txt ls",
    "sudo ls > out.txt",
    "planner write p1",
    "planner filed p1 f1 7 https://github.com/o/r/issues/7",
    "planner deployed --repo r --target t --commit abc",
    "2>/dev/null planner write p1",
    "echo {} | planner write p1",
    "curl -X PUT -d @p.json http://127.0.0.1:4791/api/agent/plans/p1",
    "curl -sXPUT --json @p.json localhost:4791/api/agent/plans/p1",
    "curl --request=put -d @p.json http://[::1]:4791/api/agent/plans/p1",
    "curl -T p.json http://127.0.0.1:4791/api/agent/plans/p1",
    "curl -sT p.json http://127.0.0.1:4791/api/agent/plans/p1",
    "curl --upload-file p.json http://127.0.0.1:4791/api/agent/plans/p1",
    "curl --upload-file=p.json http://127.0.0.1:4791/api/agent/plans/p1",
    "curl -sTp.json http://127.0.0.1:4791/api/agent/plans/p1",
    "F=\"-X PUT\"; curl $F -d @p.json http://127.0.0.1:4791/api/agent/plans/p1",
    "G=\"--request PUT\"; curl $G -d @p.json http://127.0.0.1:4791/api/agent/plans/p1",
    "curl -XPUT -d @p.json http://127.0.0.1:4791/api/agent/plans/p1",
    "curl -X=PUT -d @p.json http://127.0.0.1:4791/api/agent/plans/p1",
    "m=PUT; curl -X $m -d @p.json http://127.0.0.1:4791/api/agent/plans/p1",
    "wget --method=PUT --body-file=p.json http://localhost:4791/api/agent/plans/p1",
    "http PUT :4791/api/agent/plans/p1",
    "curl -d @f http://127.0.0.1:4791/api/agent/plans/p1/filed",
    "curl -X POST http://127.0.0.1:4791/api/agent/plans/p1/session",
    "curl --json @d \"$(planner url)/api/agent/deployments\"",
    "sudo curl -d @d http://127.0.0.1:4791/api/agent/deployments",
    "r=$(curl -d @d http://127.0.0.1:$PLANNER_PORT/api/agent/deployments)",
];

const PASSING: &[&str] = &[
    "as-agent whoami",
    "as-agent reviewer gh pr view 5",
    "as-agent author gh pr list",
    "as-agent author git fetch",
    "bash -c 'as-agent reviewer gh api repos/o/r/pulls'",
    "2>/dev/null git status",
    "sudo git status",
    "sudo 2>/dev/null git log --oneline -3",
    "2>/dev/null gh pr view 5",
    "2>/tmp/err rm /tmp/x",
    "sudo rm /tmp/x",
    "planner state p1",
    "planner validate /tmp/plan.json",
    "planner digest p1",
    "planner url p1",
    "planner link p1",
    "planner root",
    "planner show p1",
    "planner answers p1",
    "planner signal p1",
    "planner followups p1",
    "planner note p1",
    "planner gate",
    "planner diagrams p1",
    "curl http://127.0.0.1:4791/api/agent/gate",
    "curl -s http://127.0.0.1:4791/api/agent/plans/p1",
    "curl -XGET http://127.0.0.1:4791/api/agent/plans/p1/answers",
    "curl -X PUT -d @p.json http://127.0.0.1:4799/api/agent/plans/p1",
    "curl --output /tmp/p.json http://127.0.0.1:4791/api/agent/plans/p1",
    "wget -T 5 http://127.0.0.1:4791/api/agent/plans/p1",
    "curl -o/tmp/T.json http://127.0.0.1:4791/api/agent/plans/p1",
    "curl -soXPUT http://127.0.0.1:4791/api/agent/plans/p1",
    "curl -d @d http://127.0.0.1:4799/api/agent/deployments",
    "pr-loop status --result /tmp/r --head abc",
    "pr-loop brief --result /tmp/r",
    "git log --oneline -5",
    "git diff HEAD~1",
    "git show HEAD",
    "git status",
    "git branch --list",
    "git stash list",
    "gh pr view 5",
    "gh pr list",
    "gh api repos/o/r/issues",
    "rg foo src",
    "jq . package.json",
    "echo hi > /tmp/x",
    "echo hi | tee /tmp/x",
    "echo hi > $HOME/.local/share/run/findings.md",
    "echo hi > ~/.local/share/run/findings.md",
    "cat a.txt > /dev/null",
    "make 2>&1 | tail",
    "rm /tmp/x",
    "cp a.txt /tmp/a.txt",
    "mv /tmp/a /tmp/b",
    "sed -i 's/a/b/' /tmp/x",
    "sed 's/a/b/' file.txt",
    "cd /tmp && echo hi > x",
    "git diff > /tmp/x.patch",
    "git branch --contains HEAD",
    "git tag --contains HEAD",
    "gh run list",
    "echo hi > $TMPDIR/x",
    "echo hi > ${TMPDIR}/x",
    "echo hi > $AGENT_GUARD_UNSET_VAR/x",
    // Heredoc text is data.
    "cat > /tmp/x <<'EOF'\nguard -> segments\nEOF",
    "cat > /tmp/x <<EOF\nguard -> segments\nEOF",
    "cat > /tmp/x <<'EOF'\ncp a.txt b.txt\nrm -rf src\ngit push\nEOF",
    "python3 - <<'EOF'\nif a > b:\n    print(c >= d)\nEOF",
    "python3 - <<EOF\nif a > b: print(\"x -> y\")\nEOF",
    "cat > /tmp/x <<\"EOF\"\nif [ a > b ]; then $(rm file.txt); fi\nEOF",
    "cat > /tmp/x <<\\EOF\n`rm file.txt` > out.txt\nEOF",
    "cat > /tmp/x <<EOF\n\\$(rm file.txt) $((2 > 1))\nEOF",
    "cat <<-EOF > /tmp/x\n\tit's a -> b (\n\tEOF",
    "cat <<A <<B > /tmp/x\n> one\nA\n> two\nB",
    "cat <<< 'a -> b' > /tmp/x",
    "echo $((1<<2)) > /tmp/x",
    "x=$(cat <<'EOF'\nit's a > b)\nEOF\n)",
    "echo \"$(cat <<'EOF'\nsays \"a > b\" and it's ) fine\nEOF\n)\" > /tmp/x",
    "python3 - <<'EOF' | tee /tmp/x\nrm file.txt\nEOF\nbash bin/check",
    "cat <<'EOF' | tee /tmp/x && bash bin/check\nrm file.txt\nEOF",
    "read -r s <<'EOF'\nrm file.txt\nEOF\necho \"$s\"",
    "x=$(cat <<'EOF'\nrm file.txt\nEOF\n)\necho \"$x\"",
    "cat > /tmp/x <<'EOF'\nrm file.txt\nEOF\nbash \"$HOME/check.sh\"",
    "cat > /tmp/x <<EOF\n$(echo $((1<<2))\n)\ntext > foo\nEOF",
    "cat > /tmp/x <<E'O'F\n$(rm file.txt)\nEOF",
    "nix develop -c python3 - <<'EOF'\na > b\nEOF",
    "nix shell nixpkgs#python3 --command python3 - <<'EOF'\na > b\nEOF",
    "usage() { cat <<\"EOF\"\nguard -> segments\nEOF\n}\nbash bin/check",
    "case x in x) cat <<'EOF'\nguard -> segments\nEOF\n;; esac\nbash bin/check",
    "\"$HOME/.venv/bin/python\" - <<'EOF'\na > b\nEOF",
    "${VENV}/bin/python - <<'EOF'\na > b\nEOF",
    "nix develop -c $HOME/.venv/bin/python - <<'EOF'\na > b\nEOF",
    "while read -r l; do echo \"$l\"; done <<'EOF'\na > b\nEOF\nbash -n x.sh",
    "bash -n x.sh\nwhile read -r l; do echo \"$l\"; done <<'EOF'\na > b\nEOF",
    "(cat) <<'EOF'\na > b\nEOF\nls | bash",
    "for f in a; do while read -r l; do echo \"$l\"; done <<'EOF'\na > b\nEOF\nbash -n x.sh; done",
    "f() { cat; } <<'EOF'\na > b\nEOF\nf | bash",
    // A heredoc on a group or loop, or captured and run later, is text: only the command
    // it is on and that pipeline read it.
    "(cat <<'EOF'\nrm file.txt\nEOF\n) | sh",
    "(bash) <<'EOF'\nrm file.txt\nEOF",
    "(bash) 2>&1 <<'EOF'\nrm file.txt\nEOF",
    "(bash) > /tmp/log <<'EOF'\nrm file.txt\nEOF",
    "(cat <<'EOF'\nrm file.txt\nEOF\ntrue) | sh",
    "{ cat <<'EOF'\nrm file.txt\nEOF\necho; } | sh",
    "for x in 1; do cat <<'EOF'\nrm file.txt\nEOF\ndone | sh",
    "read -r -d '' s <<'EOF'\nrm file.txt\nEOF\nbash -c \"$s\"",
    "s=$(cat <<'EOF'\nrm file.txt\nEOF\n)\neval \"$s\"",
    "read -r -d '' s <<'EOF'\nrm file.txt\nEOF\neval \"$s\"",
    "s=$(cat <<'EOF'\nrm file.txt\nEOF\n)\nbash -c \"$s\"",
    "s=$(cat <<'EOF'\nrm file.txt\nEOF\n)\necho \"$s\" | bash",
    "mapfile -t a <<'EOF'\nrm file.txt\nEOF\n\"${a[0]}\"",
    "while read -r l; do $l; done <<'EOF'\nrm file.txt\nEOF",
    "while read -r l; do rtk run \"$l\"; done <<'EOF'\nrm file.txt\nEOF",
    "cat <<'EOF' | while read -r l; do $l; done\nrm file.txt\nEOF",
    "(bash) < /dev/null <<'EOF'\nrm file.txt\nEOF",
    "f() { bash; } <<'EOF'\nrm file.txt\nEOF",
    "case x in x) cat <<'EOF'\nrm file.txt\nEOF\n;; esac | sh",
    "while read -r l; do bash; done <<'EOF'\nrm file.txt\nEOF",
    "for f in a; do while read -r l; do echo \"$l\"; done <<'EOF'\nrm file.txt\nEOF\ndone | bash",
    "while read -r l; do s+=$l; done <<'EOF'\nrm file.txt\nEOF\neval \"$s\"",
    "while read -r l; do s+=$l; done <<'EOF'\nrm file.txt\nEOF\necho \"$s\" | bash",
    "{ bash -s; (echo done); } <<'EOF'\nrm file.txt\nEOF",
    "while read -r l; do sh -s; ((n++)); done <<'EOF'\nrm file.txt\nEOF",
    "cat <<'EOF' | (cd /tmp; bash)\nrm file.txt\nEOF",
    "(bash) <<'EOF'\nrm file.txt\nEOF\nbash bin/check",
    // A shell later on the line, outside the pipeline, reads nothing.
    "f() { cat > /tmp/n.md <<'EOF'\nrm file.txt\nEOF\nls | head -3\nbash bin/check\n}",
    "if true; then cat > /tmp/n.md <<'EOF'\nrm file.txt\nEOF\nls | head -3; bash -n x.sh; fi",
    "for x in 1; do cat > /tmp/n.md <<'EOF'\nrm file.txt\nEOF\nls | head -3; bash bin/check; done",
    "( cat > /tmp/n.md <<'EOF'\nrm file.txt\nEOF\nls | head -3; bash bin/check )",
    "while read -r l; do echo \"$l\"; done <<'EOF'\nrm file.txt\nEOF\nfor f in *.sh; do bash -n \"$f\"; done",
    "rtk run 'tee /tmp/x' < a.txt",
    "rtk run 'git log' 2>&1",
];

#[test]
fn state_changes_in_the_repo_are_denied_for_read_only_agents() {
    let guard = Guard::new();
    let repo = Repo::new();
    std::fs::create_dir_all(repo.0.join("sub")).unwrap();
    for agent in READ_ONLY {
        for command in BLOCKED {
            let out = repo.bash(&guard, command, agent);
            assert_eq!(
                out.decision().as_deref(),
                Some("deny"),
                "{agent}: {command}"
            );
            // The subagent reports back, so no rule's reason offers the command.
            let reason = out.reason();
            assert!(
                !reason.contains("in their own terminal"),
                "{agent}: {command}: {reason}"
            );
            assert!(
                reason.contains("agent-guard readonly-bash") || reason.contains("agent-guard git-"),
                "{command}"
            );
        }
    }
}

#[test]
fn other_rules_leave_out_the_override_advice_for_read_only_agents() {
    let guard = Guard::new();
    let repo = Repo::new();
    for agent in READ_ONLY {
        let out = repo.bash(&guard, "brew install jq", agent);
        assert_eq!(out.decision().as_deref(), Some("deny"), "{agent}");
        let reason = out.reason();
        assert!(reason.contains("agent-guard install-global"), "{reason}");
        assert!(!reason.contains("in their own terminal"), "{reason}");
    }
}

#[test]
fn reads_and_writes_outside_the_repo_pass() {
    let guard = Guard::new();
    let repo = Repo::new();
    for agent in READ_ONLY {
        for command in PASSING {
            let out = repo.bash(&guard, command, agent);
            assert!(out.is_allow(), "{agent}: {command}: {}", out.stdout);
        }
    }
}

#[test]
fn other_agents_are_not_restricted() {
    let guard = Guard::new();
    let repo = Repo::new();
    for command in ["git commit -m x", "rm file.txt", "echo hi > out.txt"] {
        for agent in ["developer", "general-purpose"] {
            assert!(
                repo.bash(&guard, command, agent).is_allow(),
                "{agent}: {command}"
            );
        }
    }
    let event = serde_json::json!({
        "tool_name": "Bash",
        "tool_input": { "command": "rm file.txt" },
        "cwd": repo.0,
        "session_id": "s",
    });
    assert!(guard.run(&["pre-tool-use"], &event.to_string()).is_allow());
}

#[test]
fn other_tools_are_ignored() {
    let guard = Guard::new();
    let out = guard.hook(
        "Write",
        serde_json::json!({ "file_path": "/tmp/x", "content": "" }),
        Some("reviewer"),
    );
    assert!(out.is_allow());
}

/// Real-world commands as a reviewer types them: (command, runs from the repo, denied).
/// `{repo}` is the checkout, and `$HOME` points at it, so `~` paths land inside.
const REGRESSIONS: &[(&str, bool, bool)] = &[
    // Operators inside quotes are arguments, not redirects.
    ("rg '>=' src", true, false),
    ("rg \"a > b\" src", true, false),
    ("grep -rn '&>' src", true, false),
    ("echo 'a>b'", true, false),
    // Redirects the old argv scan missed.
    ("echo x &> src/main.rs", true, true),
    ("echo x &>> src/main.rs", true, true),
    ("echo hi>sub/x", true, true),
    ("echo hi 2>sub/err.log", true, true),
    ("echo x &> /tmp/x", true, false),
    ("echo hi>/tmp/x", true, false),
    ("make 2>&1 >/dev/null", true, false),
    // The target decides, not where the command runs.
    ("cd /tmp && echo x > {repo}/src/main.rs", true, true),
    ("echo x > {repo}/src/main.rs", false, true),
    ("cd {repo} && echo x > main.rs", false, true),
    ("cd /tmp && echo x > /tmp/y", true, false),
    // A subshell's cd ends with it.
    ("(cd /tmp); echo pwn > src/main.rs", true, true),
    ("(cd /tmp; echo x > y)", true, false),
    // A wrapper's, group's or `cd`'s own redirects open where the command starts.
    ("bash -c 'cd /tmp && ls' > sub/x", true, true),
    ("{ cd /tmp; ls; } > sub/x", true, true),
    ("( cd /tmp; ls ) > sub/x", true, true),
    ("cd /tmp > sub/x", true, true),
    ("bash -c 'X=1' > sub/x", true, true),
    ("bash -c 'cd /tmp && ls' > /tmp/x", true, false),
    // Same-line assignments, `$PWD` and command substitutions in targets.
    ("f=src/main.rs; echo pwn > $f", true, true),
    ("d=/tmp/r; echo x > $d/f", true, false),
    (
        "echo x > \"$(git rev-parse --show-toplevel)/notes.md\"",
        true,
        true,
    ),
    (
        "echo x > `git rev-parse --show-toplevel`/notes.md",
        true,
        true,
    ),
    ("echo x > $(mktemp)", false, false),
    // The scratch-file idiom passes inside a repo; any other substitution does not.
    ("git diff > \"$(mktemp)\"", true, false),
    ("tmp=$(mktemp); git diff > \"$tmp\"", true, false),
    ("git diff > \"$(mktemp -t review.XXXXXX)\"", true, false),
    ("echo x > $(mktemp -d)/f", true, true),
    ("echo x > $(mktemp review.XXXXXX)", true, true),
    ("echo x > $(mktemp -p . review.XXXXXX)", true, true),
    ("echo x > $(mktemp --tmpdir=. review.XXXXXX)", true, true),
    ("echo x > $(mktemp; touch src/x)", true, true),
    ("git diff > \"$(mktemp -qp.)\"", true, true),
    ("git diff > \"$(mktemp -dqp.)\"", true, true),
    ("git diff > \"$(mktemp --tmpd=.)\"", true, true),
    ("git diff > '$(mktemp)'", true, true),
    ("echo x > $(git rev-parse --show-toplevel)/f", true, true),
    // A tracked `~` value expands to $HOME (the repo in this test), not under the cwd.
    ("out=~/notes/review.md; echo x > $out", false, true),
    ("cd /tmp && echo x > $PWD/f", true, false),
    ("echo x > $PWD/f", true, true),
    ("echo hi > $AGENT_GUARD_UNSET_VAR/x", true, false),
    ("echo hi > $RUN_DIR/x", true, false),
    // `~` and `$HOME` expand in cd and in targets.
    ("cd ~/sub && echo x > f", false, true),
    ("cd ~ && echo x > f", false, true),
    ("echo x > ~/sub/f", false, true),
    ("cd $HOME/sub && rm f", false, true),
    ("cd ~ && echo x > /tmp/f", false, false),
    // gh api: reads stay open, writes in any spelling are denied.
    (
        "gh api graphql -f query='query { viewer { login } }'",
        true,
        false,
    ),
    ("gh api graphql -f query='mutation { x }'", true, true),
    ("gh api repos/o/r/issues --method=GET", true, false),
    ("gh api -XGET repos/o/r/issues", true, false),
    ("gh api repos/o/r/issues --method=POST", true, true),
    ("gh api -XPOST repos/o/r/issues", true, true),
    ("gh api repos/o/r/issues -f title=x", true, true),
    (
        "gh api -q .data graphql -f query='query { a }'",
        true,
        false,
    ),
    ("gh pr checkout 5", true, true),
    // gh's global flag values are not the subcommand.
    ("gh -R o/r pr merge 5", true, true),
    ("gh --repo o/r pr create --fill", true, true),
    ("gh --hostname h pr close 5", true, true),
    ("gh -R o/r pr view 5", true, false),
    ("gh --repo o/r api -X POST repos/o/r/issues", true, true),
    // Every spelling of a file redirect, and the wrappers that hide the command.
    ("echo x >| f", true, true),
    ("echo x >&f", true, true),
    ("echo x 1>&f", true, true),
    ("echo x &>f", true, true),
    ("echo x >& f", true, true),
    ("echo x >&2", false, false),
    ("make 2>&1", false, false),
    ("env git commit -m x", true, true),
    ("env -i git add .", true, true),
    ("nice -n 5 rm f", true, true),
    ("timeout 5 gh pr merge 5", true, true),
    ("command git status", true, false),
    ("gh pr view 5", true, false),
    // A global option's value is not the verb.
    ("git --exec-path commit -m x", true, true),
    ("git --exec-path log", true, false),
];

#[test]
fn real_world_commands_get_the_right_verdict() {
    let repo = Repo::new();
    std::fs::create_dir_all(repo.0.join("sub")).unwrap();
    let guard = Guard::new().with_env("HOME", repo.0.to_str().unwrap());
    for (command, in_repo, denied) in REGRESSIONS {
        let command = command.replace("{repo}", repo.0.to_str().unwrap());
        let cwd = if *in_repo {
            repo.0.clone()
        } else {
            std::path::PathBuf::from("/tmp")
        };
        for agent in READ_ONLY {
            let out = repo.bash_in(&guard, &command, agent, &cwd);
            let got = out.decision();
            assert_eq!(
                got.as_deref() == Some("deny"),
                *denied,
                "{agent}: {command}: {}",
                out.stdout
            );
        }
    }
}
