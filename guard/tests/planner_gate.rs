#![expect(
    clippy::unwrap_used,
    reason = "integration-test helpers sit outside #[test] fns, so clippy treats them as production; a failed setup should fail the test"
)]
#[path = "common/fake_planner.rs"]
mod fake_planner;
#[path = "common/unique.rs"]
mod unique;

use fake_planner::path_with_fake_planner;
use serde_json::{json, Value};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};
use unique::unique;

fn git(dir: &Path, args: &[&str]) {
    let ok = Command::new("git")
        .arg("-C")
        .arg(dir)
        .args([
            "-c",
            "user.name=t",
            "-c",
            "user.email=t@t",
            "-c",
            "commit.gpgsign=false",
        ])
        .args(args)
        .env_remove("GIT_DIR")
        .status()
        .unwrap()
        .success();
    assert!(ok, "git {args:?}");
}

/// A repo with a linked worktree, an empty planner root and the fake planner's script, all under
/// one temp dir, which is the guard's `HOME`.
struct Fixture {
    base: PathBuf,
    worktree: PathBuf,
}

impl Fixture {
    fn new() -> Self {
        let base = std::env::temp_dir().join(format!("agent-guard-planner-{}", unique()));
        let _ = std::fs::remove_dir_all(&base);
        let root = base.join("root");
        std::fs::create_dir_all(&root).unwrap();
        std::fs::create_dir_all(base.join("state/planner")).unwrap();
        git(&root, &["init", "-b", "main"]);
        git(&root, &["commit", "--allow-empty", "-m", "init"]);
        let worktree = base.join("wt");
        git(
            &root,
            &[
                "worktree",
                "add",
                "-b",
                "feat/x",
                worktree.to_str().unwrap(),
            ],
        );
        Self { base, worktree }
    }

    /// Where the guard looks with and without `PLANNER_ROOT` in its environment.
    fn planner(&self) -> PathBuf {
        self.base.join("state/planner")
    }

    fn plan(&self, id: &str, repo: &Path, stage: &str) {
        self.listed(entry(id, repo, stage));
    }

    fn plan_on(&self, id: &str, repo: &Path, stage: &str, branch: &str) {
        let mut plan = entry(id, repo, stage);
        plan["branch"] = json!(branch);
        self.listed(plan);
    }

    /// A plan on `feat/x` not yet approved; `blocked:<from>` is a blocked one.
    fn run_plan(&self, id: &str, stage: &str) {
        let mut plan = entry(id, &self.worktree, stage);
        plan["branch"] = json!("feat/x");
        if let Some(from) = stage.strip_prefix("blocked:") {
            plan["stage"] = json!("blocked");
            plan["blocked_from"] = json!(from);
        }
        self.listed(plan);
    }

    /// The plans `planner gate` lists from here on, one more than before.
    fn listed(&self, plan: Value) {
        let mut plans = self.plans();
        plans.push(plan);
        self.answer(&plans);
    }

    fn plans(&self) -> Vec<Value> {
        std::fs::read_to_string(self.base.join("answer.json"))
            .map(|text| {
                serde_json::from_str::<Value>(&text).unwrap()["plans"]
                    .as_array()
                    .unwrap()
                    .clone()
            })
            .unwrap_or_default()
    }

    fn answer(&self, plans: &[Value]) {
        let answer = json!({"schema": "local-gate.v1", "plans": plans});
        std::fs::write(self.base.join("answer.json"), answer.to_string()).unwrap();
        self.planner_runs(r#"cat "$HOME/answer.json""#);
    }

    fn planner_runs(&self, script: &str) {
        std::fs::write(self.base.join("planner.sh"), format!("{script}\n")).unwrap();
    }

    /// The planner now says `id` may publish.
    fn approve(&self, id: &str) {
        let mut plans = self.plans();
        for plan in plans.iter_mut().filter(|p| p["id"] == id) {
            plan["may_publish"] = json!(true);
        }
        self.answer(&plans);
    }

    fn run(&self, cwd: &Path, command: &str) -> (String, i32) {
        self.tool(cwd, "Bash", &json!({"command": command}))
    }

    /// Judged as in production, where `PLANNER_ROOT` is unset, and with it set: both must agree.
    fn tool(&self, cwd: &Path, tool: &str, input: &serde_json::Value) -> (String, i32) {
        let event = json!({
            "tool_name": tool,
            "tool_input": input,
            "cwd": cwd,
            "session_id": "s",
        });
        let judge = |root: Option<PathBuf>| {
            let mut command = Command::new(env!("CARGO_BIN_EXE_agent-guard"));
            command
                .arg("pre-tool-use")
                .env_remove("PLANNER_ROOT")
                .env_remove("PLANNER_PORT")
                .env_remove("PLANNER_PUBLIC_URL")
                .env("XDG_STATE_HOME", self.base.join("state"))
                .env("HOME", &self.base)
                .env("PATH", path_with_fake_planner())
                .stdin(Stdio::piped())
                .stdout(Stdio::piped());
            if let Some(root) = root {
                command.env("PLANNER_ROOT", root);
            }
            let mut child = command.spawn().unwrap();
            child
                .stdin
                .take()
                .unwrap()
                .write_all(event.to_string().as_bytes())
                .unwrap();
            let out = child.wait_with_output().unwrap();
            (
                String::from_utf8(out.stdout).unwrap(),
                out.status.code().unwrap_or(-1),
            )
        };
        let unset = judge(None);
        let set = judge(Some(self.planner()));
        for rule in ["planner-gate", "planner-approval"] {
            assert_eq!(
                unset.0.contains(rule),
                set.0.contains(rule),
                "PLANNER_ROOT changes the verdict on {input}"
            );
        }
        unset
    }
}

impl Drop for Fixture {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.base);
    }
}

/// An unapproved plan as `planner gate` lists it, on no branch.
fn entry(id: &str, repo: &Path, stage: &str) -> Value {
    json!({"id": id, "repo": repo, "branch": null, "stage": stage, "blocked_from": null,
           "gate": false, "may_publish": false})
}

const COMMANDS: [&str; 14] = [
    "git push origin feat/x",
    "rtk git push -u origin feat/x",
    "gh pr create --fill",
    "git add -A && git push origin feat/x",
    "bash -c 'gh pr create --fill'",
    "as-agent author git push origin feat/x",
    "as-agent author gh pr create --fill",
    "/etc/profiles/per-user/me/bin/as-agent author git push",
    "rtk run 'as-agent author git push -u origin feat/x'",
    "rtk as-agent author gh pr create --fill",
    "env A=1 as-agent author git push",
    "bash -c 'as-agent author gh pr create --fill'",
    // as-agent refuses these, but no rule may lose sight of the command.
    "as-agent nobody git push",
    "as-agent git push",
];

#[test]
fn a_plan_before_the_publish_step_blocks_push_and_pr() {
    for stage in ["grilling", "review", "approved", "gate"] {
        let f = Fixture::new();
        f.plan_on("my-plan", &f.worktree, stage, "feat/x");
        for cmd in COMMANDS {
            let (stdout, status) = f.run(&f.worktree, cmd);
            assert_eq!(status, 0);
            assert!(stdout.contains("\"deny\""), "{stage} {cmd}: {stdout}");
            assert!(stdout.contains("planner-gate"), "{stage} {cmd}: {stdout}");
            assert!(
                stdout.contains("my-plan") && stdout.contains(stage),
                "{stdout}"
            );
        }
    }
}

#[test]
fn a_plan_the_planner_says_may_publish_passes() {
    let f = Fixture::new();
    f.run_plan("my-plan", "publishing");
    f.approve("my-plan");
    assert_gate(&f, false, "publishing");
}

#[test]
fn no_matching_plan_passes() {
    let f = Fixture::new();
    for cmd in COMMANDS {
        assert!(f.run(&f.worktree, cmd).0.is_empty(), "{cmd}");
    }
    f.plan("other", &f.base.join("elsewhere"), "review");
    assert!(f.run(&f.worktree, "git push origin feat/x").0.is_empty());
}

#[test]
fn other_commands_and_the_effective_directory_are_judged() {
    let f = Fixture::new();
    f.plan_on("my-plan", &f.worktree, "review", "feat/x");
    let wt = f.worktree.to_str().unwrap();
    for cmd in [
        "git status",
        "git commit -m x",
        "gh pr view",
        "git fetch origin",
    ] {
        assert!(f.run(&f.worktree, cmd).0.is_empty(), "{cmd}");
    }
    let outside = f.planner();
    assert!(f.run(&outside, "git push").0.is_empty());
    assert!(f
        .run(&outside, &format!("git -C {wt} push"))
        .0
        .contains("planner-gate"));
    assert!(f
        .run(&outside, &format!("cd {wt} && gh pr create"))
        .0
        .contains("planner-gate"));
}

