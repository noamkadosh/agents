//! The saved records as text: a row per week, or a week's PRs.

use super::{Data, Record, Records, Verdict};
use crate::time;
use jiff::civil::Date;
use std::collections::BTreeMap;

#[derive(Default)]
struct Week {
    prs: u64,
    passed: u64,
    failed: u64,
    comments: u64,
    rounds: u64,
    reverted: u64,
    /// Known costs only, in millionths of a dollar.
    costs: Vec<u64>,
    typed: u64,
}

fn tally(data: &Data) -> Result<BTreeMap<Date, Week>, String> {
    let mut weeks: BTreeMap<Date, Week> = BTreeMap::new();
    for message in data.messages.values() {
        weeks.entry(time::week_of(&message.at)?).or_default().typed += 1;
    }
    for record in data.prs.values() {
        let week = weeks.entry(time::week_of(&record.merged_at)?).or_default();
        week.prs += 1;
        match record.verdict {
            Some(Verdict::Pass) => week.passed += 1,
            Some(Verdict::Fail) => week.failed += 1,
            None => {}
        }
        week.comments += record.review_comments;
        week.rounds += record.review_rounds;
        week.reverted += u64::from(record.reverted_by.is_some());
        week.costs.extend(record.cost_micros);
    }
    Ok(weeks)
}

/// One week's numbers in one line.
pub fn line(data: &Data, monday: Date) -> Result<String, String> {
    let Some(week) = tally(data)?.remove(&monday) else {
        return Ok(format!("Week of {monday}: no PRs or typed messages"));
    };
    let cost = match week.costs.len() {
        0 => "cost unknown".to_owned(),
        known => format!(
            "est. {} ({known} with cost)",
            dollars(week.costs.iter().sum())
        ),
    };
    Ok(format!(
        "Week of {monday}: {}, first push {}/{}, {}, {} reverted, {cost}, {}",
        counted(week.prs, "PR"),
        week.passed,
        week.passed + week.failed,
        counted(week.comments, "review comment"),
        week.reverted,
        counted(week.typed, "typed message"),
    ))
}

fn counted(count: u64, noun: &str) -> String {
    let plural = if count == 1 { "" } else { "s" };
    format!("{count} {noun}{plural}")
}

pub fn weeks(data: &Data) -> Result<String, String> {
    let mut out = format!(
        "{:<10}  {:>4}  {:>10}  {:>4}  {:>10}  {:>8}  {:>6}  {:>8}  {:>11}  {:>10}  {:>9}  {:>5}\n",
        "Week of",
        "PRs",
        "First push",
        "Pass",
        "No verdict",
        "Comments",
        "Rounds",
        "Reverted",
        "Est. median",
        "Est. total",
        "With cost",
        "Typed"
    );
    for (monday, mut week) in tally(data)? {
        let judged = week.passed + week.failed;
        let rate = match judged {
            0 => "-".to_owned(),
            // Rounded to the nearest percent.
            _ => format!("{}%", (week.passed * 100 + judged / 2) / judged),
        };
        week.costs.sort_unstable();
        let (median, total) = match week.costs.len() {
            0 => ("-".to_owned(), "-".to_owned()),
            // The middle one, or halfway between the middle two.
            known => {
                let middle = |at: usize| week.costs.get(at).copied().unwrap_or(0);
                (
                    dollars((middle((known - 1) / 2) + middle(known / 2)) / 2),
                    dollars(week.costs.iter().sum()),
                )
            }
        };
        out.push_str(&format!(
            "{:<10}  {:>4}  {:>10}  {:>4}  {:>10}  {:>8}  {:>6}  {:>8}  {median:>11}  {total:>10}  {:>9}  {:>5}\n",
            monday.to_string(),
            week.prs,
            format!("{}/{judged}", week.passed),
            rate,
            week.prs - judged,
            week.comments,
            week.rounds,
            week.reverted,
            week.costs.len(),
            week.typed,
        ));
    }
    Ok(out)
}

pub fn week(records: &Records, monday: Date) -> Result<String, String> {
    let mut out = format!(
        "{:<6}  {:<16}  {:<7}  {:>8}  {:>6}  {:<8}  {:>9}  {:>8}  {}\n",
        "PR",
        "Merged",
        "Verdict",
        "Comments",
        "Rounds",
        "Reverted",
        "Est. cost",
        "Messages",
        "Title"
    );
    let mut marked = false;
    let mut rows = Vec::new();
    for (number, record) in records {
        if time::week_of(&record.merged_at)? == monday {
            let at = time::parse_iso(&record.merged_at).unwrap_or_default();
            rows.push((at, number, record));
        }
    }
    rows.sort_by_key(|(at, number, _)| (*at, **number));
    for (at, number, record) in rows {
        let verdict = match record.verdict {
            Some(Verdict::Pass) => "pass",
            Some(Verdict::Fail) => "fail",
            None => "-",
        };
        // A title is GitHub's text: keep its control characters out of the terminal.
        let title: String = record.title.chars().filter(|c| !c.is_control()).collect();
        out.push_str(&format!(
            "{:<6}  {:<16}  {:<7}  {:>8}  {:>6}  {:<8}  {:>9}  {:>8}  {title}\n",
            format!("#{number}"),
            time::label(at)?,
            verdict,
            record.review_comments,
            record.review_rounds,
            if record.reverted_by.is_some() {
                "yes"
            } else {
                "-"
            },
            estimate(record, record.cost_micros.map(dollars)),
            estimate(record, record.messages.map(|m| format!("{m:.1}"))),
        ));
        marked |= record.estimate;
    }
    if marked {
        out.push_str("~ marks an estimate: a session split between its PRs, or a forked one\n");
    }
    Ok(out)
}

/// A value of a PR's record, marked when part of it is a share.
fn estimate(record: &Record, value: Option<String>) -> String {
    match value {
        None => "-".to_owned(),
        Some(value) if record.estimate => format!("~{value}"),
        Some(value) => value,
    }
}

/// To the nearest cent.
fn dollars(micros: u64) -> String {
    let cents = (micros + 5_000) / 10_000;
    format!("${}.{:02}", cents / 100, cents % 100)
}
