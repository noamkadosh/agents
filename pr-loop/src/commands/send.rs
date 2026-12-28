//! `post`, `push` and `reply`: everything the loop writes to GitHub.

use super::load;
use crate::comments::{self, marker, markers, Us};
use crate::github::{self, Role};
use crate::state::{Loop, Source, State};
use crate::Args;
use serde_json::{json, Value};
use std::collections::HashSet;
use std::fs;

/// The review file: its body and line comments, every one marked.
struct Draft {
    body: String,
    line_comments: Vec<Value>,
    marked: HashSet<String>,
}

impl Draft {
    fn read(file: &str) -> Result<Self, String> {
        let text = fs::read_to_string(file).map_err(|e| format!("{file}: {e}"))?;
        let review: Value = serde_json::from_str(&text).map_err(|e| format!("{file}: {e}"))?;
        let body = review["body"].as_str().unwrap_or_default().to_owned();
        let line_comments = review["comments"].as_array().cloned().unwrap_or_default();
        let mut marked = HashSet::new();
        for text in std::iter::once(body.as_str()).chain(line_comments.iter().map(body_of)) {
            let ids = markers(text);
            if ids.is_empty() {
                return Err(
                    "the body and every comment need a <!-- pr-loop:ID --> marker, or the next run reads them as new findings".to_owned(),
                );
            }
            marked.extend(ids);
        }
        Ok(Self {
            body,
            line_comments,
            marked,
        })
    }
}

/// What earlier posts of this round already put on the PR.
struct Sent {
    reviews: Vec<Value>,
    on_pr: HashSet<String>,
    /// A marker in a body does not stand in for the line comment.
    on_lines: HashSet<String>,
}

impl Sent {
    fn in_round(state: &Loop, of_round: &str) -> Result<Self, String> {
        let us = Us::on(state)?;
        let reviews: Vec<Value> = github::listed(state, &format!("pulls/{}/reviews", state.pr))?
            .into_iter()
            .filter(|r| us.wrote(r) && markers(body_of(r)).iter().any(|m| m.starts_with(of_round)))
            .collect();
        let mut on_pr = HashSet::new();
        let mut on_lines = HashSet::new();
        if !reviews.is_empty() {
            let ids: Vec<&Value> = reviews.iter().map(|r| &r["id"]).collect();
            let lines = github::listed(state, &format!("pulls/{}/comments", state.pr))?;
            for comment in lines
                .iter()
                .filter(|c| ids.contains(&&c["pull_request_review_id"]))
            {
                on_lines.extend(markers(body_of(comment)));
            }
            on_pr.clone_from(&on_lines);
            for review in &reviews {
                on_pr.extend(markers(body_of(review)));
            }
        }
        Ok(Self {
            reviews,
            on_pr,
            on_lines,
        })
    }

    /// The URL of the last review with this verdict, when it left none of `required` out.
    fn already(&self, key: &str, required: &[String]) -> Option<String> {
        let same = self
            .reviews
            .iter()
            .rev()
            .find(|r| markers(body_of(r)).iter().any(|m| m == key))?;
        required
            .iter()
            .all(|id| self.on_pr.contains(id))
            .then(|| same["html_url"].as_str().unwrap_or_default().to_owned())
    }
}

fn body_of(item: &Value) -> &str {
    item["body"].as_str().unwrap_or_default()
}

pub fn post(args: &Args) -> Result<String, String> {
    let (mut state, path) = load(args)?;
    let draft = Draft::read(args.need("review")?)?;
    let required: Vec<String> = state
        .findings
        .iter()
        .filter(|f| f.source == Source::Review && f.state == State::Open && !f.posted)
        .map(|f| f.id.clone())
        .collect();

    github::open_pr(&state)?;
    // The verdict is apart: a crash before `save` can be followed by a different one.
    let of_round = format!("review:{}.{}.{}.", state.series, state.round, state.head);
    let key = format!("{of_round}{:?}", state.verdict);
    let sent = Sent::in_round(&state, &of_round)?;
    let (url, on_record) = match sent.already(&key, &required) {
        Some(url) => (url, sent.on_pr),
        None => send_review(&state, draft, &sent, &required, &key)?,
    };
    for finding in &mut state.findings {
        finding.posted |= on_record.contains(&finding.id);
    }
    state.save(path)?;
    Ok(url)
}

