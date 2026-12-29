//! The append-only decision log, `$XDG_STATE_HOME/agent-guard/blocks.jsonl`.
use std::collections::hash_map::RandomState;
use std::fs::OpenOptions;
use std::hash::{BuildHasher, Hasher};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use serde_json::{json, Value};

use crate::call::Call;
use crate::cap;
use crate::verdict::{Decision, Verdict};

/// Unit tests run inside this process, so only the build can keep them off the real log.
/// Integration tests run the normal binary with their own `XDG_STATE_HOME`.
#[cfg(test)]
fn log_path() -> Option<PathBuf> {
    let dir = format!("agent-guard-unit-{}", std::process::id());
    Some(std::env::temp_dir().join(dir).join("blocks.jsonl"))
}

#[cfg(not(test))]
fn log_path() -> Option<PathBuf> {
    let xdg = std::env::var_os("XDG_STATE_HOME").map(PathBuf::from);
    let state = match xdg.filter(|dir| dir.is_absolute()) {
        Some(dir) => dir,
        None => PathBuf::from(std::env::var_os("HOME")?).join(".local/state"),
    };
    Some(state.join("agent-guard/blocks.jsonl"))
}

/// Logging must never break a tool call, so failures are swallowed.
fn append(entry: Value) {
    let Some(path) = log_path() else { return };
    let _ = std::fs::create_dir_all(path.parent().unwrap_or(Path::new(".")));
    if let Ok(mut file) = OpenOptions::new().create(true).append(true).open(path) {
        // One write per line: parallel hooks append here, and `writeln!` on the file would
        // write a line in pieces that interleave with theirs.
        let _ = file.write_all(format!("{entry}\n").as_bytes());
    }
}

/// Every parseable entry, oldest first. A missing log or a corrupt line is skipped.
pub fn read_all() -> Vec<Value> {
    let Some(path) = log_path() else {
        return Vec::new();
    };
    std::fs::read_to_string(path)
        .unwrap_or_default()
        .lines()
        .filter_map(|line| serde_json::from_str(line).ok())
        .collect()
}

pub fn error(message: &str) {
    append(json!({ "ts": now(), "kind": "error", "message": message }));
}

/// An error that `agent-log` tells apart by `code`, which stays when the message is reworded.
pub fn error_coded(code: &str, message: &str) {
    append(json!({ "ts": now(), "kind": "error", "code": code, "message": message }));
}

pub fn rule_panicked(rule: &str) {
    append(json!({
        "ts": now(),
        "kind": "error",
        "rule": rule,
        "message": format!("rule {rule} panicked"),
    }));
}

/// A warning that `agent-log` tells apart by `code`, which stays when the message is reworded.
pub fn warn_coded(code: &str, message: &str) {
    append(json!({ "ts": now(), "kind": "warn", "code": code, "message": message }));
}

pub fn repo_config_unreadable(repo: &Path, file: &Path, cause: &std::io::Error) {
    append(json!({
        "ts": now(),
        "kind": "warn",
        "code": "repo-config-unreadable",
        "repo": repo,
        "message": format!("repo rules: cannot read {}: {cause}", file.display()),
    }));
}

pub fn false_positive(id: &str, note: &str) {
    append(json!({ "ts": now(), "kind": "fp", "ref": id, "note": note }));
}

/// Closes the false positives of the rule's blocks logged before this line, whenever they are
/// marked.
pub fn fixed(rule: &str) {
    append(json!({ "ts": now(), "kind": "fixed", "rule": rule }));
}

/// What a block's log entry says about the call.
pub struct Context {
    session_id: Option<String>,
    agent_id: Option<String>,
    agent_type: Option<String>,
    cwd: PathBuf,
    tool: String,
}

impl Context {
    pub fn of(call: &Call) -> Self {
        Self {
            session_id: call.session_id.clone(),
            agent_id: call.agent_id.clone(),
            agent_type: call.agent_type.clone(),
            cwd: call.cwd.clone(),
            tool: call.tool_name.clone(),
        }
    }
}

