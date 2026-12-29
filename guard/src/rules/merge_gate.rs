//! GitHub merges a PR once the user approves it (ADR 22), so anything an agent does around that
//! asks first: merging, approving, posting the review check, or changing the rules. A safeguard
//! against mistakes, not protection (ADR 18); ADR 5 lists what gets through.
use crate::call::Call;
use crate::normalise::{base_name, behind, expand_vars, Segment};
use crate::verdict::Verdict;

use super::launchers::launched;

/// The check the reviewer App posts.
const CHECK_NAME: &str = "agent-review";

/// The repository fields of `PATCH repos/{owner}/{repo}` that decide how PRs merge.
const MERGE_SETTINGS: [&str; 11] = [
    "allow_auto_merge",
    "allow_merge_commit",
    "allow_squash_merge",
    "allow_rebase_merge",
    "allow_update_branch",
    "delete_branch_on_merge",
    "merge_commit_title",
    "merge_commit_message",
    "squash_merge_commit_title",
    "squash_merge_commit_message",
    "use_squash_pr_title_as_default",
];

const MERGE_FLAGS: [&str; 7] = [
    "enable-auto-merge",
    "enable-merge-commit",
    "enable-squash-merge",
    "enable-rebase-merge",
    "allow-update-branch",
    "delete-branch-on-merge",
    "squash-merge-commit-message",
];

#[derive(Clone, Copy)]
enum Act {
    Merge,
    Admin,
    AutoMerge,
    Approve,
    ReviewCheck,
    Rules,
}

pub fn check(call: &Call) -> Option<Verdict> {
    // With substitutions, so `out=$(gh pr merge 5)` is seen.
    let act = call.repo_segments().iter().find_map(judge)?;
    let would = match act {
        Act::Merge => "This would merge the PR now, without waiting for the merge rules to be met.",
        Act::Admin => "This would merge the PR as an admin, skipping the repo's merge rules.",
        Act::AutoMerge => {
            "This would switch on auto-merge by hand. Without rules on the branch, GitHub merges \
             a ready PR at once."
        }
        Act::Approve => "This would approve a PR, which is the user's to do.",
        Act::ReviewCheck => {
            "This would post or change the `agent-review` check by hand, so a PR could pass \
             without that review."
        }
        Act::Rules => "This would change the repo's merge rules or settings.",
    };
    let verdict = Verdict::ask(
        "merge-gate",
        format!(
            "{would} The normal way: switch on auto-merge with `pr-loop`, and the user approves \
             the PR on GitHub, which then merges it."
        ),
    );
    Some(verdict.with_question("Allow it?"))
}

fn judge(seg: &Segment) -> Option<Act> {
    gh(seg).or_else(|| {
        behind(seg)
            .or_else(|| launched(seg))?
            .iter()
            .find_map(judge)
    })
}

fn gh(seg: &Segment) -> Option<Act> {
    let words: Vec<String> = seg
        .plain_words()
        .map(|word| expand_vars(word, &seg.dir, &seg.vars))
        .collect();
    let (program, args) = words.split_first()?;
    if base_name(program) != "gh" {
        return None;
    }
    let sub = Args::parse(args, "R", &["repo", "hostname"]);
    match sub.positional.first().copied()? {
        "api" => api(args),
        "pr" => match sub.positional.get(1).copied()? {
            "merge" => merge(args),
            "review" => review(args),
            _ => None,
        },
        "repo" if sub.positional.get(1) == Some(&"edit") => {
            let edit = Args::parse(
                args,
                "dhR",
                &["description", "homepage", "default-branch", "visibility"],
            );
            MERGE_FLAGS
                .iter()
                .any(|flag| edit.values(flag).next().is_some())
                .then_some(Act::Rules)
        }
        _ => None,
    }
}

