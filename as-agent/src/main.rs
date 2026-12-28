//! `as-agent`: runs `gh` or `git` as one of the two agent GitHub Apps (ADR 18), so no caller handles a token.
//!
//! ```text
//! as-agent <author|reviewer> <gh|git> <args>...
//! as-agent whoami
//! ```
//!
//! The Apps are set up in a JSON file: `$AS_AGENT_CONFIG`, else `as-agent/config.json` under
//! `$XDG_CONFIG_HOME` or `~/.config`. No file at the default path means no App is configured.
//!
//! ```json
//! {
//!   "author":   { "app_id": "<client id or app id>", "key_file": "/path/to/private-key.pem" },
//!   "reviewer": { "app_id": "<client id or app id>", "key_file": "/path/to/private-key.pem" }
//! }
//! ```
//!
//! With an App, `git` talks HTTPS only and gets the token for one repo, the origin's, through a
//! credential helper (see the `git` module). Its hooks inherit the token. The refusals of
//! `gh auth`, `git credential` and a local push read the command line, so an alias gets past them.
//!
//! Without an App for the role the command runs as the user and a note on stderr says why. So does
//! one aimed at another host: named by `-R`, `GH_HOST` or `--hostname`, or by the origin of a
//! checkout with no github.com remote. A push is judged by where it goes, and runs as the App of
//! that repo when origin's repo has none. An origin on another host is an error when the command
//! could still reach github.com: a github.com remote beside it, or `gh api` without `--hostname`.
//! Leave a role out to leave it unconfigured; a role that is listed must work.
//! `AS_AGENT_API_URL` replaces `https://api.github.com` with a loopback address, for tests.
//!
//! `whoami` prints this; a role whose App fails carries an `error` as well:
//!
//! ```json
//! {"repo":"o/r","user":"login","author":{"login":"slug[bot]","installed":true},"reviewer":{"login":null,"installed":false}}
//! ```

mod config;
mod gh;
mod git;
mod github;
mod push;
mod repo;

use config::{Role, Settings};
use github::App;
use repo::{Found, Repo};
use serde_json::{json, Value};
use std::os::unix::process::CommandExt;
use std::process::{Command, ExitCode};

const USAGE: &str = "usage: as-agent <author|reviewer> <gh|git> <args>... | as-agent whoami";

#[derive(Clone, Copy, PartialEq)]
enum Program {
    Gh,
    Git,
}

/// Who the child runs as.
enum SignIn {
    App {
        repo: Repo,
        token: String,
    },
    /// Why the user's own login applies.
    User(String),
}

/// Returns only when the child did not start: `exec` hands it this process, so its exit code is ours.
fn run(role: Role, program: Program, args: &[String]) -> Result<(), String> {
    if program == Program::Gh && gh::subcommands(args).contains(&"auth") {
        return Err("gh auth is refused: it can print the token".to_owned());
    }
    let mut child = Command::new(match program {
        Program::Gh => "gh",
        Program::Git => "git",
    });
    child.args(args);
    match sign_in(role, program, args)? {
        SignIn::App { repo, token } => match program {
            Program::Gh => {
                child
                    .env("GH_TOKEN", token)
                    .env_remove("GITHUB_TOKEN")
                    // `gh` would look for GH_REPO, which names no host, on that one.
                    .env_remove("GH_HOST")
                    // Or gh could pick another remote than the one the token is for.
                    .env("GH_REPO", repo.to_string());
            }
            Program::Git => git::as_app(&mut child, &repo, &token, args)?,
        },
        SignIn::User(why) => {
            eprintln!("as-agent: running as you: the {} App {why}", role.name());
        }
    }
    let error = child.exec();
    Err(format!("could not run {:?}: {error}", child.get_program()))
}

