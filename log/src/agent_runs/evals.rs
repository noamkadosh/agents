//! Telling eval sessions apart, whose rows would only be noise.

use crate::{sessions, state_home, transcript};
use serde_json::Value;
use std::collections::{HashMap, HashSet};
use std::io::ErrorKind;
use std::path::{Path, PathBuf};

/// The session ids the eval runner listed as it started them (`evals/claude.mjs`).
pub fn recorded() -> Result<HashSet<String>, String> {
    let file = state_home()?.join("agent-log/eval-sessions");
    match std::fs::read_to_string(&file) {
        Ok(text) => Ok(text.lines().map(str::to_owned).collect()),
        Err(e) if e.kind() == ErrorKind::NotFound => Ok(HashSet::new()),
        Err(e) => Err(format!("{}: {e}", file.display())),
    }
}

/// Removes the guard log blocks of eval sessions. Warnings and crashes name no session, and an
/// unrecorded session whose transcript is gone can't be told apart, so both stay.
pub fn drop_blocks(
    entries: &mut Vec<Value>,
    recorded: &HashSet<String>,
    projects: &Path,
) -> std::io::Result<()> {
    let of = |entry: &Value, ids: &HashSet<String>| {
        entry["session_id"]
            .as_str()
            .is_some_and(|id| ids.contains(id))
    };
    entries.retain(|e| !of(e, recorded));
    let transcripts: HashMap<String, PathBuf> =
        sessions::files(projects, 1, sessions::is_transcript)?
            .into_iter()
            .filter_map(|path| Some((path.file_stem()?.to_str()?.to_owned(), path)))
            .collect();
    let runs = runs_folder().map_err(std::io::Error::other)?;
    let logged: HashSet<&str> = entries
        .iter()
        .filter_map(|e| e["session_id"].as_str())
        .collect();
    let mut evals = HashSet::new();
    for id in logged {
        if let Some(path) = transcripts.get(id) {
            if started_in(path, &runs)? {
                evals.insert(id.to_owned());
            }
        }
    }
    entries.retain(|e| !of(e, &evals));
    Ok(())
}

pub fn runs_folder() -> Result<PathBuf, String> {
    Ok(crate::home()?.join(".local/share/feature-development"))
}

/// Sessions of a `feature-development` run folder count as evals too.
pub fn in_runs(cwd: Option<&Path>, runs: &Path) -> bool {
    cwd.is_some_and(|c| c.starts_with(runs))
}

fn started_in(transcript: &Path, runs: &Path) -> std::io::Result<bool> {
    let mut cwd = None;
    transcript::each_line(transcript, |line| {
        if cwd.is_none() {
            cwd = transcript::parse(line).and_then(|e| e["cwd"].as_str().map(PathBuf::from));
        }
    })?;
    Ok(in_runs(cwd.as_deref(), runs))
}
