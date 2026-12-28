//! The `agent-review` check run on a commit: the only place it is read or written.

use crate::github::{self, Role};
use crate::state::{Finding, Loop, Reviewed, Source, Verdict};
use serde_json::{json, Value};

const NAME: &str = "agent-review";
/// Anyone with `checks: write` can use the name, so a run counts by the App that made it.
pub const REVIEWER_APP: u64 = 6_382_191;
/// GitHub refuses a longer summary.
const SUMMARY_LIMIT: usize = 65_000;

pub struct Check {
    id: u64,
    conclusion: String,
    title: String,
    summary: String,
    /// `None` on a check posted by hand or by a workflow that does not say.
    pub reviewed: Option<Reviewed>,
}

impl Check {
    pub fn passed(&self) -> bool {
        self.conclusion == "success"
    }

    /// Whether the review behind it looked at the diff the PR has now.
    pub fn covers(&self, state: &Loop, pr: &Value) -> Result<bool, String> {
        let Some(reviewed) = &self.reviewed else {
            return Ok(false);
        };
        if pr["base"]["ref"] == reviewed.base.as_str() {
            return Ok(true);
        }
        match &reviewed.patch {
            Some(patch) => Ok(live_patch(state, pr)? == *patch),
            None => Ok(false),
        }
    }
}

/// The patch-id of the PR's whole diff as it stands, or why there is none to go by.
pub fn live_patch(state: &Loop, pr: &Value) -> Result<String, String> {
    let head = pr["head"]["sha"].as_str().ok_or("the PR has no head sha")?;
    let base = pr["base"]["ref"]
        .as_str()
        .ok_or("the PR has no base branch")?;
    let diff = github::diff(state, base, head)
        .map_err(|e| format!("GitHub gave no diff for {head}: {e}"))?;
    // A diff cut short could match another cut short at the same place.
    let files = diff
        .split(|&b| b == b'\n')
        .filter(|line| line.starts_with(b"diff --git "))
        .count() as u64;
    if pr["changed_files"].as_u64() != Some(files) {
        return Err(format!(
            "the diff GitHub gave for {head} does not hold all the files the PR changes"
        ));
    }
    let id = github::patch_id(&diff)?;
    if id.is_empty() {
        return Err(format!("the diff at {head} has no change to compare"));
    }
    Ok(id)
}

/// What the check on a commit is to say.
pub struct Wanted {
    pub passed: bool,
    pub title: String,
    pub summary: String,
    pub reviewed: Option<Reviewed>,
}

impl Wanted {
    fn conclusion(&self) -> &'static str {
        if self.passed {
            "success"
        } else {
            "failure"
        }
    }

    fn is(&self, check: &Check) -> bool {
        check.conclusion == self.conclusion()
            && check.title == self.title
            && check.summary == self.summary
            && self
                .reviewed
                .as_ref()
                .is_none_or(|reviewed| check.reviewed.as_ref() == Some(reviewed))
    }
}

/// The reviewer App's `agent-review` run on `sha`, if it has one.
pub fn on(state: &Loop, sha: &str) -> Result<Option<Check>, String> {
    let path =
        format!("commits/{sha}/check-runs?check_name={NAME}&app_id={REVIEWER_APP}&per_page=100");
    let answer = github::get(state, &path)?;
    let runs = answer["check_runs"]
        .as_array()
        .ok_or_else(|| format!("{path}: no check_runs"))?;
    let text = |v: &Value| v.as_str().unwrap_or_default().to_owned();
    Ok(runs
        .iter()
        .filter(|run| run["name"] == NAME && run["app"]["id"] == REVIEWER_APP)
        .filter_map(|run| {
            Some(Check {
                id: run["id"].as_u64()?,
                // A run that has not finished has no conclusion, so it has not passed.
                conclusion: text(&run["conclusion"]),
                title: text(&run["output"]["title"]),
                summary: text(&run["output"]["summary"]),
                reviewed: serde_json::from_str(&text(&run["external_id"])).ok(),
            })
        })
        .max_by_key(|check| check.id))
}

