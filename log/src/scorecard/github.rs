//! What GitHub knows about merged PRs, read through the installed `gh`.

use super::{Records, Verdict, REPO, START};
use crate::time;
use serde::de::DeserializeOwned;
use serde::Deserialize;
use std::collections::{HashMap, HashSet};
use std::process::Command;

/// How far behind the newest saved PR a later run reads again.
const REFRESH_DAYS: i64 = 14;
const PAGE: usize = 100;

#[derive(Deserialize)]
struct Pull {
    number: u64,
    title: String,
    created_at: String,
    updated_at: String,
    merged_at: Option<String>,
    merge_commit_sha: Option<String>,
    head: Head,
}

#[derive(Deserialize)]
struct Head {
    #[serde(rename = "ref")]
    branch: String,
    /// Gone when a fork is deleted.
    repo: Option<Repo>,
}

#[derive(Deserialize)]
struct Repo {
    full_name: String,
}

#[derive(Deserialize)]
struct RunPage {
    total_count: usize,
    workflow_runs: Vec<Run>,
}

#[derive(Deserialize)]
struct Run {
    id: u64,
    event: String,
    head_branch: Option<String>,
    head_repository: Option<Repo>,
    created_at: String,
}

#[derive(Deserialize)]
struct JobPage {
    jobs: Vec<Job>,
}

#[derive(Deserialize)]
struct Job {
    name: String,
    conclusion: Option<String>,
}

#[derive(Deserialize)]
struct Comment {
    pull_request_url: String,
    pull_request_review_id: Option<u64>,
    in_reply_to_id: Option<u64>,
}

#[derive(Deserialize)]
struct Commit {
    sha: String,
    commit: CommitDetail,
}

#[derive(Deserialize)]
struct CommitDetail {
    message: String,
}

/// Adds newly merged PRs and brings the saved ones up to date. On an error `records` is left
/// half done, for the caller to drop.
pub fn collect(records: &mut Records) -> Result<(), String> {
    let start = time::day_start(START)?;
    let merged = merged_since(horizon(records, start))?;
    add_verdicts(records, &merged)?;
    count_reviews(records)?;
    mark_reverts(records, start)
}

fn horizon(records: &Records, start: i64) -> i64 {
    let newest = records
        .values()
        .filter_map(|r| time::parse_iso(&r.merged_at))
        .max();
    newest.map_or(start, |at| start.max(at - REFRESH_DAYS * 86_400_000))
}

fn get<T: DeserializeOwned>(args: &[&str]) -> Result<T, String> {
    let call = format!("gh api {}", args.join(" "));
    let out = Command::new("gh")
        .arg("api")
        .args(args)
        .output()
        .map_err(|e| format!("{call}: {e}"))?;
    if !out.status.success() {
        let error = String::from_utf8_lossy(&out.stderr);
        return Err(format!("{call}: {}", error.trim()));
    }
    serde_json::from_slice(&out.stdout).map_err(|e| format!("{call}: {e}"))
}

/// Every page of an endpoint, one value each.
fn pages<T: DeserializeOwned>(path: &str) -> Result<Vec<T>, String> {
    get(&["--paginate", "--slurp", &format!("repos/{REPO}/{path}")])
}

/// PRs merged at or after `from`. Read newest update first, and a merge is an update, so the
/// first page that reaches past `from` is the last one needed. Every base branch counts.
fn merged_since(from: i64) -> Result<Vec<Pull>, String> {
    let before = |at: &str| time::parse_iso(at).is_some_and(|at| at < from);
    let mut merged = Vec::new();
    for page in 1.. {
        let pulls: Vec<Pull> = get(&[&format!(
            "repos/{REPO}/pulls?state=closed&sort=updated&direction=desc&per_page={PAGE}&page={page}"
        )])?;
        let last = pulls.len() < PAGE || pulls.last().is_some_and(|p| before(&p.updated_at));
        merged.extend(
            pulls
                .into_iter()
                .filter(|p| p.merged_at.as_deref().is_some_and(|at| !before(at))),
        );
        if last {
            break;
        }
    }
    Ok(merged)
}

