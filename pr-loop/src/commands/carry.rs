//! `carry`: a passed check follows a rebase that leaves the PR's diff as it was. It works from
//! GitHub alone, with no result file.

use super::full_sha;
use crate::checks::{self, Wanted};
use crate::github;
use crate::state::{Loop, Reviewed};
use crate::Args;

pub fn carry(args: &Args) -> Result<String, String> {
    let repo = args.need("repo")?;
    let pr: u64 = args
        .need("pr")?
        .parse()
        .map_err(|_| "--pr is not a number")?;
    let from = args.need("from")?;
    if !full_sha(from) {
        return Err("--from is not a full commit sha: pass all 40 characters".to_owned());
    }
    let state = Loop::new(repo, pr);
    if let Some(why) = checks::unavailable(&state)? {
        return Ok(format!("no agent-review check posted: {why}"));
    }
    let pr = github::open_pr(&state)?;
    let head = pr["head"]["sha"].as_str().ok_or("the PR has no head sha")?;
    let base = pr["base"]["ref"]
        .as_str()
        .ok_or("the PR has no base branch")?;

    // GitHub can show the old head for a moment after a push, and it has the check already.
    if head == from {
        return Err(format!(
            "GitHub still shows {from} as the PR's head. Nothing was sent: wait a moment and run carry again"
        ));
    }
    let refused = |why: String| format!("{why}. Nothing was sent: review {head} instead");
    if let Some(check) = checks::on(&state, head)? {
        if !check.passed() {
            return Err(refused(format!(
                "{head} has an agent-review check that did not pass, which carry never overwrites"
            )));
        }
        if !check.covers(&state, &pr).map_err(refused)? {
            return Err(refused(format!(
                "the passed agent-review check on {head} covered another diff than the PR has, or does not say"
            )));
        }
        return Ok(format!(
            "{head} already has a passed agent-review check: nothing sent"
        ));
    }
    let Some(passed) = checks::on(&state, from)?.filter(checks::Check::passed) else {
        return Err(refused(format!(
            "{from} has no passed agent-review check by the reviewer App"
        )));
    };
    let Some(reviewed) = passed.reviewed.and_then(|reviewed| reviewed.patch) else {
        return Err(refused(format!(
            "the agent-review check on {from} does not say which diff its review covered"
        )));
    };
    let live = checks::live_patch(&state, &pr).map_err(refused)?;
    if live != reviewed {
        return Err(refused(format!(
            "the PR's diff at {head} is not the one the review at {from} covered"
        )));
    }

    let wanted = Wanted {
        passed: true,
        title: "Clean".to_owned(),
        summary: format!("Carried from {from}: the PR's diff is unchanged."),
        reviewed: Some(Reviewed {
            base: base.to_owned(),
            patch: Some(live),
        }),
    };
    checks::put(&state, head, None, &wanted)?;
    Ok(format!(
        "carried the passed agent-review check from {from} to {head}"
    ))
}
