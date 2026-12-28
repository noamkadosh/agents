//! Nothing leaves the machine before the user approves the plan: `git push`, `pr-loop push` and
//! opening a PR are refused while `planner gate` lists a plan for this repo that may not publish
//! (ADR 15, ADR 17). A plan is keyed by `repo` (its worktree) and gates only its own `branch`, so a
//! plan nobody finished closing never blocks unrelated work in the same checkout. A detached HEAD
//! names no branch, so a bare push from one is not gated.
//!
//! An approved part of a plan with parts holds its branch in every worktree of its repository, the
//! root checkout too, until its part plan may publish (ADR 21).
//!
//! The planner contract requires `branch`. A plan listed without one gates every branch of its
//! repo, so the gap fails closed and loudly instead of letting its own branch through.
//! A repo with no plan is unaffected. A planner that does not answer blocks every publish.
use std::cell::OnceCell;
use std::path::{Path, PathBuf};
use std::process::Command;

use crate::call::Call;
use crate::normalise::{
    base_name, behind, expand_vars, gh_words, join_dir_with, without_redirects, Segment,
};
use crate::verdict::Verdict;

use super::git::verb_and_args;
use super::planner_client::{self, Answer, Part, Plan, Unanswered};

pub fn check(call: &Call) -> Option<Verdict> {
    // With substitutions, so a branch named by one stays a single unresolved word.
    let asked = Asked::new();
    call.repo_segments()
        .iter()
        .find_map(|seg| segment(seg, &asked))
}

/// The planner's answer, asked for at the first segment that publishes.
type Asked = OnceCell<Result<Answer, Unanswered>>;

/// `git push` flags whose value can be the next word, which is then neither remote nor branch.
const PUSH_VALUE_FLAGS: &[&str] = &["-o", "--push-option", "--receive-pack", "--exec", "--repo"];

/// The checkout a publishing segment publishes from and the branches it names: a push's refspec
/// destinations, a PR's head. `None` when the segment publishes nothing; an empty list means the
/// checkout's current branch.
fn publish_targets(seg: &Segment) -> Option<(PathBuf, Vec<String>)> {
    let here = || seg.dir.to_path_buf();
    let argv = &seg.argv;
    match argv.first().map(|w| base_name(w)) {
        Some("git") => {
            // First, or a redirect before the verb is taken for it.
            let words: Vec<String> = without_redirects(&argv[1..])
                .into_iter()
                .map(String::from)
                .collect();
            let Some(("push", args)) = verb_and_args(&words) else {
                return None;
            };
            let mut value_next = false;
            let positional = args.iter().copied().filter(|a| {
                let is_value = std::mem::replace(&mut value_next, PUSH_VALUE_FLAGS.contains(a));
                !is_value && !a.starts_with('-')
            });
            let mut branches: Vec<String> = positional
                .skip(1)
                .map(|r| destination(seg, r.trim_start_matches('+')))
                .collect();
            if args
                .iter()
                .any(|a| matches!(*a, "--all" | "--mirror" | "--branches"))
            {
                branches.push("*".to_string());
            }
            Some((here(), branches))
        }
        Some("gh") => {
            let heads = pr_heads(&argv[1..])?;
            Some((here(), heads.iter().map(|h| destination(seg, h)).collect()))
        }
        // It pushes the checkout's `HEAD` to the PR's branch.
        Some("pr-loop") if argv.get(1).is_some_and(|a| a == "push") => {
            let checkout = argv
                .iter()
                .skip_while(|a| *a != "--checkout")
                .nth(1)
                .map_or_else(here, |c| join_dir_with(&seg.dir, c, &seg.vars));
            Some((checkout, Vec::new()))
        }
        _ => None,
    }
}

/// The branch a refspec or a `--head` value lands on, after the variables set on the line.
fn destination(seg: &Segment, word: &str) -> String {
    let word = expand_vars(word, &seg.dir, &seg.vars);
    let branch = word.rsplit_once(':').map_or(word.as_str(), |(_, dst)| dst);
    // `:` pushes every matching branch, so it covers them all.
    if branch.is_empty() {
        return "*".to_string();
    }
    branch
        .strip_prefix("refs/heads/")
        .or_else(|| branch.strip_prefix("heads/"))
        .unwrap_or(branch)
        .to_string()
}

/// Whether a destination can land on `own`. A pattern is assumed to, unless it names tags or notes.
fn covers(destination: &str, own: &str) -> bool {
    destination == own
        || destination.contains('*')
            && !destination.starts_with("refs/tags/")
            && !destination.starts_with("refs/notes/")
}

/// Whether a `gh api` call asks for a read by naming the GET method.
fn asks_get(args: &[String]) -> bool {
    args.iter().enumerate().any(|(i, a)| {
        let method = match a.as_str() {
            "-X" | "--method" => args.get(i + 1).map(String::as_str),
            _ => a.strip_prefix("--method=").or_else(|| a.strip_prefix("-X")),
        };
        method.is_some_and(|m| m.trim_start_matches('=').eq_ignore_ascii_case("GET"))
    })
}

