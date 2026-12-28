//! `pr-loop`: the only writer of a PR loop's result file, and its only way to post, reply and push.
//! The format and the commands are in `skills/pr-review/references/loop-mode.md`.

mod checks;
mod commands;
mod comments;
mod github;
mod report;
mod state;

use std::collections::HashMap;
use std::process::ExitCode;

const USAGE: &str = "usage: pr-loop <record|post|comments|brief|push|reply|mark|decide|new-series|status> --result <file> ...
       pr-loop record ... (--standards <report> --spec <report> | --report <report>)
       pr-loop carry --repo <owner/repo> --pr <n> --from <sha>
       pr-loop cut --repo <owner/repo> --onto <new base> [--pr <n>] [--parent <n>] [--head <ref>]
         finds where the branch leaves its parents, merged ones or an open one rewritten under it
         fetch first and name a branch in --onto: an open parent counts only onto its own branch
         --pr or --parent is required
         exit 0: the commit to cut at is all of stdout; stderr lists the commits above it, and may
                 warn that a parent may be missing. It names a merged PR of this branch's own name,
                 or found only by the lowest commit above a cut: its commits are left out, so ask
                 the user first if it was reverted
         exit 3: it can't tell, and stderr says why: ask the user. It may name a best guess and a
                 second cut, both unverified
         exit 1: a request, a fetch or the arguments failed
       pr-loop auto-merge --repo <owner/repo> --pr <n>
         exit 0: squash auto-merge is on (now or already), or the PR is merged
         exit 3: the repo does not have the merge rules: merge it by hand
         exit 1: refused for another reason, or a request failed; it can be run again";

/// The `--name value` pairs after the command, and `--answer`.
pub struct Args(HashMap<String, String>);

impl Args {
    fn parse(mut raw: impl Iterator<Item = String>) -> Result<Self, String> {
        let mut args = HashMap::new();
        while let Some(flag) = raw.next() {
            let name = flag
                .strip_prefix("--")
                .ok_or_else(|| format!("unexpected argument {flag}\n{USAGE}"))?;
            let value = if name == "answer" {
                String::new()
            } else {
                raw.next().ok_or_else(|| format!("{flag} needs a value"))?
            };
            args.insert(name.to_owned(), value);
        }
        Ok(Self(args))
    }

    pub fn get(&self, name: &str) -> Option<&str> {
        self.0.get(name).map(String::as_str)
    }

    pub fn need(&self, name: &str) -> Result<&str, String> {
        self.get(name)
            .filter(|v| !v.trim().is_empty())
            .ok_or_else(|| format!("--{name} is required"))
    }
}

/// The exit code for what a caller hands to the user instead of retrying.
const ASK_THE_USER: u8 = 3;

/// Why a command did not succeed, and the code it exits with.
pub struct Failure {
    code: u8,
    pub reason: String,
}

impl Failure {
    pub fn cant_tell(why: &str) -> Self {
        Self {
            code: ASK_THE_USER,
            reason: format!("can't tell where to cut: {why}"),
        }
    }

    /// Names the best guess on a "can't tell", for the user to check.
    pub fn guessing(mut self, sha: Option<&str>) -> Self {
        if let (ASK_THE_USER, Some(sha)) = (self.code, sha) {
            self.reason = format!("{}\nbest guess, not verified: {sha}", self.reason);
        }
        self
    }

    /// The repo cannot hold a merge back, which a caller tells apart to hand the merge to the user.
    pub fn no_rules(repo: &str, why: String) -> Self {
        Self {
            code: ASK_THE_USER,
            reason: format!("{repo} does not have the merge rules: {why}. Nothing was changed"),
        }
    }
}

impl From<String> for Failure {
    fn from(reason: String) -> Self {
        Self { code: 1, reason }
    }
}

impl From<&str> for Failure {
    fn from(reason: &str) -> Self {
        reason.to_owned().into()
    }
}

fn run() -> Result<String, Failure> {
    let mut raw = std::env::args().skip(1);
    let command = raw.next().ok_or(USAGE)?;
    let args = Args::parse(raw)?;
    // Taken before the file is read, so a parallel command cannot save over what this one saves.
    let writes = matches!(
        command.as_str(),
        "record" | "post" | "comments" | "reply" | "mark" | "decide" | "new-series"
    );
    let _lock = if writes {
        Some(state::lock(args.need("result")?)?)
    } else {
        None
    };
    let out = match command.as_str() {
        "auto-merge" => return commands::auto_merge(&args),
        "carry" => commands::carry(&args),
        "cut" => return commands::cut(&args),
        "record" => commands::record(&args),
        "post" => commands::post(&args),
        "comments" => commands::comments(&args),
        "brief" => commands::brief(&args),
        "push" => commands::push(&args),
        "reply" => commands::reply(&args),
        "mark" => commands::mark(&args),
        "decide" => commands::decide(&args),
        "new-series" => commands::new_series(&args),
        "status" => commands::status(&args),
        _ => Err(USAGE.to_owned()),
    }?;
    let judges = match command.as_str() {
        "record" | "comments" | "mark" | "decide" | "new-series" => true,
        "reply" => args.get("answer").is_some(),
        _ => false,
    };
    if judges {
        follow(args.need("result")?, &out)?;
    }
    Ok(out)
}

/// Keeps the check on the reviewed commit at the verdict just saved.
fn follow(path: &str, out: &str) -> Result<(), String> {
    match state::Loop::load(path).and_then(|state| checks::follow(&state)) {
        Ok(None) => Ok(()),
        Ok(Some(why)) => {
            eprintln!("no agent-review check posted: {why}");
            Ok(())
        }
        // The command itself went through, so its answer still goes out.
        Err(reason) => {
            println!("{out}");
            Err(format!(
                "the result file is saved, but the agent-review check was not posted: {reason}\nRetry with: pr-loop comments --result {path}"
            ))
        }
    }
}

fn main() -> ExitCode {
    match run() {
        Ok(out) => {
            println!("{out}");
            ExitCode::SUCCESS
        }
        Err(Failure { code, reason }) => {
            eprintln!("error: {reason}");
            ExitCode::from(code)
        }
    }
}