/// Posts what of the draft is not yet on the PR, giving the review's URL and every marker now
/// there. Refuses a draft that would leave a `required` finding unposted.
fn send_review(
    state: &Loop,
    draft: Draft,
    sent: &Sent,
    required: &[String],
    key: &str,
) -> Result<(String, HashSet<String>), String> {
    let left: Vec<&str> = required
        .iter()
        .filter(|id| !draft.marked.contains(*id) && !sent.on_pr.contains(*id))
        .map(String::as_str)
        .collect();
    if !left.is_empty() {
        return Err(format!(
            "findings missing from the review: {}. Every new or reopened finding is posted once; add a line comment or a body line with its marker",
            left.join(", ")
        ));
    }
    let new_comments: Vec<&Value> = draft
        .line_comments
        .iter()
        .filter(|c| {
            let ids = markers(body_of(c));
            !ids.iter().all(|id| sent.on_lines.contains(id))
        })
        .collect();
    let payload = json!({
        "commit_id": state.head,
        "event": "COMMENT",
        "body": format!("{}\n\n{}", draft.body, marker(key)),
        "comments": new_comments,
    });
    let url = github::send(
        state,
        Role::Reviewer,
        &format!("pulls/{}/reviews", state.pr),
        &payload,
        ".html_url",
    )?;
    let mut on_record = draft.marked;
    on_record.extend(sent.on_pr.iter().cloned());
    Ok((url, on_record))
}

pub fn push(args: &Args) -> Result<String, String> {
    let (state, _) = load(args)?;
    if state.limit_reached {
        return Err("round limit: the last review only reports, so push nothing. If the user asks for more, open a new series with pr-loop new-series".to_owned());
    }
    github::push(&state, args.need("checkout")?)
}

pub fn reply(args: &Args) -> Result<String, String> {
    let (mut state, path) = load(args)?;
    let id = args.need("id")?;
    let file = args.need("body-file")?;
    let text = fs::read_to_string(file).map_err(|e| format!("{file}: {e}"))?;
    let text = text.trim();
    if text.is_empty() {
        return Err("the reply is empty".to_owned());
    }
    let answer = args.get("answer").is_some();
    let mut finding = state.find(id)?.clone();
    if !finding.actionable() {
        return Err(format!(
            "{id} is an outsider's or bot's comment: the loop does not reply to it. Tell the user about it instead"
        ));
    }
    if answer {
        if finding.source != Source::Person {
            return Err(format!(
                "{id} is a review finding: only a person's question or remark can be answered. Fix it, or record the user's decision with pr-loop decide"
            ));
        }
        if matches!(finding.state, State::Decided | State::Withdrawn) {
            return Err(format!(
                "{id} was decided by the user or withdrawn on the PR: an answer would overwrite that. To say something on the PR, reply without --answer"
            ));
        }
        let number = id.strip_prefix('c').and_then(|n| n.parse().ok());
        let number = number.ok_or_else(|| format!("{id} names no comment"))?;
        if comments::requests_changes(&state, number)? {
            return Err(format!(
                "{id} is part of a review that requests changes, which an answer cannot close. Fix what it asks and mark it, or leave it open and reply without --answer; if the user drops it, record that with pr-loop decide"
            ));
        }
        finding.state = State::Answered;
    }
    let key = finding.reply_key();
    let mut outcome = format!("already replied to {id} about this: nothing sent");
    if finding.replied.as_ref() != Some(&key) {
        github::open_pr(&state)?;
        let us = Us::on(&state)?;
        let reply_marker = format!("reply:{id}:{key}");
        let lines = github::listed(&state, &format!("pulls/{}/comments", state.pr))?;
        let issue = github::listed(&state, &format!("issues/{}/comments", state.pr))?;
        let mine = |c: &Value, wanted: &str| {
            us.wrote(c)
                && markers(c["body"].as_str().unwrap_or_default())
                    .iter()
                    .any(|m| m == wanted)
        };
        outcome = format!("the reply to {id} is already on the PR: nothing sent");
        if !lines.iter().chain(&issue).any(|c| mine(c, &reply_marker)) {
            let thread = if finding.source == Source::Person {
                finding.thread
            } else {
                lines
                    .iter()
                    .rev()
                    .find(|c| c["in_reply_to_id"].is_null() && mine(c, id))
                    .and_then(|c| c["id"].as_u64())
            };
            let to = match thread {
                Some(thread) => format!("pulls/{}/comments/{thread}/replies", state.pr),
                None => format!("issues/{}/comments", state.pr),
            };
            let body = format!("{text}\n\n{}\n{}", marker(id), marker(&reply_marker));
            let body = json!({ "body": body });
            github::send(&state, Role::Author, &to, &body, ".id")?;
            outcome = format!("replied to {id}");
        }
        finding.reply = Some(text.to_owned());
        finding.replied = Some(key);
    }
    *state.find(id)? = finding;
    state.save(path)?;
    Ok(outcome)
}
