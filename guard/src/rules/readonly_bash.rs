//! Read-only agents stay read-only in Bash: no git/gh/pr-loop/planner write verbs, and no file changes
//! (`rm`, `mv`, `cp`, `sed -i`, `tee`, redirects) that land inside a repo. Scratch
//! locations outside any repo are theirs to use; each target is judged by where it lands,
//! not by where the command runs.
use crate::call::Call;
use crate::normalise::{base_name, behind, gh_words, toplevel, without_redirects, Segment};
use crate::verdict::Verdict;

use super::git_config::git_config_write;
use super::planner_url::writes_agent_route;
use super::writes::{file_targets, git_write, landing, lands_in_repo, Landing};

/// `Explore` and `Plan` are built into Claude Code, which sends these names.
const READ_ONLY_AGENTS: &[&str] = &[
    "reviewer",
    "scout",
    "researcher",
    "secretary",
    "verifier",
    "Explore",
    "Plan",
];

const GH_WRITES: &[&str] = &[
    "create",
    "merge",
    "close",
    "reopen",
    "edit",
    "comment",
    "review",
    "ready",
    "delete",
    "transfer",
    "lock",
    "unlock",
    "pin",
    "unpin",
    "develop",
    "fork",
    "rename",
    "sync",
    "checkout",
    "set",
    "run",
    "rerun",
    "cancel",
    "enable",
    "disable",
    "remove",
    "add",
    "upload",
    "archive",
    "unarchive",
    "set-default",
];

/// Every other `pr-loop` command writes to GitHub, pushes, changes the result file or, as `cut`
/// does, fetches into the repo.
const PR_LOOP_READS: &[&str] = &["status", "brief"];

const PLANNER_WRITES: &[&str] = &["write", "filed", "deployed"];

/// `gh api` flags whose value is the next word (unless attached with `=`).
const GH_API_VALUE_FLAGS: &[&str] = &[
    "-H",
    "--header",
    "-q",
    "--jq",
    "-t",
    "--template",
    "--hostname",
    "--cache",
];

pub fn is_read_only(call: &Call) -> bool {
    call.agent_type
        .as_deref()
        .is_some_and(|agent| READ_ONLY_AGENTS.contains(&agent))
}

pub fn check(call: &Call) -> Option<Verdict> {
    if !is_read_only(call) {
        return None;
    }
    // Two parses. The plain one splits at every substitution, so it reads what the other one
    // leaves unread. Only the other keeps a `>(…)`, or a name built by `$(…)`, in one word.
    let whole = call.repo_segments();
    let split = call.segments().iter().find_map(violation);
    let processes = || whole.iter().find_map(process_violation);
    let config = || whole.iter().find_map(config_violation);
    let reason = split.or_else(processes).or_else(config).or_else(|| {
        writes_agent_route(call.input_str("command")?, &call.cwd)
            .then(|| "A request to the planner's writing routes changes its records".to_string())
    })?;
    Some(Verdict::deny(
        "readonly-bash",
        format!(
            "{reason}. This agent is read-only: save findings outside the repo (a temp or run \
             directory) and report changes back instead of making them."
        ),
    ))
}

/// What runs inside a `<(…)` or `>(…)`, and the files named beside one, which the plain parse
/// loses when it splits there. It judges the redirects itself.
fn process_violation(seg: &Segment) -> Option<String> {
    if seg.in_process {
        return violation(seg);
    }
    let beside = |w: &String| w.starts_with(">(") || w.starts_with("<(");
    seg.argv.iter().any(beside).then(|| {
        violation(&Segment {
            redirects: Vec::new(),
            inherited_redirects: Vec::new(),
            ..seg.clone()
        })
    })?
}

/// Judged on whole words only: split, `branch.$(…).remote` reads as a name and a value.
fn config_violation(seg: &Segment) -> Option<String> {
    // The lexer's marks, as a quoted `<me@x>` is a value.
    let words: Vec<String> = seg.plain_words().cloned().collect();
    if seg.argv.first().map_or("", |w| base_name(w)) == "git" && git_config_write(&words) {
        return Some(
            "`git config` with these words changes git's configuration (read it with \
             `git config get <name>` or `git config list`, or set it for one command with \
             `git -c name=value`)"
                .to_string(),
        );
    }
    behind(seg)?.iter().find_map(config_violation)
}

