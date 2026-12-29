//! Per-repo bans from `.claude/agent-guard.toml`. Add-only: under strictest-verdict-wins a repo
//! entry can tighten a global ask into a deny, but never loosen a global verdict. It sits last in
//! `RULES` so a global rule's reason is the one shown on a tie. Only Bash calls are matched.
use std::cell::OnceCell;
use std::io::ErrorKind;
use std::path::Path;

use regex::Regex;
use serde::Deserialize;

use super::wrappers::unwrapped;
use crate::call::Call;
use crate::log;
use crate::normalise::Segment;
use crate::verdict::{Decision, Verdict};

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct File {
    #[serde(default)]
    rule: Vec<Entry>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Entry {
    pattern: String,
    decision: Decision,
    reason: String,
    /// Match `pattern` against what each command's wrappers run, not the command as written.
    #[serde(default)]
    after_wrappers: bool,
    /// A command that matches this too is left alone, by this rule only.
    except: Option<String>,
}

impl<'de> Deserialize<'de> for Decision {
    fn deserialize<D: serde::Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        match String::deserialize(d)?.as_str() {
            "deny" => Ok(Decision::Deny),
            "ask" => Ok(Decision::Ask),
            other => Err(serde::de::Error::custom(format!(
                "decision must be \"deny\" or \"ask\", got \"{other}\""
            ))),
        }
    }
}

pub(super) fn toplevel(dir: &Path) -> Option<&Path> {
    dir.ancestors().find(|d| d.join(".git").exists())
}

fn verdict(id: &str, decision: Decision, reason: String) -> Verdict {
    match decision {
        Decision::Deny => Verdict::deny(id, reason),
        Decision::Ask => Verdict::ask(id, reason),
    }
}

pub fn check(call: &Call) -> Option<Verdict> {
    // The directory a segment effectively runs in decides which repo's file applies to it.
    let mut repos: Vec<(&Path, Vec<&Segment>)> = Vec::new();
    for seg in call.repo_segments() {
        let Some(top) = toplevel(&seg.dir) else {
            continue;
        };
        match repos.iter_mut().find(|(t, _)| *t == top) {
            Some((_, segments)) => segments.push(seg),
            None => repos.push((top, vec![seg])),
        }
    }
    strictest(
        repos
            .into_iter()
            .filter_map(|(top, segments)| check_repo(top, &segments)),
    )
}

/// The first deny, else the first ask, so one repo's ask never hides another's deny.
fn strictest(verdicts: impl IntoIterator<Item = Verdict>) -> Option<Verdict> {
    let mut first_ask = None;
    for v in verdicts {
        match v.decision {
            Decision::Deny => return Some(v),
            Decision::Ask => first_ask = first_ask.or(Some(v)),
        }
    }
    first_ask
}

fn check_repo(top: &Path, segments: &[&Segment]) -> Option<Verdict> {
    let path = top.join(".claude/agent-guard.toml");
    let text = match std::fs::read_to_string(&path) {
        Ok(text) => text,
        Err(e) => {
            if !matches!(e.kind(), ErrorKind::NotFound | ErrorKind::NotADirectory) {
                log::repo_config_unreadable(top, &path, &e);
            }
            return None;
        }
    };
    let broken = |e: String| {
        Verdict::ask(
            "repo:config",
            format!(
                "{} is malformed: {e}. To go on, fix that file.",
                path.display()
            ),
        )
        .with_question("Or approve this call.")
    };
    let file: File = match toml::from_str(&text) {
        Ok(file) => file,
        Err(e) => return Some(broken(e.to_string())),
    };
    let mut hits = Vec::new();
    let written = OnceCell::new();
    let behind = OnceCell::new();
    for (n, entry) in file.rule.into_iter().enumerate() {
        let compile = |field: &str, pattern: &str| {
            Regex::new(pattern).map_err(|e| broken(format!("rule {} {field}: {e}", n + 1)))
        };
        let except = entry.except.as_deref().map(|p| compile("except", p));
        let (re, except) = match (compile("pattern", &entry.pattern), except.transpose()) {
            (Ok(re), Ok(except)) => (re, except),
            (Err(verdict), _) | (_, Err(verdict)) => {
                hits.push(verdict);
                continue;
            }
        };
        let texts: &Vec<String> = if entry.after_wrappers {
            behind.get_or_init(|| segments.iter().flat_map(|s| unwrapped(s)).collect())
        } else {
            written.get_or_init(|| segments.iter().map(|s| s.quoted_text()).collect())
        };
        let spared = |t: &str| except.as_ref().is_some_and(|e| e.is_match(t));
        if texts.iter().any(|t| re.is_match(t) && !spared(t)) {
            hits.push(verdict(
                &format!("repo:{}", n + 1),
                entry.decision,
                entry.reason,
            ));
        }
    }
    strictest(hits)
}