fn merge(args: &[String]) -> Option<Act> {
    let merge = Args::parse(
        args,
        "AbFRt",
        &[
            "author-email",
            "body",
            "body-file",
            "match-head-commit",
            "repo",
            "subject",
        ],
    );
    if merge.on("help") || merge.on("h") {
        None
    } else if merge.on("admin") {
        Some(Act::Admin)
    } else if merge.on("disable-auto") {
        None
    } else if merge.on("auto") {
        Some(Act::AutoMerge)
    } else {
        Some(Act::Merge)
    }
}

fn review(args: &[String]) -> Option<Act> {
    let review = Args::parse(args, "bFR", &["body", "body-file", "repo"]);
    (review.on("approve") || review.on("a")).then_some(Act::Approve)
}

fn api(args: &[String]) -> Option<Act> {
    let api = Args::parse(
        args,
        "XfFHqtp",
        &[
            "method",
            "raw-field",
            "field",
            "header",
            "input",
            "jq",
            "template",
            "hostname",
            "preview",
            "cache",
        ],
    );
    let fields: Vec<(&str, &str)> = ["f", "raw-field", "F", "field"]
        .iter()
        .flat_map(|flag| api.values(flag))
        .filter_map(|field| field.split_once('='))
        .collect();
    let path = path_of(api.positional.get(1)?);
    if path == ["graphql"] {
        return graphql(&fields);
    }
    // A body in a file or on stdin, which the command doesn't show.
    let hidden = api.values("input").next().is_some();
    let method = api
        .flags
        .iter()
        .rfind(|(name, _)| matches!(*name, "X" | "method"))
        .map_or_else(
            || {
                if hidden || !fields.is_empty() {
                    "POST"
                } else {
                    "GET"
                }
                .to_string()
            },
            |(_, method)| method.to_ascii_uppercase(),
        );
    if matches!(method.as_str(), "GET" | "HEAD") {
        return None;
    }
    let field = |name: &str| fields.iter().find(|(key, _)| *key == name).map(|f| f.1);
    // A value the command doesn't show could be the check's name.
    let may_be_check = |value: &str| value == CHECK_NAME || value.starts_with(['$', '@', '`']);
    match path.as_slice() {
        [.., "pulls", _, "merge"] | ["repos", .., "merges"] => Some(Act::Merge),
        // A hidden body passes: it is how `pr-review` posts its comment reviews.
        [.., "pulls", _, "reviews"] | [.., "pulls", _, "reviews", _, "events"] => field("event")
            .is_some_and(|event| event.eq_ignore_ascii_case("APPROVE"))
            .then_some(Act::Approve),
        [.., "check-runs"] | [.., "check-runs", _] => field("name")
            .is_none_or(may_be_check)
            .then_some(Act::ReviewCheck),
        [.., "statuses", _] => field("context")
            .map_or(hidden, may_be_check)
            .then_some(Act::ReviewCheck),
        parts if writes_rules(parts) => Some(Act::Rules),
        // `repos/$SLUG` holds both names in one word.
        ["repos", _] | ["repos", _, _] | ["repositories", _] if method == "PATCH" => (hidden
            || fields.iter().any(|(key, _)| MERGE_SETTINGS.contains(key)))
        .then_some(Act::Rules),
        _ => None,
    }
}

/// Whether `path` is a repo's or an org's rulesets, or a branch's protection.
fn writes_rules(path: &[&str]) -> bool {
    (0..path.len()).any(|at| {
        let (owner, rest) = path.split_at(at);
        match rest {
            ["rulesets", ..] => names_repo(owner) || matches!(owner, ["orgs", _]),
            ["branches", branch @ ..] => names_repo(owner) && branch.contains(&"protection"),
            _ => false,
        }
    })
}

/// A variable or substitution may hold more than one part of a path, `$SLUG` both names.
fn names_repo(parts: &[&str]) -> bool {
    let unknown = |part: &str| part.starts_with(['$', '`']);
    match parts {
        ["repos", _, _] | ["repositories", _] => true,
        ["repos", slug] => unknown(slug),
        _ => parts.first().is_some_and(|first| unknown(first)),
    }
}

