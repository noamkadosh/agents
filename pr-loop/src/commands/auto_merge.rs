//! `auto-merge`: switches on GitHub's squash auto-merge (ADR 22), only where the rules that hold the
//! merge back are live. It works from GitHub alone, with no result file.

use crate::checks::{self, REVIEWER_APP};
use crate::github;
use crate::state::Loop;
use crate::{Args, Failure};
use serde_json::Value;
use std::collections::BTreeSet;

const AUTHOR_APP: u64 = 6_382_161;

pub fn auto_merge(args: &Args) -> Result<String, Failure> {
    let repo = args.need("repo")?;
    let number: u64 = args
        .need("pr")?
        .parse()
        .map_err(|_| "--pr is not a number")?;
    let state = Loop::new(repo, number);
    let pr = github::pr(&state)?;
    if pr["merged"] == true {
        return Ok(format!("PR #{number} is already merged: nothing sent"));
    }
    if pr["state"] != "open" {
        return Err(format!("PR #{number} is closed: nothing was sent").into());
    }
    let head = pr["head"]["sha"].as_str().ok_or("the PR has no head sha")?;
    let on = &pr["auto_merge"];
    // `gh pr merge --auto` merges at once when nothing holds it back, so all of this comes first.
    may_merge(&state, &pr, head).map_err(|mut failure| {
        if on.is_object() {
            failure.reason.push_str(&format!(
                "\nAuto-merge is already on for this PR and stays on. To switch it off: gh pr merge {number} --repo {repo} --disable-auto"
            ));
        }
        failure
    })?;
    if on.is_object() {
        let by = on["enabled_by"]["login"].as_str().unwrap_or("someone");
        return match on["merge_method"].as_str() {
            Some("squash") => Ok(format!(
                "auto-merge is already on for PR #{number}, switched on by {by}: nothing sent"
            )),
            method => Err(format!(
                "auto-merge is already on for PR #{number} with the method {}, not squash (switched on by {by}): nothing was changed. Switch it off and run this again",
                method.unwrap_or("unknown")
            )
            .into()),
        };
    }
    github::merge_when_ready(&state, head)?;
    let after = github::pr(&state).map_err(|e| {
        format!(
            "the merge request was sent, but the PR could not be read back: {e}\nRun this again"
        )
    })?;
    if after["merged"] == true {
        Ok(format!(
            "PR #{number} already met every rule, so GitHub squash-merged it at {head}"
        ))
    } else if after["auto_merge"].is_object() {
        Ok(format!(
            "squash auto-merge is on for PR #{number}, switched on at {head}: GitHub merges it once its rules are met"
        ))
    } else {
        Err(format!(
            "the merge request was sent, but GitHub shows PR #{number} neither merged nor on auto-merge: run this again"
        )
        .into())
    }
}

/// Everything that has to hold, the repo's part first: a repo without the rules answers the same
/// for every PR.
fn may_merge(state: &Loop, pr: &Value, head: &str) -> Result<(), Failure> {
    let default = pr["base"]["repo"]["default_branch"]
        .as_str()
        .ok_or("the PR names no default branch")?;
    let user = apps_installed(state)?;
    rules_live(state, default)?;
    code_owned(state, default, &user)?;

    let base = pr["base"]["ref"].as_str().unwrap_or_default();
    if base != default {
        return Err(format!(
            "the PR's base is {base}, not the default branch ({default}), so the rules do not hold it back: nothing was sent"
        )
        .into());
    }
    opened_by_author_app(state, pr)?;
    let Some(check) = checks::on(state, head)?.filter(checks::Check::passed) else {
        return Err(format!(
            "the head {head} has no passed agent-review check by the reviewer App: nothing was sent. Review it first"
        )
        .into());
    };
    if !check.covers(state, pr)? {
        return Err(format!(
            "the review covered another diff than the PR has now, or the agent-review check on {head} does not say what it covered: nothing was sent. Review it again"
        )
        .into());
    }
    Ok(())
}

/// Without the author App, `as-agent` would merge as the user. Returns the user's login.
fn apps_installed(state: &Loop) -> Result<String, Failure> {
    let no_rules = |why: String| Failure::no_rules(&state.repo, why);
    let Some(who) = github::whoami(state)? else {
        return Err(no_rules("as-agent is not installed".to_owned()));
    };
    for role in ["author", "reviewer"] {
        if let Some(error) = who[role]["error"].as_str() {
            return Err(format!("as-agent whoami: {error}").into());
        }
        if who[role]["installed"] != true {
            return Err(no_rules(format!("the {role} App is not installed on it")));
        }
    }
    let user = who["user"].as_str().ok_or("as-agent whoami: no user")?;
    Ok(user.to_owned())
}