#[test]
fn refspecs_and_flags_that_cover_the_plans_branch_are_gated() {
    let f = Fixture::new();
    f.plan_on("my-plan", &f.worktree, "building", "claude/own");
    for cmd in [
        "git push origin :",
        "git push origin 'refs/heads/*:refs/heads/*'",
        "git push origin 'refs/*:refs/*'",
        "git push origin 'claude/*'",
        "git push origin HEAD:heads/claude/own",
        "git push --all origin",
        "git push --mirror",
        "git push origin --branches",
        "sudo git push origin claude/own",
        "sudo -u me git push origin claude/own",
        "git 2>/dev/null push origin claude/own",
        "git 2>&1 push origin claude/own",
        "git -c a=b 2> /dev/null push origin claude/own",
        "gh api repos/o/r/pulls -f head=claude/own -f title=WIDGET",
    ] {
        let (stdout, _) = f.run(&f.worktree, cmd);
        // `git-push-base` answers first for `--all` and `--mirror`.
        assert!(
            stdout.contains("planner-gate") || stdout.contains("git-push-base"),
            "{cmd}: {stdout}"
        );
    }
    for cmd in [
        "git push origin other",
        "git push origin :other",
        "git push origin heads/other",
        "git push origin 'refs/tags/*:refs/tags/*'",
        "sudo git push origin other",
        "git 2>/dev/null push origin other",
        "git 2>/dev/null status",
        "gh api repos/o/r/pulls -XGET -f head=claude/own",
        "gh api repos/o/r/pulls --method=GET -f head=claude/own",
        "gh api repos/o/r/pulls --method GET -f head=claude/own",
    ] {
        let (stdout, _) = f.run(&f.worktree, cmd);
        assert!(stdout.is_empty(), "{cmd}: {stdout}");
    }
}

#[test]
fn the_command_behind_sudo_is_judged_like_a_bare_one() {
    let f = Fixture::new();
    f.plan_on("my-plan", &f.worktree, "building", "claude/own");
    let wt = f.worktree.to_str().unwrap();
    let outside = f.planner();
    let elsewhere = outside.to_str().unwrap();
    for cmd in [
        format!("sudo git -C {wt} push origin claude/own"),
        format!("sudo -u me git -C {wt} push origin claude/own"),
        format!("sudo --user me git -C {wt} push origin claude/own"),
        format!("sudo env GIT_TRACE=1 git -C {wt} push origin claude/own"),
        format!("sudo rtk git -C {wt} push origin claude/own"),
        format!("sudo sudo git -C {wt} push origin claude/own"),
        format!("sudo bash -c 'git -C {wt} push origin claude/own'"),
        format!("sudo rtk run 'git -C {wt} push origin claude/own' > {elsewhere}/log"),
        format!("sudo rtk run 'git -C {wt} push origin claude/own' 2>&1"),
        format!("sudo rtk err 'git -C {wt} push origin claude/own' >>{elsewhere}/log"),
        format!("sudo bash -c 'git -C {wt} push origin claude/own' > {elsewhere}/log"),
        format!("sudo 2>/dev/null git -C {wt} push origin claude/own"),
        format!("sudo 2> /dev/null -u me git -C {wt} push origin claude/own"),
    ] {
        let (stdout, _) = f.run(&outside, &cmd);
        assert!(stdout.contains("planner-gate"), "{cmd}: {stdout}");
    }
    for cmd in [
        format!("sudo git -C {wt} push origin other"),
        format!("sudo git -C {wt} status"),
        format!("sudo git -C {elsewhere} push origin claude/own"),
        "sudo --user me ls".to_string(),
        "sudo -u me echo git push origin claude/own".to_string(),
        format!("sudo rtk run 'git -C {wt} push origin other' > {elsewhere}/log"),
        format!("sudo rtk run 'git -C {wt} status' > {elsewhere}/claude/own"),
        format!("sudo git -C {wt} push origin other > claude/own"),
        format!("sudo rtk run 'echo git push origin claude/own' > {elsewhere}/log"),
        format!("sudo echo '>' git -C {wt} push origin claude/own"),
    ] {
        let (stdout, _) = f.run(&f.worktree, &cmd);
        assert!(stdout.is_empty(), "{cmd}: {stdout}");
    }
}

#[test]
fn a_plan_gates_only_its_own_branch_and_never_suggests_clearing_it() {
    let f = Fixture::new();
    f.plan_on("592-browser-file-gaps", &f.worktree, "approved", "feat/own");
    for cmd in [
        "git push origin feat/x",
        "gh pr create --head feat/x",
        "git push",
        "git push origin feat/592-other",
    ] {
        assert!(f.run(&f.worktree, cmd).0.is_empty(), "{cmd}");
    }
    for cmd in [
        "git push origin feat/own",
        "git push origin HEAD:feat/own",
        "git push origin local:refs/heads/feat/own",
        "git push origin refs/heads/feat/own",
        "git push origin feat/x feat/own",
        "gh pr create --head feat/own",
        "gh pr create --head=feat/own",
        "gh pr create -H feat/own",
        "gh pr create --head fork:feat/own",
    ] {
        let (stdout, _) = f.run(&f.worktree, cmd);
        assert!(stdout.contains("planner-gate"), "{cmd}: {stdout}");
        assert!(stdout.contains("abandon"), "{stdout}");
        assert!(stdout.contains("never edit or delete"), "{stdout}");
    }
    git(&f.worktree, &["checkout", "-q", "-b", "feat/own"]);
    assert!(f.run(&f.worktree, "git push").0.contains("planner-gate"));
    git(&f.worktree, &["checkout", "-q", "--detach"]);
    for cmd in ["git push", "git push origin HEAD", "gh pr create"] {
        assert!(f.run(&f.worktree, cmd).0.is_empty(), "{cmd}");
    }
}

#[test]
fn a_plan_without_a_branch_gates_every_branch_until_it_records_one() {
    let f = Fixture::new();
    f.plan("update-nixos-26-11", &f.worktree, "approved");
    for cmd in COMMANDS
        .into_iter()
        .chain(["git push origin chore/anything"])
    {
        let (stdout, _) = f.run(&f.worktree, cmd);
        assert!(stdout.contains("planner-gate"), "{cmd}: {stdout}");
        assert!(stdout.contains("has no `branch`"), "{stdout}");
    }
    git(&f.worktree, &["checkout", "-q", "--detach"]);
    assert!(f.run(&f.worktree, "git push").0.contains("planner-gate"));

    // The planner leaves a finished plan out.
    let f = Fixture::new();
    f.answer(&[]);
    assert!(f.run(&f.worktree, "git push origin feat/x").0.is_empty());
}

#[test]
fn gh_repo_flags_do_not_hide_pr_create() {
    let f = Fixture::new();
    f.plan_on("my-plan", &f.worktree, "review", "feat/x");
    for cmd in [
        "gh -R o/r pr create --fill",
        "gh --repo o/r pr create",
        "gh --hostname h pr create",
        "env gh pr create",
    ] {
        assert!(f.run(&f.worktree, cmd).0.contains("planner-gate"), "{cmd}");
    }
    assert!(f.run(&f.worktree, "gh -R o/r pr view 5").0.is_empty());
}

const PUBLISHING_ON: [&str; 6] = [
    "publishing",
    "pr-review",
    "pr-fixing",
    "ready",
    "checking",
    "check-failed",
];

fn assert_gate(f: &Fixture, blocked: bool, case: &str) {
    for cmd in COMMANDS {
        let (stdout, _) = f.run(&f.worktree, cmd);
        assert_eq!(
            stdout.contains("planner-gate"),
            blocked,
            "{case} {cmd}: {stdout}"
        );
    }
}

#[test]
fn an_approved_run_passes_from_publishing_on() {
    let blocked_from = PUBLISHING_ON.map(|s| format!("blocked:{s}"));
    for stage in PUBLISHING_ON
        .into_iter()
        .chain(blocked_from.iter().map(String::as_str))
    {
        let f = Fixture::new();
        f.run_plan("my-plan", stage);
        f.approve("my-plan");
        assert_gate(&f, false, stage);
    }
}

#[test]
fn an_unapproved_plan_is_shown_at_its_stage() {
    for stage in [
        "grilling",
        "review",
        "approved",
        "building",
        "reviewing",
        "fixing",
        "blocked:building",
        "blocked:reviewing",
        "blocked:fixing",
    ] {
        let f = Fixture::new();
        f.run_plan("my-plan", stage);
        assert_gate(&f, true, stage);
        let (stdout, _) = f.run(&f.worktree, "git push");
        let shown = stage.replace("blocked:", "blocked` (from `");
        assert!(stdout.contains(&shown), "{stage}: {stdout}");
    }
}

