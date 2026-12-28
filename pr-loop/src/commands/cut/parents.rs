//! Which of the PRs found count: their commits stay below the cut.

use super::search::{branch_name, commit_prs, is_merged, merge_sha, number_of, own_branch, Found};
use super::{contains, doubts, fetch, git, guess, here, NAME_THE_PARENT};
use crate::github;
use crate::state::Loop;
use crate::Failure;
use serde_json::Value;
use std::collections::{BTreeMap, BTreeSet};

/// A parent whose commits stay below the cut.
pub struct Parent {
    pub number: u64,
    /// The final head, and the one before each force-push.
    pub heads: Vec<String>,
    pub last: String,
    /// The revision of its merge commit's first parent: what the base held before it landed.
    pub before_merge_rev: Option<String>,
    /// Its branch, when that is one of this repo's.
    pub branch: Option<String>,
}

/// The final head, and the one before each force-push; `None` where GitHub records none.
fn recorded_heads(state: &Loop, number: u64, pr: &Value) -> Result<Vec<Option<String>>, Failure> {
    let last = pr["head"]["sha"].as_str().ok_or("a PR has no head sha")?;
    let mut heads = vec![Some(last.to_owned())];
    for event in github::force_pushes(state, number)? {
        heads.push(event["beforeCommit"]["oid"].as_str().map(str::to_owned));
    }
    Ok(heads)
}

/// Those of the recorded heads that are still to be had, all of them here afterwards, saying so on
/// stderr when one is not.
pub fn reachable_heads(state: &Loop, number: u64, pr: &Value) -> Result<BTreeSet<String>, Failure> {
    let recorded = recorded_heads(state, number, pr)?;
    let all = recorded.len();
    let mut heads = Vec::new();
    for sha in recorded.into_iter().flatten() {
        if fetch(&sha)? {
            heads.push(sha);
        }
    }
    if heads.len() < all {
        eprintln!(
            "an earlier head of #{number} could not be checked: GitHub no longer has it, or never \
             recorded it"
        );
    }
    Ok(heads.into_iter().collect())
}

fn last_heads(parents: &[(u64, &Value)]) -> BTreeSet<String> {
    parents
        .iter()
        .filter_map(|(_, pr)| pr["head"]["sha"].as_str().map(str::to_owned))
        .collect()
}

impl Found {
    pub fn child_branch(&self) -> Option<&str> {
        own_branch(&self.repo, &self.child)
    }

    /// The parents that landed in `onto` or in another that counts, and the open one `onto` is the
    /// branch of. Their heads are here afterwards.
    pub fn counting(
        &self,
        state: &Loop,
        onto: &str,
        onto_sha: &str,
        head: &str,
        child_branch: Option<&str>,
    ) -> Result<Vec<Parent>, Failure> {
        let mut counted: BTreeMap<u64, Parent> = BTreeMap::new();
        loop {
            let before = counted.len();
            for (&number, pr) in &self.candidates {
                if counted.contains_key(&number)
                    || !self.counts(pr, onto, onto_sha, counted.values())?
                {
                    continue;
                }
                let parent = match self.read(state, number, pr) {
                    Ok(parent) => parent,
                    Err(failure) => {
                        let parents =
                            self.possible_parents(&counted, onto, onto_sha, head, child_branch)?;
                        let heads = last_heads(&parents);
                        return Err(failure.guessing(guess(head, onto_sha, &heads).as_deref()));
                    }
                };
                counted.insert(number, parent);
            }
            if counted.len() == before {
                break;
            }
        }
        if counted.is_empty() {
            let parents = self.possible_parents(&counted, onto, onto_sha, head, child_branch)?;
            return Err(self.none_counts(state, &parents, onto, onto_sha, head));
        }
        Ok(counted.into_values().collect())
    }

    /// Adds the merged PRs of the lowest commit above `cut` that count: the branch may sit on one
    /// its bases never named. Any other found here is left out, so that it brings no refusal.
    /// Whether it added one.
    pub fn ask_above(
        &mut self,
        state: &Loop,
        cut: &str,
        head: &str,
        onto: &str,
        onto_sha: &str,
        counted: &[Parent],
    ) -> Result<bool, String> {
        let above = git(&["rev-list", "--reverse", "--topo-order", head, "--not", cut])?;
        let Some(lowest) = above.lines().next() else {
            return Ok(false);
        };
        let mut added = false;
        for pr in commit_prs(state, lowest)? {
            if is_merged(&pr) && self.counts(&pr, onto, onto_sha, counted)? {
                let number = number_of(&pr)?;
                if self.add(number, pr) {
                    self.joined.insert(number);
                    added = true;
                }
            }
        }
        Ok(added)
    }

