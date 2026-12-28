//! The PRs found that don't count: which of them are the branch's own work, and the refusal when one
//! that isn't holds commits above the cut.

use super::parents::{reachable_heads, Parent};
use super::search::{branch_name, is_merged, merge_sha, own_branch, Found};
use super::{contains, fetch, guess, here, holds_any, remote_tip};
use crate::state::Loop;
use crate::Failure;
use serde_json::Value;
use std::collections::BTreeSet;

/// The branch being cut, and where.
pub struct Child<'a> {
    pub cut: &'a str,
    pub head: &'a str,
    pub onto: &'a str,
    pub onto_sha: &'a str,
    pub branch: Option<&'a str>,
}

impl Found {
    /// Refuses when commits above the cut are also held by a parent that doesn't count, which the
    /// branch may be stacked on all the same.
    pub fn held_above(
        &self,
        state: &Loop,
        counted: &[Parent],
        child: &Child,
    ) -> Result<(), Failure> {
        for (&number, pr) in &self.candidates {
            if counted.iter().any(|parent| parent.number == number)
                || self.is_the_branchs_work(number, pr, child.head, child.onto, child.branch)?
            {
                continue;
            }
            let heads = reachable_heads(state, number, pr)?;
            if !holds_any(child.head, child.cut, &heads)? {
                continue;
            }
            let stale = behind_origin(pr, child.onto)?;
            let why = if let Some(merge) = stale {
                format!(
                    "commits above the cut are also #{number}'s, whose merge commit {merge} is on \
                     origin's {branch}, and that {branch} is not in this clone: fetch, then run \
                     again",
                    branch = branch_name(child.onto)
                )
            } else {
                format!(
                    "commits above the cut are also #{number}'s, a parent that was not merged into \
                     the new base or into a parent that counts"
                )
            };
            let mut all = heads;
            all.extend(counted.iter().flat_map(|parent| parent.heads.clone()));
            let best = guess(child.head, child.onto_sha, &all);
            let mut failure = Failure::cant_tell(&why).guessing(best.as_deref());
            if stale.is_none() {
                failure.reason.push_str(&format!(
                    "\nif #{number} is built on this branch, the cut is, not verified: {}",
                    child.cut
                ));
            }
            return Err(failure);
        }
        Ok(())
    }

    /// Merged into the branch, or, while unmerged, an earlier PR of it or one stacked on it.
    ///
    /// A merge commit in `head` also gets there through the new base, so it says nothing of a PR
    /// whose branch is under the child, or that was named as its parent.
    pub(super) fn is_the_branchs_work(
        &self,
        number: u64,
        pr: &Value,
        head: &str,
        onto: &str,
        child_branch: Option<&str>,
    ) -> Result<bool, String> {
        if is_merged(pr) {
            // A rebase can drop the merge commit and keep what it brought.
            if child_branch.is_some_and(|branch| self.merged_into(pr, branch, branch_name(onto))) {
                return Ok(true);
            }
            let under = own_branch(&self.repo, pr)
                .is_some_and(|name| self.under_the_child().contains(name));
            if under || self.named == Some(number) {
                return Ok(false);
            }
            let merge = merge_sha(pr)?;
            return Ok(here(merge) && contains(head, merge)?);
        }
        let Some(branch) = child_branch else {
            return Ok(false);
        };
        if own_branch(&self.repo, pr) == Some(branch) {
            return Ok(true);
        }
        // A head behind the branch is taken to be under it: a PR stacked on the branch has commits
        // of its own, unless those have since been fast-forwarded into it.
        if let Some(tip) = pr["head"]["sha"].as_str().filter(|tip| here(tip)) {
            if contains(head, tip)? {
                return Ok(false);
            }
        }
        Ok(self.sits_on(number, branch, branch_name(onto)))
    }

    /// Whether the PR was merged into `branch`, or into the branch of a PR that was, and so on.
    fn merged_into(&self, pr: &Value, branch: &str, onto_branch: &str) -> bool {
        let under = self.under_the_child();
        let mut todo: Vec<&str> = pr["base"]["ref"].as_str().into_iter().collect();
        let mut seen = BTreeSet::new();
        while let Some(base) = todo.pop() {
            if base == branch {
                return true;
            }
            // What was merged into a branch of the stack is not carried up by a sync from it.
            if base == onto_branch || under.contains(base) || !seen.insert(base) {
                continue;
            }
            todo.extend(
                self.headed(base)
                    .filter_map(|number| self.candidates.get(&number))
                    .filter(|pr| is_merged(pr))
                    .filter_map(|pr| pr["base"]["ref"].as_str()),
            );
        }
        false
    }

    /// Whether a chain of the PR's bases, through other PRs found, reaches `branch`. A base a PR
    /// only had before is left out where the child has or had it underneath: two PRs that swapped
    /// places name each other, and only the present base says which is on top.
    fn sits_on(&self, number: u64, branch: &str, onto_branch: &str) -> bool {
        let under = self.under_the_child();
        let mut todo = vec![number];
        let mut seen = BTreeSet::new();
        while let Some(number) = todo.pop() {
            if !seen.insert(number) {
                continue;
            }
            let Some(pr) = self.candidates.get(&number) else {
                continue;
            };
            let was_under = own_branch(&self.repo, pr).is_some_and(|name| under.contains(name));
            for base in self.bases.get(&number).into_iter().flatten() {
                if was_under && pr["base"]["ref"] != base.as_str() {
                    continue;
                }
                if base == branch {
                    return true;
                }
                // What is based on the new base is on no branch of the stack.
                if base != onto_branch {
                    todo.extend(self.headed(base));
                }
            }
        }
        false
    }

    /// The branches the child has or had under it, directly or through others, and the named
    /// parent's.
    fn under_the_child(&self) -> BTreeSet<&str> {
        let named = self.named.and_then(|number| self.candidates.get(&number));
        let mut todo: Vec<&str> = self
            .child_number
            .and_then(|number| self.bases.get(&number))
            .into_iter()
            .flatten()
            .map(String::as_str)
            .chain(named.and_then(|pr| own_branch(&self.repo, pr)))
            .collect();
        let mut under = BTreeSet::new();
        while let Some(branch) = todo.pop() {
            if under.insert(branch) {
                for number in self.headed(branch) {
                    todo.extend(
                        self.bases
                            .get(&number)
                            .into_iter()
                            .flatten()
                            .map(String::as_str),
                    );
                }
            }
        }
        under
    }

    fn headed<'a>(&'a self, branch: &'a str) -> impl Iterator<Item = u64> + 'a {
        self.candidates
            .iter()
            .filter(move |(_, pr)| own_branch(&self.repo, pr) == Some(branch))
            .map(|(&number, _)| number)
    }
}

/// The PR's merge commit, when the new base on origin has it. Fetches both to find out.
fn behind_origin<'a>(pr: &'a Value, onto: &str) -> Result<Option<&'a str>, String> {
    if !is_merged(pr) {
        return Ok(None);
    }
    let merge = merge_sha(pr)?;
    let Some(tip) = remote_tip(branch_name(onto))? else {
        return Ok(None);
    };
    let there = fetch(&tip)? && fetch(merge)? && contains(&tip, merge)?;
    Ok(there.then_some(merge))
}