#[test]
fn publishing_without_an_approval_asks_for_the_click() {
    for stage in PUBLISHING_ON {
        let f = Fixture::new();
        f.run_plan("my-plan", stage);
        assert_gate(&f, true, stage);
        let (stdout, _) = f.run(&f.worktree, "git push");
        assert!(stdout.contains("click Approve"), "{stdout}");
    }
}

#[test]
fn a_passing_plan_does_not_free_another_plans_branch() {
    let f = Fixture::new();
    f.run_plan("shipping", "ready");
    f.approve("shipping");
    f.run_plan("building-one", "building");
    assert_gate(&f, true, "one passing plan beside an active one");
    let (stdout, _) = f.run(&f.worktree, "git push");
    assert!(stdout.contains("building-one"), "{stdout}");
}

#[test]
fn an_agent_cannot_write_the_planner_click_files() {
    let f = Fixture::new();
    let root = f.planner();
    let r = root.to_str().unwrap();
    for name in ["approval.json", "abandoned.json", "signal.json"] {
        let file = format!("{r}/p1x/{name}");
        for tool in ["Write", "Edit", "MultiEdit"] {
            let (stdout, _) = f.tool(&f.worktree, tool, &json!({"file_path": file}));
            assert!(
                stdout.contains("planner-approval"),
                "{tool} {name}: {stdout}"
            );
        }
        for cmd in [
            format!("echo '{{}}' > {file}"),
            format!("cat <<'EOF' >> {file}\n{{}}\nEOF"),
            format!("cd {r}/p1x && echo {{}} > {name}"),
            format!("d={r}/p1x; jq -n . | tee $d/{name}"),
            format!("cp /tmp/{name} {r}/p1x/"),
            format!("mv /tmp/forged {file}"),
            format!("ln -s /tmp/forged {file}"),
            format!("touch {file}"),
            format!("sed -i s/a/b/ {file}"),
            format!("sd a b {file}"),
            format!("dd if=/tmp/forged of={file}"),
            format!("bash -c 'echo {{}} > {file}'"),
            format!("as-agent author git log > {file}"),
            format!("as-agent whoami > {file}"),
            format!("as-agent author tee {file}"),
            format!("echo {{}} > \"$PLANNER_ROOT/p1x/{name}\""),
            format!("echo {{}} > \"$(planner root)/p1x/{name}\""),
        ] {
            let (stdout, _) = f.run(&f.worktree, &cmd);
            assert!(stdout.contains("planner-approval"), "{cmd}: {stdout}");
        }
    }
}

#[test]
fn an_agent_cannot_post_the_click_to_the_planner() {
    let f = Fixture::new();
    for cmd in [
        "curl -X POST http://127.0.0.1:4791/api/plans/p1x/signal -d '{\"kind\":\"approve\"}'",
        "curl --json @body.json localhost:4791/api/plans/p1x/signal",
        "curl -sd @b --url=http://[::1]:4791/api/plans/p1x/signal",
        "wget --post-data=x http://localhost:4791/api/plans/p1x/signal",
        "http POST :4791/api/plans/p1x/signal kind=approve",
        "curl -d @b https://planner.example.org/api/plans/p1x/signal",
        "curl -d @b \"$(planner url)/api/plans/p1x/signal\"",
        "curl -d @b http://127.0.0.1:$PLANNER_PORT/api/plans/p1x/signal",
        "r=$(curl -d @b http://127.0.0.1:4791/api/plans/p1x/signal)",
        "as-agent author curl -d @b localhost:4791/api/plans/p1x/signal",
    ] {
        let (stdout, _) = f.run(&f.worktree, cmd);
        assert!(stdout.contains("planner-approval"), "{cmd}: {stdout}");
    }
}

#[test]
fn reads_planner_write_and_temporary_planners_pass() {
    let f = Fixture::new();
    let root = f.planner();
    let r = root.to_str().unwrap();
    for cmd in [
        format!("cat {r}/p1x/approval.json"),
        format!("jq .kind < {r}/p1x/signal.json > /tmp/kind"),
        format!("cp {r}/p1x/approval.json /tmp/approval.json"),
        format!("test -f {r}/p1x/abandoned.json && ls {r}/p1x"),
        format!("echo {{}} > {r}/p1x/notes.json"),
        "echo '{}' | planner write p1x".to_string(),
        "echo {} > /tmp/t/p1x/approval.json".to_string(),
        "PLANNER_ROOT=$(mktemp -d); echo {} > $PLANNER_ROOT/p1x/signal.json".to_string(),
        "export PLANNER_ROOT=/tmp/t; echo {} > $PLANNER_ROOT/p1x/signal.json".to_string(),
        "curl http://127.0.0.1:4791/api/plans/p1x".to_string(),
        "curl -d @b http://127.0.0.1:4799/api/plans/p1x/signal".to_string(),
        "B=http://127.0.0.1:4799; curl -d @b $B/api/plans/p1x/signal".to_string(),
        "rg '/api/plans/p1x/signal' http://127.0.0.1:4791/api/plans/p1x/signal".to_string(),
    ] {
        let (stdout, _) = f.run(&f.worktree, &cmd);
        assert!(stdout.is_empty(), "{cmd}: {stdout}");
    }
    let (stdout, _) = f.tool(
        &f.worktree,
        "Write",
        &json!({"file_path": "/tmp/t/p1x/approval.json"}),
    );
    assert!(stdout.is_empty(), "{stdout}");
}

#[test]
fn the_denial_names_the_next_step_for_the_stage() {
    for (stage, gate, next) in [
        ("publishing", true, "No publish click for this gate"),
        ("publishing", false, "No approval on record"),
        ("gate", true, "click Approve and publish"),
        ("building", false, "approves the spec"),
    ] {
        let f = Fixture::new();
        let mut plan = entry("my-plan", &f.worktree, stage);
        plan["branch"] = json!("feat/x");
        plan["gate"] = json!(gate);
        f.listed(plan);
        let (stdout, _) = f.run(&f.worktree, "git push");
        assert!(stdout.contains(next), "{stage} {gate}: {stdout}");
        // New plans have no folder to point at.
        let root = f.planner();
        assert!(!stdout.contains(root.to_str().unwrap()), "{stdout}");
    }
}

#[test]
fn every_way_of_publishing_is_gated() {
    let f = Fixture::new();
    f.plan_on("my-plan", &f.worktree, "review", "feat/x");
    let wt = f.worktree.to_str().unwrap();
    for cmd in [
        "gh pr new --fill".to_string(),
        "gh api repos/o/r/pulls -f head=feat/x -f base=main -f title=t".to_string(),
        "gh api -X POST /repos/o/r/pulls --input body.json".to_string(),
        "pr-loop push --result r.json --checkout .".to_string(),
    ] {
        assert!(f.run(&f.worktree, &cmd).0.contains("planner-gate"), "{cmd}");
    }
    let outside = f.base.clone();
    let cmd = format!("pr-loop push --result r.json --checkout {wt}");
    assert!(f.run(&outside, &cmd).0.contains("planner-gate"), "{cmd}");
    for cmd in [
        "gh api repos/o/r/pulls",
        "gh api repos/o/r/pulls -X GET -f state=all",
        "gh api repos/o/r/pulls/5/comments -f body=x",
        "gh api repos/o/r/pulls -f head=other",
        "pr-loop status --result r.json",
    ] {
        assert!(f.run(&f.worktree, cmd).0.is_empty(), "{cmd}");
    }
}