/// `HEAD`, `@`, or a name still holding a variable or substitution: taken for the current branch,
/// which is what the publish flow names that way.
fn is_current(branch: &str) -> bool {
    matches!(branch, "HEAD" | "@") || branch.contains(['$', '`', ')'])
}

/// The heads named by a `gh` command (its argv after `gh`) that opens a PR.
fn pr_heads(args: &[String]) -> Option<Vec<String>> {
    let words = gh_words(args);
    let api = words.first() == Some(&"api");
    if api {
        let pulls = words.iter().any(|w| {
            let path = w.trim_start_matches('/');
            path.starts_with("repos/") && path.ends_with("/pulls")
        });
        let posts = args.iter().any(|a| {
            ["-f", "-F", "--field", "--raw-field", "--input"]
                .iter()
                .any(|flag| a.starts_with(flag))
                || a.ends_with("POST")
        });
        if !pulls || !posts || asks_get(args) {
            return None;
        }
    } else if !(words.starts_with(&["pr", "create"]) || words.starts_with(&["pr", "new"])) {
        return None;
    }
    let mut heads = Vec::new();
    let mut rest = args.iter().map(String::as_str);
    while let Some(arg) = rest.next() {
        let value = match arg {
            _ if api => arg.split_once("head=").map(|(_, v)| v),
            "--head" | "-H" => rest.next(),
            _ => arg
                .strip_prefix("--head=")
                .or_else(|| arg.strip_prefix("-H")),
        };
        if let Some(v) = value {
            heads.push(v.to_string());
        }
    }
    Some(heads)
}

fn segment(seg: &Segment, asked: &Asked) -> Option<Verdict> {
    if let Some(run) = behind(seg) {
        return run.iter().find_map(|seg| segment(seg, asked));
    }
    let (dir, targets) = publish_targets(seg)?;
    let Checkout {
        top,
        common,
        current,
    } = checkout(&dir)?;
    let branches: Vec<String> = if targets.is_empty() {
        vec![current]
    } else {
        targets
            .into_iter()
            .map(|t| if is_current(&t) { current.clone() } else { t })
            .collect()
    };
    let answer = match asked.get_or_init(planner_client::holds) {
        Ok(answer) => answer,
        Err(cause) => return Some(unanswered(cause)),
    };
    let pushes = |own: &str| branches.iter().any(|b| covers(b, own));
    // Before the plans: in the part's own worktree both hold, and this one says whose part it is.
    let part_holds = |part: &&Part| {
        !part.may_publish && same_dir(&part.git_common_dir, &common) && pushes(&part.branch)
    };
    if let Some(part) = answer.parts.iter().find(part_holds) {
        return Some(part_held(part, &answer.plans));
    }
    let holds = |plan: &&Plan| {
        !plan.may_publish && same_dir(&plan.repo, &top) && plan.branch.as_deref().is_none_or(pushes)
    };
    answer.plans.iter().find(holds).map(held)
}

fn part_held(part: &Part, plans: &[Plan]) -> Verdict {
    let Part {
        main,
        part: id,
        branch,
        ..
    } = part;
    if part.abandoned {
        return Verdict::deny(
            "planner-gate",
            format!(
                "The user abandoned plan `{main}` with its part `{id}` unfinished, so branch \
                 `{branch}` is not pushed or opened as a PR from any worktree: stop work on it. A \
                 new plan for this branch takes it over, and publishes once the user approves it."
            ),
        );
    }
    let clear = match &part.plan {
        Some(own) if part.stale.is_some() => {
            let difference = part.stale.as_deref().unwrap_or_default();
            format!("Its part plan is `{own}`. {}", take_over(difference))
        }
        None => format!(
            "It has no part plan yet: publish one for this branch, with `parent` naming plan \
             `{main}` and part `{id}`, at stage `building`, which takes its approval from the main \
             plan. The push goes through once that plan reaches `publishing`."
        ),
        Some(own) => match plans.iter().find(|p| &p.id == own && !p.may_publish) {
            Some(plan) => format!(
                "Its part plan `{own}` is at stage {}. {}",
                shown_stage(plan),
                match effective_stage(plan) {
                    // Written only with an approval, so no click is owed.
                    "building" | "reviewing" | "fixing" if plan.stale.is_none() =>
                        "The push goes through once that plan reaches `publishing`.".to_string(),
                    _ => next_step(plan),
                }
            ),
            None => format!(
                "Its part plan `{own}` is not approved for this branch: put it on `{branch}`, or \
                 publish its spec with stage `review` and ask the user to click Approve."
            ),
        },
    };
    Verdict::deny(
        "planner-gate",
        format!(
            "Branch `{branch}` belongs to part `{id}` of plan `{main}`, so it is not pushed or \
             opened as a PR from any worktree until that part's plan may publish. {clear} {DROPPED}"
        ),
    )
}

