//! `agent-log agent-runs`: what needs fixing in the agent setup, as finished rows the daily brief
//! copies, and the sources that could not be read.

mod briefs;
mod evals;
mod guard;
mod runs;
mod transcripts;

use crate::candidates::{self, Candidate};
use crate::{http, printable, sessions, state_home, time, transcript, Error};
use serde::Serialize;
use serde_json::Value;
use std::collections::HashSet;
use std::path::{Path, PathBuf};
use transcripts::Runs;

pub const USAGE: &str =
    "usage: agent-log agent-runs [--since <when>] [--guard-log <file>] [--projects <dir>] [--app <dir>]";

/// The order rows print in. The chat brief shows the first five, so a check that did not run
/// leads and false positives, which stay until fixed, come last.
const ORDER: [&str; 6] = [
    "check-skipped",
    "missed-brief",
    "stopped-run",
    "repeated-denial",
    "outlier-run",
    "false-positive",
];

struct Options {
    since: i64,
    guard_log: PathBuf,
    projects: PathBuf,
    app: PathBuf,
}

impl Options {
    fn parse(args: &[String]) -> Result<Self, Error> {
        let (mut since, mut guard_log, mut projects, mut app) = (None, None, None, None);
        for pair in args.chunks(2) {
            match pair {
                [flag, value] if flag == "--since" => since = Some(value),
                [flag, value] if flag == "--guard-log" => guard_log = Some(PathBuf::from(value)),
                [flag, value] if flag == "--projects" => projects = Some(PathBuf::from(value)),
                [flag, value] if flag == "--app" => app = Some(PathBuf::from(value)),
                _ => return Err(Error::Usage),
            }
        }
        Ok(Self {
            since: time::since(since.map_or("yesterday", String::as_str))?,
            guard_log: match guard_log {
                Some(file) => file,
                None => state_home()?.join("agent-guard/blocks.jsonl"),
            },
            projects: match projects {
                Some(dir) => dir,
                None => crate::home()?.join(".claude/projects"),
            },
            app: match app {
                Some(dir) => dir,
                None => crate::home()?.join(".config/Claude/claude-code-sessions"),
            },
        })
    }
}

#[derive(Serialize)]
struct Row {
    kind: &'static str,
    what: String,
    action: String,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct Report {
    /// Absent when there are none and a source for them went unread, so the brief doesn't call
    /// that "Nothing to fix".
    #[serde(skip_serializing_if = "Option::is_none")]
    agent_runs: Option<Vec<Row>>,
    unreadable: Vec<String>,
    /// Absent when the candidates log can't be read, so the brief doesn't call that empty.
    #[serde(skip_serializing_if = "Option::is_none")]
    candidates: Option<Vec<Candidate>>,
}

/// The rows, and whether a source for them went unread.
#[derive(Default)]
struct Found {
    rows: Vec<Row>,
    unreadable: Vec<String>,
    partial: bool,
}

impl Found {
    fn unread(&mut self, gap: String) {
        self.partial = true;
        self.unreadable.push(gap);
    }
}

fn guard_rows(options: &Options, evals: &HashSet<String>, found: &mut Found) -> Result<(), Error> {
    let text = match std::fs::read_to_string(&options.guard_log) {
        Ok(text) => text,
        Err(e) => {
            found.unread(format!("guard log: {}: {e}", options.guard_log.display()));
            return Ok(());
        }
    };
    let mut entries: Vec<Value> = Vec::new();
    // A line torn before the window began would otherwise show in every later brief.
    let (mut in_window, mut broken, mut torn) = (false, 0, 0);
    for line in text.lines().filter(|line| !line.trim().is_empty()) {
        match transcript::parse(line) {
            Some(entry) => {
                let at = entry["ts"].as_str().and_then(time::parse_iso);
                in_window |= at.is_some_and(|at| at >= options.since);
                entries.push(entry);
            }
            None => {
                torn += 1;
                broken += usize::from(in_window);
            }
        }
    }
    if entries.is_empty() {
        broken = torn;
    }
    if broken > 0 {
        let lines = if broken == 1 { "line" } else { "lines" };
        found.unread(format!("guard log: {broken} {lines} unread"));
    }
    if let Err(e) = evals::drop_blocks(&mut entries, evals, &options.projects) {
        found.unread(format!("session transcripts, so eval runs may show: {e}"));
    }
    found.rows.extend(guard::rows(&entries, options.since)?);
    Ok(())
}

pub fn run(args: &[String]) -> Result<String, Error> {
    let options = Options::parse(args)?;
    let mut found = Found::default();
    let evals = evals::recorded().unwrap_or_else(|e| {
        found.unread(format!("eval sessions record, so eval runs may show: {e}"));
        HashSet::new()
    });
    guard_rows(&options, &evals, &mut found)?;
    run_rows(&options, &evals, &mut found)?;
    let url = http::api_url();
    match briefs::missed(url.as_deref(), options.since) {
        Ok(row) => found.rows.extend(row),
        Err(e) => found.unread(format!("saved briefs: {e}")),
    }
    let open = candidates::open(url.as_deref());
    found.unreadable.extend(open.unreadable);
    found
        .rows
        .sort_by_key(|row| ORDER.iter().position(|kind| *kind == row.kind));
    for row in &mut found.rows {
        row.what = printable(&row.what);
        row.action = printable(&row.action);
    }
    for gap in &mut found.unreadable {
        *gap = printable(gap);
    }
    let report = Report {
        agent_runs: (!found.rows.is_empty() || !found.partial).then_some(found.rows),
        unreadable: found.unreadable,
        candidates: open.candidates,
    };
    let out = serde_json::to_string_pretty(&report).map_err(|e| e.to_string())?;
    Ok(out + "\n")
}

/// The app's title is what the user sees, so it wins over the transcript's own.
fn app_titles(runs: &mut Runs, app: &Path) -> std::io::Result<()> {
    let records: Vec<Value> = sessions::files(app, 4, sessions::is_record)?
        .iter()
        .filter_map(|path| sessions::read_record(path))
        .collect();
    let records = sessions::by_cli_id(&records);
    for (id, session) in &mut runs.sessions {
        if let Some(title) = records.get(id.as_str()).and_then(|r| r["title"].as_str()) {
            session.title = Some(title.to_owned());
        }
    }
    Ok(())
}

fn run_rows(options: &Options, evals: &HashSet<String>, found: &mut Found) -> Result<(), Error> {
    let mut runs = match transcripts::scan(&options.projects, options.since, evals) {
        Ok(runs) => runs,
        Err(e) => {
            found.unread(format!("session transcripts: {e}"));
            return Ok(());
        }
    };
    // A title only names a row, so none is missing without it.
    if let Err(e) = app_titles(&mut runs, &options.app) {
        found.unreadable.push(format!("session titles: {e}"));
    }
    // One entry, however many there are.
    if let Some(first) = runs.unreadable.first() {
        found.unread(format!(
            "session transcripts: {} unread, such as {first}",
            runs.unreadable.len()
        ));
    }
    let now = time::now();
    found.rows.extend(runs::stopped(&runs, options.since, now)?);
    found.rows.extend(runs::outliers(&runs, options.since));
    Ok(())
}
