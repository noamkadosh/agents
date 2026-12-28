//! Which repo a `gh` command is about, read from its arguments, `GH_REPO` or the checkout.

use crate::repo::{checked_origin, elsewhere, is_github, named, pair, unnamed, var, Found, Repo};

/// Every argument that could be `gh`'s subcommand: a flag given without `=` may or may not take the
/// word after it, so both readings count.
pub fn subcommands(args: &[String]) -> Vec<&str> {
    let mut found = Vec::new();
    let mut maybe_value = false;
    for arg in args {
        if arg.starts_with('-') {
            maybe_value = !arg.contains('=');
        } else {
            found.push(arg.as_str());
            if !maybe_value {
                break;
            }
            maybe_value = false;
        }
    }
    found
}

/// Flags whose value is free text, which may look like a flag or a URL.
fn takes_text(flag: &str, verb: &str) -> bool {
    let long = [
        "--body",
        "--title",
        "--subject",
        "--jq",
        "--template",
        "--notes",
        "--description",
        "--search",
        "--duplicate-of",
        // These take issue URLs, which name another issue and not the repo.
        "--parent",
        "--add-blocked-by",
        "--add-blocking",
        "--add-sub-issue",
        "--remove-blocked-by",
        "--remove-blocking",
        "--remove-sub-issue",
    ];
    if long.contains(&flag) || (flag == "--comment" && matches!(verb, "close" | "reopen")) {
        return true;
    }
    let Some(cluster) = flag.strip_prefix('-').filter(|c| !c.starts_with('-')) else {
        return false;
    };
    let Some((last, ahead)) = cluster.as_bytes().split_last() else {
        return false;
    };
    ahead.iter().all(|c| booleans(verb).as_bytes().contains(c))
        && (b"btqTS".contains(last)
            || (*last == b'n' && verb.starts_with("release"))
            || (*last == b'd' && matches!(verb, "label" | "repo" | "gist"))
            || (*last == b'c' && matches!(verb, "close" | "reopen")))
}

/// The short flags of a `gh` verb that take no value, so another may follow them in one word.
fn booleans(verb: &str) -> &'static str {
    match verb {
        "merge" => "dmsr",
        "review" => "arc",
        "create" => "defw",
        "comment" => "ew",
        "view" => "cw",
        "list" => "dw",
        "status" => "c",
        "close" | "revert" => "d",
        "checkout" => "f",
        "develop" => "cl",
        "release create" => "dp",
        "release delete" => "y",
        "release view" => "w",
        // In `gh release download`, `-p` takes a pattern.
        "release" => "",
        "label" => "fw",
        // In `gh run list`, `-w` names a workflow.
        "run" => "",
        _ => "w",
    }
}

/// What `booleans` and `takes_text` know a command by: the verb of a `gh pr` or `gh issue`, the
/// group of any other, and both for `gh release`, whose flags differ from verb to verb.
fn known_as(args: &[String]) -> &str {
    if let Some((verb, _)) = pr_or_issue(args) {
        return verb;
    }
    match verb_of(args, &["release"]) {
        Some(("create" | "new", _)) => "release create",
        Some(("delete" | "delete-asset", _)) => "release delete",
        Some(("view", _)) => "release view",
        _ => subcommands(args).last().copied().unwrap_or_default(),
    }
}

/// The value of the last `flag`, in any of the spellings `gh` takes.
fn flag<'a>(args: &'a [String], long: &str, short: Option<char>) -> Option<&'a str> {
    let verb = known_as(args);
    let mut found = None;
    let mut args = args.iter().map(String::as_str);
    while let Some(arg) = args.next() {
        if arg == "--" {
            break;
        }
        if takes_text(arg, verb) {
            args.next();
        } else if arg == long {
            found = args.next();
        } else if let Some(value) = arg.strip_prefix(long).and_then(|r| r.strip_prefix('=')) {
            found = Some(value);
        } else if let Some((short, cluster)) =
            short.zip(arg.strip_prefix('-').filter(|c| !c.starts_with('-')))
        {
            let rest = cluster.trim_start_matches(|c| booleans(verb).contains(c));
            if let Some(value) = rest.strip_prefix(short) {
                found = match value {
                    "" => args.next(),
                    value => Some(value.strip_prefix('=').unwrap_or(value)),
                };
            }
        }
    }
    found
}

/// The verb of a `gh pr` or `gh issue` command, and what follows it.
fn pr_or_issue(args: &[String]) -> Option<(&str, &[String])> {
    verb_of(args, &["pr", "issue"])
}

