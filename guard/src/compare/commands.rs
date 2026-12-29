//! The default mode: each distinct Bash command of the transcripts through both builds' pre-call
//! check.
use std::collections::{BTreeMap, HashSet};
use std::ffi::OsString;
use std::fs::Permissions;
use std::io::Write;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};

use regex::Regex;
use serde_json::{json, Value};

use crate::rules::toplevel_and_branch;

use super::replay::{Replay, FAILED};
use super::{exit_code, failures, records, shown, transcripts};

const SHOWN_CHARS: usize = 160;

pub struct Bash {
    /// Old, then new, as the builds are.
    pub sides: [Side; 2],
    pub agent: Option<String>,
    pub full: bool,
    pub same: Option<Regex>,
}

/// What one build is replayed against.
pub struct Side {
    cwd: PathBuf,
    /// What its `planner gate` answers.
    plans: String,
}

pub fn side(cwd: &Path, plan: &str) -> Result<Side, String> {
    let cwd = cwd
        .canonicalize()
        .map_err(|e| format!("{}: {e}", cwd.display()))?;
    let (stage, may_publish) = match plan {
        "none" => return Ok(Side::new(cwd, &json!([]))),
        "pending" => ("review", false),
        "approved" => ("publishing", true),
        other => {
            return Err(format!(
                "--plan takes none, pending or approved, not {other}"
            ))
        }
    };
    // A plan without a branch of its own would hold every branch, so a detached HEAD won't do.
    let (repo, branch) = toplevel_and_branch(&cwd)
        .filter(|(_, branch)| branch != "HEAD")
        .ok_or(format!(
            "--plan {plan}: {} has no git branch checked out",
            cwd.display()
        ))?;
    let listed = json!([{
        "id": "compare", "repo": repo, "branch": branch, "stage": stage,
        "blocked_from": null, "gate": false, "may_publish": may_publish,
    }]);
    Ok(Side::new(cwd, &listed))
}

impl Side {
    fn new(cwd: PathBuf, plans: &Value) -> Self {
        let plans = format!(r#"{{"schema":"local-gate.v1","plans":{plans}}}"#);
        Self { cwd, plans }
    }
}

/// Judges and reports, giving the exit code.
pub fn compare(bash: &Bash, replay: &Replay) -> Result<i32, String> {
    let commands = distinct(&replay.inputs)?;
    if commands.is_empty() {
        return Err("no Bash commands found".into());
    }
    // Written before any worker forks, or a build could fail to exec it (`ETXTBSY`).
    let [old, new] = &bash.sides;
    let paths = [
        stub_planner(&replay.temp.join("old"), &old.plans)?,
        stub_planner(&replay.temp.join("new"), &new.plans)?,
    ];
    let verdicts = replay.each(&commands, |command, side, files| {
        let event = json!({
            "tool_name": "Bash",
            "tool_input": {"command": command},
            "cwd": bash.sides[side].cwd,
            "session_id": "compare",
            "agent_type": bash.agent,
            // The guard takes a call for a subagent's by its id, not its type.
            "agent_id": bash.agent.as_ref().map(|_| "compare"),
        });
        replay
            .hook(side, "pre-tool-use", &event, files, Some(&paths[side]))
            .and_then(|out| verdict(&out))
            .unwrap_or_else(|failed| failed)
    });
    Ok(report(bash, &commands, &verdicts))
}

/// `allow`, `deny <rule>` or `ask <rule>`: the block id in the reason differs on every run.
fn verdict(out: &str) -> Result<String, String> {
    if out.is_empty() {
        return Ok("allow".into());
    }
    parse(out).ok_or_else(|| FAILED.into())
}

fn parse(out: &str) -> Option<String> {
    let value: Value = serde_json::from_str(out).ok()?;
    let output = &value["hookSpecificOutput"];
    let decision = output["permissionDecision"].as_str()?;
    let reason = output["permissionDecisionReason"].as_str()?;
    let rule = reason.rsplit_once("[agent-guard ")?.1;
    Some(format!("{decision} {}", rule.split_once(": block ")?.0))
}

/// A replayed build's PATH: ahead of the real one, a `planner` in `bin` that answers `plans`, so
/// a verdict never depends on the live ones.
fn stub_planner(bin: &Path, plans: &str) -> Result<OsString, String> {
    let planner = bin.join("planner");
    std::fs::create_dir(bin)
        .and_then(|()| std::fs::write(bin.join("planner.json"), plans))
        .and_then(|()| std::fs::write(&planner, "#!/bin/sh\nexec cat \"$0.json\"\n"))
        .and_then(|()| std::fs::set_permissions(&planner, Permissions::from_mode(0o700)))
        .map_err(|e| format!("{}: {e}", planner.display()))?;
    let host = std::env::var_os("PATH").unwrap_or_default();
    std::env::join_paths(std::iter::once(bin.to_path_buf()).chain(std::env::split_paths(&host)))
        .map_err(|e| e.to_string())
}

/// The distinct Bash commands of the transcripts, in the order first seen.
fn distinct(inputs: &[PathBuf]) -> Result<Vec<String>, String> {
    let (mut seen, mut commands) = (HashSet::new(), Vec::new());
    for file in transcripts(inputs)? {
        records(&file, |event| {
            let content = event["message"]["content"].as_array();
            for item in content
                .filter(|_| event["type"] == "assistant")
                .into_iter()
                .flatten()
            {
                if item["type"] == "tool_use" && item["name"] == "Bash" {
                    if let Some(command) = item["input"]["command"].as_str() {
                        if seen.insert(command.to_string()) {
                            commands.push(command.to_string());
                        }
                    }
                }
            }
        });
    }
    Ok(commands)
}

fn report(bash: &Bash, commands: &[String], verdicts: &[[String; 2]]) -> i32 {
    let failures = failures(verdicts);
    let mut changes: BTreeMap<String, Vec<&str>> = BTreeMap::new();
    let mut same = Vec::new();
    for (command, [old, new]) in commands.iter().zip(verdicts) {
        if old != new {
            changes
                .entry(format!("{old} → {new}"))
                .or_default()
                .push(command);
        } else if bash.same.as_ref().is_some_and(|p| p.is_match(command)) {
            same.push((old, command));
        }
    }
    let changed: usize = changes.values().map(Vec::len).sum();
    // Written, not printed: a reader that stops early (`head`) must not panic the report.
    let mut out = std::io::stdout().lock();
    let limit = if bash.full { usize::MAX } else { SHOWN_CHARS };
    if bash.same.is_some() {
        for (verdict, command) in same {
            let _ = writeln!(out, "same {verdict}  {}", shown(command, limit));
        }
    } else {
        for (transition, commands) in &changes {
            for command in commands {
                let _ = writeln!(out, "{transition}  {}", shown(command, limit));
            }
        }
    }
    let _ = writeln!(
        out,
        "{} commands compared, {changed} changed; failures: old {}, new {}",
        commands.len(),
        failures[0],
        failures[1]
    );
    exit_code(failures, commands.len(), changed)
}
