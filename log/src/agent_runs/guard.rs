//! The rows that come from the guard log: false positives, repeated denials and checks that
//! did not run. Never a block's `subject` or an fp's `note`: either can hold private data.

use super::runs::short;
use super::Row;
use crate::time;
use serde_json::Value;
use std::cmp::Reverse;
use std::collections::{BTreeMap, HashMap, HashSet};
use std::path::Path;

/// How many denials by one rule, within how long, make a row.
const REPEATS: usize = 3;
const REPEAT_WINDOW: i64 = 10 * 60_000;

/// False positives whatever their age; the other rows from `since` on.
pub fn rows(entries: &[Value], since: i64) -> Result<Vec<Row>, String> {
    let mut rows = false_positives(entries);
    rows.extend(repeated_denials(entries, since)?);
    rows.extend(skipped_checks(entries, since));
    Ok(rows)
}

/// The ids of blocks marked false positive, and whether each was fixed since. It reads the log
/// as `agent-guard report` does: a `fixed` line closes its rule's blocks above it, whether they
/// are marked before or after that line.
fn marks(entries: &[Value]) -> HashMap<&str, (&str, bool)> {
    let mut blocks: HashMap<&str, (&str, bool)> = HashMap::new();
    let mut marked = HashSet::new();
    for entry in entries {
        if let Some(id) = entry["id"].as_str() {
            blocks.insert(id, (rule_of(entry), false));
        } else if entry["kind"] == "fp" {
            marked.extend(entry["ref"].as_str());
        } else if entry["kind"] == "fixed" {
            for (rule, fixed) in blocks.values_mut() {
                *fixed |= entry["rule"] == *rule;
            }
        }
    }
    blocks.retain(|id, _| marked.contains(id));
    blocks
}

fn rule_of(entry: &Value) -> &str {
    entry["rule"].as_str().unwrap_or("?")
}

fn false_positives(entries: &[Value]) -> Vec<Row> {
    let mut open: BTreeMap<&str, usize> = BTreeMap::new();
    for (rule, fixed) in marks(entries).into_values() {
        if !fixed {
            *open.entry(rule).or_default() += 1;
        }
    }
    most_first(open)
        .into_iter()
        .map(|(rule, count)| Row {
            kind: "false-positive",
            what: format!(
                "`{rule}`: {count} open false positive{}",
                if count == 1 { "" } else { "s" }
            ),
            action: format!("Fix the rule, then run `agent-guard fixed {rule}`"),
        })
        .collect()
}

/// Highest count first, then by key, so a list cut to five keeps the worst.
fn most_first<K: Ord>(counts: BTreeMap<K, usize>) -> Vec<(K, usize)> {
    let mut counts: Vec<_> = counts.into_iter().collect();
    counts.sort_by_key(|(_, count)| Reverse(*count));
    counts
}

fn millis(entry: &Value) -> Option<i64> {
    entry["ts"].as_str().and_then(time::parse_iso)
}

fn repo_name(block: &Value) -> &str {
    let repo = block["repo"].as_str().unwrap_or_default();
    Path::new(repo)
        .file_name()
        .and_then(|name| name.to_str())
        .unwrap_or("?")
}

/// Session, agent and rule.
type RunKey<'a> = (&'a str, Option<&'a str>, &'a str);

/// One row per rule and agent's run; a subagent is counted apart from its session.
fn repeated_denials(entries: &[Value], since: i64) -> Result<Vec<Row>, String> {
    let marked = marks(entries);
    let mut runs: BTreeMap<RunKey, Vec<(i64, &Value)>> = BTreeMap::new();
    for block in entries {
        let (Some(id), Some(session), Some(at)) = (
            block["id"].as_str(),
            block["session_id"].as_str(),
            millis(block),
        ) else {
            continue;
        };
        if at >= since && block["decision"] == "deny" && !marked.contains_key(id) {
            let run = (session, block["agent_id"].as_str(), rule_of(block));
            runs.entry(run).or_default().push((at, block));
        }
    }
    let mut rows = Vec::new();
    for ((session, agent, rule), mut blocks) in runs {
        blocks.sort_by_key(|(at, _)| *at);
        // The most that fall within one window, and where that stretch starts.
        let mut most: Option<(usize, i64, &Value)> = None;
        let mut first = 0;
        for (last, (at, _)) in blocks.iter().enumerate() {
            while blocks
                .get(first)
                .is_some_and(|(t, _)| at - t > REPEAT_WINDOW)
            {
                first += 1;
            }
            let count = last + 1 - first;
            if count >= REPEATS && most.is_none_or(|(n, ..)| count > n) {
                most = blocks.get(first).map(|(t, block)| (count, *t, *block));
            }
        }
        let Some((count, at, block)) = most else {
            continue;
        };
        let who = match (agent, block["agent_type"].as_str()) {
            (Some(_), Some(kind)) => format!("a {kind} subagent"),
            (Some(_), None) => "a subagent".to_owned(),
            (None, Some(kind)) => format!("the {kind} agent"),
            (None, None) => "the main agent".to_owned(),
        };
        let row = Row {
            kind: "repeated-denial",
            what: format!(
                "`{rule}` denied {who} {count} times in 10 minutes ({}, {} PT)",
                repo_name(block),
                time::label(at)?
            ),
            action: format!(
                "Post-mortem session `{}` to see why it kept trying",
                short(session)
            ),
        };
        rows.push((count, row));
    }
    rows.sort_by_key(|(count, _)| Reverse(*count));
    Ok(rows.into_iter().map(|(_, row)| row).collect())
}