/// The verb of a command in one of `groups`, and what follows it.
fn verb_of<'a>(args: &'a [String], groups: &[&str]) -> Option<(&'a str, &'a [String])> {
    let group = args.iter().position(|a| groups.contains(&a.as_str()))?;
    if !subcommands(args).contains(&args[group].as_str()) {
        return None;
    }
    let mut at = group + 1;
    while let Some(arg) = args.get(at) {
        match arg.as_str() {
            "-R" | "--repo" => at += 2,
            flag if flag.starts_with('-') => at += 1,
            verb => return Some((verb, &args[at + 1..])),
        }
    }
    None
}

/// The repo of a PR or issue given by URL, which `gh` puts ahead of `-R` and the checkout.
fn from_argument(args: &[String]) -> Option<Found> {
    let (verb, rest) = pr_or_issue(args)?;
    if matches!(verb, "create" | "list" | "status") {
        return None;
    }
    let mut args = rest.iter().map(String::as_str);
    while let Some(arg) = args.next() {
        if takes_text(arg, verb) {
            args.next();
            continue;
        }
        let Some((scheme, address)) = arg.split_once("://") else {
            continue;
        };
        if !["https", "http"]
            .iter()
            .any(|s| scheme.eq_ignore_ascii_case(s))
        {
            continue;
        }
        let parts: Vec<&str> = address.split('/').collect();
        if let [host, owner, name, "pull" | "issues", number, ..] = parts[..] {
            if number.starts_with(|c: char| c.is_ascii_digit()) {
                return if is_github(host) {
                    pair(owner, name).map(Found::Repo)
                } else {
                    Some(elsewhere(host))
                };
            }
        }
    }
    None
}

/// The repo in a `gh api` endpoint, and whether the endpoint names its host; gh's
/// `{owner}/{repo}` placeholders name none.
fn from_endpoint(args: &[String]) -> Option<(Repo, bool)> {
    const VALUED: [&str; 15] = [
        "-X",
        "--method",
        "-f",
        "--raw-field",
        "-F",
        "--field",
        "-H",
        "--header",
        "--input",
        "-q",
        "--jq",
        "-t",
        "--template",
        "-p",
        "--preview",
    ];
    let mut args = args.iter().map(String::as_str);
    while let Some(arg) = args.next() {
        if VALUED.contains(&arg) || matches!(arg, "--cache" | "--hostname") {
            args.next();
            continue;
        }
        let absolute = arg.strip_prefix("https://api.github.com");
        let path = absolute.unwrap_or(arg);
        let path = path.strip_prefix('/').unwrap_or(path);
        if let Some(rest) = path.strip_prefix("repos/") {
            let mut parts = rest.split(['/', '?']);
            return Some((pair(parts.next()?, parts.next()?)?, absolute.is_some()));
        }
    }
    None
}

/// Whether a repo given to `gh` carries its own host, which outranks `GH_HOST`.
fn names_host(value: &str) -> bool {
    value.contains("://") || value.contains('@') || value.split('/').count() == 3
}

pub fn for_gh(args: &[String]) -> Result<Found, String> {
    // gh sends GH_TOKEN to github.com only.
    let hostname = flag(args, "--hostname", None);
    if let Some(host) = hostname.filter(|host| !is_github(host)) {
        return Ok(elsewhere(host));
    }
    // Where gh looks for whatever does not name a host.
    let default = var("GH_HOST").filter(|host| hostname.is_none() && !is_github(host));
    if let Some(found) = from_argument(args) {
        return Ok(found);
    }
    let api = subcommands(args).contains(&"api");
    if api {
        if let Some((repo, absolute)) = from_endpoint(args) {
            if absolute || default.is_none() {
                return Ok(Found::Repo(repo));
            }
        }
    }
    let value = flag(args, "--repo", Some('R'))
        .map(str::to_owned)
        .or_else(|| var("GH_REPO"));
    if let Some(host) = &default {
        if !value.as_deref().is_some_and(names_host) {
            return Ok(elsewhere(host));
        }
    }
    // `gh api` goes to github.com whatever repo is named or checked out.
    let reaches_github = api || hostname.is_some();
    match value {
        Some(value) => match named(&value)? {
            Found::Elsewhere(host) if reaches_github => Err(unnamed(&host)),
            found => Ok(found),
        },
        None => checked_origin(&[], reaches_github),
    }
}
