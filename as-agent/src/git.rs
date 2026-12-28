//! `git` as an App. Where the token may go is decided when git connects, not by reading the
//! command: git may only talk HTTPS, and the one credential helper left answers for the one repo.

use crate::push;
use crate::repo::{is_github, Repo};
use std::io::BufRead;
use std::process::Command;

const TOKEN_VAR: &str = "AS_AGENT_TOKEN";
const REPO_VAR: &str = "AS_AGENT_REPO";

/// The remote URL forms sent over HTTPS with the token.
const PREFIXES: [&str; 4] = [
    "https://github.com/",
    "git@github.com:",
    "ssh://git@github.com/",
    "ssh://git@ssh.github.com:443/",
];

/// How GitHub's tokens start. A user name may hold an underscore too, so only these mark one.
const TOKEN_PREFIXES: [&str; 6] = ["ghp_", "gho_", "ghu_", "ghs_", "ghr_", "github_pat_"];

/// Sets `child`, which runs `git <args>`, up to reach `repo` with `token` and no other login.
pub fn as_app(
    child: &mut Command,
    repo: &Repo,
    token: &str,
    args: &[String],
) -> Result<(), String> {
    let (globals, subcommand) = globals(args);
    let rest = &args[(globals.len() + 1).min(args.len())..];
    if subcommand == Some("push") {
        push::refuse_local(globals, rest)?;
    }
    if subcommand.is_some_and(|sub| sub.starts_with("credential")) {
        return Err("git credential is refused: it can print the token".to_owned());
    }
    refuse_other_logins(globals)?;
    let configured = configured_urls(globals)?;
    // These take text, not a URL to connect to.
    let text = matches!(
        subcommand,
        Some("commit" | "tag" | "notes" | "merge" | "log" | "grep")
    );
    let logins: Vec<&str> = (if text { globals } else { args })
        .iter()
        .flat_map(|a| logins(a))
        .chain(logins(&configured))
        .collect();
    refuse_written_secrets(&logins)?;

    let exe = std::env::current_exe().map_err(|e| format!("cannot find as-agent itself: {e}"))?;
    let exe = exe
        .to_str()
        .ok_or("cannot find as-agent itself: its path is not UTF-8")?;
    let exe = format!("'{}'", exe.replace('\'', r"'\''"));

    // Elsewhere a colon is not a URL's: `commit -m "feat(x): …"`, `show HEAD:file`.
    let takes_url = matches!(
        subcommand,
        Some("push" | "fetch" | "pull" | "ls-remote" | "clone")
    );
    let written = push::written_urls(&configured, if takes_url { rest } else { &[] }, repo)?;
    let config = settings(&exe, repo, &logins, &written);

    add_config(child, &config)?;
    child
        // It would outrank the `protocol.*` settings.
        .env_remove("GIT_ALLOW_PROTOCOL")
        .env("GIT_SSH_COMMAND", format!("{exe} refuse-ssh"))
        .env("GIT_SSH_VARIANT", "ssh")
        // Turning it off would put the Authorization header into GIT_TRACE_CURL output.
        .env_remove("GIT_TRACE_REDACT")
        .env(TOKEN_VAR, token)
        .env(REPO_VAR, repo.to_string());
    Ok(())
}

/// Adds `config` after whatever the caller already passes through the environment.
fn add_config(child: &mut Command, config: &[(String, String)]) -> Result<(), String> {
    let first = match std::env::var("GIT_CONFIG_COUNT") {
        Ok(count) if !count.is_empty() => count
            .parse::<usize>()
            .map_err(|_| "GIT_CONFIG_COUNT is not a number")?,
        _ => 0,
    };
    for (n, (key, value)) in (first..).zip(config) {
        child
            .env(format!("GIT_CONFIG_KEY_{n}"), key)
            .env(format!("GIT_CONFIG_VALUE_{n}"), value);
    }
    child.env("GIT_CONFIG_COUNT", (first + config.len()).to_string());
    Ok(())
}

