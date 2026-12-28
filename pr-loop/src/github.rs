//! The one place the loop's GitHub identity is set, and the only way it reads, posts, replies and
//! pushes. With `as-agent` on `PATH` (ADR 18), reviews go out as the reviewer App and everything
//! else, reads included, as the author App. Without it: whoever `gh` is logged in as, and git's own
//! credentials for the push.

mod graphql;

pub use graphql::*;

use crate::state::Loop;
use serde_json::Value;
use std::collections::BTreeSet;
use std::io::Write;
use std::process::{Command, Stdio};
use std::sync::Mutex;

#[derive(Clone, Copy)]
pub enum Role {
    Author,
    Reviewer,
}

fn has_as_agent() -> bool {
    std::env::var_os("PATH")
        .is_some_and(|path| std::env::split_paths(&path).any(|dir| dir.join("as-agent").is_file()))
}

/// `program` as `role`. A failing `as-agent` is an error, never a reason to run `program` alone.
fn acting(state: &Loop, role: Role, program: &str) -> Command {
    if !has_as_agent() {
        return Command::new(program);
    }
    let role = match role {
        Role::Author => "author",
        Role::Reviewer => "reviewer",
    };
    let mut command = Command::new("as-agent");
    // A GraphQL call names no repo, and the caller may stand anywhere.
    command.args([role, program]).env("GH_REPO", &state.repo);
    command
}

/// `as-agent` says on every call that it fell back to the user; once is enough to pass on.
fn pass_on_notes(stderr: &[u8]) {
    static SAID: Mutex<BTreeSet<String>> = Mutex::new(BTreeSet::new());
    let Ok(mut said) = SAID.lock() else { return };
    for line in String::from_utf8_lossy(stderr).lines() {
        if line.starts_with("as-agent: ") && said.insert(line.to_owned()) {
            eprintln!("{line}");
        }
    }
}

fn output(command: Command, input: Option<&str>) -> Result<String, String> {
    let out = bytes(command, input.map(str::as_bytes))?;
    Ok(String::from_utf8_lossy(&out).into_owned())
}

fn bytes(mut command: Command, input: Option<&[u8]>) -> Result<Vec<u8>, String> {
    let shown = format!("{command:?}");
    let failed = |e: std::io::Error| format!("{shown}: {e}");
    command
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    let mut child = command.spawn().map_err(failed)?;
    let sent = child
        .stdin
        .take()
        .map(|mut pipe| pipe.write_all(input.unwrap_or_default()));
    let out = child.wait_with_output().map_err(failed)?;
    if !out.status.success() {
        return Err(format!(
            "{shown}: {}",
            String::from_utf8_lossy(&out.stderr).trim()
        ));
    }
    if input.is_some() {
        sent.transpose().map_err(failed)?;
    }
    pass_on_notes(&out.stderr);
    Ok(out.stdout)
}

fn gh(state: &Loop, role: Role, args: &[&str], input: Option<&str>) -> Result<String, String> {
    let mut command = acting(state, role, "gh");
    command.args(args);
    output(command, input)
}

fn json(state: &Loop, args: &[&str]) -> Result<Value, String> {
    serde_json::from_str(&gh(state, Role::Author, args, None)?)
        .map_err(|e| format!("gh {}: {e}", args.join(" ")))
}

pub fn git(checkout: &str, args: &[&str]) -> Result<String, String> {
    let mut command = Command::new("git");
    command.arg("-C").arg(checkout).args(args);
    output(command, None)
}

/// One resource of the repo.
pub fn get(state: &Loop, path: &str) -> Result<Value, String> {
    json(state, &["api", &format!("repos/{}/{path}", state.repo)])
}

/// What `head` adds since it left `base`, as the bytes GitHub sends.
pub fn diff(state: &Loop, base: &str, head: &str) -> Result<Vec<u8>, String> {
    let mut command = acting(state, Role::Author, "gh");
    command.args([
        "api",
        "-H",
        "Accept: application/vnd.github.diff",
        &format!("repos/{}/compare/{base}...{head}", state.repo),
    ]);
    bytes(command, None)
}

/// Blind to line numbers and blob names, but not to whitespace. A line is `<patch id> <commit>`.
fn patch_id_lines(diff: &[u8]) -> Result<String, String> {
    let mut command = Command::new("git");
    command.args(["patch-id", "--verbatim"]);
    let out = bytes(command, Some(diff))?;
    Ok(String::from_utf8_lossy(&out).into_owned())
}

pub fn patch_id(diff: &[u8]) -> Result<String, String> {
    // The id, then the commit id, which a bare diff has none of.
    Ok(patch_id_lines(diff)?
        .split_whitespace()
        .next()
        .unwrap_or_default()
        .to_owned())
}

/// Each commit of a `git log -p` as `(patch id, commit)`. One with no diff has none.
pub fn patch_ids(log: &[u8]) -> Result<Vec<(String, String)>, String> {
    Ok(patch_id_lines(log)?
        .lines()
        .filter_map(|line| line.split_once(' '))
        .map(|(patch, commit)| (patch.to_owned(), commit.to_owned()))
        .collect())
}

/// Every item of a paginated list.
pub fn listed(state: &Loop, path: &str) -> Result<Vec<Value>, String> {
    let path = format!("repos/{}/{path}", state.repo);
    let pages = json(state, &["api", &path, "--paginate", "--slurp"])?;
    let mut items = Vec::new();
    for page in pages
        .as_array()
        .ok_or_else(|| format!("{path}: no pages"))?
    {
        items.extend(
            page.as_array()
                .ok_or_else(|| format!("{path}: a page is not a list"))?
                .clone(),
        );
    }
    Ok(items)
}

