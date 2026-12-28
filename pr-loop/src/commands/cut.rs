//! `cut`: where a stacked branch's own work starts, so that a rebase leaves its parents' commits
//! out. It reads GitHub, and reads and fetches into the repo in the current directory.

mod doubts;
mod parents;
mod search;
mod uncounted;

use crate::github;
use crate::state::Loop;
use crate::{Args, Failure};
use parents::Parent;
use search::Found;
use std::collections::BTreeSet;
use uncounted::Child;

const NAME_THE_PARENT: &str =
    "if this branch was built on another PR, --parent <that PR> settles it";

pub fn cut(args: &Args) -> Result<String, Failure> {
    let repo = args.need("repo")?;
    let onto = args.need("onto")?;
    let pr = number(args, "pr")?;
    let named = number(args, "parent")?;
    if pr.is_none() && named.is_none() {
        return Err("--pr or --parent is required".into());
    }
    if pr == named {
        return Err("--parent is the PR itself: name the PR this one was built on".into());
    }
    let state = Loop::new(repo, pr.unwrap_or_default());
    let head_name = args.get("head").unwrap_or("HEAD");
    let head = commit(head_name)?;
    let onto_sha = commit(onto)?;
    if !github::origin_may_be(".", repo)? {
        return Err(format!("origin is not {repo}: run this in a clone of it").into());
    }

    let mut found = search::find(&state, pr, named, &head, onto, &onto_sha)?;
    let local = match pr {
        Some(_) => None,
        None => local_branch(head_name)?,
    };
    let (counted, cut) = settle(&state, &mut found, &head, onto, &onto_sha, local.as_deref())?;
    let child_branch = found.child_branch().or(local.as_deref());
    let child = Child {
        cut: &cut,
        head: &head,
        onto,
        onto_sha: &onto_sha,
        branch: child_branch,
    };
    found.held_above(&state, &counted, &child)?;
    doubts::check(&child, &counted)?;

    report(&found, &child, &counted)?;
    Ok(cut)
}

/// The counted parents and the cut, once neither search adds a PR that moves it.
fn settle(
    state: &Loop,
    found: &mut Found,
    head: &str,
    onto: &str,
    onto_sha: &str,
    local: Option<&str>,
) -> Result<(Vec<Parent>, String), Failure> {
    loop {
        let child_branch = found.child_branch().or(local);
        let counted = found.counting(state, onto, onto_sha, head, child_branch)?;
        let heads: BTreeSet<String> = counted.iter().flat_map(|p| p.heads.clone()).collect();
        let cut = boundary(head, onto_sha, &heads)?;
        // In no parent's head, the cut is only where the branch leaves the new base, and a parent the
        // bases don't show may have landed there.
        if !found.commits_asked && !in_any(&cut, &heads)? {
            found.ask_commits(state, head, onto_sha)?;
        } else if !found.ask_above(state, &cut, head, onto, onto_sha, &counted)? {
            return Ok((counted, cut));
        }
    }
}

/// What stderr says beside a cut.
fn report(found: &Found, child: &Child, counted: &[Parent]) -> Result<(), String> {
    let &Child {
        cut,
        head,
        onto,
        onto_sha,
        branch,
    } = child;
    let above = git(&[
        "log",
        "--no-show-signature",
        "--reverse",
        "--format=  %h %s",
        &format!("{cut}..{head}"),
    ])?;
    eprintln!("commits above the cut:\n{}", above.trim_end());
    let landed = contains(onto_sha, cut)?;
    if landed {
        eprintln!("{cut} is already in {onto}: an ordinary rebase does");
    }
    if found.by_commit() && (found.commits_added || landed) {
        eprintln!("a parent rewritten since may be missing: {NAME_THE_PARENT}");
    }
    // Either may have taken the branch's own commits: a relanded branch, or one whose first commit
    // another branch's PR also landed.
    for parent in counted {
        let own = branch.is_some_and(|b| parent.branch.as_deref() == Some(b));
        if own || found.joined.contains(&parent.number) {
            let number = parent.number;
            eprintln!(
                "commits merged by #{number} are left out: if #{number} was reverted, ask the \
                 user first"
            );
        }
    }
    Ok(())
}

fn number(args: &Args, name: &str) -> Result<Option<u64>, String> {
    args.get(name)
        .map(|value| {
            value
                .parse()
                .map_err(|_| format!("--{name} is not a number"))
        })
        .transpose()
}

fn git(args: &[&str]) -> Result<String, String> {
    github::git(".", args)
}

fn commit(name: &str) -> Result<String, String> {
    let sha = git(&[
        "rev-parse",
        "--verify",
        "--end-of-options",
        &format!("{name}^{{commit}}"),
    ])?;
    Ok(sha.trim().to_owned())
}

