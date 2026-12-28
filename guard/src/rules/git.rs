//! Git guards: the root checkout stays on the base branch and clean of commits, the base
//! branch changes only through merged PRs, and nothing destroys work other sessions share.
//! Git itself is consulted only once a segment has matched a verb, so other calls pay nothing.
use std::path::Path;

use crate::call::Call;
use crate::normalise::{behind, short_flag, without_redirects, Segment};
use crate::verdict::Verdict;

pub fn check(call: &Call) -> Option<Verdict> {
    call.segments().iter().find_map(segment)
}

fn segment(seg: &Segment) -> Option<Verdict> {
    if let Some(run) = behind(seg) {
        return run.iter().find_map(segment);
    }
    if seg.argv.first().map(String::as_str) != Some("git") {
        return None;
    }
    // A redirect is no argument of the verb.
    let words: Vec<String> = without_redirects(&seg.argv[1..])
        .into_iter()
        .map(String::from)
        .collect();
    let (verb, args) = verb_and_args(&words)?;
    match verb {
        "commit" => root_commit(seg),
        "switch" | "checkout" => root_switch(seg, verb, &args),
        "push" => push(seg, &args),
        "reset" => reset_hard(&args),
        "clean" => clean(&args),
        "stash" => stash(&args),
        _ => None,
    }
}

/// Skips git's global options (`-c k=v`, `--no-pager`, …) to find the verb.
pub(super) fn verb_and_args(words: &[String]) -> Option<(&str, Vec<&str>)> {
    let mut i = 0;
    while i < words.len() {
        match words[i].as_str() {
            "-c" | "--git-dir" | "--work-tree" | "--namespace" => i += 2,
            w if w.starts_with('-') => i += 1,
            verb => return Some((verb, words[i + 1..].iter().map(String::as_str).collect())),
        }
    }
    None
}

pub(super) use crate::util::git;

/// The root checkout is where the git dir equals the common dir; a linked worktree's differs.
fn is_root_checkout(dir: &Path) -> bool {
    let Some(paths) = git(
        dir,
        &[
            "rev-parse",
            "--path-format=absolute",
            "--git-dir",
            "--git-common-dir",
        ],
    ) else {
        return false;
    };
    let mut lines = paths.lines();
    matches!((lines.next(), lines.next()), (Some(a), Some(b)) if a == b)
}

fn base_branch(dir: &Path) -> String {
    git(
        dir,
        &["symbolic-ref", "--short", "refs/remotes/origin/HEAD"],
    )
    .and_then(|r| r.strip_prefix("origin/").map(String::from))
    .unwrap_or_else(|| "main".to_string())
}

fn current_branch(dir: &Path) -> Option<String> {
    git(dir, &["symbolic-ref", "--short", "HEAD"])
}

fn root_commit(seg: &Segment) -> Option<Verdict> {
    is_root_checkout(&seg.dir).then(|| {
        Verdict::deny(
            "git-root-commit",
            "The root checkout stays clean on the base branch. Commit in a worktree: \
             `git worktree add ../.worktrees/<repo>/<branch> -b <branch>` (alias `gwtan`).",
        )
    })
}

fn root_switch(seg: &Segment, verb: &str, args: &[&str]) -> Option<Verdict> {
    let before_paths = args.split(|a| *a == "--").next().unwrap_or(&[]);
    let positional: Vec<&str> = before_paths
        .iter()
        .copied()
        .filter(|a| !a.starts_with('-'))
        .collect();
    let creates = before_paths.iter().any(|a| {
        matches!(
            *a,
            "-b" | "-B" | "-c" | "-C" | "--orphan" | "--detach" | "-d"
        )
    });
    let target = positional.first().copied();
    let moves = if verb == "switch" {
        creates || target.is_some_and(|t| t != "-")
    } else {
        creates
            || (!args.contains(&"--")
                && target.is_some_and(|t| {
                    git(
                        &seg.dir,
                        &[
                            "rev-parse",
                            "--verify",
                            "--quiet",
                            &format!("{t}^{{commit}}"),
                        ],
                    )
                    .is_some()
                }))
    };
    if !moves || !is_root_checkout(&seg.dir) || target == Some(base_branch(&seg.dir).as_str()) {
        return None;
    }
    Some(Verdict::deny(
        "git-root-switch",
        "The root checkout stays on the base branch. Work on another branch in a worktree: \
         `git worktree add ../.worktrees/<repo>/<branch> -b <branch>` (alias `gwtan`, or `gwtco` for an existing branch).",
    ))
}