fn violation(seg: &Segment) -> Option<String> {
    own_violation(seg).or_else(|| behind(seg)?.iter().find_map(violation))
}

fn own_violation(seg: &Segment) -> Option<String> {
    // A redirect may stand between the tool and its verb.
    let words: Vec<String> = without_redirects(&seg.argv)
        .into_iter()
        .map(String::from)
        .collect();
    let cmd = seg.argv.first().map_or("", |w| base_name(w));
    match cmd {
        "git" => {
            if let Some(v) = git_write(&words) {
                return Some(format!("`git {v}` changes repo state"));
            }
        }
        "gh" => {
            if let Some(v) = gh_write(&words) {
                return Some(format!("`gh {v}` changes remote state"));
            }
        }
        "pr-loop" => {
            let v = words.get(1).filter(|v| !v.starts_with('-'));
            if let Some(v) = v.filter(|v| !PR_LOOP_READS.contains(&v.as_str())) {
                return Some(format!(
                    "`pr-loop {v}` can change the PR, the repo or its result file"
                ));
            }
        }
        "planner" => {
            let v = words.get(1).map(String::as_str);
            if let Some(v) = v.filter(|v| PLANNER_WRITES.contains(v)) {
                return Some(format!("`planner {v}` changes a plan's records"));
            }
        }
        _ => {}
    }
    for target in file_targets(seg) {
        match landing(seg, &target) {
            // Only `git -C` sets `redirect_dir`, and its targets are all redirects.
            Some(Landing::Unknown)
                if toplevel(seg.redirect_dir.as_ref().unwrap_or(&seg.dir)).is_some() =>
            {
                return Some(format!(
                    "`{cmd}` writes `{target}`, which may be inside the repo"
                ));
            }
            Some(Landing::At(path)) if lands_in_repo(&path) => {
                return Some(format!("`{cmd}` writes `{target}` inside the repo"));
            }
            _ => {}
        }
    }
    None
}

fn gh_write(argv: &[String]) -> Option<String> {
    let words = gh_words(argv.get(1..)?);
    if words.first() == Some(&"api") {
        let at = argv.iter().position(|a| a == "api")?;
        return gh_api_mutates(&argv[at + 1..]).then(|| "api (mutating)".to_string());
    }
    let verb = words.get(1)?;
    GH_WRITES.contains(verb).then(|| words[..2].join(" "))
}

/// Whether `gh api <args>` writes: a non-GET method (`-X POST`, `-XPOST`, `--method=POST`), or
/// request fields / `--input` without an explicit method, which make it a POST. GraphQL is
/// always a POST, so a query is a read and only a `mutation` (or an unreadable `--input`) writes.
fn gh_api_mutates(args: &[String]) -> bool {
    let (mut endpoint, mut method, mut body, mut input) = (None, None, false, false);
    let mut rest = args.iter().map(String::as_str);
    while let Some(arg) = rest.next() {
        let (name, attached) = match arg.split_once('=') {
            Some((n, v)) if n.starts_with("--") => (n, Some(v)),
            _ => (arg, None),
        };
        let mut value = || attached.or_else(|| rest.next());
        match name {
            "-X" | "--method" => method = value(),
            "-f" | "-F" | "--field" | "--raw-field" => {
                body = true;
                value();
            }
            "--input" => {
                input = true;
                value();
            }
            n if GH_API_VALUE_FLAGS.contains(&n) => {
                value();
            }
            n if n.starts_with("-X") => method = Some(&n[2..]),
            n if n.len() > 2 && !n.starts_with("--") && n[1..].starts_with(['f', 'F']) => {
                body = true
            }
            n if n.starts_with('-') => {}
            _ => endpoint = endpoint.or(Some(arg)),
        }
    }
    if endpoint == Some("graphql") {
        return input
            || args
                .iter()
                .any(|a| a.to_ascii_lowercase().contains("mutation"));
    }
    match method {
        Some(m) => !m.eq_ignore_ascii_case("GET"),
        None => body || input,
    }
}
