//! What the transcripts say about each session and subagent run active in the window.

use super::evals;
use crate::{sessions, time, transcript};
use serde::Deserialize;
use serde_json::value::RawValue;
use serde_json::Value;
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::time::UNIX_EPOCH;

/// The first Claude Code version seen to record `finished`; before it, its absence says nothing.
const RECORDS_FINISHED: [u32; 3] = [2, 1, 309];

#[derive(Default)]
pub struct Session {
    pub title: Option<String>,
    /// The last record of the session or of any of its subagents.
    pub last: i64,
    /// Known only of a session with a `cost-state`, with when that total started counting.
    pub cost: Option<(f64, Option<u64>)>,
    pub error: Option<ApiError>,
    pub eval: bool,
}

pub struct ApiError {
    pub at: i64,
    /// The record's own id, which a fork's copy of it keeps.
    pub id: String,
    pub code: String,
}

pub struct Subagent {
    pub session: String,
    pub agent_type: Option<String>,
    pub last: i64,
    pub turns: usize,
    /// It never finished, on a version that would have said so, and nobody stopped it.
    pub stopped: bool,
    pub eval: bool,
}

#[derive(Default)]
pub struct Runs {
    pub sessions: HashMap<String, Session>,
    pub subagents: Vec<Subagent>,
    pub unreadable: Vec<String>,
}

/// The fields of one record; the rest of its line is skipped, not built.
#[derive(Deserialize)]
struct Record<'a> {
    #[serde(rename = "type")]
    kind: Option<String>,
    timestamp: Option<Value>,
    uuid: Option<String>,
    cwd: Option<String>,
    version: Option<String>,
    #[serde(rename = "isApiErrorMessage")]
    api_error: Option<bool>,
    error: Option<Value>,
    #[serde(borrow)]
    message: Option<&'a RawValue>,
}

#[derive(Deserialize)]
struct Reply {
    id: Option<String>,
    model: Option<String>,
}

#[derive(Default)]
struct Read {
    session: Session,
    cwd: Option<PathBuf>,
    version: Option<String>,
    /// One turn per reply, however many records it was written as.
    replies: HashSet<String>,
}

impl Read {
    fn take(&mut self, line: &str) {
        if ["\"cost-state\"", "\"custom-title\"", "\"ai-title\""]
            .iter()
            .any(|mark| line.contains(mark))
        {
            if let Some(entry) = transcript::parse(line) {
                self.note(&entry);
            }
        }
        let Ok(record) = serde_json::from_str::<Record>(line) else {
            return;
        };
        self.cwd = self.cwd.take().or(record.cwd.map(PathBuf::from));
        self.version = record.version.or(self.version.take());
        let at = record
            .timestamp
            .as_ref()
            .and_then(Value::as_str)
            .and_then(time::parse_iso);
        self.session.last = self.session.last.max(at.unwrap_or(0));
        if record.kind.as_deref() != Some("assistant") {
            return;
        }
        let reply = record
            .message
            .and_then(|m| serde_json::from_str::<Reply>(m.get()).ok());
        let synthetic = reply
            .as_ref()
            .is_some_and(|r| r.model.as_deref() == Some("<synthetic>"));
        if record.api_error == Some(true) {
            let code = record.error.as_ref().and_then(Value::as_str);
            self.session.error = at.map(|at| ApiError {
                at,
                id: record.uuid.unwrap_or_default(),
                code: code.unwrap_or("unknown").to_owned(),
            });
        } else if !synthetic {
            self.session.error = None;
            self.replies.extend(reply.and_then(|r| r.id));
        }
    }

    fn note(&mut self, entry: &Value) {
        let text = |key: &str| entry[key].as_str().map(str::to_owned);
        match entry["type"].as_str() {
            Some("custom-title") => self.session.title = text("customTitle"),
            Some("ai-title") if self.session.title.is_none() => {
                self.session.title = text("aiTitle");
            }
            Some("cost-state") => {
                // As the scorecard does: the largest total it recorded.
                if let Some(usd) = entry["totalCostUSD"].as_f64() {
                    if self.session.cost.is_none_or(|(most, _)| usd > most) {
                        self.session.cost = Some((usd, entry["startTime"].as_u64()));
                    }
                }
            }
            _ => {}
        }
    }
}

