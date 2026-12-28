//! Where a `git push` goes, and the URLs a checkout writes a repo's remotes as.

use crate::git::{globals, read};
use crate::repo::{from_url, Found, Repo};

/// The `--repo` or first positional argument of `git push <rest>`.
fn named(rest: &[String]) -> Option<&str> {
    let mut named = None;
    let mut args = rest.iter().map(String::as_str);
    while let Some(arg) = args.next() {
        match arg {
            "--push-option" | "--receive-pack" | "--exec" | "--recurse-submodules" => {
                args.next();
            }
            "--repo" => named = args.next(),
            _ => {
                if let Some(value) = arg.strip_prefix("--repo=") {
                    named = Some(value);
                } else if let Some(cluster) = arg.strip_prefix('-').filter(|c| !c.starts_with('-'))
                {
                    // `-o` takes the rest of its word, else the next one.
                    if cluster.find('o').is_some_and(|at| at + 1 == cluster.len()) {
                        args.next();
                    }
                } else if !arg.starts_with('-') {
                    return Some(arg);
                }
            }
        }
    }
    named
}

/// The URLs `git push <rest>` sends to, with git's rewrites applied.
fn urls(globals: &[String], rest: &[String]) -> Result<Vec<String>, String> {
    let target = match named(rest) {
        Some(named) => named.to_owned(),
        None => default_remote(globals)?,
    };
    let remote = read(
        globals,
        &["remote", "get-url", "--push", "--all", &target],
        2,
    )?;
    let urls = match remote {
        Some(urls) => urls,
        // Not a remote's name, so a URL or a path.
        None => read(globals, &["ls-remote", "--get-url", &target], 128)?.unwrap_or(target),
    };
    Ok(urls.lines().map(str::to_owned).collect())
}

/// The github.com repo `git <args>` pushes to, if it is a push to one.
pub fn target(args: &[String]) -> Result<Option<Repo>, String> {
    let (globals, Some("push")) = globals(args) else {
        return Ok(None);
    };
    let mut target: Option<Repo> = None;
    for url in urls(globals, &args[globals.len() + 1..])? {
        if let Found::Repo(repo) = from_url(&url)? {
            if target.as_ref().is_some_and(|first| !first.same(&repo)) {
                return Err(
                    "this push goes to more than one github.com repo: push to one at a time"
                        .to_owned(),
                );
            }
            target = Some(repo);
        }
    }
    Ok(target)
}

/// Refuses `git push <rest>` to a directory: as an App, git pushes only to GitHub. Read from the
/// command, because git's protocol settings still let a hook's own push reach one.
pub fn refuse_local(globals: &[String], rest: &[String]) -> Result<(), String> {
    // git reads it as a path unless there is a scheme, or a colon ahead of the first slash.
    let local = |url: &String| {
        url.starts_with("file://")
            || (!url.contains("://") && url.split('/').next().is_none_or(|h| !h.contains(':')))
    };
    if urls(globals, rest)?.iter().any(local) {
        return Err("a local push is refused: as an App, git pushes only to GitHub".to_owned());
    }
    Ok(())
}

/// What git would make of `url` under the longest `url.<base>.<kind>` rule that matches it.
fn rewritten(configured: &str, url: &str, kind: &str) -> Option<String> {
    configured
        .lines()
        .filter_map(|line| {
            let (key, prefix) = line.split_once(' ')?;
            let base = key.strip_prefix("url.")?.strip_suffix(kind)?;
            Some((base, prefix, url.strip_prefix(prefix)?))
        })
        .max_by_key(|(_, prefix, _)| prefix.len())
        .map(|(base, _, rest)| format!("{base}{rest}"))
}

/// Each URL of `repo` as a remote or the push writes it, ahead of any rewrite: git rewrites a URL
/// once, so only a rewrite of that spelling sends it over HTTPS. A `.git` ending is left off.
pub fn written_urls(configured: &str, rest: &[String], repo: &Repo) -> Result<Vec<String>, String> {
    let remotes = configured.lines().filter_map(|line| {
        let (key, url) = line.split_once(' ')?;
        (key.starts_with("remote.") && (key.ends_with(".url") || key.ends_with(".pushurl")))
            .then_some(url)
    });
    let mut written = Vec::new();
    // A remote's name has no colon.
    for url in remotes.chain(named(rest).filter(|url| url.contains(':'))) {
        let spellings = [
            Some(url.to_owned()),
            rewritten(configured, url, ".insteadof"),
            rewritten(configured, url, ".pushinsteadof"),
        ];
        for spelling in spellings.into_iter().flatten() {
            if matches!(from_url(&spelling)?, Found::Repo(found) if found.same(repo)) {
                let url = url.trim_end_matches('/');
                written.push(url.strip_suffix(".git").unwrap_or(url).to_owned());
                break;
            }
        }
    }
    Ok(written)
}

/// Where a `git push` that names nothing goes.
fn default_remote(globals: &[String]) -> Result<String, String> {
    let get = |key: &str| {
        read(globals, &["config", "--get", key], 1).map(|value| value.map(|v| v.trim().to_owned()))
    };
    let branch = read(globals, &["symbolic-ref", "-q", "--short", "HEAD"], 1)?;
    let branch = branch.as_deref().map(str::trim);
    if let Some(branch) = branch {
        if let Some(remote) = get(&format!("branch.{branch}.pushRemote"))? {
            return Ok(remote);
        }
    }
    if let Some(remote) = get("remote.pushDefault")? {
        return Ok(remote);
    }
    let tracked = match branch {
        Some(branch) => get(&format!("branch.{branch}.remote"))?,
        None => None,
    };
    Ok(tracked.unwrap_or_else(|| "origin".to_owned()))
}
