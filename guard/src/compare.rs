//! `agent-guard compare`: replays past transcripts through two guard builds and lists the answers
//! that moved: each Bash command's verdict, or with `--finish` each run's done-gate.
mod commands;
mod finish;
mod replay;

use std::fs::File;
use std::io::{BufRead, BufReader};
use std::path::{Path, PathBuf};

use regex::Regex;
use serde_json::Value;

use commands::Bash;

const USAGE: &str = "\
usage: agent-guard compare <old-binary> <new-binary> [--cwd DIR] [--plan none|pending|approved]
         [--agent TYPE] [--same PATTERN] [--full] [--jobs N] [FILE|DIR…]
       agent-guard compare <old-binary> <new-binary> --finish [--agent developer|debugger]
         [--jobs N] [FILE|DIR…]
--cwd and --plan cover both builds when given once, and the old then the new one when twice.
--plan pretends the branch checked out in --cwd has such a plan (default none).
--same lists the commands matching the regex PATTERN whose verdict did not change, not the changes.
--full prints commands whole.
--finish replays developer and debugger runs through the done-gate, against today's repos.";

struct Options {
    builds: [PathBuf; 2],
    jobs: usize,
    inputs: Vec<PathBuf>,
    mode: Mode,
}

enum Mode {
    Commands(Box<Bash>),
    /// The one agent type to replay, when not both.
    Finish(Option<String>),
}

/// The flags that shape a mode, as given.
#[derive(Default)]
struct Flags {
    cwds: Vec<PathBuf>,
    plans: Vec<String>,
    agent: Option<String>,
    same: Option<String>,
    full: bool,
    finish: bool,
}

/// The exit code: 0 when no answer moved, 1 when one did, 2 when nothing could be compared, as
/// when a build failed every time.
pub fn run(args: &[String]) -> i32 {
    match options(args).and_then(compare) {
        Ok(code) => code,
        Err(e) => {
            eprintln!("agent-guard compare: {e}\n{USAGE}");
            2
        }
    }
}

fn options(args: &[String]) -> Result<Options, String> {
    let mut flags = Flags::default();
    let mut jobs = 2;
    let mut paths = Vec::new();
    let mut args = args.iter();
    while let Some(arg) = args.next() {
        let mut value = || args.next().ok_or(format!("{arg} needs a value"));
        match arg.as_str() {
            "--cwd" => flags.cwds.push(PathBuf::from(value()?)),
            "--plan" => flags.plans.push(value()?.clone()),
            "--full" => flags.full = true,
            "--finish" => flags.finish = true,
            "--same" => flags.same = Some(value()?.clone()),
            "--agent" => flags.agent = Some(value()?.clone()),
            "--jobs" => {
                jobs = value()?
                    .parse()
                    .ok()
                    .filter(|n| *n > 0)
                    .ok_or("--jobs takes a positive number")?;
            }
            flag if flag.starts_with('-') => return Err(format!("unknown flag {flag}")),
            path => paths.push(PathBuf::from(path)),
        }
    }
    let mut paths = paths.into_iter();
    let mut build = || {
        let path = paths.next().ok_or("two guard binaries are needed")?;
        // Absolute, links unresolved: a multi-call binary goes by the name it is started under.
        std::path::absolute(&path)
            .ok()
            .filter(|p| p.is_file())
            .ok_or(format!("{}: not a file", path.display()))
    };
    let builds = [build()?, build()?];
    let mut inputs: Vec<PathBuf> = paths.collect();
    if inputs.is_empty() {
        let home = std::env::var_os("HOME").ok_or("HOME is unset")?;
        inputs.push(Path::new(&home).join(".claude/projects"));
    }
    Ok(Options {
        builds,
        jobs,
        inputs,
        mode: mode(flags)?,
    })
}

