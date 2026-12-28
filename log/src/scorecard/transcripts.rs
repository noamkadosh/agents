//! What the transcripts know: what each session cost, which PRs it linked and which branches it
//! was on, and the messages typed in homelab sessions. Their text is untrusted data, and none of
//! it is kept.

use super::{Data, Message, Session, Span, REPO, START};
use crate::time;
use crate::{sessions, transcript};
use serde::Deserialize;
use serde_json::Value;
use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

pub fn default_folder() -> Result<PathBuf, String> {
    Ok(crate::home()?.join(".claude/projects"))
}

/// Never matched to a PR: the default branch, a detached head and no branch.
const NO_BRANCH: [&str; 3] = ["main", "HEAD", ""];
/// Records closer than this are one span, so a PR merged within such a pause counts as worked on.
const PAUSE: i64 = 3_600_000;
/// How long a fork may still be on its parent's branch before it moves to its own.
const MOVING: i64 = 5 * 60_000;

/// Where and when a record was written. The rest of its line is skipped, not built.
#[derive(Deserialize)]
struct Place {
    #[serde(rename = "type")]
    kind: Option<String>,
    cwd: Option<String>,
    #[serde(rename = "gitBranch")]
    branch: Option<String>,
    timestamp: Option<String>,
    /// The session a reply was first made in, only on those a fork copied.
    #[serde(rename = "requestSessionId")]
    first_in: Option<String>,
}

/// Where a forked session's own records start. The ones it copied all come before them.
#[derive(Default)]
struct Fork {
    /// The branch it was forked on.
    branch: Option<String>,
    /// The PRs its parent linked. Claude Code keeps writing the latest link again, so finding
    /// one of these later doesn't make it the fork's own.
    prs: BTreeSet<String>,
    /// Its first reply. Before it, a record without a mark may still be a copied one.
    began: Option<i64>,
}

/// Adds a span, joining it with those less than [`PAUSE`] away.
fn cover(spans: &mut Vec<Span>, (mut first, mut last): Span) {
    spans.retain(|&(from, to)| {
        let apart = from > last + PAUSE || first > to + PAUSE;
        if !apart {
            (first, last) = (first.min(from), last.max(to));
        }
        apart
    });
    spans.push((first, last));
    spans.sort_unstable();
}

/// The checkout and the two places its worktrees live; `.claude/worktrees` is inside the first.
struct Homelab([PathBuf; 2]);

impl Homelab {
    fn holds(&self, cwd: &str) -> bool {
        self.0.iter().any(|root| Path::new(cwd).starts_with(root))
    }

    /// A cheap look, before a line is parsed.
    fn named_in(&self, line: &str) -> bool {
        self.0
            .iter()
            .any(|root| root.to_str().is_some_and(|root| line.contains(root)))
    }
}

/// One transcript.
#[derive(Default)]
struct Found {
    session: Session,
    /// Id and time of each typed message.
    messages: Vec<(String, String)>,
    /// It ran in homelab, or opened a PR there.
    homelab: bool,
    fork: Option<Fork>,
}

impl Found {
    fn place(&mut self, id: &str, line: &str, homelab: &Homelab) {
        let Ok(place) = serde_json::from_str::<Place>(line) else {
            return;
        };
        if place.first_in.is_some_and(|first| first != id) {
            // All so far was copied, which is not this session's work.
            self.session.branches.clear();
            let fork = self.fork.get_or_insert_default();
            fork.prs.append(&mut self.session.prs);
            fork.branch = place.branch;
            fork.began = None;
            return;
        }
        let at = place.timestamp.as_deref().and_then(time::parse_iso);
        if let Some(fork) = &mut self.fork {
            if fork.began.is_none() && place.kind.as_deref() == Some("assistant") {
                fork.began = at;
            }
        }
        let (Some(cwd), Some(branch), Some(at)) = (place.cwd, place.branch, at) else {
            return;
        };
        if let Some(fork) = &self.fork {
            let Some(began) = fork.began else {
                return;
            };
            if fork.branch.as_ref() == Some(&branch) && at <= began + MOVING {
                return;
            }
        }
        if homelab.holds(&cwd) && !NO_BRANCH.contains(&branch.as_str()) {
            cover(self.session.branches.entry(branch).or_default(), (at, at));
        }
    }

