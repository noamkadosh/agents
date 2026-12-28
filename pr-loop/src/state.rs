//! The result file, and the one place a verdict is worked out from it.

use serde::{Deserialize, Serialize};
use std::fs;
use std::path::Path;

const VERSION: u32 = 1;
/// Three review-and-fix rounds, then one that only reports.
pub const LAST_ROUND: usize = 4;

/// Held until dropped, or until the process dies. The lock is on a sibling file because `save`
/// replaces the result file itself.
pub fn lock(path: &str) -> Result<fs::File, String> {
    let lock = format!("{path}.lock");
    let failed = |e: std::io::Error| format!("{lock}: {e}");
    let file = fs::File::options()
        .create(true)
        .append(true)
        .open(&lock)
        .map_err(failed)?;
    file.lock().map_err(failed)?;
    Ok(file)
}

#[derive(Serialize, Deserialize, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Debug)]
#[serde(rename_all = "lowercase")]
pub enum Severity {
    Low,
    Medium,
    High,
    Critical,
}

#[derive(Serialize, Deserialize, Clone, Copy, PartialEq, Eq, Debug)]
#[serde(rename_all = "lowercase")]
pub enum Confidence {
    Confirmed,
    Plausible,
}

#[derive(Serialize, Deserialize, Clone, Copy, PartialEq, Eq, Debug)]
#[serde(rename_all = "lowercase")]
pub enum Source {
    Review,
    Person,
    Outsider,
    Bot,
}

#[derive(Serialize, Deserialize, Clone, Copy, PartialEq, Eq, Debug)]
#[serde(rename_all = "lowercase")]
pub enum State {
    Open,
    Fixed,
    Deferred,
    Answered,
    Decided,
    /// A person's finding whose thread was resolved or whose review a person dismissed.
    Withdrawn,
}

#[derive(Serialize, Deserialize, Clone, Copy, PartialEq, Eq, Debug)]
#[serde(rename_all = "lowercase")]
pub enum Verdict {
    Clean,
    Blocking,
    Incomplete,
}

/// Where the user said something: a comment GitHub vouches for, or their quoted words.
#[derive(Serialize, Deserialize, Clone, Debug)]
pub struct Said {
    pub comment: Option<u64>,
    pub quote: Option<String>,
    pub from: Option<String>,
}

#[derive(Serialize, Deserialize, Clone, Debug)]
pub struct Decision {
    pub reason: String,
    #[serde(flatten)]
    pub said: Said,
}

#[derive(Serialize, Deserialize, Clone, Debug)]
#[serde(rename_all = "camelCase")]
pub struct Fix {
    pub head: String,
    /// Heads reviewed before the fix was marked, its own excluded: it is not in those.
    pub unfixed_at: Vec<String>,
}

#[derive(Serialize, Deserialize, Clone, Debug)]
#[serde(rename_all = "camelCase")]
pub struct Finding {
    pub id: String,
    pub source: Source,
    pub round: usize,
    pub severity: Severity,
    pub confidence: Confidence,
    pub file: Option<String>,
    pub line: Option<u64>,
    pub title: String,
    pub detail: String,
    pub scenario: Option<String>,
    /// What a later report under this id replaced, when it changed the title or file.
    pub earlier: Vec<String>,
    /// The body of an approving review, which never blocks.
    pub approval: bool,
    /// Times the person has edited the comment.
    pub edits: u32,
    pub blocks: bool,
    pub state: State,
    /// Why it is deferred.
    pub reason: Option<String>,
    pub decision: Option<Decision>,
    pub fix: Option<Fix>,
    /// The head it was last raised against; a fix has to land in another.
    pub raised_at: String,
    /// The line comment a reply to a person goes under.
    pub thread: Option<u64>,
    pub reply: Option<String>,
    /// What the last reply was about, so the same news is not sent twice.
    pub replied: Option<String>,
    pub posted: bool,
}

impl Finding {
    /// Outsiders' and bots' comments are only listed.
    pub fn actionable(&self) -> bool {
        matches!(self.source, Source::Review | Source::Person)
    }

    fn settled(&self, head: &str) -> bool {
        match self.state {
            State::Open | State::Deferred => false,
            State::Fixed => self
                .fix
                .as_ref()
                .is_some_and(|fix| !fix.unfixed_at.iter().any(|h| h == head)),
            State::Answered | State::Decided | State::Withdrawn => true,
        }
    }