fn rules_live(state: &Loop, branch: &str) -> Result<(), Failure> {
    let no_rules = |why: String| Failure::no_rules(&state.repo, why);
    match github::repo(state)?["allow_auto_merge"].as_bool() {
        Some(true) => {}
        Some(false) => return Err(no_rules("auto-merge is not allowed in its settings".into())),
        None => return Err("GitHub did not say whether the repo allows auto-merge".into()),
    }
    // Every active rule on the branch, from all rulesets together.
    let rules = github::listed(state, &format!("rules/branches/{branch}"))?;
    let of = |kind: &'static str| rules.iter().filter(move |rule| rule["type"] == kind);
    let required = |context: &str, app: Option<u64>| {
        of("required_status_checks")
            .flat_map(|rule| rule["parameters"]["required_status_checks"].as_array())
            .flatten()
            .any(|check| {
                check["context"] == context
                    && app.is_none_or(|app| check["integration_id"].as_u64() == Some(app))
            })
    };
    let reviewed = |field: &str| of("pull_request").any(|rule| rule["parameters"][field] == true);
    let missing = [
        (required("ci", None), "a required `ci` check"),
        (
            required("agent-review", Some(REVIEWER_APP)),
            "a required `agent-review` check from the reviewer App alone",
        ),
        (
            reviewed("require_code_owner_review"),
            "required code owner approval",
        ),
        (
            reviewed("dismiss_stale_reviews_on_push"),
            "dismissal of stale approvals on push",
        ),
    ]
    .into_iter()
    .filter_map(|(live, rule)| (!live).then_some(rule))
    .collect::<Vec<_>>();
    if !missing.is_empty() {
        return Err(no_rules(format!(
            "{branch} has no rule for: {}",
            missing.join("; ")
        )));
    }

    let rulesets: BTreeSet<u64> = of("required_status_checks")
        .chain(of("pull_request"))
        .filter_map(|rule| rule["ruleset_id"].as_u64())
        .collect();
    for id in rulesets {
        match github::ruleset(state, id)?["bypass_actors"].as_array() {
            Some(actors) if actors.is_empty() => {}
            Some(_) => {
                return Err(no_rules(format!("ruleset {id} lets someone bypass it")));
            }
            None => eprintln!(
                "not checked: whether anyone can bypass ruleset {id}, which GitHub shows only to an admin"
            ),
        }
    }
    Ok(())
}

/// GitHub asks for no approval on a file without an owner, and takes any one owner's.
fn code_owned(state: &Loop, branch: &str, user: &str) -> Result<(), Failure> {
    let no_rules = |why: String| Failure::no_rules(&state.repo, why);
    let Some(text) = github::codeowners(state)? else {
        return Err(no_rules(format!("{branch} has no CODEOWNERS file")));
    };
    if !owns_everything(&text, user) {
        return Err(no_rules(format!(
            "CODEOWNERS on {branch} does not make {user} the only owner of every file: it needs a `*` line naming only @{user}, and no later line naming anyone else or no one"
        )));
    }
    // GitHub skips a line it cannot read, such as one naming an owner who may not write.
    let answer = github::get(state, "codeowners/errors")?;
    let errors = answer["errors"]
        .as_array()
        .ok_or("codeowners/errors: no errors list")?;
    if !errors.is_empty() {
        return Err(no_rules(format!(
            "CODEOWNERS on {branch} has errors, so GitHub skips those lines"
        )));
    }
    Ok(())
}

/// The last matching line wins, so only `*` and the lines after it can be trusted for every file.
fn owns_everything(codeowners: &str, user: &str) -> bool {
    let mut covered = false;
    for line in codeowners.lines() {
        let mut words = line.split_whitespace();
        let Some(pattern) = words.next().filter(|word| !word.starts_with('#')) else {
            continue;
        };
        let mut owners = words.take_while(|word| !word.starts_with('#')).peekable();
        let owned = owners.peek().is_some()
            && owners.all(|owner| {
                owner
                    .strip_prefix('@')
                    .is_some_and(|login| login.eq_ignore_ascii_case(user))
            });
        if pattern == "*" {
            covered = owned;
        } else if !owned {
            covered = false;
        }
    }
    covered
}

/// GitHub asks no approval of the code owner's own PR, so only the author App's may merge itself.
fn opened_by_author_app(state: &Loop, pr: &Value) -> Result<(), Failure> {
    let login = pr["user"]["login"].as_str().unwrap_or_default();
    let slug = login
        .strip_suffix("[bot]")
        .filter(|_| pr["user"]["type"] == "Bot");
    if let Some(slug) = slug {
        if github::app(state, slug)?["id"].as_u64() == Some(AUTHOR_APP) {
            return Ok(());
        }
    }
    Err(format!(
        "{login} opened the PR, not the author App: nothing was sent. It is merged by hand"
    )
    .into())
}