    fn take(&mut self, id: &str, entry: &Value, homelab: &Homelab, start: i64) {
        self.homelab |= entry["cwd"].as_str().is_some_and(|cwd| homelab.holds(cwd));
        match entry["type"].as_str() {
            Some("cost-state") => {
                // A total never goes below zero.
                let micros = entry["totalCostUSD"]
                    .as_f64()
                    .map(|usd| (usd * 1e6).round() as u64);
                if micros > self.session.cost_micros {
                    self.session.cost_micros = micros;
                    self.session.start = entry["startTime"].as_u64();
                }
            }
            Some("derived-from") => {
                let parents = entry["sessions"].as_array().into_iter().flatten();
                for parent in parents.filter(|parent| parent["via"] == "fork") {
                    if let Some(parent) = parent["id"].as_str().filter(|parent| *parent != id) {
                        self.session.forked_from.insert(parent.to_owned());
                    }
                }
            }
            Some("pr-link") => {
                let repo = entry["prRepository"].as_str();
                if let (Some(repo), Some(number)) = (repo, entry["prNumber"].as_u64()) {
                    self.homelab |= repo == REPO;
                    let pr = format!("{repo}#{number}");
                    match &mut self.fork {
                        Some(fork) if fork.began.is_none() => {
                            fork.prs.insert(pr);
                        }
                        Some(fork) if fork.prs.contains(&pr) => {}
                        _ => {
                            self.session.prs.insert(pr);
                        }
                    }
                }
            }
            _ => {
                let id = transcript::typed_message(entry);
                if let (Some(id), Some(at)) = (id, entry["timestamp"].as_str()) {
                    if time::parse_iso(at).is_some_and(|at| at >= start) {
                        self.messages.push((id.to_owned(), at.to_owned()));
                    }
                }
            }
        }
    }
}

fn read(id: &str, file: &Path, homelab: &Homelab, start: i64) -> std::io::Result<Found> {
    let mut found = Found::default();
    transcript::each_line(file, |line| {
        let in_homelab = homelab.named_in(line);
        // A fork's first reply counts wherever it was made.
        let starting = found.fork.as_ref().is_some_and(|fork| fork.began.is_none());
        if in_homelab && line.contains("\"gitBranch\"")
            || line.contains("\"requestSessionId\"")
            || starting && line.contains("\"assistant\"")
        {
            found.place(id, line, homelab);
        }
        // Most of a transcript is none of these, and parsing it all would take far longer.
        let wanted = [
            "\"cost-state\"",
            "\"pr-link\"",
            "\"derived-from\"",
            "\"human\"",
        ]
        .iter()
        .any(|mark| line.contains(mark))
            || (!found.homelab && in_homelab);
        if let Some(entry) = wanted.then(|| transcript::parse(line)).flatten() {
            found.take(id, &entry, homelab, start);
        }
    })?;
    Ok(found)
}

/// Adds to what is saved and never lowers it, so a deleted or shortened transcript changes
/// nothing. A transcript that cannot be read is reported after the others are taken.
pub fn collect(data: &mut Data, projects: &Path) -> Result<(), String> {
    let fail = |e: std::io::Error| format!("{}: {e}", projects.display());
    std::fs::metadata(projects).map_err(fail)?;
    let files = sessions::files(projects, 1, sessions::is_transcript).map_err(fail)?;
    let developer = crate::home()?.join("Developer");
    let homelab = Homelab([
        developer.join("homelab"),
        developer.join(".worktrees/homelab"),
    ]);
    let start = time::day_start(START)?;

    let mut unread = Vec::new();
    let mut read_in = Vec::new();
    for file in &files {
        let Some(id) = file.file_stem().and_then(|name| name.to_str()) else {
            continue;
        };
        match read(id, file, &homelab, start) {
            Ok(found) => read_in.push((id, found)),
            Err(e) => unread.push(format!("{}: {e}", file.display())),
        }
    }
    // Known only once every transcript is read: a parent that linked no PR is saved for its
    // forks' sake.
    let forked: BTreeSet<String> = data
        .sessions
        .values()
        .chain(read_in.iter().map(|(_, found)| &found.session))
        .flat_map(|session| session.forked_from.iter().cloned())
        .collect();
    for (id, found) in read_in {
        merge(data, id, found, forked.contains(id));
    }
    match unread.first() {
        None => Ok(()),
        Some(first) => Err(format!("{} unread, such as {first}", unread.len())),
    }
}

fn merge(data: &mut Data, id: &str, found: Found, forked: bool) {
    if found.homelab {
        for (message, at) in found.messages {
            let saved = data.messages.entry(message).or_insert_with(|| Message {
                at,
                sessions: Default::default(),
            });
            saved.sessions.insert(id.to_owned());
        }
    }
    let new = found.session;
    if new.prs.is_empty() && new.branches.is_empty() && !forked {
        return;
    }
    let saved = data.sessions.entry(id.to_owned()).or_default();
    saved.prs.extend(new.prs);
    saved.forked_from.extend(new.forked_from);
    for (branch, spans) in new.branches {
        let known = saved.branches.entry(branch).or_default();
        spans.into_iter().for_each(|span| cover(known, span));
    }
    if new.cost_micros > saved.cost_micros {
        saved.cost_micros = new.cost_micros;
        saved.start = new.start;
    }
}
