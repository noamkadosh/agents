//! `agent-log`: Claude Code session transcripts, the agent setup's open problems and unanswered
//! candidates, and the PR scorecard.

mod agent_runs;
mod candidates;
mod http;
mod scorecard;
mod sessions;
mod time;
mod transcript;

use std::io::Write;
use std::path::PathBuf;
use std::process::ExitCode;

const USAGE: &str =
    "usage: agent-log sessions [--since <when>] [--max-chars <n>] [--projects <dir>] [--app <dir>]";

pub enum Error {
    Usage,
    Failed(String),
}

impl From<String> for Error {
    fn from(message: String) -> Self {
        Self::Failed(message)
    }
}

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args_os()
        .skip(1)
        .map(|a| a.to_string_lossy().into_owned())
        .collect();
    let (result, help) = match args.split_first() {
        Some((command, rest)) if command == "agent-runs" => {
            (agent_runs::run(rest), agent_runs::USAGE)
        }
        Some((command, rest)) if command == "candidates" => {
            (candidates::run(rest), candidates::USAGE)
        }
        Some((command, rest)) if command == "sessions" => (sessions::list(rest), USAGE),
        Some((command, rest)) if command == "scorecard" => (scorecard::run(rest), scorecard::USAGE),
        _ => {
            return usage(&format!(
                "{USAGE}\n{}\n{}\n{}",
                agent_runs::USAGE,
                candidates::USAGE,
                scorecard::USAGE
            ))
        }
    };
    match result {
        Ok(out) => match std::io::stdout().write_all(out.as_bytes()) {
            Ok(()) => ExitCode::SUCCESS,
            Err(_) => ExitCode::FAILURE,
        },
        Err(Error::Usage) => usage(help),
        Err(Error::Failed(e)) => {
            eprintln!("Error: {}", redact(&e));
            ExitCode::FAILURE
        }
    }
}

fn usage(text: &str) -> ExitCode {
    eprintln!("{text}");
    ExitCode::from(2)
}

/// Drops each word shaped like a GitHub token. An error quotes other programs, and what is
/// printed ends up in the journal.
pub fn redact(text: &str) -> String {
    const PREFIXES: [&str; 6] = ["ghp_", "gho_", "ghu_", "ghs_", "ghr_", "github_pat_"];
    let space = |c: char| c.is_whitespace() || c.is_control();
    text.split_inclusive(space)
        .map(|piece| {
            let word = piece.trim_end_matches(space);
            if PREFIXES.iter().any(|prefix| word.contains(prefix)) {
                format!("[token]{}", piece.get(word.len()..).unwrap_or_default())
            } else {
                piece.to_owned()
            }
        })
        .collect()
}

pub fn home() -> Result<PathBuf, String> {
    std::env::var_os("HOME")
        .filter(|home| !home.is_empty())
        .map(PathBuf::from)
        .ok_or_else(|| "HOME names no folder".to_owned())
}

/// The brief's schema takes neither angle brackets nor empty text, and one such text from a
/// title or a warning would lose the whole brief.
pub fn printable(text: &str) -> String {
    let text = text
        .split(|c: char| c.is_whitespace() || c.is_control())
        .filter(|word| !word.is_empty())
        .collect::<Vec<_>>()
        .join(" ")
        .replace('<', "‹")
        .replace('>', "›");
    if text.is_empty() {
        "(no text)".to_owned()
    } else {
        text
    }
}

/// `$XDG_STATE_HOME`, or `~/.local/state` when that is unset or relative.
pub fn state_home() -> Result<PathBuf, String> {
    let absolute = |name: &str| {
        std::env::var_os(name)
            .map(PathBuf::from)
            .filter(|path| path.is_absolute())
    };
    absolute("XDG_STATE_HOME")
        .or_else(|| absolute("HOME").map(|home| home.join(".local/state")))
        .ok_or_else(|| "neither XDG_STATE_HOME nor HOME names a folder".to_owned())
}