/// A saved verdict is final: the first run cannot change, but GitHub can forget it, and a later
/// run would then pass for the first.
fn add_verdicts(records: &mut Records, merged: &[Pull]) -> Result<(), String> {
    let runs = ci_runs()?;
    for pull in merged {
        let Some(merged_at) = &pull.merged_at else {
            continue;
        };
        let verdict = match records.get(&pull.number).and_then(|r| r.verdict) {
            Some(saved) => Some(saved),
            None => match first_run(&runs, pull, merged_at) {
                Some(run) => verdict(run.id)?,
                None => None,
            },
        };
        let record = records.entry(pull.number).or_default();
        record.title.clone_from(&pull.title);
        record.head.clone_from(&pull.head.branch);
        record.merged_at.clone_from(merged_at);
        if pull.merge_commit_sha.is_some() {
            record.merge_commit.clone_from(&pull.merge_commit_sha);
        }
        record.verdict = verdict;
    }
    Ok(())
}

/// Read unfiltered: GitHub stops a filtered list of runs at 1,000 without saying so.
fn ci_runs() -> Result<Vec<Run>, String> {
    let pages: Vec<RunPage> = pages("actions/workflows/pr-ci.yml/runs?per_page=100")?;
    let expected = pages.first().map_or(0, |p| p.total_count);
    let runs: Vec<Run> = pages.into_iter().flat_map(|p| p.workflow_runs).collect();
    let found = runs.iter().map(|r| r.id).collect::<HashSet<_>>().len();
    if found < expected {
        return Err(format!("GitHub listed {found} of {expected} CI runs"));
    }
    Ok(runs)
}

/// The earliest CI run on the PR's branch while it was open. GitHub drops a run's link to its
/// PR once the PR closes, so the branch and the time are what tie them.
fn first_run<'a>(runs: &'a [Run], pull: &Pull, merged_at: &str) -> Option<&'a Run> {
    let opened = time::parse_iso(&pull.created_at)?;
    let closed = time::parse_iso(merged_at)?;
    let repo = pull.head.repo.as_ref().map(|r| &r.full_name);
    runs.iter()
        .filter(|run| run.event == "pull_request")
        .filter(|run| run.head_branch.as_ref() == Some(&pull.head.branch))
        .filter(|run| {
            let from = run.head_repository.as_ref().map(|r| &r.full_name);
            repo.is_none() || from == repo
        })
        .filter_map(|run| Some((time::parse_iso(&run.created_at)?, run)))
        .filter(|(at, _)| (opened..=closed).contains(at))
        .min_by_key(|(at, run)| (*at, run.id))
        .map(|(_, run)| run)
}

/// Judged by the jobs of the run's first attempt. `ci` only sums up the others, and fails on
/// every cancelled run, so on its own it says nothing failed.
fn verdict(run: u64) -> Result<Option<Verdict>, String> {
    let pages: Vec<JobPage> = pages(&format!("actions/runs/{run}/attempts/1/jobs?per_page=100"))?;
    let jobs: Vec<Job> = pages.into_iter().flat_map(|p| p.jobs).collect();
    let is = |job: &Job, any: &[&str]| job.conclusion.as_deref().is_some_and(|c| any.contains(&c));
    Ok(
        if jobs
            .iter()
            .any(|j| j.name != "ci" && is(j, &["failure", "timed_out"]))
        {
            Some(Verdict::Fail)
        } else if jobs.iter().all(|j| is(j, &["success", "skipped"]))
            && jobs.iter().any(|j| is(j, &["success"]))
        {
            Some(Verdict::Pass)
        } else {
            None
        },
    )
}

