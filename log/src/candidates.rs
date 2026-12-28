//! `agent-log candidates`: the improvements agents suggested that nobody has answered, in an
//! append-only log (ADR 13). A line with an `id` adds one and a line with `settles` answers it.

use crate::{http, printable, redact, state_home, time, transcript, Error};
use serde::Serialize;
use serde_json::{json, Value};
use std::io::{ErrorKind, Read, Write};
use std::path::PathBuf;

pub const USAGE: &str =
    "usage: agent-log candidates add --kind <kind> --home <home> --repo <repo> --text <text>
       agent-log candidates list
       agent-log candidates settle <id> implemented|ignored
       agent-log candidates settle <id> filed <issue>";

/// How long an unanswered candidate stays open.
const LIFETIME: i64 = 14 * 24 * 3_600_000;

#[derive(Serialize)]
pub struct Candidate {
    id: String,
    /// The Los Angeles date it was added; with the id it names the candidate a tick is for.
    date: String,
    kind: String,
    home: String,
    repo: String,
    text: String,
}

/// The open candidates, `None` when the log can't be read, and what else couldn't be.
#[derive(Serialize)]
pub struct Open {
    pub candidates: Option<Vec<Candidate>>,
    pub unreadable: Vec<String>,
}

pub fn run(args: &[String]) -> Result<String, Error> {
    let args: Vec<&str> = args.iter().map(String::as_str).collect();
    match args.as_slice() {
        ["add", flags @ ..] => add(flags),
        ["list"] => {
            let mut open = open(http::api_url().as_deref());
            for gap in &mut open.unreadable {
                *gap = printable(gap);
            }
            let out = serde_json::to_string_pretty(&open).map_err(|e| e.to_string())?;
            Ok(out + "\n")
        }
        ["settle", id, outcome @ ("implemented" | "ignored")] => settle(id, outcome, None),
        ["settle", id, outcome @ "filed", issue] => settle(id, outcome, Some(issue)),
        _ => Err(Error::Usage),
    }
}

fn path() -> Result<PathBuf, String> {
    Ok(state_home()?.join("agent-log/candidates.jsonl"))
}

fn add(flags: &[&str]) -> Result<String, Error> {
    let (mut kind, mut home, mut repo, mut text) = (None, None, None, None);
    for pair in flags.chunks(2) {
        match pair {
            ["--kind", value] => kind = Some(value),
            ["--home", value] => home = Some(value),
            ["--repo", value] => repo = Some(value),
            ["--text", value] => text = Some(value),
            _ => return Err(Error::Usage),
        }
    }
    let (Some(kind), Some(home), Some(repo), Some(text)) = (kind, home, repo, text) else {
        return Err(Error::Usage);
    };
    for (flag, value) in [
        ("kind", kind),
        ("home", home),
        ("repo", repo),
        ("text", text),
    ] {
        if value.trim().is_empty() {
            return Err(Error::Failed(format!("--{flag} is empty")));
        }
    }
    let ts = time::utc(time::now())?;
    append(|entries| {
        let last = entries
            .iter()
            .filter_map(|e| e["id"].as_str().or_else(|| e["settles"].as_str()))
            .filter_map(|id| id.strip_prefix('c')?.parse::<u64>().ok())
            .max()
            .unwrap_or(0);
        let id = format!("c{}", last + 1);
        let line = json!({"ts": ts, "id": id, "kind": redact(kind), "home": redact(home),
                          "repo": redact(repo), "text": redact(text)});
        Ok((line, format!("{id}\n")))
    })
}

fn settle(id: &str, outcome: &str, issue: Option<&str>) -> Result<String, Error> {
    let ts = time::utc(time::now())?;
    append(|entries| {
        if !entries.iter().any(|e| e["id"] == id) {
            return Err(format!("no candidate {id}"));
        }
        if let Some(answer) = entries.iter().find(|e| e["settles"] == id) {
            let outcome = answer["outcome"].as_str().unwrap_or("?");
            return Err(format!("{id} is already settled: {outcome}"));
        }
        let mut line = json!({"ts": ts, "settles": id, "outcome": outcome});
        let mut said = format!("{id} settled: {outcome}");
        if let Some(issue) = issue {
            line["issue"] = json!(redact(issue));
            said = format!("{said} {}", redact(issue));
        }
        Ok((line, said + "\n"))
    })
}