/// The local branch `name` stands for; none for a detached `HEAD`, a sha or another kind of ref.
fn local_branch(name: &str) -> Result<Option<String>, String> {
    let full = git(&[
        "rev-parse",
        "--verify",
        "--symbolic-full-name",
        "--end-of-options",
        name,
    ])?;
    Ok(full.trim().strip_prefix("refs/heads/").map(str::to_owned))
}

fn here(sha: &str) -> bool {
    git(&["cat-file", "-e", &format!("{sha}^{{commit}}")]).is_ok()
}

/// Whether `sha` is `tip` or behind it.
fn contains(tip: &str, sha: &str) -> Result<bool, String> {
    Ok(git(&["rev-list", "-n1", sha, "--not", tip])?.is_empty())
}

/// Brings `sha` here; false when GitHub no longer has it.
fn fetch(sha: &str) -> Result<bool, String> {
    if here(sha) {
        return Ok(true);
    }
    match git(&["fetch", "--quiet", "--no-tags", "origin", sha]) {
        Ok(_) => Ok(true),
        // What the server answers for an object it does not have.
        Err(why) if why.contains("not our ref") => Ok(false),
        Err(why) => Err(why),
    }
}

fn in_any<'a>(sha: &'a str, tips: impl IntoIterator<Item = &'a String>) -> Result<bool, String> {
    let mut args = vec!["rev-list", "-n1", sha, "--not"];
    args.extend(tips.into_iter().map(String::as_str));
    Ok(git(&args)?.is_empty())
}

/// Whether any commit of `head` above `cut` is also in one of `tips`. Past a single cut, nothing is
/// left of the new base to leave out.
fn holds_any<'a>(
    head: &'a str,
    cut: &'a str,
    tips: impl IntoIterator<Item = &'a String>,
) -> Result<bool, String> {
    let above: [&str; 4] = ["rev-list", head, "--not", cut];
    let mut without: Vec<&str> = above.to_vec();
    without.extend(tips.into_iter().map(String::as_str));
    Ok(git(&without)? != git(&above)?)
}

/// The commit origin has `branch` at, if it has that branch.
fn remote_tip(branch: &str) -> Result<Option<String>, String> {
    let name = format!("refs/heads/{branch}");
    let listed = git(&["ls-remote", "origin", &name])?;
    Ok(listed
        .lines()
        .find_map(|line| line.strip_suffix(&name)?.strip_suffix('\t'))
        .map(str::to_owned))
}

/// Where `head` leaves all of `heads` and `onto`.
struct Exits {
    /// Whether any commit of `head` is in none of them.
    own: bool,
    /// The places it leaves them, without those behind another.
    latest: Vec<String>,
}

fn exits(head: &str, onto_sha: &str, heads: &BTreeSet<String>) -> Result<Exits, String> {
    let mut args = vec!["rev-list", "--boundary", head, "--not", onto_sha];
    args.extend(heads.iter().map(String::as_str));
    let walked = git(&args)?;
    let (edges, own): (Vec<&str>, Vec<&str>) =
        walked.lines().partition(|line| line.starts_with('-'));
    let mut latest = Vec::new();
    if !edges.is_empty() {
        let mut args = vec!["merge-base", "--independent"];
        args.extend(edges.iter().map(|line| &line[1..]));
        latest = git(&args)?.lines().map(str::to_owned).collect();
    }
    Ok(Exits {
        own: !own.is_empty(),
        latest,
    })
}

/// The one commit where `head` leaves all of `heads` and `onto`.
fn boundary(head: &str, onto_sha: &str, heads: &BTreeSet<String>) -> Result<String, Failure> {
    let Exits { own, latest } = exits(head, onto_sha, heads)?;
    if !own {
        return Err(Failure::cant_tell(
            "the branch has no commits of its own: all of it is in a parent or the new base",
        ));
    }
    match &latest[..] {
        [] => Err(Failure::cant_tell(
            "the branch shares no commit with a parent or the new base",
        )),
        [cut] => Ok(cut.clone()),
        several => {
            let why = format!(
                "the branch leaves its parents and the new base at more than one commit: {}",
                several.join(", ")
            );
            Err(Failure::cant_tell(&why).guessing(guess(head, onto_sha, heads).as_deref()))
        }
    }
}

/// Where the branch leaves whichever of `heads` are here, when that is one commit the new base
/// lacks. Only ever a hint beside a refusal, so a git failure here is no guess.
fn guess(head: &str, onto_sha: &str, heads: &BTreeSet<String>) -> Option<String> {
    let heads = heads.iter().filter(|sha| here(sha)).cloned().collect();
    let Exits { own, latest } = exits(head, onto_sha, &heads).ok()?;
    let mut beyond = latest
        .into_iter()
        .filter(|sha| !contains(onto_sha, sha).unwrap_or(true));
    match (own, beyond.next(), beyond.next()) {
        (true, Some(sha), None) => Some(sha),
        _ => None,
    }
}
