//! The rows about the runs themselves: those that stopped or failed, and the outliers.

use super::transcripts::{Runs, Session};
use super::Row;
use crate::time;
use std::collections::{HashMap, HashSet};

/// A session with no record for this long is no longer active.
const QUIET: i64 = 30 * 60_000;
/// A run that stopped this soon after a row's last one joins that row.
const TOGETHER: i64 = 30 * 60_000;
/// Over either is an outlier.
const COSTLY_USD: f64 = 20.0;
const LONG_TURNS: usize = 50;
const OUTLIERS: usize = 3;
/// How many sessions one row names.
const NAMED: usize = 3;
const TITLE_CHARS: usize = 60;

pub(super) fn short(id: &str) -> String {
    id.chars().take(8).collect()
}

/// A session's title and short id.
fn name(id: &str, title: Option<&str>) -> String {
    let title = crate::redact(title.unwrap_or_default());
    let title = title.split_whitespace().collect::<Vec<_>>().join(" ");
    let mut clipped: String = title.chars().take(TITLE_CHARS).collect();
    if clipped.len() < title.len() {
        clipped.push('…');
    }
    if clipped.is_empty() {
        clipped.push_str("untitled");
    }
    format!("“{clipped}” ({})", short(id))
}

fn named(runs: &Runs, id: &str) -> String {
    name(id, runs.sessions.get(id).and_then(|s| s.title.as_deref()))
}

struct Stop<'a> {
    at: i64,
    session: &'a str,
    /// The error's code; a subagent that stopped has none.
    error: Option<&'a str>,
}

fn stops(runs: &Runs, since: i64, now: i64) -> Vec<Stop<'_>> {
    let quiet = |session: &Session| !session.eval && now - session.last >= QUIET;
    let mut stops: Vec<Stop> = runs
        .subagents
        .iter()
        .filter(|agent| agent.stopped && !agent.eval && agent.last >= since)
        .filter(|agent| runs.sessions.get(&agent.session).is_some_and(quiet))
        .map(|agent| Stop {
            at: agent.last,
            session: &agent.session,
            error: None,
        })
        .collect();
    let mut failed: Vec<_> = runs.sessions.iter().collect();
    failed.sort_by_key(|(id, _)| *id);
    let mut seen = HashSet::new();
    for (id, session) in failed {
        if let Some(error) = &session.error {
            if quiet(session) && error.at >= since && seen.insert(error.id.as_str()) {
                stops.push(Stop {
                    at: error.at,
                    session: id,
                    error: Some(&error.code),
                });
            }
        }
    }
    stops.sort_by_key(|stop| (stop.at, stop.session));
    stops
}

/// Newest first.
pub fn stopped(runs: &Runs, since: i64, now: i64) -> Result<Vec<Row>, String> {
    let mut groups: Vec<Vec<Stop>> = Vec::new();
    for stop in stops(runs, since, now) {
        match groups.last_mut() {
            Some(group)
                if group
                    .last()
                    .is_some_and(|last| stop.at - last.at <= TOGETHER) =>
            {
                group.push(stop);
            }
            _ => groups.push(vec![stop]),
        }
    }
    groups.iter().rev().map(|group| row(runs, group)).collect()
}

fn row(runs: &Runs, group: &[Stop]) -> Result<Row, String> {
    let at = time::label(group.first().map_or(0, |stop| stop.at))?;
    let mut ids: Vec<&str> = Vec::new();
    for stop in group {
        if !ids.contains(&stop.session) {
            ids.push(stop.session);
        }
    }
    let subagents = group.iter().filter(|stop| stop.error.is_none()).count();
    let (what, action) = match (ids.as_slice(), group) {
        (
            [id],
            [Stop {
                error: Some(code), ..
            }],
        ) => (
            format!("{} ended in an error ({code}), {at} PT", named(runs, id)),
            format!("Reopen session `{}` and ask it to continue", short(id)),
        ),
        ([id], _) if subagents == group.len() => (
            format!(
                "{subagents} subagent{} of {} stopped, {at} PT",
                if subagents == 1 { "" } else { "s" },
                named(runs, id)
            ),
            format!("Reopen session `{}` and restart what stopped", short(id)),
        ),
        _ => {
            let listed = |each: &dyn Fn(&str) -> String| {
                let mut list: Vec<String> = ids.iter().take(NAMED).map(|id| each(id)).collect();
                if ids.len() > NAMED {
                    list.push(format!("+{} more", ids.len() - NAMED));
                }
                list.join(", ")
            };
            (
                format!(
                    "{} runs stopped or failed around {at} PT: {}",
                    group.len(),
                    listed(&|id| named(runs, id))
                ),
                format!(
                    "Reopen {} and restart what stopped",
                    listed(&|id| format!("`{}`", short(id)))
                ),
            )
        }
    };
    Ok(Row {
        kind: "stopped-run",
        what,
        action,
    })
}

/// The sessions over the cost limit: of those sharing one running total, as a fork does with its
/// parent, only the largest.
fn costly(runs: &Runs, since: i64) -> Vec<(&str, f64)> {
    let mut families: HashMap<(Option<u64>, &str), (&str, f64)> = HashMap::new();
    for (id, session) in &runs.sessions {
        let Some((usd, start)) = session.cost else {
            continue;
        };
        if session.eval || session.last < since || usd <= COSTLY_USD {
            continue;
        }
        let alone = if start.is_some() { "" } else { id };
        let largest = families.entry((start, alone)).or_insert((id, usd));
        if usd > largest.1 {
            *largest = (id, usd);
        }
    }
    families.into_values().collect()
}

/// At most three: the sessions over their limit, costliest first, then the subagents over theirs,
/// longest first. A subagent's cost is not recorded.
pub fn outliers(runs: &Runs, since: i64) -> Vec<Row> {
    let row = |id: &str, what: String| Row {
        kind: "outlier-run",
        what,
        action: format!("Post-mortem session `{}`", short(id)),
    };
    let mut sessions = costly(runs, since);
    sessions.sort_by(|a, b| b.1.total_cmp(&a.1).then_with(|| a.0.cmp(b.0)));
    let mut subagents: Vec<_> = runs
        .subagents
        .iter()
        .filter(|agent| !agent.eval && agent.last >= since && agent.turns > LONG_TURNS)
        .collect();
    subagents.sort_by(|a, b| {
        b.turns
            .cmp(&a.turns)
            .then_with(|| a.session.cmp(&b.session))
            .then_with(|| a.agent_type.cmp(&b.agent_type))
    });
    let sessions = sessions
        .into_iter()
        .map(|(id, usd)| row(id, format!("{} cost ${usd:.2}", named(runs, id))));
    let subagents = subagents.into_iter().map(|agent| {
        let kind = agent.agent_type.as_deref().unwrap_or("unnamed");
        let what = format!(
            "A {kind} subagent of {} took {} turns",
            named(runs, &agent.session),
            agent.turns
        );
        row(&agent.session, what)
    });
    sessions.chain(subagents).take(OUTLIERS).collect()
}
