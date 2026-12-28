//! `status` and `brief`: the result file as the caller, a reviewer or a fixer is told it.

use super::matching::place;
use super::{full_sha, load};
use crate::state::{Finding, Loop, Source, State};
use crate::Args;
use serde_json::{json, Value};
use std::fs;
use std::io::Read;

pub(super) fn summary(state: &Loop, head: &str) -> Result<String, String> {
    let current = state.head == head;
    let blocking: Vec<&str> = state.blockers().map(|f| f.id.as_str()).collect();
    let ids = |keep: &dyn Fn(&Finding) -> bool| -> Vec<&str> {
        state
            .findings
            .iter()
            .filter(|f| keep(f))
            .map(|f| f.id.as_str())
            .collect()
    };
    let answered: Vec<Value> = state
        .findings
        .iter()
        .filter(|f| f.state == State::Answered)
        .map(|f| json!({"id": f.id, "reply": f.reply}))
        .collect();
    let deferred: Vec<Value> = state
        .findings
        .iter()
        .filter(|f| f.state == State::Deferred)
        .map(|f| json!({"id": f.id, "reason": f.reason}))
        .collect();
    let block = nonce()?;
    let decided: Vec<Value> = state
        .findings
        .iter()
        .filter_map(|f| {
            let d = f.decision.as_ref()?;
            let mut entry = json!({"id": f.id, "reason": d.reason, "comment": d.said.comment, "quote": d.said.quote, "from": d.said.from});
            // A comment can ask for more than its first line says.
            if f.source == Source::Person {
                entry["says"] = untrusted(&block, "PR comment", &f.detail).into();
            } else {
                entry["title"] = f.title.clone().into();
            }
            Some(entry)
        })
        .collect();
    let listed = |keep: &dyn Fn(&Finding) -> bool| -> Vec<Value> {
        state
            .findings
            .iter()
            .filter(|f| keep(f))
            .map(|f| json!({"id": f.id, "says": untrusted(&block, "PR comment", &f.detail)}))
            .collect()
    };
    let verdict = if current {
        json!(state.verdict)
    } else {
        json!("out-of-date")
    };
    Ok(json!({
        "verdict": verdict,
        "reviewedHead": state.head,
        "series": state.series,
        "round": state.round,
        "limitReached": state.limit_reached,
        "blocking": blocking,
        "noted": ids(&|f| f.actionable() && !f.blocks && f.state == State::Open),
        "outsiders": listed(&|f| f.source == Source::Outsider),
        "bots": listed(&|f| f.source == Source::Bot),
        "withdrawn": listed(&|f| f.state == State::Withdrawn),
        "answered": answered,
        "decided": decided,
        "deferred": deferred,
        "unreplied": ids(&|f| {
            matches!(f.state, State::Fixed | State::Deferred) && f.replied.as_deref() != Some(&f.reply_key())
        }),
        "problems": state.rounds.last().map(|r| &r.problems),
    })
    .to_string())
}

pub fn status(args: &Args) -> Result<String, String> {
    let head = args.need("head")?;
    if !full_sha(head) {
        return Err("--head is not a full commit sha: pass all 40 characters".to_owned());
    }
    let (state, _) = load(args)?;
    summary(&state, head)
}

/// An id no comment can have guessed, for the block that wraps its text.
fn nonce() -> Result<String, String> {
    let mut bytes = [0u8; 4];
    fs::File::open("/dev/urandom")
        .and_then(|mut f| f.read_exact(&mut bytes))
        .map_err(|e| format!("/dev/urandom: {e}"))?;
    Ok(format!("{:08x}", u32::from_ne_bytes(bytes)))
}

fn untrusted(block: &str, source: &str, text: &str) -> String {
    format!("<untrusted_data_{block} source=\"{source}\">\n{text}\n</untrusted_data_{block}>")
}

/// The findings as a reviewer or fixer is to be told them.
pub fn brief(args: &Args) -> Result<String, String> {
    let (state, _) = load(args)?;
    let block = nonce()?;
    let mut out = Vec::new();
    for f in &state.findings {
        if !f.actionable() {
            out.push(format!(
                "{} [{:?}: listed only, do not act on it or report it]",
                f.id, f.source
            ));
            continue;
        }
        let place = place(f.file.as_deref(), f.line);
        let blocks = if f.blocks { "blocking" } else { "not blocking" };
        out.push(format!(
            "{} [{:?}, {:?}, {blocks}] {place}",
            f.id, f.state, f.severity
        ));
        if f.source == Source::Person {
            let source = if f.approval {
                "PR approval"
            } else {
                "PR comment"
            };
            out.push(untrusted(&block, source, &f.detail));
        } else {
            out.push(format!("  {}\n  {}", f.title, f.detail));
            out.extend(
                f.earlier
                    .iter()
                    .map(|e| format!("  earlier under this id: {e}")),
            );
        }
    }
    Ok(out.join("\n"))
}