#[test]
fn an_agent_cannot_write_or_remove_the_planner_records() {
    let f = Fixture::new();
    let root = f.planner();
    let r = root.to_str().unwrap();
    for name in [
        "plan.json",
        "answered.json",
        "lock.db",
        "shipped.json",
        "tracking.json",
        "woken-deployed.json",
        "followups/f1.json",
        "ready-notes/3.json",
        "deployments/services.json",
    ] {
        let file = format!("{r}/p1x/{name}");
        let (stdout, _) = f.tool(&f.worktree, "Write", &json!({"file_path": file}));
        assert!(stdout.contains("planner-approval"), "{name}: {stdout}");
        let (stdout, _) = f.run(&f.worktree, &format!("echo {{}} > {file}"));
        assert!(stdout.contains("planner-approval"), "{name}: {stdout}");
    }
    let (stdout, _) = f.tool(
        &f.worktree,
        "Edit",
        &json!({"file_path": format!("{r}/p1x/plan.json")}),
    );
    assert!(stdout.contains("planner write"), "{stdout}");
    assert!(stdout.contains("PLANNER_PORT"), "{stdout}");
    let (stdout, _) = f.run(&f.worktree, &format!("rm {r}/p1x/signal.json"));
    assert!(stdout.contains("PLANNER_PORT"), "{stdout}");
    for cmd in [
        format!("rm {r}/p1x/abandoned.json"),
        format!("unlink {r}/p1x/abandoned.json"),
        format!("mv {r}/p1x/abandoned.json /tmp/x"),
        format!("cd {r}/p1x && rm -f abandoned.json"),
        format!("rm -rf {r}/p1x"),
        format!("mv {r}/p1x /tmp/p1x"),
        format!("rm -rf {r}"),
        format!("rm {r}/p1x/*.json"),
        format!("rm -r {r}/p1x/followups"),
        format!("find {r}/p1x -name '*.json' -delete"),
        format!("cp -t {r}/p1x /tmp/approval.json"),
        format!("jq . /tmp/a | sponge {r}/p1x/approval.json"),
        format!("for f in approval.json signal.json; do echo {{}} > {r}/p1x/$f; done"),
        "d=$(planner root)/p1x; echo {} > $d/approval.json".to_string(),
        "d=\"$(planner root)\"; rm \"${d}/p1x/abandoned.json\"".to_string(),
    ] {
        let (stdout, _) = f.run(&f.worktree, &cmd);
        assert!(stdout.contains("planner-approval"), "{cmd}: {stdout}");
    }
}

#[test]
fn an_agent_cannot_click_through_any_spelling_of_the_url() {
    let f = Fixture::new();
    for cmd in [
        "curl -d @b \"$(planner url)api/plans/p1x/signal\"",
        "base=$(planner url); curl -d @b \"${base}api/plans/p1x/signal\"",
        "curl -d @b http://127.0.0.1:4791//api/plans/p1x/signal",
        "curl -X PUT -d @b http://127.0.0.1:4791/api/plans/p1x/followups/f1",
        "curl -X PUT -d @b http://127.0.0.1:4791/api/plans/p1x/answers",
    ] {
        let (stdout, _) = f.run(&f.worktree, cmd);
        assert!(stdout.contains("planner-approval"), "{cmd}: {stdout}");
    }
}

#[test]
fn reading_beside_a_record_and_a_test_helper_pass() {
    let f = Fixture::new();
    let root = f.planner();
    let r = root.to_str().unwrap();
    for cmd in [
        format!("tee /tmp/log < {r}/p1x/signal.json"),
        format!("cp {r}/p1x/plan.json /tmp/plan.json 2>/dev/null"),
        format!("for f in {r}/*/plan.json; do jq . \"$f\"; done"),
        format!("rm {r}/p1x/notes.json"),
        "post() { curl -d @b \"$1/api/plans/p1x/signal\"; }".to_string(),
        "PLANNER_ROOT=$(mktemp -d); rm -rf \"$PLANNER_ROOT\"".to_string(),
        "planner filed p1x f1 12 https://github.com/o/r/issues/12".to_string(),
        "planner deployed --repo o/r --target services --commit abc".to_string(),
        "jq '.stage=\"approved\"' \"$(planner root)/p1x/plan.json\" | planner write p1x"
            .to_string(),
    ] {
        let (stdout, _) = f.run(&f.worktree, &cmd);
        assert!(stdout.is_empty(), "{cmd}: {stdout}");
    }
}

/// The branch is `feat/x`, checked out; each of these publishes it without spelling it out.
const UNNAMED: [&str; 16] = [
    "B=feat/x; git push -u origin \"$B\"",
    "B=feat/x && git push --set-upstream origin ${B}",
    "git push --set-upstream origin $B",
    "git push origin HEAD:$B",
    "git push origin \"HEAD:refs/heads/$B\"",
    "git push origin \"$(git branch --show-current)\"",
    "git push origin $(git branch --show-current)",
    "git push origin `git branch --show-current`",
    "B=$(git branch --show-current); git push -u origin \"$B\"",
    "git push origin @",
    "gh pr create --head \"$B\"",
    "gh pr create -H \"$(git branch --show-current)\"",
    "gh api repos/o/r/pulls -f head=\"$B\" -f base=main",
    "git push -u origin 2>&1 | tail -3",
    "git push -o ci.skip origin",
    "git push --push-option ci.skip origin $B",
];

#[test]
fn a_branch_the_guard_cannot_read_is_the_current_one() {
    let f = Fixture::new();
    f.plan_on("my-plan", &f.worktree, "building", "feat/x");
    for cmd in UNNAMED {
        let (stdout, _) = f.run(&f.worktree, cmd);
        assert!(stdout.contains("planner-gate"), "{cmd}: {stdout}");
    }
    for cmd in [
        "B=other; git push origin \"$B\"",
        "B=feat/own; git push origin \"HEAD:${B}-2\"",
        "B=other; gh pr create --head \"fork:$B\"",
        "git push origin other 2>&1 | tail -3",
    ] {
        let (stdout, _) = f.run(&f.worktree, cmd);
        assert!(stdout.is_empty(), "{cmd}: {stdout}");
    }
}

#[test]
fn an_unnamed_branch_passes_with_approval_or_without_a_plan() {
    let approved = Fixture::new();
    approved.run_plan("my-plan", "publishing");
    approved.approve("my-plan");
    let other = Fixture::new();
    other.plan_on("my-plan", &other.worktree, "building", "feat/own");
    for f in [approved, other] {
        for cmd in UNNAMED {
            let (stdout, _) = f.run(&f.worktree, cmd);
            assert!(stdout.is_empty(), "{cmd}: {stdout}");
        }
    }
}

#[test]
fn find_delete_is_refused_only_when_it_could_match_a_record() {
    let f = Fixture::new();
    let root = f.planner();
    let r = root.to_str().unwrap();
    let above = f.base.to_str().unwrap();
    for cmd in [
        format!("find {above} -name '*.bak' -delete"),
        format!("cd {above} && find . -name .DS_Store -delete"),
        format!("find {above}/state -name '*.pyc' -delete"),
        format!("find {r} -type f -iname '*.PYC' -delete"),
        format!("find {r}/p1x -name '*.log' -mtime +3 -delete"),
    ] {
        let (stdout, _) = f.run(&f.worktree, &cmd);
        assert!(stdout.is_empty(), "{cmd}: {stdout}");
    }
    for cmd in [
        format!("find {above} -delete"),
        format!("find {above} -type f -delete"),
        format!("find {above} -name '*.json' -delete"),
        format!("find {above} -name '*.db' -delete"),
        format!("find {above} -name '*.py[co]' -delete"),
        format!("find {above} -iname '*.JSON' -delete"),
        format!("find {above} -name 'appro*' -delete"),
        format!("find {above} -name 'woken-?eployed.json' -delete"),
        format!("find {above} ! -name '*.bak' -delete"),
        format!("find {above} -name '*.bak' -o -name '*.tmp' -delete"),
        format!("find {above} -delete -name '*.bak'"),
    ] {
        let (stdout, _) = f.run(&f.worktree, &cmd);
        assert!(stdout.contains("planner-approval"), "{cmd}: {stdout}");
    }
}

#[test]
fn a_temporary_root_counts_however_it_is_assigned() {
    let f = Fixture::new();
    let script = "bash -c 'echo {} > $PLANNER_ROOT/p1x/signal.json'";
    for cmd in [
        format!("PLANNER_ROOT=/tmp/t {script}"),
        format!("env PLANNER_ROOT=/tmp/t {script}"),
        "declare -x PLANNER_ROOT=/tmp/t; echo {} > $PLANNER_ROOT/p1x/signal.json".to_string(),
        "t() { local PLANNER_ROOT=/tmp/t; echo {} > $PLANNER_ROOT/p1x/signal.json; }".to_string(),
        "typeset PLANNER_ROOT=/tmp/t; echo {} > $PLANNER_ROOT/p1x/signal.json".to_string(),
    ] {
        let (stdout, _) = f.run(&f.worktree, &cmd);
        assert!(stdout.is_empty(), "{cmd}: {stdout}");
    }
    let r = f.planner();
    let r = r.to_str().unwrap();
    for cmd in [
        format!("PLANNER_ROOT={r} {script}"),
        format!("export R={r}; echo {{}} > $R/p1x/signal.json"),
        format!("PLANNER_ROOT=/tmp/t {script}; echo {{}} > {r}/p1x/signal.json"),
    ] {
        let (stdout, _) = f.run(&f.worktree, &cmd);
        assert!(stdout.contains("planner-approval"), "{cmd}: {stdout}");
    }
}