fn read(path: &Path, runs: &Path) -> std::io::Result<Read> {
    let mut read = Read::default();
    transcript::each_line(path, |line| read.take(line))?;
    read.session.eval = evals::in_runs(read.cwd.as_deref(), runs);
    Ok(read)
}

fn modified_since(path: &Path, since: i64) -> bool {
    // One that can't be checked is read, so its error is reported.
    std::fs::metadata(path)
        .and_then(|m| m.modified())
        .ok()
        .and_then(|at| at.duration_since(UNIX_EPOCH).ok())
        .is_none_or(|at| i128::from(since) <= at.as_millis() as i128)
}

fn is_subagent(name: &str) -> bool {
    name.starts_with("agent-") && sessions::is_transcript(name)
}

fn records_finished(version: Option<&str>) -> bool {
    version.is_some_and(|v| {
        let parts: Vec<u32> = v.split('.').map_while(|part| part.parse().ok()).collect();
        parts.as_slice() >= RECORDS_FINISHED.as_slice()
    })
}

/// The session whose folder holds this subagent transcript.
fn session_of(path: &Path) -> Option<&Path> {
    let folder = path.parent()?;
    folder
        .file_name()
        .filter(|name| *name == "subagents")
        .and_then(|_| folder.parent())
}

fn stem(path: &Path) -> Option<String> {
    Some(path.file_stem()?.to_str()?.to_owned())
}

/// Reads every transcript written since `since`, and the sessions of those subagents. `evals` are
/// the recorded eval sessions.
pub fn scan(projects: &Path, since: i64, evals: &HashSet<String>) -> Result<Runs, String> {
    let fail = |e: std::io::Error| format!("{}: {e}", projects.display());
    std::fs::metadata(projects).map_err(fail)?;
    let runs = evals::runs_folder()?;
    let mut found = Runs::default();

    let subagents: Vec<PathBuf> = sessions::files(projects, 3, is_subagent)
        .map_err(fail)?
        .into_iter()
        .filter(|path| session_of(path).is_some() && modified_since(path, since))
        .collect();
    let parents: HashSet<PathBuf> = subagents
        .iter()
        .filter_map(|path| session_of(path))
        .map(|folder| folder.with_extension("jsonl"))
        .collect();
    for path in sessions::files(projects, 1, sessions::is_transcript).map_err(fail)? {
        if !(modified_since(&path, since) || parents.contains(&path)) {
            continue;
        }
        let Some(id) = stem(&path) else { continue };
        match read(&path, &runs) {
            Ok(mut read) => {
                read.session.eval |= evals.contains(&id);
                found.sessions.insert(id, read.session);
            }
            Err(e) => found.unreadable.push(format!("{}: {e}", path.display())),
        }
    }

    for path in subagents {
        let Some(id) = session_of(&path)
            .and_then(Path::file_name)
            .and_then(|name| name.to_str())
        else {
            continue;
        };
        let read = match read(&path, &runs) {
            Ok(read) => read,
            Err(e) => {
                found.unreadable.push(format!("{}: {e}", path.display()));
                continue;
            }
        };
        let meta_path = path.with_extension("meta.json");
        let meta = std::fs::read_to_string(&meta_path)
            .ok()
            .and_then(|text| transcript::parse(&text));
        if meta.is_none() {
            found
                .unreadable
                .push(format!("{}: missing or malformed", meta_path.display()));
        }
        let session = found.sessions.entry(id.to_owned()).or_default();
        session.last = session.last.max(read.session.last);
        // Its own transcript may be gone or unread.
        session.eval |= evals.contains(id);
        found.subagents.push(Subagent {
            session: id.to_owned(),
            agent_type: meta
                .as_ref()
                .and_then(|m| m["agentType"].as_str().map(str::to_owned)),
            last: read.session.last,
            turns: read.replies.len(),
            stopped: meta.is_some_and(|m| {
                !transcript::truthy(&m["finished"])
                    && !transcript::truthy(&m["stoppedByUser"])
                    && records_finished(read.version.as_deref())
            }),
            eval: read.session.eval || session.eval,
        });
    }
    Ok(found)
}
