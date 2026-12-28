//! `mark`, `decide` and `new-series`: closing a finding, and the user's say.

use super::{checked_out, load};
use crate::comments::{self, Us};
use crate::github;
use crate::state::{Decision, Fix, Loop, Request, Said, Source, State};
use crate::Args;

pub fn mark(args: &Args) -> Result<String, String> {
    let (mut state, path) = load(args)?;
    let id = args.need("id")?;
    let next = args.need("state")?;
    let fix = if next == "fixed" {
        let head = checked_out(args.need("checkout")?)?;
        let pr = github::open_pr(&state)?;
        if pr["head"]["sha"] != head.as_str() {
            return Err(format!(
                "a fix counts once it is on the PR: the checkout's HEAD {head} is not the PR head. Push it with pr-loop push, then mark"
            ));
        }
        let unfixed_at = state
            .rounds
            .iter()
            .map(|r| r.head.clone())
            .filter(|h| *h != head)
            .collect();
        Some(Fix { head, unfixed_at })
    } else {
        None
    };
    let finding = state.find(id)?;
    if !finding.actionable() {
        return Err(format!(
            "{id} is an outsider's or bot's comment: it is listed only, so leave it"
        ));
    }
    if matches!(finding.state, State::Decided | State::Withdrawn) {
        return Err(format!(
            "{id} was decided by the user or withdrawn on the PR, so there is nothing to mark"
        ));
    }
    match (next, fix) {
        ("fixed", Some(fix)) => {
            if finding.source == Source::Review && fix.head == finding.raised_at {
                return Err(format!(
                    "a review of {} reported {id}, so that commit does not fix it. Commit a fix and push it first; if the review is wrong, leave it open for the user to decide (pr-loop decide)",
                    fix.head
                ));
            }
            finding.state = State::Fixed;
            finding.fix = Some(fix);
            finding.reason = None;
        }
        ("deferred", _) => {
            if finding.blocks {
                return Err(format!(
                    "{id} is blocking and an agent cannot defer it. Leave it open for the user; once they decide, record it with pr-loop decide"
                ));
            }
            finding.reason = Some(args.need("reason")?.to_owned());
            finding.state = State::Deferred;
        }
        _ => return Err("--state is fixed or deferred".to_owned()),
    }
    state.save(path)?;
    Ok(format!("{id} {next}"))
}

/// The user's words: a comment of a trusted person that GitHub holds, or a quote and where from.
fn said(args: &Args, state: &Loop) -> Result<Said, String> {
    match (args.get("comment"), args.get("quote"), args.get("from")) {
        (Some(comment), None, None) => {
            let number: u64 = comment.parse().map_err(|_| "--comment is not a number")?;
            let us = Us::on(state)?;
            let found = comments::all(state)?
                .into_iter()
                .any(|c| c["id"] == number && comments::trusted(&c) && !us.wrote(&c));
            if !found {
                return Err(format!(
                    "comment {number} is not a trusted person's comment on this PR: cite the owner's, a member's or a collaborator's comment, or quote the user with --quote and --from"
                ));
            }
            Ok(Said {
                comment: Some(number),
                quote: None,
                from: None,
            })
        }
        (None, Some(_), Some(from @ ("session" | "planner"))) => Ok(Said {
            comment: None,
            quote: Some(args.need("quote")?.to_owned()),
            from: Some(from.to_owned()),
        }),
        _ => Err("say where the user said it: --comment <id>, or --quote \"$(cat <file with their words>)\" --from session|planner".to_owned()),
    }
}

pub fn decide(args: &Args) -> Result<String, String> {
    let (mut state, path) = load(args)?;
    let id = args.need("id")?;
    let decision = Decision {
        reason: args.need("reason")?.to_owned(),
        said: said(args, &state)?,
    };
    // Records the cited comment first, or the next run would import it as a new blocker.
    if decision.said.comment.is_some() {
        let round = state.round.max(1);
        comments::import(&mut state, round)?;
    }
    let finding = state.find(id)?;
    if !finding.actionable() {
        return Err(format!(
            "{id} is an outsider's or bot's comment: it never blocks, so there is nothing to decide"
        ));
    }
    finding.state = State::Decided;
    finding.decision = Some(decision.clone());
    // The comment that carries the decision is not a second thing to settle.
    if let Some(number) = decision.said.comment {
        if let Ok(own) = state.find(&format!("c{number}")) {
            own.state = State::Decided;
            own.decision = Some(decision);
        }
    }
    state.save(path)?;
    Ok(format!("{id} decided"))
}

pub fn new_series(args: &Args) -> Result<String, String> {
    let (mut state, path) = load(args)?;
    let said = said(args, &state)?;
    if state.rounds_in_series() > 0 {
        state.series += 1;
    }
    // The comment that asks for the series is settled by it.
    if let Some(number) = said.comment {
        let round = state.round.max(1);
        comments::import(&mut state, round)?;
        if let Ok(own) = state.find(&format!("c{number}")) {
            if own.source == Source::Person && own.state == State::Open {
                own.state = State::Decided;
                own.decision = Some(Decision {
                    reason: "asked for a new series".to_owned(),
                    said: said.clone(),
                });
            }
        }
    }
    state.requests.push(Request {
        series: state.series,
        said,
    });
    state.save(path)?;
    Ok(format!("series {}", state.series))
}