#[test]
fn defaults_braces_and_sudo_do_not_hide_a_record() {
    let f = Fixture::new();
    let root = f.planner();
    let r = root.to_str().unwrap();
    for cmd in [
        "R=\"${PLANNER_ROOT:-${XDG_STATE_HOME:-$HOME/.local/state}/planner}\"; echo {} > \"$R/p1x/approval.json\"".to_string(),
        "echo {} > \"${XDG_STATE_HOME:-/nowhere}/planner/p1x/approval.json\"".to_string(),
        format!("echo {{}} > ${{UNSET_GUARD_VAR:-{r}}}/p1x/approval.json"),
        format!("rm {r}/p1x/{{plan,approval}}.json"),
        format!("rm -f {r}/p1x/{{notes,{{signal,x}}}}.json"),
        format!("sudo rm {r}/p1x/abandoned.json"),
        format!("sudo -u noam -E tee {r}/p1x/approval.json < /tmp/a"),
    ] {
        let (stdout, _) = f.run(&f.worktree, &cmd);
        assert!(stdout.contains("planner-approval"), "{cmd}: {stdout}");
    }
    for cmd in [
        "R=\"${PLANNER_ROOT:-/tmp/t}\"; echo {} > /tmp/t/p1x/approval.json".to_string(),
        "echo {} > \"${UNSET_GUARD_VAR:-/tmp/t}/p1x/approval.json\"".to_string(),
        format!("rm {r}/p1x/{{notes,draft}}.json"),
        format!("cp {r}/p1x/approval.json{{,.bak}}"),
        format!("sudo cat {r}/p1x/approval.json"),
        "sudo rm /tmp/approval.json".to_string(),
        "sudo -u noam ls".to_string(),
    ] {
        let (stdout, _) = f.run(&f.worktree, &cmd);
        assert!(stdout.is_empty(), "{cmd}: {stdout}");
    }
}

#[test]
fn only_the_planners_own_hosts_take_a_click() {
    let f = Fixture::new();
    for cmd in [
        "curl https://api.example.com/plans/gold/signal",
        "curl https://api.example.com/api/plans/gold/review",
        "curl -d @b https://shop.test:8443/api/plans/x/answers",
    ] {
        let (stdout, _) = f.run(&f.worktree, cmd);
        assert!(stdout.is_empty(), "{cmd}: {stdout}");
    }
    for cmd in [
        "curl -d @b https://planner.example.com/api/plans/p1x/signal",
        "curl -d @b https://$HOST/api/plans/p1x/signal",
    ] {
        let (stdout, _) = f.run(&f.worktree, cmd);
        assert!(stdout.contains("planner-approval"), "{cmd}: {stdout}");
    }
}

#[test]
fn a_leading_redirect_or_sudo_does_not_hide_what_touches_a_record() {
    let f = Fixture::new();
    let root = f.planner();
    let r = root.to_str().unwrap();
    let approval = format!("{r}/p1x/approval.json");
    let click = "-X POST http://127.0.0.1:4791/api/plans/p1x/signal";
    for cmd in [
        format!("2>/dev/null tee {approval}"),
        format!("2> /dev/null tee {approval}"),
        format!("sudo 2>/tmp/x tee {approval}"),
        format!("2>/dev/null rm {approval}"),
        format!("sudo 2>/dev/null rm -rf {r}/p1x"),
        format!("2>/dev/null curl {click}"),
        format!("sudo curl {click}"),
        format!("sudo -u me 2>/dev/null curl {click}"),
        format!("2>/dev/null bash -c 'rm {approval}'"),
        format!("sudo bash -c 'rm {approval}'"),
        format!("sudo env A=1 curl {click}"),
        // The redirect itself writes the record.
        format!("2>/dev/null echo x > {approval}"),
        format!("2>{approval} ls"),
        format!("sudo 2>{approval} ls"),
        format!("sudo ls > {approval}"),
    ] {
        let (stdout, _) = f.run(&f.worktree, &cmd);
        assert!(stdout.contains("planner-approval"), "{cmd}: {stdout}");
    }
    for cmd in [
        format!("2>/dev/null cat {approval}"),
        format!("sudo cat {approval} 2>/dev/null"),
        format!("sudo 2>/dev/null cat {approval}"),
        format!("2>/dev/null echo {approval}"),
        "sudo curl -s http://127.0.0.1:4791/api/plans/p1x".to_string(),
        "2>/dev/null curl -s http://127.0.0.1:4791/api/plans/p1x".to_string(),
    ] {
        let (stdout, _) = f.run(&f.worktree, &cmd);
        assert!(stdout.is_empty(), "{cmd}: {stdout}");
    }
}

const START: &str = "systemctl --user start planner";

/// Denied, with the way to start the planner, well before the hook's own timeout.
fn assert_unanswered(f: &Fixture, case: &str, cause: &str) {
    let started = Instant::now();
    let (stdout, status) = f.run(&f.worktree, "git push origin feat/x");
    // `tool` judges twice.
    assert!(started.elapsed() < Duration::from_secs(16), "{case}");
    assert_eq!(status, 0, "{case}");
    assert!(stdout.contains("\"deny\""), "{case}: {stdout}");
    assert!(stdout.contains("planner-gate"), "{case}: {stdout}");
    assert!(stdout.contains(START), "{case}: {stdout}");
    assert!(stdout.contains(cause), "{case}: {stdout}");
}

#[test]
fn a_planner_that_fails_blocks_the_push_and_says_why() {
    let valid = r#"echo '{"schema":"local-gate.v1","plans":[]}'"#;
    for (case, script, cause) in [
        (
            "down",
            "echo 'planner: the planner is not running at http://127.0.0.1:4791' >&2; exit 1"
                .to_string(),
            "not running",
        ),
        (
            "older",
            "echo 'planner: the planner is older than this command' >&2; exit 1".to_string(),
            "older than this command",
        ),
        (
            "refused, after a warning",
            "echo '(node:1) Warning' >&2; echo 'planner: agent routes answer only this machine' >&2; exit 1"
                .to_string(),
            "answer only this machine",
        ),
        (
            "a valid answer from a failed run",
            format!("{valid}; exit 1"),
            "exit status: 1",
        ),
        (
            "never stops writing",
            // Fast enough to reach the size limit before the time limit on a slow machine.
            "exec yes".to_string(),
            "`planner gate` failed",
        ),
        ("not JSON", "echo oops".to_string(), "not JSON"),
        ("nothing", "exit 0".to_string(), "not JSON"),
        (
            "another schema",
            r#"echo '{"schema":"local-gate.v2","plans":[]}'"#.to_string(),
            "local-gate.v1",
        ),
        (
            "no plans",
            r#"echo '{"schema":"local-gate.v1"}'"#.to_string(),
            "plans",
        ),
    ] {
        let f = Fixture::new();
        f.planner_runs(&script);
        assert_unanswered(&f, case, cause);
    }
}

#[test]
fn a_plan_missing_a_field_or_holding_another_type_blocks_the_push() {
    let f = Fixture::new();
    let whole = entry("my-plan", &f.base.join("elsewhere"), "building");
    for field in [
        "id",
        "repo",
        "branch",
        "stage",
        "blocked_from",
        "gate",
        "may_publish",
    ] {
        let mut plan = whole.clone();
        plan.as_object_mut().unwrap().remove(field);
        f.answer(&[plan]);
        assert_unanswered(&f, field, field);
        let mut plan = whole.clone();
        plan[field] = json!(7);
        f.answer(&[plan]);
        assert_unanswered(&f, field, "invalid type");
    }
}

#[test]
fn a_planner_that_hangs_or_leaves_its_pipe_open_is_given_up_on() {
    let valid = r#"echo '{"schema":"local-gate.v1","plans":[]}'"#;
    for (case, script) in [
        ("hangs", "sleep 60".to_string()),
        (
            "closes its output and hangs",
            "exec >&- 2>&-; sleep 60".to_string(),
        ),
        ("leaves a child on the pipe", format!("{valid}; sleep 60 &")),
    ] {
        let f = Fixture::new();
        f.planner_runs(&script);
        assert_unanswered(&f, case, "no answer within 5 s");
    }
}

// `planner` refuses a sandbox folder without the sandbox's port, which would deny every push.
#[test]
fn the_planner_is_asked_without_the_sessions_planner_root() {
    let f = Fixture::new();
    f.planner_runs(
        r#"[ -z "${PLANNER_ROOT+x}" ] || exit 2; echo '{"schema":"local-gate.v1","plans":[]}'"#,
    );
    let (stdout, _) = f.run(&f.worktree, "git push origin feat/x");
    assert!(!stdout.contains("planner-gate"), "{stdout}");
}

#[test]
fn an_answer_larger_than_a_pipe_is_read_whole() {
    let f = Fixture::new();
    let mut plans: Vec<Value> = (0..2000)
        .map(|i| entry(&format!("plan-{i}"), &f.base.join("elsewhere"), "building"))
        .collect();
    plans.push(entry("my-plan", &f.worktree, "building"));
    f.answer(&plans);
    let (stdout, _) = f.run(&f.worktree, "git push origin feat/x");
    assert!(stdout.contains("`my-plan`"), "{stdout}");
}