pub fn record_and_render(call: &Call, verdict: &Verdict) -> String {
    record(verdict, Some(&Context::of(call)), &subject(call))
}

/// Logs the decision and returns the hook's JSON output, whose reason ends in the block id.
pub fn record(verdict: &Verdict, call: Option<&Context>, subject: &str) -> String {
    let id = block_id();
    append(json!({
        "ts": now(),
        "id": id,
        "rule": verdict.rule,
        "decision": verdict.decision.as_str(),
        "session_id": call.and_then(|c| c.session_id.as_deref()),
        "agent_id": call.and_then(|c| c.agent_id.as_deref()),
        "agent_type": call.and_then(|c| c.agent_type.as_deref()),
        "repo": call.map(|c| repo_of(&c.cwd)),
        "tool": call.map(|c| c.tool.as_str()),
        "subject": subject,
    }));
    let user_override = if verdict.user_override {
        " If the user wants it anyway, give them the exact command to run in their own terminal."
    } else {
        ""
    };
    let advice = match verdict.decision {
        Decision::Deny if verdict.unanswerable => {
            format!("If this denial is wrong, run `agent-guard fp {id}` and tell your caller.")
        }
        // Its reason asks for the call in another form.
        Decision::Deny if verdict.rule == cap::RULE => {
            format!("If this denial is wrong, run `agent-guard fp {id}` and ask the user.")
        }
        Decision::Deny => format!(
            "Don't retry in another form; if this denial is wrong, run `agent-guard fp {id}` and ask the user.{user_override}"
        ),
        Decision::Ask => format!("if this is wrong, run `agent-guard fp {id}`"),
    };
    let question = verdict
        .question
        .map(|q| format!(" {q}"))
        .unwrap_or_default();
    json!({
        "hookSpecificOutput": {
            "hookEventName": "PreToolUse",
            "permissionDecision": verdict.decision.as_str(),
            "permissionDecisionReason": format!(
                "{}{question} [agent-guard {}: block {id}; {advice}]",
                verdict.reason, verdict.rule
            ),
        }
    })
    .to_string()
}

/// Bash commands are logged as the normalised segments, so an env prefix such as
/// `GH_TOKEN=… gh pr create` never reaches the log.
fn subject(call: &Call) -> String {
    if call.tool_name == "Bash" {
        let segments = call.segments();
        if !segments.is_empty() {
            return segments
                .iter()
                .map(|s| s.text())
                .collect::<Vec<_>>()
                .join(" ; ");
        }
    }
    call.subject()
}

fn block_id() -> String {
    let mut hasher = RandomState::new().build_hasher();
    hasher.write_u128(
        SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_or(0, |d| d.as_nanos()),
    );
    hasher.write_u32(std::process::id());
    format!("{:08x}", hasher.finish() as u32)
}

/// The nearest ancestor holding `.git`, found by walking up: no git process on the hot path.
fn repo_of(cwd: &Path) -> String {
    cwd.ancestors()
        .find(|dir| dir.join(".git").exists())
        .unwrap_or(cwd)
        .display()
        .to_string()
}

fn now() -> String {
    let secs = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_secs());
    let (days, rem) = ((secs / 86400) as i64, secs % 86400);
    // Civil-from-days (Howard Hinnant), to avoid a date crate for one timestamp.
    let z = days + 719468;
    let era = z.div_euclid(146097);
    let doe = z.rem_euclid(146097);
    let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = doy - (153 * mp + 2) / 5 + 1;
    let month = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = yoe + era * 400 + i64::from(month <= 2);
    format!(
        "{year:04}-{month:02}-{day:02}T{:02}:{:02}:{:02}Z",
        rem / 3600,
        rem % 3600 / 60,
        rem % 60
    )
}
