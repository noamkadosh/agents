//! Which planner route an HTTP client in a command reaches: the clicks, which are the user's, and
//! the agent routes, which write as the `planner` command does.
use std::path::Path;

use crate::normalise::{base_name, behind, expand_vars, repo_segments, Segment};

pub(super) fn planner_port() -> String {
    std::env::var("PLANNER_PORT").unwrap_or_else(|_| "4791".into())
}

/// `command` as segments, `$(planner url)` and `$(planner link)` read as this machine's planner.
pub(super) fn segments_of(command: &str, cwd: &Path, port: &str) -> Vec<Segment> {
    // Before parsing, so a variable assigned from it expands like any other.
    let local = format!("http://127.0.0.1:{port}/");
    let command = command
        .replace("$(planner url)", &local)
        .replace("$(planner link)", &local);
    // With substitutions, so `r=$(curl …)` is seen.
    repo_segments(&command, cwd)
}

/// An HTTP client that writes through the planner's agent routes, as `planner write`, `filed` and
/// `deployed` do.
pub(super) fn writes_agent_route(command: &str, cwd: &Path) -> bool {
    let port = planner_port();
    segments_of(command, cwd, &port)
        .iter()
        .any(|seg| writes_route(seg, &port))
}

fn writes_route(seg: &Segment, port: &str) -> bool {
    if let Some(run) = behind(seg) {
        return run.iter().any(|seg| writes_route(seg, port));
    }
    // A plan's own route reads on GET and writes only on PUT.
    let curl = seg.argv.first().is_some_and(|w| base_name(w) == "curl");
    let puts = || {
        seg.argv.iter().skip(1).any(|word| {
            let expanded = expand_vars(word, &seg.dir, &seg.vars);
            // The shell splits an unquoted expansion, so `F="-X PUT"; curl $F` passes two words.
            if expanded == *word {
                return asks_put(word, curl);
            }
            expanded.split_whitespace().any(|w| asks_put(w, curl))
        })
    };
    urls(seg).any(|url| {
        planner_path(&url, port).is_some_and(|path| {
            match path.iter().map(String::as_str).collect::<Vec<_>>()[..] {
                [.., "api", "agent", "deployments"]
                | [.., "api", "agent", "plans", _, "filed" | "session"] => true,
                [.., "api", "agent", "plans", _] => puts(),
                _ => false,
            }
        })
    })
}

/// Whether a word of an HTTP client asks for a PUT: the method, after `-X`, `--request`, `--method`
/// or alone, and for curl its upload flag. wget's `-T` is a timeout.
fn asks_put(word: &str, curl: bool) -> bool {
    let is_put = |method: &str| method.eq_ignore_ascii_case("PUT");
    if let Some(long) = word.strip_prefix("--") {
        let (name, value) = long.split_once('=').unwrap_or((long, ""));
        return is_put(value) || curl && name.ends_with("upload-file");
    }
    let Some(flags) = word.strip_prefix('-') else {
        return is_put(word);
    };
    let puts = |method: &str| is_put(method.trim_start_matches('='));
    if !curl {
        return flags.split_once('X').is_some_and(|(_, m)| puts(m));
    }
    // A cluster of short flags ends at the first that takes a value, which is the rest of the word.
    // A flag left out here is read past, which can only deny more.
    let valued = flags.find(|c| "AbcCdDeEFHKmoPQrtTuUwxXyYz".contains(c));
    valued.is_some_and(|at| match &flags[at..=at] {
        "T" => true,
        "X" => puts(&flags[at + 1..]),
        _ => false,
    })
}

/// The words of an HTTP client that may be its URL, variables expanded; none for another tool.
fn urls(seg: &Segment) -> impl Iterator<Item = String> + '_ {
    let tool = seg.argv.first().map_or("", |w| base_name(w));
    let client = matches!(tool, "curl" | "wget" | "http" | "https" | "xh" | "xhs");
    seg.argv.iter().skip(1).filter(move |_| client).map(|word| {
        let word = word.strip_prefix("--url=").unwrap_or(word);
        expand_vars(word, &seg.dir, &seg.vars)
    })
}

/// An HTTP client aimed at the route `planner import` asks, which is the user's too.
pub(super) fn calls_import(seg: &Segment, port: &str) -> bool {
    urls(seg).any(|url| {
        planner_path(&url, port)
            .is_some_and(|path| path.ends_with(&["api".into(), "agent".into(), "import".into()]))
    })
}

/// An HTTP client aimed at an endpoint the page's buttons use.
pub(super) fn posts_click(seg: &Segment, port: &str) -> bool {
    urls(seg).any(|url| is_click_url(&url, port))
}

fn is_click_url(url: &str, planner_port: &str) -> bool {
    planner_path(url, planner_port).is_some_and(|path| {
        let parts: Vec<&str> = path.iter().map(String::as_str).collect();
        matches!(parts[..], [.., "plans", _, "signal"])
            || matches!(
                parts[..],
                [.., "api", "plans", _, "answers" | "review"]
                    | [.., "api", "plans", _, "followups", _]
            )
    })
}

/// The path of a URL that reaches the planner. A loopback URL counts only on the planner's port, so
/// a test server elsewhere passes. So does a helper's own `$1`. Another host counts only as the
/// planner behind its public name.
fn planner_path(url: &str, planner_port: &str) -> Option<Vec<String>> {
    // The server's URL parser reads a backslash as a slash, and `%2e` in a dot segment as a dot.
    let url = url.replace('\\', "/");
    let url = url.split_once("://").map_or(url.as_str(), |(_, rest)| rest);
    let (authority, path) = url.split_once('/')?;
    let path = path.split(['?', '#']).next().unwrap_or_default();
    // `.` and `..` resolved, as curl and the server do before the route is matched.
    let mut parts = Vec::new();
    for part in path.split('/') {
        match part.to_ascii_lowercase().replace("%2e", ".").as_str() {
            "" | "." => {}
            ".." => drop(parts.pop()),
            _ => parts.push(part.to_string()),
        }
    }
    let positional = authority
        .trim_start_matches('$')
        .trim_matches(['{', '}'])
        .parse::<u8>()
        .is_ok()
        && authority.starts_with('$');
    if positional {
        return None;
    }
    let host_port = authority.rsplit('@').next().unwrap_or(authority);
    let (host, port) = match host_port.rsplit_once(':') {
        Some((host, port)) if !port.contains(']') => (host, port),
        _ => (host_port, ""),
    };
    let loopback =
        matches!(host, "" | "localhost" | "0.0.0.0" | "[::1]") || host.starts_with("127.");
    let reaches = if loopback {
        port == planner_port || port.contains('$')
    } else {
        is_public_planner(&host.to_ascii_lowercase())
    };
    reaches.then_some(parts)
}

/// The server answers clicks only for loopback and its allowed names: the one in
/// `$PLANNER_PUBLIC_URL`, a `planner.…` one where that is unset, or one the guard can't read.
fn is_public_planner(host: &str) -> bool {
    let public = std::env::var("PLANNER_PUBLIC_URL").unwrap_or_default();
    let public = public.split_once("://").map_or("", |(_, rest)| rest);
    let public = public.split(['/', ':']).next().unwrap_or_default();
    host.contains('$') || host.starts_with("planner.") || host == public.to_ascii_lowercase()
}