fn push(seg: &Segment, args: &[&str]) -> Option<Verdict> {
    let (flags, positional): (Vec<&str>, Vec<&str>) = args.iter().partition(|a| a.starts_with('-'));
    let refspecs = positional.get(1..).unwrap_or(&[]);

    let forced = flags.iter().any(|f| *f == "--force" || short_flag(f, 'f'))
        || refspecs.iter().any(|r| r.starts_with('+'));
    let bulk = flags.iter().any(|f| matches!(*f, "--all" | "--mirror"));

    let base = base_branch(&seg.dir);
    let current = || current_branch(&seg.dir);
    let hits_base = if refspecs.is_empty() {
        current().is_some_and(|c| c == base)
    } else {
        refspecs.iter().any(|r| {
            let r = r.trim_start_matches('+');
            let (src, dst) = r.split_once(':').unwrap_or((r, r));
            let dst = if dst == "HEAD" || (!r.contains(':') && src == "HEAD") {
                current().unwrap_or_default()
            } else {
                dst.to_string()
            };
            dst.trim_start_matches("refs/heads/") == base
        })
    };

    if hits_base || bulk {
        return Some(Verdict::deny(
            "git-push-base",
            format!(
                "`{base}` changes only through merged PRs. Push a feature branch and open a PR \
                 (`gh pr create`); avoid `--all`/`--mirror`, which include the base branch."
            ),
        ));
    }
    forced.then(|| {
        Verdict::deny(
            "git-force-push",
            "Plain `--force` overwrites work you have not seen. Use `--force-with-lease` \
             (never on a shared or base branch).",
        )
    })
}

fn reset_hard(args: &[&str]) -> Option<Verdict> {
    args.contains(&"--hard").then(|| {
        Verdict::deny(
            "git-reset-hard",
            "`git reset --hard` destroys uncommitted work. Use `git restore <path>` for specific files, \
             `git reset --soft`/`--mixed` to move the branch, or `git switch` in a worktree.",
        )
    })
}

fn clean(args: &[&str]) -> Option<Verdict> {
    let dry_run = args.iter().any(|a| *a == "--dry-run" || short_flag(a, 'n'));
    let force = args.iter().any(|a| *a == "--force" || short_flag(a, 'f'));
    (force && !dry_run).then(|| {
        Verdict::deny(
            "git-clean",
            "`git clean -f` deletes untracked files for good. Preview with `git clean -n`, \
             then remove the specific paths you know are yours.",
        )
    })
}

const STASH_SUBCOMMANDS: &[&str] = &[
    "push", "save", "list", "show", "apply", "pop", "drop", "clear", "branch", "create", "store",
];

fn stash(args: &[&str]) -> Option<Verdict> {
    let sub = args.first().filter(|a| !a.starts_with('-')).copied();
    // Legacy `git stash save <msg>` carries its message as a positional word.
    let legacy_message = sub == Some("save") && args[1..].iter().any(|a| !a.starts_with('-'));
    let tagged = legacy_message
        || args
            .iter()
            .any(|a| short_flag(a, 'm') || a.starts_with("--message"));
    let denied = match sub {
        Some("pop") => true,
        Some(s) if STASH_SUBCOMMANDS.contains(&s) && !matches!(s, "push" | "save") => false,
        _ => !tagged,
    };
    denied.then(|| {
        Verdict::deny(
            "git-stash",
            "The stash is shared by every session on this checkout, so bare `git stash` and \
             `git stash pop` can take another session's changes. Tag yours: \
             `git stash push -u -m <tag>`, capture the sha with `git stash list --format='%H %gs'`, \
             restore with `git stash apply <sha>`, then drop that entry.",
        )
    })
}