/// Warnings, rule crashes and unreadable repo rule files, identical ones as one row.
fn skipped_checks(entries: &[Value], since: i64) -> Vec<Row> {
    let mut checks: BTreeMap<(String, String), usize> = BTreeMap::new();
    for entry in entries {
        if millis(entry).is_none_or(|at| at < since) {
            continue;
        }
        if let Some(check) = skipped_check(entry) {
            *checks.entry(check).or_default() += 1;
        }
    }
    most_first(checks)
        .into_iter()
        .map(|((mut what, action), count)| {
            if count > 1 {
                what += &format!(" ({count} times)");
            }
            Row {
                kind: "check-skipped",
                what,
                action,
            }
        })
        .collect()
}

/// What did not run and what to do. A message's part that can come from a tool call (a searched
/// path, a parse error quoting the input) is left out.
fn skipped_check(entry: &Value) -> Option<(String, String)> {
    // A `fixed` line names a rule too, and has no id.
    if entry["rule"] == "repo:config" && entry["id"].is_string() {
        let repo = repo_name(entry);
        return Some((
            format!("`{repo}`: .claude/agent-guard.toml is malformed"),
            format!("Fix that file in `{repo}`; rules in it may be off until then"),
        ));
    }
    if entry["kind"] != "warn" && entry["kind"] != "error" {
        return None;
    }
    let message = entry["message"].as_str().unwrap_or_default();
    if let Some(code) = entry["code"].as_str() {
        return Some(coded_check(code, message, entry));
    }
    if let Some(rule) = entry["rule"].as_str() {
        return Some((
            format!("The `{rule}` rule crashed"),
            format!("Fix the crash in `{rule}`; it lets calls through"),
        ));
    }
    if message == "a rule panicked" {
        return Some(row(
            "A guard rule crashed, name not logged",
            "Rebuild so the guard logs the name; its old unit tests also wrote these",
        ));
    }
    Some(by_lead(message))
}

fn row(what: &str, action: &str) -> (String, String) {
    (what.to_owned(), action.to_owned())
}

/// What leads a message names the check; the rest is printed only for a code known to be safe.
fn by_lead(message: &str) -> (String, String) {
    row(
        &crate::redact(message.split(": ").next().unwrap_or_default()),
        "Find it in the guard log and fix its cause",
    )
}

/// The row for a warning or error that carries a code.
fn coded_check(code: &str, message: &str, entry: &Value) -> (String, String) {
    let whole = |action| row(&crate::redact(message), action);
    match code {
        "repo-config-unreadable" => {
            let repo = repo_name(entry);
            (
                format!("`{repo}`: .claude/agent-guard.toml could not be read"),
                format!("Make that file in `{repo}` readable; its rules are off until then"),
            )
        }
        "secret-scan-key-file" => whole("Fix the key file it names, then commit again"),
        "secret-scan-no-key" => whole("Give the guard a scanning key, then rebuild"),
        "secret-scan-failed" => whole("Check `ggshield` and `op`, then scan what was committed"),
        _ => match fixed_text(code) {
            Some((what, action)) => row(what, action),
            None => by_lead(message),
        },
    }
}

/// The codes whose row says nothing from the entry itself.
fn fixed_text(code: &str) -> Option<(&'static str, &'static str)> {
    Some(match code {
        "held-out-search-too-broad" => (
            "held-out-read: a search was too broad to check in time",
            "If it recurs, have agents search a narrower folder",
        ),
        "malformed-hook-input" => (
            "The guard could not read a hook's input",
            "Check the guard against Claude Code's current hook input",
        ),
        "subagent-stop-no-tree" => (
            "The done gate did not check `bin/check`: the tree hash could not be computed",
            "Check that `git add -A` works in the agent's repo",
        ),
        "subagent-stop-no-transcript" => (
            "The done gate checked only the working folder: the agent transcript could not be read",
            "Check the transcript path Claude Code gives the hook",
        ),
        "subagent-stop-worktree-gone" => (
            "The done gate did not check `bin/check`: the worktree was removed first",
            "Check that the work was merged or meant to be dropped",
        ),
        "subagent-stop-long-loop" => (
            "The done gate checked only the start of a long `for` loop",
            "If the loop wrote to a repo, run `bin/check` there",
        ),
        "subagent-stop-unknown-directory" => (
            "The done gate could not tell where a git write ran",
            "If it recurs, have agents spell the path in `git -C <path>`",
        ),
        "check-fast-not-started" => (
            "`bin/check-fast` did not check an edit: it did not start",
            "Check its first line and that its interpreter exists",
        ),
        "check-fast-timed-out" => (
            "`bin/check-fast` did not check an edit: it timed out",
            "Make it faster for the files it is given",
        ),
        "check-fast-killed" => (
            "`bin/check-fast` did not check an edit: a signal killed it",
            "Check for an out-of-memory kill or a crash in it",
        ),
        "check-fast-failed" => (
            "`bin/check-fast` did not check an edit: the guard could not follow its run",
            "Find the cause in the guard log",
        ),
        "memory-limit" => (
            "A check after an edit or the done-gate was skipped: the guard reached 256 MB",
            "If it recurs, find the oversized edit or transcript behind it",
        ),
        _ => return None,
    })
}