/// Top-level inline comments per PR, and the reviews that carried them.
fn count_reviews(records: &mut Records) -> Result<(), String> {
    let comments: Vec<Vec<Comment>> = pages("pulls/comments?per_page=100")?;
    let mut found: HashMap<u64, (u64, HashSet<Option<u64>>)> = HashMap::new();
    for comment in comments.into_iter().flatten() {
        if comment.in_reply_to_id.is_some() {
            continue;
        }
        let number = comment
            .pull_request_url
            .rsplit('/')
            .next()
            .and_then(|n| n.parse().ok())
            .ok_or_else(|| format!("no PR number in {}", comment.pull_request_url))?;
        let (count, reviews) = found.entry(number).or_default();
        *count += 1;
        reviews.insert(comment.pull_request_review_id);
    }
    for (number, record) in records {
        let (count, rounds) = found
            .get(number)
            .map_or((0, 0), |(count, reviews)| (*count, reviews.len() as u64));
        record.review_comments = count;
        record.review_rounds = rounds;
    }
    Ok(())
}

fn mark_reverts(records: &mut Records, start: i64) -> Result<(), String> {
    let since = time::utc(start)?;
    let commits: Vec<Vec<Commit>> = pages(&format!("commits?sha=main&since={since}&per_page=100"))?;
    // Oldest first, so a PR reverted twice keeps the first.
    for commit in commits.into_iter().flatten().rev() {
        let (shas, numbers) = reverted(&commit.commit.message);
        for (number, record) in records.iter_mut() {
            let named = numbers.contains(number)
                || record
                    .merge_commit
                    .as_ref()
                    .is_some_and(|merge| shas.iter().any(|sha| merge.starts_with(sha)));
            if named && record.reverted_by.is_none() {
                record.reverted_by = Some(commit.sha.clone());
            }
        }
    }
    Ok(())
}

/// The commits and PRs a commit message says it reverts. Only a subject starting with "revert"
/// and lines starting "This reverts" or "Reverts" count; prose about reverting does not.
fn reverted(message: &str) -> (Vec<&str>, Vec<u64>) {
    let (mut shas, mut numbers) = (Vec::new(), Vec::new());
    let mut lines = message.lines();
    let subject = lines.next().unwrap_or_default();
    if starts_with_revert(subject) {
        // A squash merge ends the subject with the number of the PR doing the reverting.
        let subject = match subject.rsplit_once(" (#") {
            Some((rest, own)) if own.ends_with(')') => rest,
            _ => subject,
        };
        match (subject.find('"'), subject.rfind('"')) {
            // `Revert "<title>"`: only the title's own PR, not ones it quotes in turn.
            (Some(open), Some(close)) if open < close => {
                numbers.extend(pr_numbers(&subject[open..close]).last());
            }
            _ => numbers.extend(pr_numbers(subject)),
        }
    }
    for line in lines {
        if let Some(rest) = line.strip_prefix("This reverts commit ") {
            let sha = rest.split(|c: char| !c.is_ascii_hexdigit()).next();
            shas.extend(sha.filter(|sha| sha.len() >= 7));
        } else if let Some(rest) = line
            .strip_prefix("This reverts ")
            .or_else(|| line.strip_prefix("Reverts "))
        {
            let rest = rest.strip_prefix(REPO).unwrap_or(rest);
            if rest.starts_with('#') {
                numbers.extend(pr_numbers(rest).next());
            }
        }
    }
    (shas, numbers)
}

fn starts_with_revert(subject: &str) -> bool {
    subject
        .split_at_checked("revert".len())
        .is_some_and(|(word, rest)| {
            word.eq_ignore_ascii_case("revert") && rest.starts_with([' ', ':', '(', '!'])
        })
}

/// Every `#<n>` in the text.
fn pr_numbers(text: &str) -> impl Iterator<Item = u64> + '_ {
    text.split('#').skip(1).filter_map(|after| {
        after
            .split(|c: char| !c.is_ascii_digit())
            .next()?
            .parse()
            .ok()
    })
}
