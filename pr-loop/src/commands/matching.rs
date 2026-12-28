//! What one review's reports do to the recorded findings.

use crate::github;
use crate::report::Raw;
use crate::state::{Finding, Loop, Severity, Source, State};
use std::collections::HashSet;

/// Whether a line can be shown to be untouched between two commits. Anything else counts as changed.
fn unchanged(
    checkout: &str,
    since: &str,
    head: &str,
    file: &str,
    line: u64,
) -> Result<bool, String> {
    let exists = |object: String| github::git(checkout, &["cat-file", "-e", &object]).is_ok();
    if !exists(format!("{since}^{{commit}}")) || !exists(format!("{head}:{file}")) {
        return Ok(false);
    }
    let diff = github::git(
        checkout,
        &[
            "diff",
            "--no-color",
            "--no-ext-diff",
            "--no-textconv",
            "-U0",
            since,
            head,
            "--",
            &format!(":(top,literal){file}"),
        ],
    )?;
    let touched = diff
        .lines()
        .filter_map(|l| l.strip_prefix("@@ "))
        .filter_map(|l| l.split_whitespace().find_map(|p| p.strip_prefix('+')))
        .any(|range| {
            let (start, count) = range.split_once(',').unwrap_or((range, "1"));
            let (Ok(start), Ok(count)) = (start.parse::<u64>(), count.parse::<u64>()) else {
                return true;
            };
            // A pure deletion holds no line: the two it left side by side changed.
            let (from, to) = if count == 0 {
                (start, start + 2)
            } else {
                (start, start + count)
            };
            (from..to).contains(&line)
        });
    Ok(!touched)
}

fn another(known: &Finding, raw: &Raw) -> bool {
    known.file != raw.file && known.title != raw.title
}

pub(super) fn place(file: Option<&str>, line: Option<u64>) -> String {
    match (file, line) {
        (Some(file), Some(line)) => format!("{file}:{line}"),
        (Some(file), None) => file.to_owned(),
        _ => "no file".to_owned(),
    }
}

/// A title or path is a model's reading of untrusted text: it must not write its own lines or
/// terminal codes.
fn one_line(text: &str) -> String {
    let joined = text.split_whitespace().collect::<Vec<_>>().join(" ");
    joined.chars().filter(|c| !c.is_control()).collect()
}

pub(super) struct Review<'a> {
    pub(super) checkout: &'a str,
    pub(super) head: &'a str,
    pub(super) since: Option<String>,
    pub(super) round: usize,
}

