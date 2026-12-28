//! `record` and `comments`: what the reviewers and people said goes into the result file.

use super::matching::Review;
use super::view::summary;
use super::{checked_out, load};
use crate::checks;
use crate::comments;
use crate::github;
use crate::report;
use crate::state::{Loop, Reviewed, Round, LAST_ROUND};
use crate::Args;
use serde_json::{json, Value};
use std::collections::HashSet;
use std::fs;

pub fn record(args: &Args) -> Result<String, String> {
    let path = args.need("result")?;
    let repo = args.need("repo")?;
    let pr: u64 = args
        .need("pr")?
        .parse()
        .map_err(|_| "--pr is not a number")?;
    let head = args.need("head")?;
    let checkout = args.need("checkout")?;
    let actual = checked_out(checkout)?;
    if head != actual {
        return Err(format!(
            "a verdict names the commit that was reviewed: --head {head} is not the checkout's full HEAD sha {actual}. Review the checkout at that commit and pass its sha"
        ));
    }

    let mut state = load_or_new(path, repo, pr)?;
    let live = github::open_pr(&state)?;
    let base = live["base"]["ref"]
        .as_str()
        .ok_or("the PR has no base branch")?
        .to_owned();
    let reports = reports(args, head)?;
    let round = next_round(&mut state, head, path)?;
    let review = Review {
        checkout,
        head,
        since: state
            .rounds
            .iter()
            .rev()
            .find(|r| r.complete)
            .map(|r| r.head.clone()),
        round,
    };
    let problems = take_findings(&mut state, &review, reports)?;
    head.clone_into(&mut state.head);
    state.reviewed = Some(reviewed(&state, &live, head, base));
    comments::import(&mut state, round)?;

    for problem in &problems {
        eprintln!("incomplete: {problem}");
    }
    state.rounds.push(Round {
        series: state.series,
        round,
        head: head.to_owned(),
        complete: problems.is_empty(),
        problems,
    });
    state.save(path)?;
    summary(&state, head)
}

/// The result file's loop, which must be this PR's own.
fn load_or_new(path: &str, repo: &str, pr: u64) -> Result<Loop, String> {
    let state = if fs::exists(path).map_err(|e| format!("{path}: {e}"))? {
        Loop::load(path)?
    } else {
        Loop::new(repo, pr)
    };
    if state.repo != repo || state.pr != pr {
        return Err(format!(
            "result file belongs to {}#{}, not {repo}#{pr}: each PR has its own result file",
            state.repo, state.pr
        ));
    }
    Ok(state)
}

/// One report for a single review, else the standards and the spec one.
fn reports(args: &Args, head: &str) -> Result<Vec<report::Report>, String> {
    Ok(match args.get("report") {
        None => vec![
            report::read("standards", args.need("standards")?, head),
            report::read("spec", args.need("spec")?, head),
        ],
        Some(_) if args.get("standards").is_some() || args.get("spec").is_some() => {
            return Err("--report is the report of a single review and stands alone: pass it, or --standards and --spec".to_owned());
        }
        Some(_) => vec![report::read("review", args.need("report")?, head)],
    })
}

/// The number of the round about to be recorded. A retry on the same head replaces that round.
fn next_round(state: &mut Loop, head: &str, path: &str) -> Result<usize, String> {
    if state
        .rounds
        .last()
        .is_some_and(|r| r.head == head && r.series == state.series)
    {
        state.rounds.pop();
    }
    let round = state.rounds_in_series() + 1;
    if round > LAST_ROUND {
        return Err(format!(
            "round limit: three fix rounds and a report-only review are recorded. If the user asks for more, open a new series: pr-loop new-series --result {path} --quote \"$(cat <file with their words>)\" --from session|planner (or --comment <id>)"
        ));
    }
    Ok(round)
}

/// Takes each report's findings into `state`, giving what was wrong with the reports.
fn take_findings(
    state: &mut Loop,
    review: &Review,
    reports: Vec<report::Report>,
) -> Result<Vec<String>, String> {
    let before: HashSet<String> = state.findings.iter().map(|f| f.id.clone()).collect();
    let mut problems = Vec::new();
    let top = github::git(review.checkout, &["rev-parse", "--show-toplevel"])?;
    let top = format!("{}/", top.trim());
    for report in reports {
        problems.extend(report.problems);
        let mut claimed = HashSet::new();
        for mut raw in report.findings {
            raw.file = raw.file.map(|f| {
                let f = f.strip_prefix(&top).unwrap_or(&f);
                f.strip_prefix("./").unwrap_or(f).to_owned()
            });
            review.take(state, raw, &before, &mut claimed)?;
        }
    }
    Ok(problems)
}

/// The base and patch-id of what was looked at.
fn reviewed(state: &Loop, live: &Value, head: &str, base: String) -> Reviewed {
    // Only the live head's diff can be checked for being whole.
    let patch = if live["head"]["sha"] == head {
        checks::live_patch(state, live)
    } else {
        Err(format!("the PR's head is not {head}"))
    };
    Reviewed {
        base,
        patch: patch
            .map_err(|why| eprintln!("no patch-id kept for this review: {why}"))
            .ok(),
    }
}

pub fn comments(args: &Args) -> Result<String, String> {
    let (mut state, path) = load(args)?;
    let round = state.round.max(1);
    let added = comments::import(&mut state, round)?;
    state.save(path)?;
    Ok(json!(added).to_string())
}
