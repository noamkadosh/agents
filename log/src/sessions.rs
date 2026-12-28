//! `agent-log sessions`: the sessions active since a point in time, one JSON object each, from
//! the transcripts joined to the desktop app's records by CLI session id.

use crate::transcript::{self, truthy};
use crate::{time, Error};
use serde::Serialize;
use serde_json::value::RawValue;
use serde_json::{Map, Value};
use std::collections::HashMap;
use std::path::{Component, Path, PathBuf};
use std::time::UNIX_EPOCH;

struct Options {
    since: i64,
    max_chars: usize,
    projects: PathBuf,
    app: PathBuf,
}

impl Options {
    fn parse(args: &[String]) -> Result<Self, Error> {
        let (mut since, mut max_chars, mut projects, mut app) = (None, 400, None, None);
        for pair in args.chunks(2) {
            match pair {
                [flag, value] if flag == "--since" => since = Some(value),
                [flag, value] if flag == "--max-chars" => {
                    max_chars = value.parse().map_err(|_| Error::Usage)?;
                }
                [flag, value] if flag == "--projects" => projects = Some(PathBuf::from(value)),
                [flag, value] if flag == "--app" => app = Some(PathBuf::from(value)),
                _ => return Err(Error::Usage),
            }
        }
        let folder = |given: Option<PathBuf>, default: &str| match given {
            Some(folder) => Ok(folder),
            None => crate::home().map(|home| home.join(default)),
        };
        Ok(Self {
            since: time::since(since.map_or("yesterday", String::as_str))?,
            max_chars,
            projects: folder(projects, ".claude/projects")?,
            app: folder(app, ".config/Claude/claude-code-sessions")?,
        })
    }
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct Session {
    #[serde(skip)]
    last: f64,
    app_id: Value,
    app_link: Option<String>,
    cli_session_id: String,
    current: Option<bool>,
    title: Value,
    archived: Value,
    cwd: Value,
    branch: Value,
    last_activity: String,
    user_turns: usize,
    app_status: Option<Map<String, Value>>,
    prs: Vec<Map<String, Value>>,
    first_user: Option<Box<RawValue>>,
    last_user: Option<Box<RawValue>>,
    last_assistant: Option<Box<RawValue>>,
    transcript: String,
}

#[derive(Default)]
struct Summary {
    cwd: Value,
    branch: Value,
    first_user: Option<String>,
    last_user: Option<String>,
    last_assistant: Option<String>,
    user_turns: usize,
    last_ts: i64,
}

fn summarize(file: &Path) -> std::io::Result<Summary> {
    let mut s = Summary::default();
    for entry in transcript::read(file)? {
        if truthy(&entry["cwd"]) {
            s.cwd = entry["cwd"].clone();
        }
        if truthy(&entry["gitBranch"]) {
            s.branch = entry["gitBranch"].clone();
        }
        if entry["type"] == "user" || entry["type"] == "assistant" {
            let ts = entry["timestamp"].as_str().and_then(time::parse_iso);
            s.last_ts = s.last_ts.max(ts.unwrap_or(0));
        }
        if let Some(text) = transcript::typed_text(&entry) {
            s.user_turns += 1;
            s.first_user.get_or_insert_with(|| text.clone());
            s.last_user = Some(text);
        }
        if let Some(text) = transcript::reply_text(&entry) {
            s.last_assistant = Some(text);
        }
    }
    Ok(s)
}

/// Files under `dir`, at most `depth` folders down, in name order. Symlinks are not followed.
fn walk(
    dir: &Path,
    depth: usize,
    matches: fn(&str) -> bool,
    out: &mut Vec<PathBuf>,
) -> std::io::Result<()> {
    if !dir.exists() {
        return Ok(());
    }
    let mut entries = std::fs::read_dir(dir)?.collect::<std::io::Result<Vec<_>>>()?;
    entries.sort_by_key(std::fs::DirEntry::file_name);
    for entry in entries {
        // The path is printed, so `--projects ./x` must give `x/…`.
        let path: PathBuf = dir
            .join(entry.file_name())
            .components()
            .filter(|c| *c != Component::CurDir)
            .collect();
        if entry.file_type()?.is_dir() {
            if depth > 0 {
                walk(&path, depth - 1, matches, out)?;
            }
        } else if matches(&entry.file_name().to_string_lossy()) {
            out.push(path);
        }
    }
    Ok(())
}

pub fn files(dir: &Path, depth: usize, matches: fn(&str) -> bool) -> std::io::Result<Vec<PathBuf>> {
    let mut out = Vec::new();
    walk(dir, depth, matches, &mut out)?;
    Ok(out)
}

pub fn is_record(name: &str) -> bool {
    name.starts_with("local_") && name.ends_with(".json")
}

pub fn is_transcript(name: &str) -> bool {
    name.ends_with(".jsonl")
}

pub fn read_record(path: &Path) -> Option<Value> {
    transcript::parse(&String::from_utf8_lossy(&std::fs::read(path).ok()?))
}

/// Every CLI session id an app record has had, so a resumed session still finds it.
pub fn by_cli_id(records: &[Value]) -> HashMap<&str, &Value> {
    let mut map = HashMap::new();
    for record in records {
        let prior = record["priorCliSessionIds"].as_array();
        let ids = std::iter::once(&record["cliSessionId"]).chain(prior.into_iter().flatten());
        for id in ids.filter_map(Value::as_str).filter(|id| !id.is_empty()) {
            map.insert(id, record);
        }
    }
    map
}

/// `from`'s values under new names; a key `from` lacks stays absent.
fn pick(from: &Value, keys: &[(&str, &str)]) -> Map<String, Value> {
    keys.iter()
        .filter_map(|(name, source)| Some(((*name).to_owned(), from.get(source)?.clone())))
        .collect()
}

/// One line of at most `max` UTF-16 units, as a JSON string.
fn clip(text: &str, max: usize) -> serde_json::Result<Box<RawValue>> {
    // U+FEFF counts as space and U+0085 does not, which the brief's output is fixed to.
    let space = |c: char| c == '\u{feff}' || (c.is_whitespace() && c != '\u{85}');
    let flat = text
        .split(space)
        .filter(|word| !word.is_empty())
        .collect::<Vec<_>>()
        .join(" ");
    let units: Vec<u16> = flat.encode_utf16().collect();
    if units.len() <= max {
        return RawValue::from_string(serde_json::to_string(&flat)?);
    }
    let mut kept = units.get(..max).unwrap_or(&units);
    // A cut through a surrogate pair leaves half of it, which only an escape can carry.
    let mut tail = String::new();
    if let Some((&half @ 0xD800..=0xDBFF, rest)) = kept.split_last() {
        kept = rest;
        tail = format!("\\u{half:04x}");
    }
    let mut json = serde_json::to_string(&String::from_utf16_lossy(kept))?;
    json.pop();
    json.push_str(&tail);
    json.push_str("…\"");
    RawValue::from_string(json)
}

fn session(
    file: &Path,
    cli_id: &str,
    mtime: f64,
    record: Option<&Value>,
    options: &Options,
) -> Result<Option<Session>, String> {
    let summary = summarize(file).map_err(|e| format!("{}: {e}", file.display()))?;
    let field = |key: &str| record.map_or(Value::Null, |r| r[key].clone());
    let app_last = record.and_then(|r| r["lastActivityAt"].as_f64());
    let mut last = app_last.unwrap_or(0.0).max(summary.last_ts as f64);
    if last == 0.0 {
        last = mtime;
    }
    if last < options.since as f64 {
        return Ok(None);
    }
    let clipped = |text: Option<String>| {
        text.map(|t| clip(&t, options.max_chars))
            .transpose()
            .map_err(|e| e.to_string())
    };
    Ok(Some(Session {
        last,
        app_id: field("sessionId"),
        app_link: record.map(|r| match r.get("sessionId") {
            Some(Value::String(id)) => format!("#{id}"),
            Some(other) => format!("#{other}"),
            None => "#undefined".to_owned(),
        }),
        cli_session_id: cli_id.to_owned(),
        current: record.map(|r| r["cliSessionId"] == cli_id),
        title: field("title"),
        archived: field("isArchived"),
        cwd: match summary.cwd {
            Value::Null => field("cwd"),
            cwd => cwd,
        },
        branch: summary.branch,
        last_activity: time::label(last.floor() as i64)?,
        user_turns: summary.user_turns,
        app_status: record
            .map(|r| &r["postTurnSummary"])
            .filter(|s| truthy(s))
            .map(|s| {
                pick(
                    s,
                    &[
                        ("category", "status_category"),
                        ("detail", "status_detail"),
                        ("needsAction", "needs_action"),
                    ],
                )
            }),
        prs: record
            .and_then(|r| r["prs"].as_array())
            .into_iter()
            .flatten()
            .map(|pr| {
                pick(
                    pr,
                    &[
                        ("repo", "repo"),
                        ("number", "prNumber"),
                        ("state", "state"),
                        ("own", "own"),
                    ],
                )
            })
            .collect(),
        first_user: clipped(summary.first_user)?,
        last_user: clipped(summary.last_user)?,
        last_assistant: clipped(summary.last_assistant)?,
        transcript: file.to_string_lossy().into_owned(),
    }))
}

fn modified(file: &Path) -> std::io::Result<f64> {
    let time = std::fs::metadata(file)?.modified()?;
    Ok(time
        .duration_since(UNIX_EPOCH)
        .map_or(0.0, |d| d.as_secs_f64() * 1000.0))
}

pub fn list(args: &[String]) -> Result<String, Error> {
    let options = Options::parse(args)?;
    let records: Vec<Value> = files(&options.app, 4, is_record)
        .map_err(|e| e.to_string())?
        .iter()
        .filter_map(|path| read_record(path))
        .filter(truthy)
        .collect();
    let by_cli = by_cli_id(&records);

    let mut sessions = Vec::new();
    for file in files(&options.projects, 1, is_transcript).map_err(|e| e.to_string())? {
        let mtime = modified(&file).map_err(|e| format!("{}: {e}", file.display()))?;
        if mtime < options.since as f64 {
            continue;
        }
        let name = file.file_name().unwrap_or_default().to_string_lossy();
        let id = name.strip_suffix(".jsonl").unwrap_or(&name);
        let record = by_cli.get(id);
        sessions.extend(session(&file, id, mtime, record.copied(), &options)?);
    }
    sessions.sort_by(|a, b| b.last.total_cmp(&a.last));

    let lines = sessions
        .iter()
        .map(serde_json::to_string)
        .collect::<serde_json::Result<Vec<_>>>()
        .map_err(|e| e.to_string())?;
    Ok(format!("[\n{}\n]\n", lines.join(",\n")))
}