/// Why no check can be posted here. Never with the user's login in the reviewer App's place.
pub fn unavailable(state: &Loop) -> Result<Option<String>, String> {
    let Some(who) = github::whoami(state)? else {
        return Ok(Some("as-agent is not installed".to_owned()));
    };
    if let Some(error) = who["reviewer"]["error"].as_str() {
        return Err(format!("as-agent whoami: {error}"));
    }
    Ok((who["reviewer"]["installed"] != true)
        .then(|| format!("the reviewer App is not installed on {}", state.repo)))
}

/// Makes `sha` say `wanted`, given the run it has now. Nothing is sent when it already does.
pub fn put(state: &Loop, sha: &str, now: Option<&Check>, wanted: &Wanted) -> Result<(), String> {
    if now.is_some_and(|check| wanted.is(check)) {
        return Ok(());
    }
    let mut body = json!({
        "name": NAME,
        "status": "completed",
        "conclusion": wanted.conclusion(),
        "output": {"title": wanted.title, "summary": wanted.summary},
    });
    // Left out, a PATCH keeps what the run has.
    if let Some(reviewed) = &wanted.reviewed {
        body["external_id"] = serde_json::to_string(reviewed)
            .map_err(|e| e.to_string())?
            .into();
    }
    let (method, path) = match now {
        Some(check) => ("PATCH", format!("check-runs/{}", check.id)),
        None => {
            body["head_sha"] = sha.into();
            ("POST", "check-runs".to_owned())
        }
    };
    github::write(state, Role::Reviewer, method, &path, &body, ".html_url")?;
    Ok(())
}

fn line(finding: &Finding) -> String {
    let place = match (&finding.file, finding.line) {
        (Some(file), Some(line)) => format!(" {file}:{line}"),
        (Some(file), None) => format!(" {file}"),
        _ => String::new(),
    };
    // A person's words stay where they wrote them.
    if finding.source == Source::Person {
        format!("- {}:{place} a comment on the PR", finding.id)
    } else {
        let severity = format!("{:?}", finding.severity).to_lowercase();
        format!("- {} ({severity}){place}: {}", finding.id, finding.title)
    }
}

fn verdict_of(state: &Loop) -> Wanted {
    let blockers: Vec<&Finding> = state.blockers().collect();
    let mut lines: Vec<String> = Vec::new();
    let title = match state.verdict {
        Verdict::Clean => {
            lines.push("No finding blocks.".to_owned());
            "Clean".to_owned()
        }
        Verdict::Blocking => {
            let ids: Vec<&str> = blockers.iter().map(|f| f.id.as_str()).collect();
            format!("Blocking: {}", ids.join(", "))
        }
        Verdict::Incomplete => {
            lines.extend(
                state
                    .rounds
                    .last()
                    .into_iter()
                    .flat_map(|round| &round.problems)
                    .map(|problem| format!("- {problem}")),
            );
            "Incomplete review".to_owned()
        }
    };
    lines.extend(blockers.into_iter().map(line));
    Wanted {
        passed: state.verdict == Verdict::Clean,
        title,
        summary: lines.join("\n").chars().take(SUMMARY_LIMIT).collect(),
        reviewed: state.reviewed.clone(),
    }
}

/// Brings the reviewed commit's check to the recorded verdict. A note says why none was posted.
pub fn follow(state: &Loop) -> Result<Option<String>, String> {
    if let Some(why) = unavailable(state)? {
        return Ok(Some(why));
    }
    if github::pr(state)?["state"] != "open" {
        return Ok(Some("the PR is no longer open".to_owned()));
    }
    let now = on(state, &state.head)?;
    put(state, &state.head, now.as_ref(), &verdict_of(state))?;
    Ok(None)
}
