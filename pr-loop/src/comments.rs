//! Comments on the PR: which are the loop's own, which block, and recording the new ones.

use crate::github;
use crate::state::{Confidence, Finding, Loop, Severity, Source, State};
use serde_json::Value;
use std::collections::HashSet;

const OPEN: &str = "<!-- pr-loop:";

/// The ids in a text's markers. A quoted line carries no marker of its own.
pub fn markers(text: &str) -> Vec<String> {
    text.lines()
        .filter(|line| !line.trim_start().starts_with('>'))
        .flat_map(|line| line.split(OPEN).skip(1))
        .filter_map(|rest| rest.split_once(" -->").map(|(id, _)| id.to_owned()))
        .collect()
}

pub fn marker(id: &str) -> String {
    format!("{OPEN}{id} -->")
}

pub fn trusted(comment: &Value) -> bool {
    matches!(
        comment["author_association"].as_str(),
        Some("OWNER" | "MEMBER" | "COLLABORATOR")
    ) && comment["user"]["type"] != "Bot"
}

/// The logins that are the loop's on one PR.
pub struct Us {
    user: String,
    /// The Apps (`slug[bot]`), which no person types under.
    author: Option<String>,
    /// Unmarked, its post is a separate review's, so a finding.
    reviewer: Option<String>,
    /// Whether the loop can have posted under the user's login too.
    user_posts: bool,
}

impl Us {
    pub fn on(state: &Loop) -> Result<Self, String> {
        let Some(who) = github::whoami(state)? else {
            return Ok(Self {
                user: github::login()?,
                author: None,
                reviewer: None,
                user_posts: true,
            });
        };
        let user = who["user"].as_str().ok_or("as-agent whoami: no user")?;
        let roles = [&who["author"], &who["reviewer"]];
        // Without both logins the loop cannot tell its own posts apart, so nothing goes out.
        if let Some(error) = roles.iter().find_map(|role| role["error"].as_str()) {
            return Err(format!("as-agent whoami: {error}"));
        }
        let login = |role: &Value| role["login"].as_str().map(str::to_owned);
        // Only on a PR the author App opened, with neither role falling back to the user, is
        // everything under the user's login typed by a person.
        let user_posts = !roles.iter().all(|role| role["installed"] == true)
            || github::pr(state)?["user"]["login"] != who["author"]["login"];
        Ok(Self {
            user: user.to_owned(),
            author: login(roles[0]),
            reviewer: login(roles[1]),
            user_posts,
        })
    }

    /// The author App's comment, a marked one by the reviewer App, or a marked one under the
    /// user's login where the loop posts under it.
    pub fn wrote(&self, comment: &Value) -> bool {
        let login = comment["user"]["login"].as_str().unwrap_or_default();
        let marked = || !markers(comment["body"].as_str().unwrap_or_default()).is_empty();
        self.author.as_deref() == Some(login)
            || ((self.reviews_as(login) || (self.user_posts && login == self.user)) && marked())
    }

    fn reviews_as(&self, login: &str) -> bool {
        self.reviewer.as_deref() == Some(login)
    }
}

/// A nit opens with "nit" or "nitpick", singular or plural.
fn is_nit(body: &str) -> bool {
    let first = body
        .lines()
        .map(str::trim)
        .find(|l| !l.is_empty() && !l.starts_with('>'))
        .unwrap_or_default();
    let word: String = first
        .trim_start_matches(['*', '_', '(', '['])
        .chars()
        .take_while(|c| c.is_alphanumeric())
        .collect();
    ["nit", "nits", "nitpick", "nitpicks"]
        .iter()
        .any(|nit| word.eq_ignore_ascii_case(nit))
}

fn finding(us: &Us, comment: &Value, id: String, round: usize, head: &str) -> Finding {
    let body = comment["body"].as_str().unwrap_or_default();
    let reviewer = us.reviews_as(comment["user"]["login"].as_str().unwrap_or_default());
    let source = if reviewer {
        Source::Person
    } else if comment["user"]["type"] == "Bot" {
        Source::Bot
    } else if trusted(comment) {
        Source::Person
    } else {
        Source::Outsider
    };
    let approval = comment["state"] == "APPROVED";
    let blocks = source == Source::Person && !approval && !is_nit(body);
    let file = comment["path"].as_str().map(str::to_owned);
    Finding {
        id,
        source,
        round,
        severity: if blocks {
            Severity::High
        } else {
            Severity::Low
        },
        confidence: Confidence::Confirmed,
        line: comment["line"].as_u64(),
        title: body
            .trim()
            .lines()
            .next()
            .unwrap_or_default()
            .chars()
            .take(120)
            .collect(),
        detail: body.to_owned(),
        scenario: None,
        earlier: Vec::new(),
        approval,
        edits: 0,
        blocks,
        state: State::Open,
        reason: None,
        decision: None,
        fix: None,
        raised_at: head.to_owned(),
        thread: file
            .is_some()
            .then(|| {
                comment["in_reply_to_id"]
                    .as_u64()
                    .or(comment["id"].as_u64())
            })
            .flatten(),
        file,
        reply: None,
        replied: None,
        posted: true,
    }
}