fn mode(flags: Flags) -> Result<Mode, String> {
    if flags.finish {
        // Refused, not ignored: each would look as if it had narrowed or changed the replay.
        for (flag, given, why) in [
            (
                "--cwd",
                !flags.cwds.is_empty(),
                "each run has its own folder",
            ),
            (
                "--plan",
                !flags.plans.is_empty(),
                "the done-gate asks no planner",
            ),
            ("--same", flags.same.is_some(), "it matches command text"),
            ("--full", flags.full, "no command is printed"),
        ] {
            if given {
                return Err(format!("{flag} has no meaning with --finish: {why}"));
            }
        }
        return match flags.agent {
            Some(agent) if !finish::AGENTS.contains(&agent.as_str()) => Err(format!(
                "--finish replays developer or debugger runs, not {agent}"
            )),
            agent => Ok(Mode::Finish(agent)),
        };
    }
    let same = flags.same.map(|p| Regex::new(&p));
    let [old_cwd, new_cwd] = per_side("--cwd", flags.cwds, PathBuf::from("."))?;
    let [old_plan, new_plan] = per_side("--plan", flags.plans, "none".into())?;
    Ok(Mode::Commands(Box::new(Bash {
        sides: [
            commands::side(&old_cwd, &old_plan)?,
            commands::side(&new_cwd, &new_plan)?,
        ],
        agent: flags.agent,
        full: flags.full,
        same: same.transpose().map_err(|e| format!("--same: {e}"))?,
    })))
}

/// A flag's values for the old and the new build.
fn per_side<T: Clone>(flag: &str, values: Vec<T>, default: T) -> Result<[T; 2], String> {
    let mut values = values.into_iter();
    let old = values.next().unwrap_or(default);
    let new = values.next().unwrap_or_else(|| old.clone());
    match values.next() {
        Some(_) => Err(format!("{flag} takes at most two values")),
        None => Ok([old, new]),
    }
}

fn compare(options: Options) -> Result<i32, String> {
    let replay = replay::Replay::new(options.builds, options.jobs, options.inputs)?;
    match &options.mode {
        Mode::Commands(bash) => commands::compare(bash, &replay),
        Mode::Finish(agent) => finish::compare(agent.as_deref(), &replay),
    }
}

/// The transcripts named by `inputs`, and those under the directories among them, in path order.
fn transcripts(inputs: &[PathBuf]) -> Result<Vec<PathBuf>, String> {
    let mut files = Vec::new();
    let mut pending = Vec::new();
    for input in inputs {
        if input.is_dir() {
            pending.push(input.clone());
        } else if input.is_file() {
            files.push(input.clone());
        } else {
            return Err(format!("{}: no such file or directory", input.display()));
        }
    }
    while let Some(dir) = pending.pop() {
        for entry in std::fs::read_dir(dir).into_iter().flatten().flatten() {
            let path = entry.path();
            // `file_type` does not follow links, so a link cycle is never walked.
            if entry.file_type().is_ok_and(|t| t.is_dir()) {
                pending.push(path);
            } else if path.extension().is_some_and(|e| e == "jsonl") && path.is_file() {
                files.push(path);
            }
        }
    }
    files.sort();
    Ok(files)
}

/// Each JSON line of a transcript, one in memory at a time.
fn records(file: &Path, mut each: impl FnMut(Value)) {
    let Ok(file) = File::open(file) else { return };
    let mut reader = BufReader::new(file);
    let mut line = Vec::new();
    while reader.read_until(b'\n', &mut line).is_ok_and(|n| n > 0) {
        if let Ok(record) = serde_json::from_slice::<Value>(&line) {
            each(record);
        }
        line.clear();
    }
}

/// How often the old and the new build gave no answer.
fn failures(answers: &[[String; 2]]) -> [usize; 2] {
    [0, 1].map(|side| {
        answers
            .iter()
            .filter(|a| a[side] == replay::TIMED_OUT || a[side] == replay::FAILED)
            .count()
    })
}

fn exit_code(failures: [usize; 2], compared: usize, changed: usize) -> i32 {
    if failures.contains(&compared) {
        eprintln!("agent-guard compare: a build failed every time, so nothing was compared");
        return 2;
    }
    i32::from(changed > 0)
}

/// One line, with no control character reaching the terminal.
fn shown(command: &str, limit: usize) -> String {
    let mut line = String::new();
    for c in command.chars() {
        if line.chars().count() >= limit {
            line.push('…');
            break;
        }
        if c.is_control() {
            line.extend(c.escape_default());
        } else {
            line.push(c);
        }
    }
    line
}