/// Writes the one line `next` makes from the log so far, and returns what it says. The file
/// stays locked from the read to the write, so two calls can't take the same id.
fn append(next: impl FnOnce(&[Value]) -> Result<(Value, String), String>) -> Result<String, Error> {
    let path = path()?;
    let fail = |e: std::io::Error| format!("candidates log: {}: {e}", path.display());
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir).map_err(fail)?;
    }
    let mut file = std::fs::OpenOptions::new()
        .read(true)
        .append(true)
        .create(true)
        .open(&path)
        .map_err(fail)?;
    file.lock().map_err(fail)?;
    let mut log = String::new();
    file.read_to_string(&mut log).map_err(fail)?;
    let entries: Vec<Value> = log.lines().filter_map(transcript::parse).collect();
    let (line, said) = next(&entries)?;
    // A write cut short leaves no newline; this line must not join it.
    let gap = if log.is_empty() || log.ends_with('\n') {
        ""
    } else {
        "\n"
    };
    file.write_all(format!("{gap}{line}\n").as_bytes())
        .map_err(fail)?;
    Ok(said)
}

/// What is neither settled, ticked on the dashboard at `api`, nor expired, oldest first.
pub fn open(api: Option<&str>) -> Open {
    let mut unreadable = Vec::new();
    let mut candidates = match unanswered(&mut unreadable) {
        Ok(found) => found,
        Err(e) => {
            unreadable.push(format!("candidates log: {e}"));
            return Open {
                candidates: None,
                unreadable,
            };
        }
    };
    if !candidates.is_empty() {
        match ticks(api) {
            Ok(ticks) => candidates.retain(|c| {
                !ticks
                    .iter()
                    .any(|t| t["id"] == *c.id && t["date"] == *c.date)
            }),
            Err(e) => unreadable.push(format!("candidate ticks, so ticked ones may show: {e}")),
        }
    }
    Open {
        candidates: Some(candidates),
        unreadable,
    }
}

fn unanswered(unreadable: &mut Vec<String>) -> Result<Vec<Candidate>, String> {
    let path = path()?;
    let log = match std::fs::read_to_string(&path) {
        Ok(log) => log,
        Err(e) if e.kind() == ErrorKind::NotFound => String::new(),
        Err(e) => return Err(format!("{}: {e}", path.display())),
    };
    let entries: Vec<Value> = log.lines().filter_map(transcript::parse).collect();
    let mut broken = log.lines().count() - entries.len();
    let oldest = time::now() - LIFETIME;
    let mut found = Vec::new();
    for entry in &entries {
        let Some(id) = entry["id"].as_str() else {
            continue;
        };
        if entries.iter().any(|e| e["settles"] == id) {
            continue;
        }
        let Some(at) = entry["ts"].as_str().and_then(time::parse_iso) else {
            broken += 1;
            continue;
        };
        if at <= oldest {
            continue;
        }
        let field = |name: &str| printable(&redact(entry[name].as_str().unwrap_or_default()));
        found.push(Candidate {
            id: printable(id),
            date: time::date(at)?,
            kind: field("kind"),
            home: field("home"),
            repo: field("repo"),
            text: field("text"),
        });
    }
    if broken > 0 {
        let lines = if broken == 1 { "line" } else { "lines" };
        unreadable.push(format!("candidates log: {broken} {lines} unread"));
    }
    Ok(found)
}

fn ticks(api: Option<&str>) -> Result<Vec<Value>, String> {
    let base = api.ok_or("BRIEF_API_URL is not set")?.trim_end_matches('/');
    let body = http::get(base, "/api/candidate-ticks")?;
    serde_json::from_str(&body).map_err(|e| format!("{base} sent no list of ticks: {e}"))
}