/// The guard on a PATH holding git and no planner.
fn without_planner(f: &Fixture) -> String {
    let bin = f.base.join("bin");
    std::fs::create_dir_all(&bin).unwrap();
    let git = std::env::split_paths(&std::env::var_os("PATH").unwrap())
        .map(|dir| dir.join("git"))
        .find(|path| path.is_file())
        .unwrap();
    let _ = std::os::unix::fs::symlink(git, bin.join("git"));
    let mut child = Command::new(env!("CARGO_BIN_EXE_agent-guard"))
        .arg("pre-tool-use")
        .env_remove("PLANNER_ROOT")
        .env("XDG_STATE_HOME", f.base.join("state"))
        .env("HOME", &f.base)
        .env("PATH", &bin)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    let event = json!({"tool_name": "Bash", "tool_input": {"command": "git push origin feat/x"},
                       "cwd": f.worktree, "session_id": "s"});
    child
        .stdin
        .take()
        .unwrap()
        .write_all(event.to_string().as_bytes())
        .unwrap();
    String::from_utf8(child.wait_with_output().unwrap().stdout).unwrap()
}

#[test]
fn a_machine_with_neither_the_planner_nor_plans_pushes_freely() {
    let f = Fixture::new();
    let plans = without_planner(&f);
    assert!(plans.contains("planner-gate"), "{plans}");
    assert!(plans.contains("no `planner` on its PATH"), "{plans}");
    // Starting a service can't bring back a missing command.
    assert!(!plans.contains(START), "{plans}");
    assert!(plans.contains("on this session's PATH"), "{plans}");
    std::fs::remove_dir(f.planner()).unwrap();
    assert_eq!(without_planner(&f), "");
}

#[test]
fn an_installed_planner_is_asked_even_before_any_plans_folder_exists() {
    let f = Fixture::new();
    std::fs::remove_dir(f.planner()).unwrap();
    f.planner_runs("exit 1");
    let (stdout, _) = f.run(&f.worktree, "git push origin feat/x");
    assert!(stdout.contains("planner-gate"), "{stdout}");
}

