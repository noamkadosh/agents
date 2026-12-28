//! `agent-log scorecard`: one saved record per merged homelab PR, printed as a row per week.

mod github;
mod notify;
mod shares;
mod store;
mod table;
mod transcripts;

use crate::{time, Error};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};
use std::path::PathBuf;

/// The repo whose PRs are recorded.
const REPO: &str = "noamkadosh/homelab";
/// Where the measured data starts.
const START: &str = "2026-11-24";

pub const USAGE: &str =
    "usage: agent-log scorecard update [--file <path>] [--projects <dir>] [--notify <notify-send>]
       agent-log scorecard show [--week <date>] [--file <path>]";

/// Records by PR number.
type Records = BTreeMap<u64, Record>;

/// All that is saved. Transcripts are deleted in time, so what they held is kept by session and
/// by message, and a PR's share of it is worked out from those.
#[derive(Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Data {
    prs: Records,
    /// The sessions that linked a PR, were forked from or worked on a branch in homelab, by
    /// session id.
    sessions: BTreeMap<String, Session>,
    /// Typed messages by id. Never their text.
    messages: BTreeMap<String, Message>,
}

#[derive(Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Session {
    /// The highest running total, in millionths of a dollar.
    cost_micros: Option<u64>,
    /// When that total started counting. A forked session shares its parent's.
    start: Option<u64>,
    /// The sessions it was forked from, its parent's parent too. Older transcripts name none.
    forked_from: BTreeSet<String>,
    /// As `owner/repo#number`, every repo's. Only the ones it linked itself, not in what it
    /// copied as a fork; the same goes for `branches`.
    prs: BTreeSet<String>,
    /// When it was on each branch of homelab but the default one.
    branches: BTreeMap<String, Vec<Span>>,
}

/// First and last millisecond of a stretch of records.
type Span = (i64, i64);

#[derive(Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Message {
    at: String,
    /// More than one when a resumed or forked session copied it.
    sessions: BTreeSet<String>,
}

#[derive(Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Record {
    title: String,
    /// The head branch's name.
    head: String,
    /// As GitHub writes it, in UTC.
    merged_at: String,
    merge_commit: Option<String>,
    /// `None` is "no verdict".
    verdict: Option<Verdict>,
    review_comments: u64,
    review_rounds: u64,
    /// The commit on main that reverted this PR.
    reverted_by: Option<String>,
    cost_micros: Option<u64>,
    /// Typed messages, a fraction when a session was split.
    messages: Option<f64>,
    /// Whether the two above include an even share of a session that counts for other PRs too, or what
    /// a forked session is guessed to have added.
    estimate: bool,
}

#[derive(Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
enum Verdict {
    Pass,
    Fail,
}

/// What to print.
pub fn run(args: &[String]) -> Result<String, Error> {
    match args.split_first() {
        Some((action, flags)) if action == "update" => run_update(flags),
        Some((action, flags)) if action == "show" => show(flags),
        _ => Err(Error::Usage),
    }
}

fn run_update(flags: &[String]) -> Result<String, Error> {
    let (mut file, mut projects, mut notifier) = (None, None, None);
    for pair in flags.chunks(2) {
        match pair {
            [flag, value] if flag == "--file" => file = Some(PathBuf::from(value)),
            [flag, value] if flag == "--projects" => projects = Some(PathBuf::from(value)),
            [flag, value] if flag == "--notify" => notifier = Some(value),
            _ => return Err(Error::Usage),
        }
    }
    let outcome = update(file, projects);
    if let Some(program) = notifier {
        let shown = match &outcome {
            Ok((_, data)) => time::last_week()
                .and_then(|monday| table::line(data, monday))
                .map_err(|e| format!("saved, but last week cannot be summed up: {e}")),
            Err(e) => Err(e.clone()),
        };
        notify::send(program, shown.as_deref().map_err(String::as_str));
    }
    Ok(outcome?.0)
}

fn show(flags: &[String]) -> Result<String, Error> {
    let (mut file, mut week) = (None, None);
    for pair in flags.chunks(2) {
        match pair {
            [flag, value] if flag == "--file" => file = Some(PathBuf::from(value)),
            [flag, value] if flag == "--week" => week = Some(value),
            _ => return Err(Error::Usage),
        }
    }
    let file = match file {
        Some(file) => file,
        None => store::default_file()?,
    };
    let data = store::load(&file)?.ok_or_else(|| {
        format!(
            "nothing saved in {}; run `agent-log scorecard update` first",
            file.display()
        )
    })?;
    Ok(match week {
        None => table::weeks(&data)?,
        Some(day) => table::week(&data.prs, time::week_containing(day)?)?,
    })
}

/// A source that fails leaves what is saved as it was, and the others are still saved.
fn update(file: Option<PathBuf>, projects: Option<PathBuf>) -> Result<(String, Data), String> {
    let file = match file {
        Some(file) => file,
        None => store::default_file()?,
    };
    let projects = match projects {
        Some(projects) => projects,
        None => transcripts::default_folder()?,
    };
    // Held until the save: an update takes minutes, and another would save over it.
    let _lock = store::lock(&file)?;
    let saved = store::load(&file)?.unwrap_or_default();
    let mut data = saved.clone();
    let mut missing = Vec::new();

    let mut from_github = data.prs.clone();
    match github::collect(&mut from_github) {
        Ok(()) => data.prs = from_github,
        Err(e) => missing.push(format!("GitHub ({e})")),
    }
    // This one only ever adds, so what it did read stays when it fails part way.
    if let Err(e) = transcripts::collect(&mut data, &projects) {
        missing.push(format!("transcripts ({e})"));
    }
    shares::apply(&mut data);

    if data != saved {
        store::save(&file, &data)?;
    }
    if !missing.is_empty() {
        return Err(format!("not collected: {}", missing.join(", ")));
    }
    let report = format!(
        "{} PRs saved, {} new, and {} typed messages, {} new, in {}\n",
        data.prs.len(),
        data.prs.len() - saved.prs.len(),
        data.messages.len(),
        data.messages.len() - saved.messages.len(),
        file.display()
    );
    Ok((report, data))
}