/// Every line, review and conversation comment on the PR.
pub fn all(state: &Loop) -> Result<Vec<Value>, String> {
    let mut all = Vec::new();
    for path in [
        format!("pulls/{}/comments", state.pr),
        format!("pulls/{}/reviews", state.pr),
        format!("issues/{}/comments", state.pr),
    ] {
        all.extend(github::listed(state, &path)?);
    }
    Ok(all)
}

/// A push dismisses reviews by itself, which takes nothing back: such a review is read as it was.
fn undo_push_dismissals(state: &Loop, comments: &mut [Value]) -> Result<(), String> {
    // Only reviews carry a `state`.
    if !comments.iter().any(|c| c["state"] == "DISMISSED") {
        return Ok(());
    }
    for event in github::listed(state, &format!("issues/{}/events", state.pr))? {
        let dismissal = &event["dismissed_review"];
        if dismissal["dismissal_commit_id"].is_null() {
            continue;
        }
        let Some(was) = dismissal["state"].as_str() else {
            continue;
        };
        for review in comments
            .iter_mut()
            .filter(|c| c["state"] == "DISMISSED" && c["id"] == dismissal["review_id"])
        {
            review["state"] = was.to_uppercase().into();
        }
    }
    Ok(())
}

/// Whether the comment is a review that requests changes, or one of its line comments.
pub fn requests_changes(state: &Loop, number: u64) -> Result<bool, String> {
    let mut comments = all(state)?;
    undo_push_dismissals(state, &mut comments)?;
    let review = comments
        .iter()
        .find(|c| c["id"] == number)
        .and_then(|c| c["pull_request_review_id"].as_u64())
        .unwrap_or(number);
    Ok(comments
        .iter()
        .any(|c| c["id"] == review && c["state"] == "CHANGES_REQUESTED"))
}

/// A person's finding follows its comment: withdrawn with its thread or review, back with them.
fn follow(known: &mut Finding, now: Finding, void: bool) -> bool {
    if known.source == Source::Person {
        match known.state {
            State::Open if void => known.state = State::Withdrawn,
            State::Withdrawn if !void => known.state = State::Open,
            _ => {}
        }
    }
    if void || known.detail == now.detail {
        return false;
    }
    known.title = now.title;
    known.detail = now.detail;
    if known.source == Source::Person {
        known.severity = now.severity;
        known.blocks = now.blocks;
        known.approval = now.approval;
        known.raised_at = now.raised_at;
        known.state = State::Open;
        known.reason = None;
        known.decision = None;
        known.fix = None;
        known.edits += 1;
    }
    true
}

/// Brings the findings up to the PR's comments and returns the ids of the new and edited ones.
pub fn import(state: &mut Loop, round: usize) -> Result<Vec<String>, String> {
    let us = Us::on(state)?;
    let resolved = github::resolved_threads(state)?;
    let mut comments = all(state)?;
    undo_push_dismissals(state, &mut comments)?;
    let dismissed: HashSet<u64> = comments
        .iter()
        .filter(|c| c["state"] == "DISMISSED")
        .filter_map(|c| c["id"].as_u64())
        .collect();
    let mut changed = Vec::new();
    for comment in comments {
        let Some(number) = comment["id"].as_u64() else {
            continue;
        };
        if comment["body"].as_str().is_none_or(|b| b.trim().is_empty()) || us.wrote(&comment) {
            continue;
        }
        let id = format!("c{number}");
        let root = comment["in_reply_to_id"].as_u64().unwrap_or(number);
        let void = matches!(comment["state"].as_str(), Some("DISMISSED" | "PENDING"))
            || comment["pull_request_review_id"]
                .as_u64()
                .is_some_and(|review| dismissed.contains(&review))
            || (comment["path"].is_string() && resolved.contains(&root));
        let now = finding(&us, &comment, id.clone(), round, &state.head);
        match state.findings.iter_mut().find(|f| f.id == id) {
            Some(known) => {
                if follow(known, now, void) {
                    changed.push(id);
                }
            }
            None if void => {}
            None => {
                state.findings.push(now);
                changed.push(id);
            }
        }
    }
    Ok(changed)
}