/// Refuses `-c` and `--config-env` settings that would bring another login, or keep the token.
fn refuse_other_logins(globals: &[String]) -> Result<(), String> {
    let inherited = std::env::var("GIT_CONFIG_PARAMETERS").unwrap_or_default();
    let mut flagged = globals
        .windows(2)
        .filter(|pair| matches!(pair[0].as_str(), "-c" | "--config-env"))
        .map(|pair| pair[1].as_str())
        .chain(
            globals
                .iter()
                .filter_map(|a| a.strip_prefix("--config-env=")),
        );
    if overrides_login(&inherited) || flagged.any(overrides_login) {
        return Err(
            "credential and extraHeader settings given with -c are refused: they could use your login or keep the token"
                .to_owned(),
        );
    }
    Ok(())
}

fn refuse_written_secrets(logins: &[&str]) -> Result<(), String> {
    // git sends a password or token written into a URL itself, without asking any helper.
    let secret = |login: &str| {
        login.contains(':')
            || login == "x-access-token"
            || TOKEN_PREFIXES.iter().any(|p| login.starts_with(p))
    };
    if logins.iter().any(|login| secret(login)) {
        return Err(
            "a github.com URL here has a login written into it, which git would use instead of the App: remove it"
                .to_owned(),
        );
    }
    Ok(())
}

/// The git config that sends `repo` over HTTPS with the App's token, and nothing else.
fn settings(exe: &str, repo: &Repo, logins: &[&str], written: &[String]) -> Vec<(String, String)> {
    // Named in the URL, so curl does not take another account's password from ~/.netrc.
    let https = format!("https://x-access-token@github.com/{repo}");
    let mut config = vec![
        // The empty value drops every helper configured before it, the user's included.
        ("credential.helper".to_owned(), String::new()),
        ("credential.helper".to_owned(), format!("!{exe} credential")),
        ("credential.useHttpPath".to_owned(), "true".to_owned()),
    ];
    // ssh stays allowed only so that its refusal can say why. file is for the hooks' own remotes (a
    // push to one is refused above), and `user` keeps submodules off local paths (CVE-2022-39253).
    for (protocol, allow) in [
        ("https", "always"),
        ("ssh", "always"),
        ("file", "user"),
        ("http", "never"),
        ("git", "never"),
        ("ext", "never"),
    ] {
        config.push((format!("protocol.{protocol}.allow"), allow.to_owned()));
    }
    config.push(("protocol.allow".to_owned(), "never".to_owned()));
    // git applies only the most specific `http.<url>.*`, so each level is emptied.
    for scope in [
        String::new(),
        "https://github.com/.".to_owned(),
        format!("{https}."),
        format!("{https}.git."),
    ] {
        config.push((format!("http.{scope}extraHeader"), String::new()));
    }
    // A user name left in a URL would have curl take that user's password from ~/.netrc.
    let named = logins
        .iter()
        .map(|login| format!("https://{login}@github.com/"));
    let prefixes = PREFIXES.iter().map(|p| (*p).to_owned()).chain(named);
    // With the repo in them these are longer than any host-wide rewrite of the user's, so they win.
    let rewritten = prefixes
        .map(|prefix| format!("{prefix}{repo}"))
        .chain(written.iter().cloned());
    for url in rewritten {
        for rewrite in ["insteadOf", "pushInsteadOf"] {
            config.push((format!("url.{https}.{rewrite}"), url.clone()));
        }
    }
    config
}

/// The output of a git query, or `None` on the exit code that means there is none.
pub fn read(globals: &[String], args: &[&str], none: i32) -> Result<Option<String>, String> {
    let out = Command::new("git")
        .args(globals)
        .args(args)
        .output()
        .map_err(|e| format!("git: {e}"))?;
    match out.status.code() {
        Some(0) => Ok(Some(String::from_utf8_lossy(&out.stdout).into_owned())),
        Some(code) if code == none => Ok(None),
        _ => Err(format!(
            "git {} failed: {}",
            args[0],
            String::from_utf8_lossy(&out.stderr).trim()
        )),
    }
}

