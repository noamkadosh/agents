//! A repo and how it is named: a URL, `-R`'s forms, or the checkout's remotes.

use std::fmt;
use std::process::Command;

#[derive(Clone)]
pub struct Repo {
    pub owner: String,
    pub name: String,
    /// What stands before `owner/name` in the URL it was read from, unless that holds a login.
    pub prefix: Option<String>,
}

impl Repo {
    /// GitHub takes either case.
    pub fn same(&self, other: &Repo) -> bool {
        self.owner.eq_ignore_ascii_case(&other.owner) && self.name.eq_ignore_ascii_case(&other.name)
    }
}

/// What names the repo, or fails to.
pub enum Found {
    Repo(Repo),
    /// On a host no App can act on.
    Elsewhere(String),
    Nothing,
}

impl fmt::Display for Repo {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        write!(f, "{}/{}", self.owner, self.name)
    }
}

/// `owner/name`, checked because it goes into a URL path.
pub fn pair(owner: &str, name: &str) -> Option<Repo> {
    let name = name.strip_suffix(".git").unwrap_or(name);
    let fine = |part: &str| {
        !matches!(part, "" | "." | "..")
            && part
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || "-_.".contains(c))
    };
    (fine(owner) && fine(name)).then(|| Repo {
        owner: owner.to_owned(),
        name: name.to_owned(),
        prefix: None,
    })
}

pub fn is_github(host: &str) -> bool {
    let host = host.strip_suffix(":443").unwrap_or(host);
    ["github.com", "www.github.com", "ssh.github.com"]
        .iter()
        .any(|known| host.eq_ignore_ascii_case(known))
}

pub fn elsewhere(host: &str) -> Found {
    // Printed in a note, so anything that is not a plain host name is left out.
    let plain = host
        .chars()
        .all(|c| c.is_ascii_alphanumeric() || "-_.".contains(c));
    Found::Elsewhere(if plain { host } else { "another host" }.to_owned())
}

/// The host `ssh` would really connect to for `alias`.
fn ssh_host(alias: &str) -> Result<String, String> {
    // A leading dash would be read by ssh as an option.
    if alias.starts_with('-') {
        return Ok(alias.to_owned());
    }
    let out = Command::new("ssh")
        .args(["-G", alias])
        .output()
        .map_err(|e| format!("ssh -G: {e}"))?;
    if !out.status.success() {
        return Err(format!(
            "ssh -G {alias} failed: {}",
            String::from_utf8_lossy(&out.stderr).trim()
        ));
    }
    Ok(String::from_utf8_lossy(&out.stdout)
        .lines()
        .find_map(|line| line.strip_prefix("hostname "))
        .unwrap_or(alias)
        .to_owned())
}

/// The repo a remote URL names. A local path names none.
pub fn from_url(url: &str) -> Result<Found, String> {
    let (scheme, rest) = match url.split_once("://") {
        Some((scheme, rest)) => (Some(scheme), rest),
        None => (None, url),
    };
    let separator = if scheme.is_some() { '/' } else { ':' };
    let Some((authority, path)) = rest.split_once(separator) else {
        return Ok(Found::Nothing);
    };
    // Without a scheme, a slash ahead of the colon makes it a path.
    if scheme == Some("file") || (scheme.is_none() && authority.contains('/')) {
        return Ok(Found::Nothing);
    }
    let host = authority.rsplit('@').next().unwrap_or_default();
    let host = host.split(':').next().unwrap_or_default();
    let ssh = matches!(scheme, None | Some("ssh" | "git+ssh" | "ssh+git"));
    let aliased = !is_github(host);
    if aliased && !(ssh && is_github(&ssh_host(host)?)) {
        return Ok(elsewhere(host));
    }
    let repo = path
        .trim_matches('/')
        .split_once('/')
        .and_then(|(owner, name)| pair(owner, name));
    // An HTTP user name may be a token; SSH's is `git`.
    let login = !ssh && authority.contains('@');
    Ok(repo.map_or(Found::Nothing, |mut repo| {
        repo.prefix = (!login).then(|| url[..url.len() - path.len()].to_owned());
        Found::Repo(repo)
    }))
}

/// The forms `gh` takes for a repo: `owner/name`, `host/owner/name` or a URL.
pub fn named(value: &str) -> Result<Found, String> {
    let found = if value.contains("://") || value.contains('@') {
        from_url(value)?
    } else {
        match value.split('/').collect::<Vec<_>>()[..] {
            [owner, name] => pair(owner, name).map_or(Found::Nothing, Found::Repo),
            [host, owner, name] => match pair(owner, name) {
                Some(repo) if is_github(host) => Found::Repo(repo),
                Some(_) => elsewhere(host),
                None => Found::Nothing,
            },
            _ => Found::Nothing,
        }
    };
    match found {
        // The value is not echoed: a URL can carry credentials.
        Found::Nothing => Err("the repo named is not an owner/name on github.com".to_owned()),
        found => Ok(found),
    }
}

pub fn var(name: &str) -> Option<String> {
    std::env::var(name).ok().filter(|value| !value.is_empty())
}

/// `GH_REPO`, else the origin of the current directory.
pub fn for_checkout() -> Result<Found, String> {
    match var("GH_REPO") {
        Some(value) => named(&value),
        None => checked_origin(&[], false),
    }
}

/// The repo of the checkout git would work in, after its options ahead of the subcommand. A push
/// is judged by its target as well, so only other commands are stopped here.
pub fn for_git(args: &[String]) -> Result<Found, String> {
    match crate::git::globals(args) {
        (globals, Some("push")) => origin(globals),
        (globals, _) => checked_origin(globals, false),
    }
}

pub fn unnamed(host: &str) -> String {
    format!(
        "origin or the repo named is on {host}, but this command could reach github.com: name the github.com repo with -R owner/name (GH_REPO=owner/name for gh api), push by naming its remote, or run it without as-agent"
    )
}

/// `origin`, unless it is on another host and the command could still reach github.com.
pub fn checked_origin(globals: &[String], reaches_github: bool) -> Result<Found, String> {
    let found = origin(globals)?;
    if let Found::Elsewhere(host) = &found {
        if reaches_github || has_github_remote(globals)? {
            return Err(unnamed(host));
        }
    }
    Ok(found)
}

fn has_github_remote(globals: &[String]) -> Result<bool, String> {
    let remotes = crate::git::read(globals, &["remote", "-v"], 128)?.unwrap_or_default();
    for url in remotes.lines().filter_map(|l| l.split_whitespace().nth(1)) {
        if matches!(from_url(url)?, Found::Repo(_)) {
            return Ok(true);
        }
    }
    Ok(false)
}

fn origin(globals: &[String]) -> Result<Found, String> {
    let out = Command::new("git")
        .args(globals)
        .args(["remote", "get-url", "origin"])
        // The message is matched below.
        .env("LC_ALL", "C")
        .output()
        .map_err(|e| format!("git: {e}"))?;
    let error = String::from_utf8_lossy(&out.stderr);
    match out.status.code() {
        Some(0) => from_url(String::from_utf8_lossy(&out.stdout).trim()),
        // No such remote, or no repository here.
        Some(2) => Ok(Found::Nothing),
        _ if error.contains("not a git repository") => Ok(Found::Nothing),
        _ => Err(format!("git could not name origin: {}", error.trim())),
    }
}
