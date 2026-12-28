//! Each PR's share of what its sessions cost and were told.

use super::{Data, Record, Records, Session, REPO};
use crate::time;
use std::collections::{BTreeMap, BTreeSet, HashMap};

/// What one session adds to its PRs.
#[derive(Default)]
struct Spent {
    micros: u64,
    estimate: bool,
}

/// A forked session's total carries on from its parent's, and both show the same start.
fn spent(sessions: &BTreeMap<String, Session>) -> HashMap<&str, Spent> {
    let mut families: BTreeMap<(Option<u64>, &str), Vec<Member>> = BTreeMap::new();
    for (id, session) in sessions {
        if let Some(total) = session.cost_micros {
            // One with no start is a family of its own.
            let alone = if session.start.is_some() { "" } else { id };
            let family = families.entry((session.start, alone)).or_default();
            family.push((total, id, session));
        }
    }
    let mut spent = HashMap::new();
    for mut family in families.into_values() {
        family.sort_unstable_by_key(|(total, id, _)| (*total, *id));
        share_out(&family, &mut spent);
    }
    spent
}

/// Total, id and session.
type Member<'a> = (u64, &'a String, &'a Session);

/// What each of a family adds, lowest total first. No transcript says what a fork's total was
/// when it was made, so it is taken to be the whole of its parent's, or of the fork's own when
/// that is lower. That is right only for a parent that stopped there.
fn share_out<'a>(family: &[Member<'a>], spent: &mut HashMap<&'a str, Spent>) {
    for (at, (total, id, session)) in family.iter().enumerate() {
        let before = before(family, at);
        let inherited = highest(&before);
        let forked_here = family.iter().any(|(_, _, s)| s.forked_from.contains(*id));
        // Without a recorded parent, what it inherited is a guess.
        let estimate =
            !session.forked_from.is_empty() || inherited > 0 || (family.len() > 1 && !forked_here);
        let micros = total.saturating_sub(inherited);
        spent.insert(id.as_str(), Spent { micros, estimate });
    }

    // What a session with no PR spent before a fork goes to the first fork that reached one, up
    // to what that fork's own total leaves room for: the session may have gone on.
    let mut claimed = BTreeSet::new();
    for (at, (total, id, session)) in family.iter().enumerate() {
        if session.prs.is_empty() {
            continue;
        }
        let (unlinked, linked): (Vec<Member>, Vec<Member>) = before(family, at)
            .into_iter()
            .partition(|(_, _, other)| other.prs.is_empty());
        let waiting: u64 = unlinked
            .iter()
            .filter(|(_, ancestor, _)| claimed.insert(*ancestor))
            .filter_map(|(_, ancestor, _)| spent.get(ancestor.as_str()))
            .map(|ancestor| ancestor.micros)
            .sum();
        let most = total.saturating_sub(highest(&linked));
        if let Some(share) = spent.get_mut(id.as_str()) {
            let room = most.saturating_sub(share.micros);
            share.micros += waiting.min(room);
        }
    }
}

/// The sessions that one carries on from: those it names, or else every lower total that is not
/// its own fork.
fn before<'a>(family: &[Member<'a>], at: usize) -> Vec<Member<'a>> {
    let Some((_, id, session)) = family.get(at) else {
        return Vec::new();
    };
    let named: Vec<Member> = family
        .iter()
        .filter(|(_, other, _)| other != id && session.forked_from.contains(*other))
        .copied()
        .collect();
    if !named.is_empty() {
        return named;
    }
    let lower = family.iter().take(at);
    lower
        .filter(|(_, _, other)| !other.forked_from.contains(*id))
        .copied()
        .collect()
}

/// The highest total of the closest of these: not of one that another was forked from, which may
/// have gone on.
fn highest(before: &[Member]) -> u64 {
    let closest = before
        .iter()
        .filter(|(_, id, _)| !before.iter().any(|(_, _, s)| s.forked_from.contains(*id)));
    closest.map(|(total, _, _)| *total).max().unwrap_or(0)
}

/// Adds to each session's PRs those whose head branch it was on: after the previous merge from a
/// branch of that name, and no later than the PR's own.
fn match_branches(prs: &Records, sessions: &mut BTreeMap<String, Session>) {
    let merged = |record: &Record| time::parse_iso(&record.merged_at);
    for (number, record) in prs {
        let Some(until) = merged(record) else {
            continue;
        };
        let after = prs
            .values()
            .filter(|other| other.head == record.head)
            .filter_map(merged)
            .filter(|at| *at < until)
            .max()
            .unwrap_or(i64::MIN);
        for session in sessions.values_mut() {
            let spans = session.branches.get(&record.head);
            if spans.is_some_and(|s| s.iter().any(|&(from, to)| from <= until && to > after)) {
                session.prs.insert(format!("{REPO}#{number}"));
            }
        }
    }
}

/// Rewrites the cost and messages of every PR a saved session linked or matched. A session's are
/// split evenly between its PRs, whatever their repo.
pub fn apply(data: &mut Data) {
    let mut sessions = data.sessions.clone();
    match_branches(&data.prs, &mut sessions);
    let spent = spent(&sessions);
    // A copied message belongs to the session it was typed in: the one the others were forked
    // from, or else the one with the lowest total.
    let mut told: HashMap<&str, u64> = HashMap::new();
    for message in data.messages.values() {
        let linked: Vec<(&String, &Session)> = message
            .sessions
            .iter()
            .filter_map(|id| sessions.get_key_value(id))
            .filter(|(_, session)| !session.prs.is_empty())
            .collect();
        let owner = linked.iter().min_by_key(|(id, session)| {
            let copied = linked
                .iter()
                .any(|(other, _)| session.forked_from.contains(*other));
            (copied, session.cost_micros.unwrap_or(0), *id)
        });
        if let Some((id, _)) = owner {
            *told.entry(id).or_default() += 1;
        }
    }

    let mut shares: BTreeMap<u64, Record> = BTreeMap::new();
    for (id, session) in &sessions {
        let parts = session.prs.len() as u64;
        for number in session.prs.iter().filter_map(|pr| homelab_number(pr)) {
            let share = shares.entry(number).or_default();
            if let Some(spent) = spent.get(id.as_str()) {
                *share.cost_micros.get_or_insert(0) += spent.micros / parts;
                share.estimate |= spent.estimate;
            }
            let messages = told.get(id.as_str()).copied().unwrap_or(0);
            *share.messages.get_or_insert(0.0) += messages as f64 / parts as f64;
            share.estimate |= parts > 1;
        }
    }
    for (number, share) in shares {
        if let Some(record) = data.prs.get_mut(&number) {
            record.cost_micros = share.cost_micros;
            // Short enough to read back exactly as written.
            record.messages = share.messages.map(|m| (m * 1e6).round() / 1e6);
            record.estimate = share.estimate;
        }
    }
}

fn homelab_number(pr: &str) -> Option<u64> {
    pr.strip_prefix(REPO)?.strip_prefix('#')?.parse().ok()
}