/// git's options ahead of the subcommand, and the subcommand.
pub fn globals(args: &[String]) -> (&[String], Option<&str>) {
    let mut at = 0;
    while let Some(arg) = args.get(at) {
        match arg.as_str() {
            "-C" | "-c" | "--git-dir" | "--work-tree" | "--namespace" | "--config-env" => at += 2,
            flag if flag.starts_with('-') => at += 1,
            subcommand => return (&args[..at], Some(subcommand)),
        }
    }
    (args, None)
}

fn overrides_login(setting: &str) -> bool {
    let setting = setting.to_ascii_lowercase();
    setting.starts_with("credential.")
        || setting.contains("'credential.")
        || setting.contains("extraheader")
}

fn configured_urls(globals: &[String]) -> Result<String, String> {
    let found = read(
        globals,
        &["config", "--get-regexp", r"^(remote|url|submodule)\."],
        1,
    )?;
    // The rewrites an outer as-agent added for its repo, inherited by a hook's own call.
    Ok(found
        .unwrap_or_default()
        .lines()
        .filter(|line| {
            !line
                .strip_prefix("url.https://x-access-token@github.com/")
                .is_some_and(|rest| rest.contains('/'))
        })
        .collect::<Vec<_>>()
        .join("\n"))
}

/// What stands before the `@` in each github.com URL in `text`.
fn logins(text: &str) -> Vec<&str> {
    text.split_whitespace()
        .flat_map(|word| {
            word.match_indices("://").filter_map(move |(at, _)| {
                let authority = word[at + 3..].split('/').next().unwrap_or_default();
                let (login, host) = authority.rsplit_once('@')?;
                let host = host.split(':').next().unwrap_or_default();
                is_github(host).then_some(login)
            })
        })
        .collect()
}

/// git's credential helper: the token for this repo over HTTPS, and `quit` for anything else, so
/// that git neither asks another helper nor prompts.
pub fn credential(operation: &str) -> Result<(), String> {
    // `store` and `erase` have nothing to do: the token is not kept.
    if operation != "get" {
        return Ok(());
    }
    let var = |name| std::env::var(name).map_err(|_| format!("{name} is not set"));
    let (repo, token) = (var(REPO_VAR)?, var(TOKEN_VAR)?);
    let (mut protocol, mut host, mut path) = (String::new(), String::new(), String::new());
    for line in std::io::stdin().lock().lines() {
        let line = line.map_err(|e| e.to_string())?;
        match line.split_once('=') {
            Some(("protocol", value)) => protocol = value.to_owned(),
            Some(("host", value)) => host = value.to_owned(),
            Some(("path", value)) => path = value.to_owned(),
            Some(_) => {}
            None => break,
        }
    }
    let mut parts = path.trim_matches('/').split('/');
    let owner = parts.next().unwrap_or_default();
    let name = parts.next().unwrap_or_default();
    let asked = format!("{owner}/{}", name.strip_suffix(".git").unwrap_or(name));
    let github = host.eq_ignore_ascii_case("github.com") || host == "github.com:443";
    if protocol == "https" && github && asked.eq_ignore_ascii_case(&repo) {
        println!("username=x-access-token\npassword={token}");
    } else {
        eprintln!(
            "as-agent: refused: the token is for {repo} on github.com, and git asked for {host}/{path}"
        );
        println!("quit=1");
    }
    Ok(())
}

/// What git runs in place of ssh.
pub fn refuse_ssh() -> String {
    let repo = std::env::var(REPO_VAR).unwrap_or_default();
    format!(
        "refused: as an App, git reaches only {repo}, over HTTPS; this remote would connect over SSH as you"
    )
}

#[cfg(test)]
mod tests {
    use super::logins;

    #[test]
    fn logins_are_read_from_github_com_urls_only() {
        for (text, login) in [
            ("https://me:pw@github.com/o/r", "me:pw"),
            ("--repo=https://ghp_abc@github.com/o/r", "ghp_abc"),
            (
                "url.https://me@GitHub.com:443/.insteadof https://github.com/",
                "me",
            ),
        ] {
            assert_eq!(logins(text), [login], "{text}");
        }
        for text in [
            "https://me:pw@example.com/o/r",
            "git@github.com:o/r.git",
            "ssh://ssh.github.com:443/o/r",
        ] {
            assert!(logins(text).is_empty(), "{text}");
        }
    }
}
