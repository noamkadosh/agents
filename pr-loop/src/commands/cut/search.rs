//! Which PRs a branch may be stacked on, and what GitHub's answers say about each.

use crate::github;
use crate::state::Loop;
use serde_json::Value;
use std::collections::{BTreeMap, BTreeSet};

pub struct Found {
    /// Every PR the search turned up: a candidate parent, whether it counts or not.
    pub(super) candidates: BTreeMap<u64, Value>,
    /// The PRs of the branch's commits were asked for. GitHub links none to a commit its PR has
    /// since rewritten.
    pub commits_asked: bool,
    /// That search added to what the bases gave.
    pub commits_added: bool,
    /// The PRs found only by the lowest commit above a cut.
    pub(super) joined: BTreeSet<u64>,
    /// The bases each of them, and the child, has or had.
    pub(super) bases: BTreeMap<u64, BTreeSet<String>>,
    pub(super) child: Value,
    pub(super) child_number: Option<u64>,
    pub(super) named: Option<u64>,
    pub(super) repo: String,
    /// Base branches already looked up, so that two PRs naming each other's branch don't loop.
    branches: BTreeSet<String>,
}

/// The candidates: the named PR, the PRs whose head is a base this PR has or had, and, repeating for
/// each of those, theirs.
///
/// The PRs that the branch's commits belong to are added when the first two kinds give nothing but
/// PRs headed by the new base's branch, or nothing at all. Such a PR is a release or a sync, which
/// says nothing about what this branch sits on. `cut` asks for more later: every commit's PRs if
/// the cut is in no parent's head, and the merged PRs of the lowest commit above each cut.
pub fn find(
    state: &Loop,
    child: Option<u64>,
    named: Option<u64>,
    head: &str,
    onto: &str,
    onto_sha: &str,
) -> Result<Found, String> {
    let mut found = Found {
        candidates: BTreeMap::new(),
        commits_asked: false,
        commits_added: false,
        joined: BTreeSet::new(),
        bases: BTreeMap::new(),
        child: Value::Null,
        child_number: child,
        named,
        repo: state.repo.clone(),
        branches: BTreeSet::new(),
    };
    if let Some(number) = named {
        found.add(number, github::get(state, &format!("pulls/{number}"))?);
    }
    if let Some(number) = child {
        found.child = github::get(state, &format!("pulls/{number}"))?;
        let pr = found.child.clone();
        found.under(state, number, &pr)?;
    }
    let onto_branch = branch_name(onto);
    let only_new_base = found
        .candidates
        .values()
        .all(|pr| own_branch(&state.repo, pr) == Some(onto_branch));
    if only_new_base {
        found.ask_commits(state, head, onto_sha)?;
    } else {
        found.further(state)?;
    }
    Ok(found)
}

impl Found {
    /// Adds the PRs the branch's commits belong to, and what their bases lead to.
    pub fn ask_commits(&mut self, state: &Loop, head: &str, onto_sha: &str) -> Result<(), String> {
        let before = self.candidates.len();
        for sha in super::git(&["rev-list", head, "--not", onto_sha])?.lines() {
            for pr in commit_prs(state, sha)? {
                self.add(number_of(&pr)?, pr);
            }
        }
        self.commits_asked = true;
        self.commits_added = self.candidates.len() > before;
        self.further(state)
    }

    /// Whether the commits' PRs were asked for with no parent named.
    pub fn by_commit(&self) -> bool {
        self.commits_asked && self.named.is_none()
    }

    /// Whether `number` is a new candidate: not the child, and not found before.
    pub(super) fn add(&mut self, number: u64, pr: Value) -> bool {
        let new = Some(number) != self.child_number && !self.candidates.contains_key(&number);
        if new {
            self.candidates.insert(number, pr);
        }
        new
    }

    /// Adds the PRs whose head is a base `pr` has or had.
    fn under(&mut self, state: &Loop, number: u64, pr: &Value) -> Result<(), String> {
        let (owner, _) = github::owner_and_name(state)?;
        let bases = bases(state, number, pr)?;
        for base in &bases {
            if !self.branches.insert(base.clone()) {
                continue;
            }
            let path = format!(
                "pulls?state=all&head={owner}:{}&per_page=100",
                query_value(base)
            );
            for pr in github::listed(state, &path)? {
                self.add(number_of(&pr)?, pr);
            }
        }
        self.bases.insert(number, bases);
        Ok(())
    }

    /// Repeats the search for each parent's own bases until it adds none.
    fn further(&mut self, state: &Loop) -> Result<(), String> {
        while let Some((number, pr)) = self
            .candidates
            .iter()
            .find(|(number, _)| !self.bases.contains_key(number))
            .map(|(&number, pr)| (number, pr.clone()))
        {
            self.under(state, number, &pr)?;
        }
        Ok(())
    }
}

pub(super) fn commit_prs(state: &Loop, sha: &str) -> Result<Vec<Value>, String> {
    let path = format!("commits/{sha}/pulls?per_page=100");
    match github::listed(state, &path) {
        // GitHub's 422 for a commit that was never pushed: no PR has it.
        Err(why) if why.contains("No commit found for SHA") => Ok(Vec::new()),
        listed => listed,
    }
}

pub(super) fn number_of(pr: &Value) -> Result<u64, String> {
    Ok(pr["number"].as_u64().ok_or("a listed PR has no number")?)
}

/// The branch a `--onto` such as `origin/main` names.
pub fn branch_name(onto: &str) -> &str {
    ["refs/remotes/origin/", "refs/heads/", "origin/"]
        .iter()
        .find_map(|prefix| onto.strip_prefix(prefix))
        .unwrap_or(onto)
}

pub fn is_merged(pr: &Value) -> bool {
    !pr["merged_at"].is_null()
}

pub fn merge_sha(pr: &Value) -> Result<&str, &'static str> {
    pr["merge_commit_sha"]
        .as_str()
        .ok_or("a merged PR has no merge commit")
}

/// Its head branch, when that is one of `repo`'s and not a fork's.
pub fn own_branch<'a>(repo: &str, pr: &'a Value) -> Option<&'a str> {
    // An explicit null is a deleted fork.
    let elsewhere = pr["head"].get("repo").is_some_and(|head_repo| {
        head_repo["full_name"]
            .as_str()
            .is_none_or(|name| !name.eq_ignore_ascii_case(repo))
    });
    pr["head"]["ref"].as_str().filter(|_| !elsewhere)
}

/// A branch name may hold characters that would end or split a query parameter.
fn query_value(value: &str) -> String {
    value
        .bytes()
        .map(|byte| {
            if byte.is_ascii_alphanumeric() || b"-._/".contains(&byte) {
                char::from(byte).to_string()
            } else {
                format!("%{byte:02X}")
            }
        })
        .collect()
}

fn bases(state: &Loop, number: u64, pr: &Value) -> Result<BTreeSet<String>, String> {
    let now = pr["base"]["ref"]
        .as_str()
        .ok_or_else(|| format!("PR #{number} has no base branch"))?;
    let mut bases = BTreeSet::from([now.to_owned()]);
    for event in github::base_changes(state, number)? {
        let before = event["previousRefName"]
            .as_str()
            .or_else(|| event["oldBase"].as_str())
            .ok_or("a base change names no earlier base")?;
        bases.insert(before.to_owned());
    }
    Ok(bases)
}