fn unanswered(why: &Unanswered) -> Verdict {
    let (cause, remedy) = match why {
        Unanswered::Missing(cause) => (
            cause,
            "Ask the user to put `planner` back on this session's PATH (the home-manager module \
             installs it: rebuild, then restart the session), or to remove that folder themselves \
             if they no longer use the planner.",
        ),
        Unanswered::Failed(cause) => (
            cause,
            "Start it with `systemctl --user start planner`, or restart it with `systemctl --user \
             restart planner` if it is already running, then try again.",
        ),
    };
    Verdict::deny(
        "planner-gate",
        format!(
            "The planner did not say which plans may publish, so nothing is pushed or opened as a \
             PR: {cause}. {remedy}"
        ),
    )
}

fn held(plan: &Plan) -> Verdict {
    let id = &plan.id;
    let reason = match &plan.branch {
        Some(own) => format!(
            "Plan `{id}` for this repo is at stage {}, so branch `{own}` is not pushed or \
             opened as a PR yet. {} {DROPPED}",
            shown_stage(plan),
            next_step(plan),
        ),
        None => format!(
            "Plan `{id}` for this repo has no `branch`, so it blocks every push and PR here. \
             Record the branch its work lands on (`git branch --show-current` in its worktree) \
             and republish it: read it with `planner show {id}` and write it with \
             `planner write {id}`."
        ),
    };
    Verdict::deny("planner-gate", reason)
}

const DROPPED: &str = "If the work was dropped, ask the user to abandon the plan in the planner; \
                       never edit or delete the planner's records to get past this.";

/// The stage a `blocked` plan returns to stands for it.
fn effective_stage(plan: &Plan) -> &str {
    plan.blocked_from.as_deref().unwrap_or(&plan.stage)
}

/// The stages a plan publishes from, which the planner decides; here they only word the denial.
const PUBLISHING_ON: &[&str] = &[
    "publishing",
    "pr-review",
    "pr-fixing",
    "ready",
    "checking",
    "check-failed",
];

fn shown_stage(plan: &Plan) -> String {
    match &plan.blocked_from {
        Some(from) => format!("`blocked` (from `{from}`)"),
        None => format!("`{}`", plan.stage),
    }
}

fn next_step(plan: &Plan) -> String {
    if let Some(difference) = &plan.stale {
        return take_over(difference);
    }
    let step = if plan.stage == "publishing" && plan.gate {
        "No publish click for this gate is on record: publish the plan with stage `gate` and ask \
         the user to click Approve and publish."
    } else if PUBLISHING_ON.contains(&effective_stage(plan)) {
        "No approval on record matches its repo, branch and spec: publish the spec with stage \
         `review` and ask the user to click Approve."
    } else if plan.stage == "gate" {
        "Ask the user to click Approve and publish in the planner."
    } else {
        "The user approves the spec in the planner (ask them to click Approve), and the push \
         goes through once the run reaches `publishing`."
    };
    step.to_string()
}

/// A stale part needs no click: it takes its approval from the main plan again.
fn take_over(difference: &str) -> String {
    format!(
        "It no longer matches what the user approved on its main plan ({difference}): copy the \
         part's approved spec from the main plan's spec folder (`parts/<part>/`) into the part \
         plan's spec folder, match the approved branch, targets, checks and target_environment, \
         and write the part plan with stage `building`, which needs no click. The push goes \
         through once that plan reaches `publishing` again."
    )
}

/// Mirrors the planner CLI: `$PLANNER_ROOT`, else `$XDG_STATE_HOME/planner`.
pub(super) fn planner_root() -> Option<PathBuf> {
    if let Some(root) = std::env::var_os("PLANNER_ROOT").filter(|r| !r.is_empty()) {
        return Some(root.into());
    }
    let state = std::env::var_os("XDG_STATE_HOME")
        .filter(|s| !s.is_empty())
        .map(PathBuf::from)
        .or_else(|| std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".local/state")))?;
    Some(state.join("planner"))
}

/// The repo toplevel and current branch (`HEAD` when detached) of `dir`.
pub(crate) fn toplevel_and_branch(dir: &Path) -> Option<(PathBuf, String)> {
    checkout(dir).map(|c| (c.top, c.current))
}

struct Checkout {
    top: PathBuf,
    /// The git directory every worktree of the repository shares.
    common: PathBuf,
    /// The current branch, `HEAD` when detached.
    current: String,
}

fn checkout(dir: &Path) -> Option<Checkout> {
    let out = Command::new("git")
        .arg("-C")
        .arg(dir)
        // Each flag applies to what follows it.
        .args(["rev-parse", "--show-toplevel", "--path-format=absolute"])
        .args(["--git-common-dir", "--abbrev-ref", "HEAD"])
        .output()
        .ok()?;
    if !out.status.success() {
        return None;
    }
    let text = String::from_utf8_lossy(&out.stdout);
    let mut lines = text.lines().map(str::trim);
    Some(Checkout {
        top: lines.next()?.into(),
        common: lines.next()?.into(),
        current: lines.next().unwrap_or("HEAD").to_string(),
    })
}

fn same_dir(a: &Path, b: &Path) -> bool {
    match (a.canonicalize(), b.canonicalize()) {
        (Ok(a), Ok(b)) => a == b,
        _ => a == b,
    }
}
