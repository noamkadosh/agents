//! What can still be wrong with a single place to cut: a cut too early replays a parent's commits,
//! one too late drops the branch's own.

use super::parents::Parent;
use super::uncounted::Child;
use super::{fetch, git, holds_any, remote_tip};
use crate::github;
use crate::Failure;
use std::collections::{BTreeMap, BTreeSet};

pub fn check(child: &Child, parents: &[Parent]) -> Result<(), Failure> {
    copies_above(child.cut, child.head, parents)?;
    on_a_parents_branch(child.cut, child.head, parents, child.branch)?;
    dropped_below(child.cut, child.onto_sha, parents)
}

/// Whether `parent`'s final head still has, under some sha, all that `merge` had beyond the new base.
/// An open parent has not landed, so there is no base from before a landing to leave out: only what
/// its head adds to `merge` is read.
pub fn still_holds(parent: &Parent, merge: &str, onto_sha: &str) -> Result<bool, String> {
    let base = parent.before_merge_rev.as_deref().unwrap_or(merge);
    let kept = Known::of(marks(&[&parent.last, "--not", base])?);
    Ok(marks(&[merge, "--not", onto_sha])?
        .iter()
        .all(|mark| kept.has(mark)))
}

/// A commit as a rewrite keeps it: by its patch, or by its author and author date.
struct Mark {
    sha: String,
    patch: Option<String>,
    author: String,
}

/// The marks of the commits `revs` selects, newest first. A merge has no patch of its own.
fn marks(revs: &[&str]) -> Result<Vec<Mark>, String> {
    let log = |format: &str, more: &[&str]| {
        let mut args = vec![
            "log",
            "--no-show-signature",
            "--no-merges",
            "--topo-order",
            format,
        ];
        args.extend(more);
        args.extend(revs);
        git(&args)
    };
    let patches = log(
        "--format=commit %H",
        &["-p", "--no-color", "--no-ext-diff", "--no-textconv"],
    )?;
    let patches: BTreeMap<String, String> = github::patch_ids(patches.as_bytes())?
        .into_iter()
        .map(|(patch, sha)| (sha, patch))
        .collect();
    Ok(log("--format=%H %ae %at", &[])?
        .lines()
        .filter_map(|line| line.split_once(' '))
        .map(|(sha, author)| Mark {
            sha: sha.to_owned(),
            patch: patches.get(sha).cloned(),
            author: author.to_owned(),
        })
        .collect())
}

/// What one parent holds beyond the cut under `tips`, without what its base had before it landed.
fn held(parent: &Parent, tips: &[String], cut: &str) -> Result<Vec<Mark>, String> {
    let mut revs: Vec<&str> = tips.iter().map(String::as_str).collect();
    revs.extend(["--not", cut]);
    revs.extend(parent.before_merge_rev.as_deref());
    marks(&revs)
}

struct Known {
    patches: BTreeSet<String>,
    authors: BTreeSet<String>,
}

impl Known {
    fn of(marks: impl IntoIterator<Item = Mark>) -> Self {
        let mut known = Self {
            patches: BTreeSet::new(),
            authors: BTreeSet::new(),
        };
        for mark in marks {
            known.patches.extend(mark.patch);
            known.authors.insert(mark.author);
        }
        known
    }

    fn has(&self, mark: &Mark) -> bool {
        self.authors.contains(&mark.author)
            || mark
                .patch
                .as_ref()
                .is_some_and(|patch| self.patches.contains(patch))
    }
}

/// A commit above the cut that is a parent's under another sha, as after an amend before a push.
fn copies_above(cut: &str, head: &str, parents: &[Parent]) -> Result<(), Failure> {
    let mut theirs = Vec::new();
    for parent in parents {
        theirs.extend(held(parent, &parent.heads, cut)?);
    }
    let theirs = Known::of(theirs);
    // Past a single cut, nothing is left of the new base to leave out.
    let above = marks(&[head, "--not", cut])?;
    let Some(latest) = above.iter().find(|mark| theirs.has(mark)) else {
        return Ok(());
    };
    let why = format!(
        "{} above the cut matches one of a parent's commits by patch, or by author and date",
        latest.sha
    );
    Err(Failure::cant_tell(&why).guessing(Some(&latest.sha)))
}

/// A parent's branch kept and pushed to after its merge: no head of the PR holds those commits.
fn on_a_parents_branch(
    cut: &str,
    head: &str,
    parents: &[Parent],
    child_branch: Option<&str>,
) -> Result<(), Failure> {
    for branch in parents.iter().filter_map(|parent| parent.branch.as_deref()) {
        // A branch used again for this PR holds all of it.
        if Some(branch) == child_branch {
            continue;
        }
        let Some(tip) = remote_tip(branch)? else {
            continue;
        };
        if !fetch(&tip)? {
            return Err(Failure::cant_tell(&format!(
                "GitHub no longer has {tip}, the tip of a parent's branch"
            )));
        }
        if holds_any(head, cut, [&tip])? {
            let why = format!("commits above the cut are also on {branch}, a parent's branch");
            return Err(Failure::cant_tell(&why).guessing(Some(cut)));
        }
    }
    Ok(())
}

/// A cut at a head the parent has since rewritten: what is below it may be the branch's own, pushed
/// to the parent's branch and taken off again, unless the parent's final head still has it.
fn dropped_below(cut: &str, onto_sha: &str, parents: &[Parent]) -> Result<(), Failure> {
    let finals: Vec<String> = parents.iter().map(|parent| parent.last.clone()).collect();
    let mut kept = Vec::new();
    for parent in parents {
        kept.extend(held(parent, std::slice::from_ref(&parent.last), cut)?);
    }
    let kept = Known::of(kept);
    let mut revs = vec![cut, "--not", onto_sha];
    revs.extend(finals.iter().map(String::as_str));
    if let Some(lost) = marks(&revs)?.iter().find(|mark| !kept.has(mark)) {
        let why = format!(
            "{} below the cut is in no parent's final head, so it may be the branch's own",
            lost.sha
        );
        return Err(Failure::cant_tell(&why).guessing(Some(cut)));
    }
    Ok(())
}