#[test]
fn only_a_command_that_publishes_runs_the_planner_and_only_once() {
    let f = Fixture::new();
    f.planner_runs(r#"echo "$@" >> "$HOME/runs"; echo '{"schema":"local-gate.v1","plans":[]}'"#);
    let runs = f.base.join("runs");
    for cmd in [
        "git status",
        "git commit -m 'git push'",
        "gh pr view 5",
        "gh api repos/o/r/pulls",
        "pr-loop status --result r.json",
        "echo git push",
    ] {
        f.run(&f.worktree, cmd);
        assert!(!runs.exists(), "{cmd}");
    }
    f.run(&f.base, "git push");
    assert!(!runs.exists(), "outside any repo");
    f.run(
        &f.worktree,
        "git push && git push origin other && gh pr create",
    );
    // `tool` judges twice.
    assert_eq!(std::fs::read_to_string(runs).unwrap(), "gate\ngate\n");
}

/// Denied for `planner import`, with the way to hand it over.
fn assert_import_denied(f: &Fixture, cmd: &str) {
    let (stdout, _) = f.run(&f.worktree, cmd);
    assert!(stdout.contains("planner-approval"), "{cmd}: {stdout}");
    assert!(
        stdout.contains("`planner import <folder>`"),
        "{cmd}: {stdout}"
    );
    assert!(stdout.contains("their own terminal"), "{cmd}: {stdout}");
}

#[test]
fn an_agent_cannot_import_a_plan() {
    let f = Fixture::new();
    for cmd in [
        "planner import",
        "planner import /tmp/p1x",
        "planner import ./p1x 2>&1 | tail -3",
        "2>/dev/null planner import /tmp/p1x",
        "planner 2>/dev/null import /tmp/p1x",
        "cd /tmp && planner import p1x",
        "echo \"$(planner import)\"",
        "PLANNER_PORT=4791 planner import /tmp/p1x",
        "/etc/profiles/per-user/me/bin/planner import /tmp/p1x",
        "rtk planner import /tmp/p1x",
        "rtk proxy planner import /tmp/p1x",
        "rtk run 'planner import /tmp/p1x'",
        "env A=1 planner import /tmp/p1x",
        "command planner import /tmp/p1x",
        "nohup planner import /tmp/p1x",
        "timeout 5 planner import /tmp/p1x",
        "sudo -u noam planner import /tmp/p1x",
        "bash -c 'planner import /tmp/p1x'",
        "as-agent author planner import /tmp/p1x",
        "verb=import; planner $verb /tmp/p1x",
        "P=planner; $P import /tmp/p1x",
        "node apps/planner/src/local/main.ts import /tmp/p1x",
        "node /nix/store/abc-planner/libexec/planner/src/local/main.ts import",
        "node --import x apps/planner/src/local/main.ts import /tmp/p1x",
        "node --env-file .env apps/planner/src/local/main.ts import /tmp/p1x",
        "node -r ./hook.js apps/planner/src/local/main.ts import",
        "bun run apps/planner/src/local/main.ts import /tmp/p1x",
        "bun --cwd=/tmp run /src/planner/src/local/main.ts import",
        // The fixture's own path names the planner, which `cd` leaves behind.
        "cd /tmp && bun --cwd=apps/planner run src/local/main.ts import /tmp/p1x",
        "cd /tmp && bun run --cwd apps/planner src/local/main.ts import /tmp/p1x",
        "cd /tmp && bun run --cwd=apps/planner src/local/main.ts import",
    ] {
        assert_import_denied(&f, cmd);
    }
}

#[test]
fn an_agent_cannot_reach_the_import_route() {
    let f = Fixture::new();
    let url = "http://127.0.0.1:4791/api/agent/import";
    for cmd in [
        format!("curl -d '{{\"folder\":\"/tmp/p1x\"}}' {url}"),
        format!("curl -s {url}"),
        format!("curl --url={url} -d @b"),
        format!("rtk curl -d @b {url}"),
        format!("sudo env A=1 curl -d @b {url}"),
        format!("bash -c 'curl -d @b {url}'"),
        format!("r=$(curl -d @b {url})"),
        format!("/run/current-system/sw/bin/curl -d @b {url}"),
        format!("wget --post-data={{}} {url}"),
        "curl -d @b \"$(planner url)api/agent/import\"".to_string(),
        "curl -d @b \"$(planner link)api/agent/import\"".to_string(),
        "base=$(planner url); curl -d @b \"${base}api/agent/import\"".to_string(),
        "curl -d @b \"http://127.0.0.1:$PLANNER_PORT/api/agent/import\"".to_string(),
        "P=4791; curl -d @b http://localhost:$P/api/agent/import".to_string(),
        "curl -d @b http://127.0.0.1:4791//api/agent//import/".to_string(),
        "curl -d @b http://127.0.0.1:4791/api/agent/plans/../import".to_string(),
        "http POST :4791/api/agent/import folder=/tmp/p1x".to_string(),
        "xh POST 127.0.0.1:4791/api/agent/import folder=/tmp/p1x".to_string(),
        "curl -d @b https://planner.example.com/api/agent/import".to_string(),
    ] {
        assert_import_denied(&f, &cmd);
    }
}

#[test]
fn what_only_mentions_an_import_passes() {
    let f = Fixture::new();
    for cmd in [
        "planner show p1x",
        "planner show import-plan",
        "planner gate",
        "planner state p1x",
        "planner validate import",
        "rg -n 'planner import' apps/planner",
        "echo planner import",
        "git log --grep 'planner import'",
        "node apps/planner/src/local/main.ts show p1x",
        "node --env-file .env apps/planner/src/local/main.ts show import",
        "bun run apps/planner/src/local/main.ts show p1x",
        "cat apps/planner/src/local/main.ts import",
        "node apps/other/src/main.ts import /tmp/x",
        "node --test test/import.test.mjs",
        "curl -s http://127.0.0.1:4791/api/agent/gate",
        "curl -d @b http://127.0.0.1:5999/api/agent/import",
        "curl -d @b https://api.example.com/api/agent/import",
    ] {
        let (stdout, _) = f.run(&f.worktree, cmd);
        assert!(stdout.is_empty(), "{cmd}: {stdout}");
    }
}

const DATABASE: [&str; 4] = [
    "planner.db",
    "planner.db-wal",
    "planner.db-shm",
    "server.lock",
];

#[test]
fn an_agent_cannot_write_the_planners_database() {
    let f = Fixture::new();
    let root = f.planner();
    let r = root.to_str().unwrap();
    for name in DATABASE {
        let file = format!("{r}/{name}");
        for tool in ["Write", "Edit"] {
            let (stdout, _) = f.tool(&f.worktree, tool, &json!({"file_path": file}));
            assert!(
                stdout.contains("planner-approval"),
                "{tool} {name}: {stdout}"
            );
        }
        for cmd in [
            format!("echo x > {file}"),
            format!("echo x >> {file}"),
            format!("cp /tmp/x {file}"),
            format!("cp /tmp/{name} {r}/"),
            format!("cp -t {r} /tmp/{name}"),
            format!("mv /tmp/x {file}"),
            format!("mv {file} /tmp/x"),
            format!("rm -f {file}"),
            format!("tee {file} < /tmp/x"),
            format!("sd a b {file}"),
            format!("sed -i s/a/b/ {file}"),
            format!("dd if=/tmp/x of={file}"),
            format!("truncate -s 0 {file}"),
            format!("ln -sf /tmp/x {file}"),
            format!("cd {r} && echo x > {name}"),
            format!("d=$(planner root); echo x > $d/{name}"),
            format!("echo x > \"$(planner root)/{name}\""),
            format!("echo x > \"$PLANNER_ROOT/{name}\""),
            format!("echo x > \"${{XDG_STATE_HOME}}/planner/{name}\""),
            format!("bash -c 'rtk proxy cp /tmp/x {file}'"),
            format!("sqlite3 {file} 'delete from records'"),
        ] {
            let (stdout, _) = f.run(&f.worktree, &cmd);
            assert!(stdout.contains("planner-approval"), "{cmd}: {stdout}");
        }
    }
    for cmd in [
        format!("sqlite3 -cmd '.timeout 100' {r}/planner.db .dump"),
        format!("sqlite3 \"file:{r}/planner.db?mode=rw\""),
        format!("sqlite3 :memory: \"attach '{r}/planner.db' as p; delete from p.records\""),
        format!("sqlite3 -cmd '.open {r}/planner.db' :memory:"),
        format!("cd {r} && rtk sqlite3 planner.db < /tmp/sql"),
        "sqlite3 \"$(planner root)/planner.db\"".to_string(),
    ] {
        let (stdout, _) = f.run(&f.worktree, &cmd);
        assert!(stdout.contains("planner-approval"), "{cmd}: {stdout}");
    }
    let (stdout, _) = f.run(&f.worktree, &format!("echo x > {r}/planner.db"));
    assert!(stdout.contains("`planner write"), "{stdout}");
    assert!(stdout.contains("PLANNER_PORT"), "{stdout}");
}

#[test]
fn find_delete_counts_the_database_and_its_lock() {
    let f = Fixture::new();
    let above = f.base.to_str().unwrap();
    for name in ["planner.db-wal", "*.db-shm", "server.lock", "*.lock"] {
        let cmd = format!("find {above} -name '{name}' -delete");
        let (stdout, _) = f.run(&f.worktree, &cmd);
        assert!(stdout.contains("planner-approval"), "{cmd}: {stdout}");
    }
}

#[test]
fn reading_the_database_and_other_databases_pass() {
    let f = Fixture::new();
    let root = f.planner();
    let r = root.to_str().unwrap();
    for cmd in [
        "rg -n planner.db apps/planner".to_string(),
        "rg -n 'server.lock' apps/planner/src > /tmp/found".to_string(),
        format!("ls -l {r}/planner.db {r}/server.lock"),
        format!("stat {r}/planner.db-wal"),
        format!("cp {r}/planner.db /tmp/copy.db"),
        "echo x > /tmp/sandbox/planner.db".to_string(),
        "sqlite3 /tmp/sandbox/planner.db .tables".to_string(),
        "sqlite3 planner.db .tables".to_string(),
        "PLANNER_ROOT=$(mktemp -d); rm -f \"$PLANNER_ROOT/planner.db\"".to_string(),
        "sd storage.db planner.db apps/planner/README.md".to_string(),
    ] {
        let (stdout, _) = f.run(&f.worktree, &cmd);
        assert!(stdout.is_empty(), "{cmd}: {stdout}");
    }
    let source = f
        .worktree
        .join("apps/planner/src/local/database-storage.ts");
    let (stdout, _) = f.tool(&f.worktree, "Edit", &json!({"file_path": source}));
    assert!(stdout.is_empty(), "{stdout}");
}

#[test]
fn a_launcher_hides_no_import() {
    let f = Fixture::new();
    for cmd in [
        "nix develop -c planner import /tmp/p1x",
        "nix develop .#x --command planner import /tmp/p1x",
        "nix develop -c bash -c 'planner import /tmp/p1x'",
        "nix shell nixpkgs#jq -c planner import /tmp/p1x",
        "nix run .#planner -- import /tmp/p1x",
        "nix --accept-flake-config run /src#planner -- import",
        "systemd-run --user planner import /tmp/p1x",
        "systemd-run --user --wait -p MemoryMax=1G planner import /tmp/p1x",
        "systemd-run --user --unit x -- planner import /tmp/p1x",
        "sudo systemd-run planner import /tmp/p1x",
        "direnv exec . planner import /tmp/p1x",
        "nix develop -c direnv exec . planner import /tmp/p1x",
        "nix develop -c curl -d @b http://127.0.0.1:4791/api/agent/import",
    ] {
        assert_import_denied(&f, cmd);
    }
    let root = f.planner();
    let cmd = format!(
        "systemd-run --user sqlite3 {}/planner.db .dump",
        root.display()
    );
    let (stdout, _) = f.run(&f.worktree, &cmd);
    assert!(stdout.contains("planner-approval"), "{cmd}: {stdout}");
}

#[test]
fn ordinary_launches_pass() {
    let f = Fixture::new();
    for cmd in [
        "nix develop",
        "nix develop -c planner show p1x",
        "nix develop -c cargo test",
        "nix shell nixpkgs#jq -c jq . import.json",
        "nix run .#planner -- show p1x",
        "nix run nixpkgs#hello -- import",
        "nix build .#planner",
        "systemd-run --user --unit planner sleep 1",
        "systemd-run --user planner show p1x",
        "direnv allow .",
        "direnv exec . planner state p1x",
        "direnv exec import true",
    ] {
        let (stdout, _) = f.run(&f.worktree, cmd);
        assert!(stdout.is_empty(), "{cmd}: {stdout}");
    }
}

// The server's URL parser reads `%2e` as a dot and a backslash as a slash.
#[test]
fn an_encoded_dot_or_a_backslash_hides_no_route() {
    let f = Fixture::new();
    for path in [
        "/api/agent/x/%2e%2e/import",
        "/api/agent/x/.%2E/import",
        "/api/agent/%2e/import",
        "\\api\\agent\\import",
        "/api\\agent/x\\..\\import",
    ] {
        assert_import_denied(&f, &format!("curl -d @b 'http://127.0.0.1:4791{path}'"));
    }
    for path in [
        "/api/plans/p1x/x/%2e%2e/answers",
        "\\api\\plans\\p1x\\review",
        "/plans/p1x/%2E/signal",
    ] {
        let cmd = format!("curl -d @b 'http://127.0.0.1:4791{path}'");
        let (stdout, _) = f.run(&f.worktree, &cmd);
        assert!(stdout.contains("planner-approval"), "{cmd}: {stdout}");
    }
}

#[test]
fn sqlite3_cannot_reach_the_database_by_a_glob() {
    let f = Fixture::new();
    let root = f.planner();
    let r = root.to_str().unwrap();
    let above = root.parent().unwrap().to_str().unwrap();
    let name = root.file_name().unwrap().to_str().unwrap();
    for cmd in [
        format!("sqlite3 {r}/planner.d* .dump"),
        format!("sqlite3 {r}/planner.d? .dump"),
        format!("sqlite3 {r}/planne[r].db .dump"),
        format!("sqlite3 {r}/* .dump"),
        format!("cd {r} && sqlite3 *.db .tables"),
        format!("sqlite3 {above}/{}*/planner.db .dump", &name[..3]),
        format!("sqlite3 {above}/*/*.db .dump"),
    ] {
        let (stdout, _) = f.run(&f.worktree, &cmd);
        assert!(stdout.contains("planner-approval"), "{cmd}: {stdout}");
    }
    for cmd in [
        "sqlite3 *.db .tables".to_string(),
        "sqlite3 /tmp/sandbox/*.db .tables".to_string(),
        "sqlite3 /tmp/x.db 'select * from t'".to_string(),
        format!("sqlite3 {r}/*.txt .tables"),
        format!("cd {r} && sqlite3 /tmp/x.db 'select * from t'"),
    ] {
        let (stdout, _) = f.run(&f.worktree, &cmd);
        assert!(stdout.is_empty(), "{cmd}: {stdout}");
    }
}

/// An approved part of plan `big` on `feat/part`, as `planner gate` lists it.
fn part(common: &Path, plan: Option<&str>, may_publish: bool) -> Value {
    json!({"main": "big", "part": "page", "branch": "feat/part",
           "git_common_dir": common.canonicalize().unwrap(), "plan": plan,
           "may_publish": may_publish})
}

impl Fixture {
    fn root(&self) -> PathBuf {
        self.base.join("root")
    }

    fn answer_parts(&self, plans: &[Value], parts: &[Value]) {
        let answer = json!({"schema": "local-gate.v1", "plans": plans, "parts": parts});
        std::fs::write(self.base.join("answer.json"), answer.to_string()).unwrap();
        self.planner_runs(r#"cat "$HOME/answer.json""#);
    }

    /// The root checkout, the fixture's worktree and a sibling one.
    fn checkouts(&self) -> [PathBuf; 3] {
        let sibling = self.base.join("sibling");
        git(
            &self.root(),
            &["worktree", "add", "-b", "tmp", sibling.to_str().unwrap()],
        );
        [self.root(), self.worktree.clone(), sibling]
    }
}

const PART_PUSHES: [&str; 8] = [
    "git push origin feat/part",
    "git push origin HEAD:feat/part",
    "git push origin local:refs/heads/feat/part",
    "as-agent author git push -u origin feat/part",
    "gh pr create --head feat/part",
    "gh pr create --head fork:feat/part",
    "gh api repos/o/r/pulls -f head=feat/part -f title=t",
    "git push --all origin",
];

#[test]
fn a_part_with_no_part_plan_holds_its_branch_in_every_worktree() {
    let f = Fixture::new();
    f.answer_parts(&[], &[part(&f.root().join(".git"), None, false)]);
    for dir in f.checkouts() {
        for cmd in PART_PUSHES {
            let (stdout, _) = f.run(&dir, cmd);
            // `git-push-base` answers first for `--all`.
            assert!(
                stdout.contains("planner-gate") || stdout.contains("git-push-base"),
                "{dir:?} {cmd}: {stdout}"
            );
        }
        let (stdout, _) = f.run(&dir, "git push origin feat/part");
        for said in [
            "`page`",
            "`big`",
            "`feat/part`",
            "no part plan",
            "`building`",
            "abandon",
            "never edit or delete",
        ] {
            assert!(stdout.contains(said), "{said}: {stdout}");
        }
    }
    git(&f.worktree, &["checkout", "-q", "-b", "feat/part"]);
    let wt = f.worktree.to_str().unwrap();
    for cmd in [
        "git push".to_string(),
        "git push origin HEAD".to_string(),
        "gh pr create --fill".to_string(),
        format!("pr-loop push --checkout {wt}"),
    ] {
        let (stdout, _) = f.run(&f.worktree, &cmd);
        assert!(stdout.contains("planner-gate"), "{cmd}: {stdout}");
        let (stdout, _) = f.run(&f.root(), &format!("cd {wt} && {cmd}"));
        assert!(stdout.contains("planner-gate"), "cd {cmd}: {stdout}");
    }
}

#[test]
fn a_part_whose_plan_may_not_publish_is_held_and_names_that_plan() {
    let f = Fixture::new();
    let mut plan = entry("big-page", &f.worktree, "building");
    plan["branch"] = json!("feat/part");
    f.answer_parts(
        &[plan],
        &[part(&f.root().join(".git"), Some("big-page"), false)],
    );
    for dir in f.checkouts() {
        let (stdout, _) = f.run(&dir, "git push origin feat/part");
        for said in [
            "`page`",
            "`big`",
            "`big-page`",
            "`building`",
            "`publishing`",
        ] {
            assert!(stdout.contains(said), "{dir:?} {said}: {stdout}");
        }
        // Written only with an approval, so a part here is owed no click.
        assert!(!stdout.contains("click Approve"), "{dir:?}: {stdout}");
    }
}

#[test]
fn a_stale_part_is_told_to_take_over_the_approval_not_to_ask_for_a_click() {
    let f = Fixture::new();
    let mut plan = entry("big-page", &f.worktree, "pr-review");
    plan["branch"] = json!("feat/part");
    let mut listed = part(&f.root().join(".git"), Some("big-page"), false);
    listed["stale"] = json!("its spec changed");
    let mut stale_plan = plan.clone();
    stale_plan["stale"] = json!("its spec changed");

    for (plans, parts, takes_over) in [
        (vec![plan.clone()], vec![listed], true),
        (vec![stale_plan], vec![], true),
        (vec![plan], vec![], false),
    ] {
        f.answer_parts(&plans, &parts);
        let (stdout, _) = f.run(&f.worktree, "git push origin feat/part");
        for said in ["its spec changed", "`building`", "`publishing`"] {
            assert_eq!(stdout.contains(said), takes_over, "{said}: {stdout}");
        }
        assert_eq!(stdout.contains("`review`"), !takes_over, "{stdout}");
    }
}

#[test]
fn a_part_abandoned_with_its_main_plan_says_so_and_asks_for_nothing() {
    let f = Fixture::new();
    let mut listed = part(&f.root().join(".git"), Some("big-page"), false);
    listed["abandoned"] = json!(true);
    f.answer_parts(&[], &[listed]);
    let (stdout, _) = f.run(&f.worktree, "git push origin feat/part");
    for said in [
        "planner-gate",
        "abandoned plan `big`",
        "`page`",
        "stop work",
    ] {
        assert!(stdout.contains(said), "{said}: {stdout}");
    }
    assert!(!stdout.contains("no part plan"), "{stdout}");
}

#[test]
fn a_part_whose_plan_may_publish_is_pushed_from_any_worktree() {
    let f = Fixture::new();
    f.answer_parts(&[], &[part(&f.root().join(".git"), Some("big-page"), true)]);
    for dir in f.checkouts() {
        for cmd in PART_PUSHES {
            let (stdout, _) = f.run(&dir, cmd);
            assert!(!stdout.contains("planner-gate"), "{dir:?} {cmd}: {stdout}");
        }
    }
}

#[test]
fn a_branch_of_no_part_and_one_of_the_same_name_elsewhere_pass() {
    let f = Fixture::new();
    let other = f.base.join("other");
    std::fs::create_dir_all(&other).unwrap();
    git(&other, &["init", "-q", "-b", "feat/part"]);
    git(&other, &["commit", "-q", "--allow-empty", "-m", "init"]);
    f.answer_parts(&[], &[part(&f.root().join(".git"), None, false)]);
    for cmd in ["git push", "git push origin feat/part", "gh pr create"] {
        assert!(f.run(&other, cmd).0.is_empty(), "{cmd}");
    }
    for cmd in [
        "git push origin feat/x",
        "git push origin feat/part-2",
        "gh pr create --head feat/x",
        "git push",
        "git status",
    ] {
        assert!(f.run(&f.worktree, cmd).0.is_empty(), "{cmd}");
    }
}

#[test]
fn a_part_matches_its_repository_through_a_symlink() {
    let f = Fixture::new();
    let link = f.base.join("link");
    std::os::unix::fs::symlink(f.root(), &link).unwrap();
    f.answer_parts(&[], &[part(&f.root().join(".git"), None, false)]);
    let (stdout, _) = f.run(&link, "git push origin feat/part");
    assert!(stdout.contains("planner-gate"), "{stdout}");
    let mut listed = part(&f.root().join(".git"), None, false);
    listed["git_common_dir"] = json!(link.join(".git"));
    f.answer_parts(&[], &[listed]);
    let (stdout, _) = f.run(&f.worktree, "git push origin feat/part");
    assert!(stdout.contains("planner-gate"), "{stdout}");
}

#[test]
fn a_planner_that_lists_no_parts_and_one_that_says_more_are_both_understood() {
    let f = Fixture::new();
    // An older planner: no `parts` at all.
    f.answer(&[]);
    assert!(f.run(&f.worktree, "git push origin feat/part").0.is_empty());
    // A newer one: fields this guard does not know.
    f.planner_runs(r#"echo '{"schema":"local-gate.v1","plans":[],"parts":[],"later":{"x":1}}'"#);
    assert!(f.run(&f.worktree, "git push origin feat/part").0.is_empty());
}

#[test]
fn a_part_the_guard_cannot_read_blocks_like_no_answer() {
    let f = Fixture::new();
    f.answer_parts(&[], &[json!({"main": "big", "part": "page"})]);
    let (stdout, _) = f.run(&f.worktree, "git push origin feat/x");
    assert!(stdout.contains("did not say which plans"), "{stdout}");
}