    pub fn reply_key(&self) -> String {
        let news = match (&self.fix, self.state) {
            (Some(fix), State::Fixed) => format!("fixed:{}", fix.head),
            // Left open again after another review is news again.
            (_, State::Open) => format!("open:{}", self.raised_at),
            _ => format!("{:?}", self.state).to_lowercase(),
        };
        match self.edits {
            0 => news,
            n => format!("{news}:edit{n}"),
        }
    }
}

#[derive(Serialize, Deserialize, Clone, Debug)]
pub struct Round {
    pub series: u32,
    pub round: usize,
    pub head: String,
    pub complete: bool,
    /// What was wrong with a reviewer report.
    pub problems: Vec<String>,
}

#[derive(Serialize, Deserialize, Clone, Debug)]
pub struct Request {
    pub series: u32,
    #[serde(flatten)]
    pub said: Said,
}

/// What a review looked at. It is posted as the check's `external_id`.
#[derive(Serialize, Deserialize, Clone, PartialEq, Eq, Debug)]
pub struct Reviewed {
    /// The PR's base branch at the time.
    pub base: String,
    /// The patch-id of the PR's diff, when GitHub gave all of it.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub patch: Option<String>,
}

#[derive(Serialize, Deserialize, Clone, Debug)]
#[serde(rename_all = "camelCase")]
pub struct Loop {
    pub version: u32,
    pub repo: String,
    pub pr: u64,
    /// The commit of the latest review, the only one `verdict` holds for.
    pub head: String,
    /// Set by `record` alone, so it stays true after a retarget. Older files have none.
    pub reviewed: Option<Reviewed>,
    pub series: u32,
    pub round: usize,
    pub limit_reached: bool,
    pub verdict: Verdict,
    pub rounds: Vec<Round>,
    pub requests: Vec<Request>,
    pub findings: Vec<Finding>,
}

impl Loop {
    pub fn new(repo: &str, pr: u64) -> Self {
        Self {
            version: VERSION,
            repo: repo.to_owned(),
            pr,
            head: String::new(),
            reviewed: None,
            series: 1,
            round: 0,
            limit_reached: false,
            verdict: Verdict::Incomplete,
            rounds: Vec::new(),
            requests: Vec::new(),
            findings: Vec::new(),
        }
    }

    pub fn load(path: &str) -> Result<Self, String> {
        let text = fs::read_to_string(path).map_err(|e| format!("{path}: {e}"))?;
        let state: Self = serde_json::from_str(&text).map_err(|e| format!("{path}: {e}"))?;
        if state.version != VERSION {
            return Err(format!(
                "result file is version {}, this pr-loop writes {VERSION}",
                state.version
            ));
        }
        Ok(state)
    }

    pub fn blockers(&self) -> impl Iterator<Item = &Finding> {
        self.findings
            .iter()
            .filter(|f| f.actionable() && f.blocks && !f.settled(&self.head))
    }

    fn judge(&self) -> Verdict {
        if !self.rounds.last().is_some_and(|r| r.complete) {
            Verdict::Incomplete
        } else if self.blockers().next().is_some() {
            Verdict::Blocking
        } else {
            Verdict::Clean
        }
    }

    pub fn rounds_in_series(&self) -> usize {
        self.rounds
            .iter()
            .filter(|r| r.series == self.series)
            .count()
    }

    /// Recomputes everything derived, then replaces the file in one step.
    pub fn save(&mut self, path: &str) -> Result<(), String> {
        self.round = self.rounds_in_series();
        self.limit_reached = self.round >= LAST_ROUND;
        self.verdict = self.judge();
        let text = serde_json::to_string_pretty(self).map_err(|e| e.to_string())?;
        let tmp = format!("{path}.{}.tmp", std::process::id());
        fs::write(&tmp, format!("{text}\n"))
            .and_then(|()| fs::rename(&tmp, Path::new(path)))
            .map_err(|e| format!("{path}: {e}"))
    }

    pub fn find(&mut self, id: &str) -> Result<&mut Finding, String> {
        self.findings
            .iter_mut()
            .find(|f| f.id == id)
            .ok_or_else(|| format!("no finding {id}"))
    }
}