impl Review<'_> {
    fn blocks(&self, raw: &Raw) -> Result<bool, String> {
        Ok(match raw.severity {
            Severity::Critical | Severity::High => true,
            Severity::Low => false,
            Severity::Medium if raw.scenario.is_none() => false,
            Severity::Medium => match (&self.since, &raw.file, raw.line) {
                (Some(since), Some(file), Some(line)) => {
                    !unchanged(self.checkout, since, self.head, file, line)?
                }
                _ => true,
            },
        })
    }

    /// The recorded finding a report means. One report's findings are never merged into each other.
    fn known(
        &self,
        state: &Loop,
        raw: &Raw,
        before: &HashSet<String>,
        claimed: &HashSet<String>,
    ) -> Option<usize> {
        let free = |f: &Finding| f.source == Source::Review && !claimed.contains(&f.id);
        if let Some(id) = raw.id.as_deref().filter(|id| before.contains(*id)) {
            // A decision covers one problem: another file and title under its id is a new one.
            let named = state.findings.iter().position(|f| {
                f.id == id && free(f) && !(f.state == State::Decided && another(f, raw))
            });
            if named.is_some() {
                return named;
            }
        }
        let alike = |f: &Finding| free(f) && f.file == raw.file && f.title == raw.title;
        state
            .findings
            .iter()
            .position(|f| alike(f) && f.line == raw.line)
            .or_else(|| {
                // Lines move between rounds; within one, another line is another finding.
                state
                    .findings
                    .iter()
                    .position(|f| alike(f) && f.state != State::Decided && before.contains(&f.id))
            })
    }

    /// The person's comment a report repeats after the user decided it. Worse than what they
    /// judged, or about another file, it is a different problem.
    fn settled_comment(state: &Loop, raw: &Raw, claimed: &HashSet<String>) -> Option<String> {
        let id = raw.id.as_deref().filter(|id| !claimed.contains(*id))?;
        state
            .findings
            .iter()
            .any(|f| {
                f.id == id
                    && f.source == Source::Person
                    && f.state == State::Decided
                    && raw.severity <= f.severity
                    && (f.file.is_none() || raw.file.is_none() || f.file == raw.file)
            })
            .then(|| id.to_owned())
    }

    pub(super) fn take(
        &self,
        state: &mut Loop,
        raw: Raw,
        before: &HashSet<String>,
        claimed: &mut HashSet<String>,
    ) -> Result<(), String> {
        let known = self.known(state, &raw, before, claimed);
        // A recorded finding the user has not decided comes back under whatever id it is given.
        let recorded = known
            .and_then(|index| state.findings.get(index))
            .is_some_and(|f| f.state != State::Decided);
        if let Some(id) = Self::settled_comment(state, &raw, claimed).filter(|_| !recorded) {
            let severity = format!("{:?}", raw.severity).to_lowercase();
            eprintln!(
                "dropped as settled by {id}: {severity} \"{}\" ({})",
                one_line(&raw.title),
                one_line(raw.file.as_deref().unwrap_or("no file")),
            );
            claimed.insert(id);
            return Ok(());
        }
        let blocks = self.blocks(&raw)?;
        let Some(index) = known else {
            let number = state
                .findings
                .iter()
                .filter(|f| f.source == Source::Review)
                .count()
                + 1;
            let id = format!("f{number}");
            claimed.insert(id.clone());
            state.findings.push(Finding {
                id,
                source: Source::Review,
                round: self.round,
                severity: raw.severity,
                confidence: raw.confidence,
                file: raw.file,
                line: raw.line,
                title: raw.title,
                detail: raw.detail,
                scenario: raw.scenario,
                earlier: Vec::new(),
                approval: false,
                edits: 0,
                blocks,
                state: State::Open,
                reason: None,
                decision: None,
                fix: None,
                raised_at: self.head.to_owned(),
                thread: None,
                reply: None,
                replied: None,
                posted: false,
            });
            return Ok(());
        };
        let Some(known) = state.findings.get_mut(index) else {
            return Ok(());
        };
        claimed.insert(known.id.clone());
        known.raised_at = self.head.to_owned();
        let raised = raw.severity > known.severity;
        if raised
            || (raw.severity == known.severity
                && raw.confidence == crate::state::Confidence::Confirmed)
        {
            known.confidence = raw.confidence;
        }
        if known.title != raw.title || known.file != raw.file {
            let place = place(known.file.as_deref(), known.line);
            let replaced = format!("{} ({place}): {}", known.title, known.detail);
            if !known.earlier.contains(&replaced) {
                known.earlier.push(replaced);
            }
        }
        // Possibly another problem altogether, so the PR is told again.
        if another(known, &raw) {
            known.posted = false;
        }
        // The latest report describes it; severity and blocking only go up.
        known.severity = known.severity.max(raw.severity);
        known.title = raw.title;
        known.detail = raw.detail;
        known.scenario = raw.scenario;
        known.file = raw.file;
        known.line = raw.line;
        known.blocks |= blocks;
        let reopen = match known.state {
            State::Fixed => true,
            State::Deferred => known.blocks,
            // The user's decision stands unless the finding got worse than what they judged.
            State::Decided => raised,
            State::Open | State::Answered | State::Withdrawn => false,
        };
        if reopen {
            known.state = State::Open;
            known.reason = None;
            known.decision = None;
            known.fix = None;
            known.posted = false;
        }
        Ok(())
    }
}