fn sign_in(role: Role, program: Program, args: &[String]) -> Result<SignIn, String> {
    // Read first: without an App there is no repo to find.
    let Some(settings) = config::load()?.role(role) else {
        return Ok(SignIn::User("is not configured".to_owned()));
    };
    let found = match program {
        Program::Gh => gh::for_gh(args)?,
        Program::Git => repo::for_git(args)?,
    };
    // The repo a push goes to, which need not be origin's.
    let pushed = || match program {
        Program::Git => push::target(args),
        Program::Gh => Ok(None),
    };
    let repo = match found {
        Found::Repo(repo) => repo,
        Found::Elsewhere(host) => match pushed()? {
            Some(repo) => repo,
            None => {
                return Ok(SignIn::User(format!(
                    "is only for github.com, and this repo is on {host}"
                )))
            }
        },
        Found::Nothing => pushed()?.ok_or_else(|| {
            let or = match program {
                Program::Gh => "name one with -R owner/name (GH_REPO=owner/name for gh api)",
                Program::Git => "name that checkout with git -C <checkout>",
            };
            format!("no github.com repo found: run this in a checkout with a github.com origin, or {or}")
        })?,
    };
    let app = App::new(&settings)?;
    if let Some(signed) = as_app(&app, &repo, role)? {
        return Ok(signed);
    }
    // As the user only if the push target has no App either.
    Ok(match pushed()?.filter(|target| !target.same(&repo)) {
        Some(target) => as_app(&app, &target, role)?
            .unwrap_or_else(|| SignIn::User(format!("is not installed on {target}"))),
        None => SignIn::User(format!("is not installed on {repo}")),
    })
}

/// `None` when the App is not installed on `repo`.
fn as_app(app: &App, repo: &Repo, role: Role) -> Result<Option<SignIn>, String> {
    let Some(id) = app.installation(repo)? else {
        return Ok(None);
    };
    Ok(Some(SignIn::App {
        token: app.token(id, repo, role)?,
        repo: repo.clone(),
    }))
}

/// One role's part of `whoami`: what could be learned, and the first thing that failed.
fn status(settings: &Settings, repo: &Found) -> Value {
    let app = match App::new(settings) {
        Ok(app) => app,
        Err(error) => return json!({"login": null, "installed": null, "error": error}),
    };
    let installed = match repo {
        Found::Repo(repo) => app.installation(repo).map(|id| Some(id.is_some())),
        Found::Elsewhere(_) => Ok(Some(false)),
        Found::Nothing => Ok(None),
    };
    let login = app.login();
    let error = installed.as_ref().err().or(login.as_ref().err()).cloned();
    let mut status = json!({"login": login.ok(), "installed": installed.ok().flatten()});
    if let Some(error) = error {
        status["error"] = error.into();
    }
    status
}

fn whoami() -> Result<String, String> {
    let config = config::load();
    let roles = [Role::Author, Role::Reviewer];
    let any_app = config
        .as_ref()
        .map_or(true, |c| roles.iter().any(|role| c.role(*role).is_some()));
    let repo = match repo::for_checkout() {
        Ok(found) => found,
        // With no App, the repo makes no difference.
        Err(_) if !any_app => Found::Nothing,
        Err(e) => return Err(e),
    };
    let mut answer = json!({
        "repo": match &repo {
            Found::Repo(repo) => Some(repo.to_string()),
            _ => None,
        },
        "user": user()?,
    });
    for role in roles {
        answer[role.name()] = match &config {
            Err(error) => json!({"login": null, "installed": null, "error": error}),
            Ok(config) => match config.role(role) {
                None => json!({"login": null, "installed": false}),
                Some(settings) => status(&settings, &repo),
            },
        };
    }
    Ok(answer.to_string())
}

fn user() -> Result<String, String> {
    let out = Command::new("gh")
        .args(["api", "user", "--jq", ".login"])
        .output()
        .map_err(|e| format!("gh: {e}"))?;
    let login = String::from_utf8_lossy(&out.stdout).trim().to_owned();
    if !out.status.success() || login.is_empty() {
        return Err(format!(
            "gh could not say who you are: {}",
            String::from_utf8_lossy(&out.stderr).trim()
        ));
    }
    Ok(login)
}

fn dispatch(args: &[String]) -> Result<(), String> {
    match args {
        [command] if command == "whoami" => {
            println!("{}", whoami()?);
            Ok(())
        }
        // git calls these two back; see `git::as_app`.
        [command, operation] if command == "credential" => git::credential(operation),
        [command, ..] if command == "refuse-ssh" => Err(git::refuse_ssh()),
        [role, program, rest @ ..] => {
            let role = match role.as_str() {
                "author" => Role::Author,
                "reviewer" => Role::Reviewer,
                _ => return Err(USAGE.to_owned()),
            };
            let program = match program.as_str() {
                "gh" => Program::Gh,
                "git" => Program::Git,
                _ => return Err(USAGE.to_owned()),
            };
            run(role, program, rest)
        }
        _ => Err(USAGE.to_owned()),
    }
}

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    match dispatch(&args) {
        Ok(()) => ExitCode::SUCCESS,
        Err(reason) => {
            eprintln!("error: {reason}");
            ExitCode::FAILURE
        }
    }
}
