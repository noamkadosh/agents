//! `--finish`: each past developer or debugger run through both builds' done-gate. It judges
//! the repos as they are today, so a difference between the builds means something and a lone
//! answer does not. The check only reads git; it never runs `bin/check`.
use std::collections::BTreeMap;
use std::io::Write;
use std::path::{Path, PathBuf};

use serde_json::{json, Value};

use super::replay::{Replay, FAILED};
use super::{exit_code, failures, records, shown, transcripts};

/// The agent types whose definitions wire the done-gate.
pub const AGENTS: [&str; 2] = ["developer", "debugger"];

struct Run {
    transcript: PathBuf,
    agent: String,
    cwd: PathBuf,
}

/// Replays and reports, giving the exit code.
pub fn compare(agent: Option<&str>, replay: &Replay) -> Result<i32, String> {
    let (runs, skipped) = past_runs(&replay.inputs, agent)?;
    if runs.is_empty() {
        return Err(match skipped {
            0 => "no developer or debugger transcripts found".into(),
            n => format!("nothing to replay: {n} runs skipped, their folders are gone"),
        });
    }
    let answers = replay.each(&runs, |run, side, files| {
        let event = json!({
            "hook_event_name": "SubagentStop",
            "agent_type": run.agent,
            // A second stop always passes, so only the first says anything.
            "stop_hook_active": false,
            "cwd": run.cwd,
            "agent_transcript_path": run.transcript,
        });
        replay
            .hook(side, "subagent-stop", &event, files, None)
            .and_then(|out| answer(&out))
            .unwrap_or_else(|failed| failed)
    });
    Ok(report(&runs, &answers, skipped))
}

/// The runs to replay, and how many were left out because their folder is gone.
fn past_runs(inputs: &[PathBuf], only: Option<&str>) -> Result<(Vec<Run>, usize), String> {
    let (mut runs, mut skipped) = (Vec::new(), 0);
    for file in transcripts(inputs)? {
        let Some(agent) = agent_type(&file) else {
            continue;
        };
        if !AGENTS.contains(&agent.as_str()) || only.is_some_and(|only| only != agent) {
            continue;
        }
        // Where the run was when it stopped.
        let mut cwd = None;
        records(&file, |record| {
            if let Some(dir) = record["cwd"].as_str() {
                cwd = Some(PathBuf::from(dir));
            }
        });
        match cwd.filter(|dir| dir.is_dir()) {
            Some(cwd) => runs.push(Run {
                // The build reads it from its own process.
                transcript: std::path::absolute(&file)
                    .map_err(|e| format!("{}: {e}", file.display()))?,
                agent,
                cwd,
            }),
            None => skipped += 1,
        }
    }
    Ok((runs, skipped))
}

/// The type Claude Code records beside a subagent's transcript; none for a main session.
fn agent_type(transcript: &Path) -> Option<String> {
    let meta = std::fs::read_to_string(transcript.with_extension("meta.json")).ok()?;
    let meta: Value = serde_json::from_str(&meta).ok()?;
    meta["agentType"].as_str().map(String::from)
}

/// `allow`, or `block` with the repos the refusal names. A reason worded otherwise stands whole,
/// so a build that rewords it is compared all the same.
fn answer(out: &str) -> Result<String, String> {
    if out.is_empty() {
        return Ok("allow".into());
    }
    let value: Value = serde_json::from_str(out).map_err(|_| FAILED)?;
    let reason = value["reason"]
        .as_str()
        .filter(|_| value["decision"] == "block")
        .ok_or(FAILED)?;
    let repos = reason
        .strip_prefix("bin/check has not passed on the current tree of ")
        .and_then(|rest| rest.split_once(". Run "))
        .map(|(repos, _)| repos.strip_prefix("each of these: ").unwrap_or(repos));
    Ok(format!("block {}", repos.unwrap_or(reason)))
}

fn report(runs: &[Run], answers: &[[String; 2]], skipped: usize) -> i32 {
    let failures = failures(answers);
    let mut changes: BTreeMap<String, Vec<&Path>> = BTreeMap::new();
    for (run, [old, new]) in runs.iter().zip(answers) {
        if old != new {
            changes
                .entry(format!("{old} → {new}"))
                .or_default()
                .push(&run.transcript);
        }
    }
    let changed: usize = changes.values().map(Vec::len).sum();
    // Written, not printed: a reader that stops early (`head`) must not panic the report.
    let mut out = std::io::stdout().lock();
    for (transition, transcripts) in &changes {
        for transcript in transcripts {
            let line = format!("{transition}  {}", transcript.display());
            let _ = writeln!(out, "{}", shown(&line, usize::MAX));
        }
    }
    let _ = writeln!(
        out,
        "{} runs compared, {changed} changed, {skipped} skipped (folder gone); \
        failures: old {}, new {}",
        runs.len(),
        failures[0],
        failures[1]
    );
    exit_code(failures, runs.len(), changed)
}