/// The path of an API endpoint, given with or without a host, a leading slash or a query.
fn path_of(endpoint: &str) -> Vec<&str> {
    let path = endpoint
        .split_once("://")
        .map_or(endpoint, |(_, url)| url.split_once('/').map_or("", |u| u.1));
    let path = path.split('?').next().unwrap_or_default();
    let path = path.trim_start_matches('/');
    let path = path.strip_prefix("api/v3/").unwrap_or(path);
    path.split('/').filter(|part| !part.is_empty()).collect()
}

/// The mutations the command's query calls.
fn graphql(fields: &[(&str, &str)]) -> Option<Act> {
    // Another field is data, such as a comment that names a mutation.
    let calls = |names: &[&str]| {
        fields
            .iter()
            .filter(|(key, _)| *key == "query")
            .any(|(_, query)| names.iter().any(|name| calls_mutation(query, name)))
    };
    let approves = || {
        fields.iter().any(|(_, value)| {
            value
                .split(|c: char| !(c.is_alphanumeric() || c == '_'))
                .any(|word| word == "APPROVE")
        })
    };
    if calls(&["mergePullRequest", "mergeBranch", "enqueuePullRequest"]) {
        Some(Act::Merge)
    } else if calls(&["enablePullRequestAutoMerge"]) {
        Some(Act::AutoMerge)
    } else if calls(&["addPullRequestReview", "submitPullRequestReview"]) && approves() {
        Some(Act::Approve)
    } else if calls(&["createCheckRun", "updateCheckRun"]) {
        Some(Act::ReviewCheck)
    } else if calls(&[
        "createRepositoryRuleset",
        "updateRepositoryRuleset",
        "deleteRepositoryRuleset",
        "createBranchProtectionRule",
        "updateBranchProtectionRule",
        "deleteBranchProtectionRule",
    ]) {
        Some(Act::Rules)
    } else {
        None
    }
}

/// Whether `query` holds `name(`, the name whole.
fn calls_mutation(query: &str, name: &str) -> bool {
    query.match_indices(name).any(|(at, _)| {
        !query[..at].ends_with(|c: char| c.is_alphanumeric() || c == '_')
            && query[at + name.len()..].trim_start().starts_with('(')
    })
}

/// A `gh` command's words, read as its flag parser does.
struct Args<'a> {
    /// Each flag's name without dashes, with its value; a switch's is `true`.
    flags: Vec<(&'a str, &'a str)>,
    positional: Vec<&'a str>,
}

impl<'a> Args<'a> {
    /// `short` and `long` name the flags that take a value.
    fn parse(args: &'a [String], short: &str, long: &[&str]) -> Self {
        let mut flags = Vec::new();
        let mut positional = Vec::new();
        let mut words = args.iter().map(String::as_str);
        while let Some(word) = words.next() {
            if let Some(flag) = word.strip_prefix("--") {
                match flag.split_once('=') {
                    Some(pair) => flags.push(pair),
                    None if long.contains(&flag) => {
                        flags.push((flag, words.next().unwrap_or_default()));
                    }
                    None => flags.push((flag, "true")),
                }
            } else if let Some(cluster) = word.strip_prefix('-').filter(|c| !c.is_empty()) {
                for (at, letter) in cluster.char_indices() {
                    let (name, rest) = cluster[at..].split_at(letter.len_utf8());
                    if !short.contains(letter) {
                        flags.push((name, "true"));
                        continue;
                    }
                    let value = if rest.is_empty() {
                        words.next().unwrap_or_default()
                    } else {
                        rest.strip_prefix('=').unwrap_or(rest)
                    };
                    flags.push((name, value));
                    break;
                }
            } else {
                positional.push(word);
            }
        }
        Self { flags, positional }
    }

    fn values<'s>(&'s self, name: &'s str) -> impl Iterator<Item = &'a str> + 's {
        self.flags
            .iter()
            .filter(move |(flag, _)| *flag == name)
            .map(|(_, value)| *value)
    }

    /// A switch that is set and not to `false`.
    fn on(&self, name: &str) -> bool {
        self.values(name)
            .last()
            .is_some_and(|value| value != "false")
    }
}