    /// The PRs found that count or are not the branch's own work, and the named one. A merged PR from
    /// the new base's branch that does not count is a release, and no parent.
    fn possible_parents(
        &self,
        counted: &BTreeMap<u64, Parent>,
        onto: &str,
        onto_sha: &str,
        head: &str,
        child_branch: Option<&str>,
    ) -> Result<Vec<(u64, &Value)>, String> {
        let mut parents = Vec::new();
        for (&number, pr) in &self.candidates {
            let release = is_merged(pr) && own_branch(&self.repo, pr) == Some(branch_name(onto));
            if self.named == Some(number)
                || self.counts(pr, onto, onto_sha, counted.values())?
                || !(release || self.is_the_branchs_work(number, pr, head, onto, child_branch)?)
            {
                parents.push((number, pr));
            }
        }
        Ok(parents)
    }

    fn none_counts(
        &self,
        state: &Loop,
        parents: &[(u64, &Value)],
        onto: &str,
        onto_sha: &str,
        head: &str,
    ) -> Failure {
        // For a parent the search cannot see.
        let unseen = format!(
            "GitHub links no PR to the old commits of a parent rewritten since: {NAME_THE_PARENT}; \
             if it was never stacked, an ordinary rebase does"
        );
        // A named parent is always among `parents`.
        if parents.is_empty() {
            let searched = if self.by_commit() {
                "no PR this branch could be built on has the branch of this PR's base, or of one \
                 it had before, or holds one of its commits"
            } else {
                "the PRs found by this PR's bases, and by theirs, are this branch's own work, and \
                 the commits' PRs were not asked for"
            };
            return Failure::cant_tell(&format!("no parent PR: {searched}\n{unseen}"));
        }
        let numbers: Vec<String> = parents.iter().map(|(n, _)| format!("#{n}")).collect();
        let mut why = format!(
            "none of the parents ({}) was merged into {onto} (is {onto} fetched?), and an open \
             one counts only onto its own branch",
            numbers.join(", ")
        );
        if self.by_commit() {
            why = format!("{why}\n{unseen}");
        }
        // Only for the guess: a parent that does not count may be long gone.
        let heads: BTreeSet<String> = parents
            .iter()
            .filter_map(|&(number, pr)| reachable_heads(state, number, pr).ok())
            .flatten()
            .collect();
        Failure::cant_tell(&why).guessing(guess(head, onto_sha, &heads).as_deref())
    }

    fn counts<'a>(
        &self,
        pr: &Value,
        onto: &str,
        onto_sha: &str,
        counted: impl IntoIterator<Item = &'a Parent>,
    ) -> Result<bool, String> {
        // An open PR's `merge_commit_sha` is GitHub's trial merge, so `merged_at` is asked first.
        if !is_merged(pr) {
            let branch = own_branch(&self.repo, pr);
            return Ok(pr["state"] == "open" && branch == Some(branch_name(onto)));
        }
        let merge = merge_sha(pr)?;
        // A merge commit this repo lacks is behind none of its refs.
        if !here(merge) {
            return Ok(false);
        }
        if contains(onto_sha, merge)? {
            return Ok(true);
        }
        for parent in counted {
            if contains(&parent.last, merge)? {
                return Ok(true);
            }
            // A head since rewritten proves a landing only if the work outlived the rewrite.
            for head in &parent.heads {
                if contains(head, merge)? && doubts::still_holds(parent, merge, onto_sha)? {
                    return Ok(true);
                }
            }
        }
        Ok(false)
    }

    fn read(&self, state: &Loop, number: u64, pr: &Value) -> Result<Parent, Failure> {
        let mut heads = Vec::new();
        for sha in recorded_heads(state, number, pr)? {
            let Some(sha) = sha else {
                return Err(Failure::cant_tell(&format!(
                    "GitHub does not record the head of #{number} before one of its force-pushes"
                )));
            };
            if !fetch(&sha)? {
                return Err(Failure::cant_tell(&format!(
                    "GitHub no longer has {sha}, an earlier head of a parent"
                )));
            }
            heads.push(sha);
        }
        let before_merge_rev = if is_merged(pr) {
            Some(format!("{}^", merge_sha(pr)?))
        } else {
            None
        };
        Ok(Parent {
            number,
            last: heads[0].clone(),
            heads,
            before_merge_rev,
            branch: own_branch(&self.repo, pr).map(str::to_owned),
        })
    }
}