/// The repo itself, with its merge settings.
pub fn repo(state: &Loop) -> Result<Value, String> {
    json(state, &["api", &format!("repos/{}", state.repo)])
}

pub fn app(state: &Loop, slug: &str) -> Result<Value, String> {
    json(state, &["api", &format!("apps/{slug}")])
}

/// Read as the user: GitHub leaves `bypass_actors` out for anyone without admin, as both Apps are.
pub fn ruleset(state: &Loop, id: u64) -> Result<Value, String> {
    let path = format!("repos/{}/rulesets/{id}", state.repo);
    let mut command = Command::new("gh");
    command.args(["api", &path]);
    serde_json::from_str(&output(command, None)?).map_err(|e| format!("{path}: {e}"))
}

/// The answer of `as-agent whoami` for the PR's repo, or `None` without `as-agent`.
pub fn whoami(state: &Loop) -> Result<Option<Value>, String> {
    if !has_as_agent() {
        return Ok(None);
    }
    let mut command = Command::new("as-agent");
    command.arg("whoami").env("GH_REPO", &state.repo);
    let out = output(command, None)?;
    serde_json::from_str(&out)
        .map(Some)
        .map_err(|e| format!("as-agent whoami: {e}"))
}

/// The login `gh` has, for a machine without `as-agent`.
pub fn login() -> Result<String, String> {
    let mut command = Command::new("gh");
    command.args(["api", "user"]);
    let user: Value =
        serde_json::from_str(&output(command, None)?).map_err(|e| format!("gh api user: {e}"))?;
    user["login"]
        .as_str()
        .map(str::to_owned)
        .ok_or_else(|| "gh api user: no login".to_owned())
}

pub fn pr(state: &Loop) -> Result<Value, String> {
    get(state, &format!("pulls/{}", state.pr))
}

/// The PR as it is now; refused once it is no longer open.
pub fn open_pr(state: &Loop) -> Result<Value, String> {
    let pr = pr(state)?;
    if pr["state"] != "open" {
        let how = if pr["merged"] == true {
            "merged"
        } else {
            "closed"
        };
        return Err(format!(
            "PR is {how}: nothing was sent. Nothing is written to a finished PR, so end the loop"
        ));
    }
    Ok(pr)
}

/// Sends a JSON body and returns what `jq` picks from the answer.
pub fn send(
    state: &Loop,
    role: Role,
    path: &str,
    body: &Value,
    jq: &str,
) -> Result<String, String> {
    write(state, role, "POST", path, body, jq)
}

pub fn write(
    state: &Loop,
    role: Role,
    method: &str,
    path: &str,
    body: &Value,
    jq: &str,
) -> Result<String, String> {
    let path = format!("repos/{}/{path}", state.repo);
    let out = gh(
        state,
        role,
        &["api", "-X", method, &path, "--input", "-", "--jq", jq],
        Some(&body.to_string()),
    )?;
    Ok(out.trim().to_owned())
}

/// Squash auto-merge as the author App, only while `head` is still the PR's head. GitHub merges at
/// once when nothing holds the PR back.
pub fn merge_when_ready(state: &Loop, head: &str) -> Result<(), String> {
    let pr = state.pr.to_string();
    let args = [
        "pr",
        "merge",
        &pr,
        "--repo",
        &state.repo,
        "--auto",
        "--squash",
        "--match-head-commit",
        head,
    ];
    gh(state, Role::Author, &args, None)?;
    Ok(())
}

/// Whether `origin` may be `repo`: only a GitHub URL says which repo it is, so a path passes.
pub fn origin_may_be(checkout: &str, repo: &str) -> Result<bool, String> {
    let origin = git(checkout, &["remote", "get-url", "origin"])?;
    let origin = origin.trim().to_lowercase();
    let path = origin.trim_end_matches('/').trim_end_matches(".git");
    let named = path
        .trim_end_matches('/')
        .strip_suffix(&repo.to_lowercase())
        .is_some_and(|before| before.ends_with(['/', ':']));
    Ok(!origin.contains("github.com") || named)
}

/// Pushes `HEAD` to the PR's branch, only when that is a side branch of the repo itself.
pub fn push(state: &Loop, checkout: &str) -> Result<String, String> {
    let pr = open_pr(state)?;
    let head_repo = pr["head"]["repo"]["full_name"].as_str().unwrap_or_default();
    let branch = pr["head"]["ref"]
        .as_str()
        .ok_or("the PR has no head branch")?;
    let origin_matches = origin_may_be(checkout, head_repo)?;
    if !head_repo.eq_ignore_ascii_case(&state.repo) || !origin_matches {
        return Err(format!(
            "the PR's head repo ({head_repo}) is not the origin repo: the loop pushes only there. Ask the user to push this fix"
        ));
    }
    if Some(branch) == pr["base"]["ref"].as_str() {
        return Err(format!(
            "the PR's head branch is its base branch ({branch}): the loop never pushes to a base. Ask the user to move the work to a branch"
        ));
    }
    let default = pr["base"]["repo"]["default_branch"]
        .as_str()
        .ok_or("the PR names no default branch")?;
    if branch == default {
        return Err(format!(
            "the PR's head branch is the repo's default branch ({branch}): the loop never pushes to it. Ask the user to move the work to a branch"
        ));
    }
    let mut command = acting(state, Role::Author, "git");
    command
        .args(["-C", checkout, "push", "origin"])
        .arg(format!("HEAD:refs/heads/{branch}"));
    output(command, None)?;
    Ok(format!("pushed to {branch}"))
}
