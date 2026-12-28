//! The commands left once a command's wrappers are skipped, for repo rules with
//! `after_wrappers`. Only repo rules read this: some of what is skipped here runs code of its
//! own, which no global rule may pass as the command behind it.
use crate::normalise::{
    base_name, is_env_assignment, keyword_len, options_len, repo_segments, run_by, script_of,
    split_string, wrapper_len, Segment, Valued, SUDO,
};

/// Shell strings inside shell strings. Each level needs another layer of quoting, so real
/// commands stay far below this.
const MAX_DEPTH: usize = 8;

const XARGS: Valued = (
    "adEILnPs",
    &[
        "--arg-file",
        "--delimiter",
        "--max-args",
        "--max-procs",
        "--max-chars",
    ],
);
const SSH: Valued = ("BbcDEeFIiJLlmOoPpQRSWw", &[]);
const SHELLS: &[&str] = &["sh", "bash", "zsh", "dash", "fish", "ksh"];

/// The text of each command `seg` runs, as repo patterns see it, without redirect words.
pub(super) fn unwrapped(seg: &Segment) -> Vec<String> {
    let mut out = Vec::new();
    unwrap(seg, 0, &mut out);
    out
}

/// Where a command's wrappers lead.
enum Behind<'a> {
    /// A shell string, read as commands of its own.
    Script(String),
    Command(Reached<'a>),
}

/// The words a command's wrappers leave, and what skipping them showed.
struct Reached<'a> {
    command: &'a [String],
    /// `ssh` sends it to another shell, after this many hops.
    remote: bool,
    hops: usize,
    /// Set past `sudo` or `direnv exec`.
    may_take_flag: bool,
}

fn unwrap(seg: &Segment, depth: usize, out: &mut Vec<String>) {
    let words: Vec<String> = seg.plain_words().cloned().collect();
    // Commands still to be looked at, and whether `ssh` sends each to another shell.
    let mut left = vec![(words.as_slice(), false)];
    while let Some((command, remote)) = left.pop() {
        match skip_wrappers(seg, command, remote, &mut left) {
            Behind::Script(script) => read(seg, &script, depth, out),
            Behind::Command(reached) if reached.command.is_empty() => {}
            Behind::Command(reached) => {
                read_reached(seg, &reached, depth, out);
                // Every word of the segment left means no wrapper was skipped.
                if reached.command.len() == words.len() {
                    out.push(quoted(seg, reached.command));
                } else {
                    parse_again(seg, reached.command, depth, out);
                }
            }
        }
    }
}

/// Skips the wrappers in front of `command`. What `find` runs is added to `left`.
fn skip_wrappers<'a>(
    seg: &Segment,
    command: &'a [String],
    remote: bool,
    left: &mut Vec<(&'a [String], bool)>,
) -> Behind<'a> {
    let mut reached = Reached {
        command,
        remote,
        hops: 0,
        may_take_flag: false,
    };
    loop {
        let command = reached.command;
        let Some(first) = command.first() else {
            break;
        };
        // `ssh` joins its words for the far shell, so one holding shell syntax is read as
        // part of that string.
        if reached.remote && is_shell_syntax(first) {
            break;
        }
        let args = &command[1..];
        let name = base_name(first);
        // Joined before its `-c` is looked for, as the far shell reads it.
        let joins = SHELLS.contains(&name) || matches!(name, "su" | "nixos-enter" | "nix-shell");
        if reached.remote && joins && command.iter().any(|w| is_shell_syntax(w)) {
            break;
        }
        let skipped = match name {
            _ if is_env_assignment(first) => 1,
            "sudo" => {
                reached.may_take_flag = true;
                1 + options_len(args, SUDO)
            }
            "xargs" => 1 + options_len(args, XARGS),
            "ssh" => {
                reached.remote = true;
                reached.hops += 1;
                let host = options_len(args, SSH) + 1;
                let more = args.get(host..).unwrap_or_default();
                1 + host + options_len(more, SSH)
            }
            "env" => match split_string(args) {
                Some((string, rest)) => {
                    return Behind::Script(format!("{string} {}", quoted(seg, rest)))
                }
                None => match wrapper_len(command) {
                    Some(n) => n,
                    None => break,
                },
            },
            "direnv" if args.first().is_some_and(|w| w == "exec") => {
                reached.may_take_flag = true;
                3
            }
            "nix" => match command_flag(args) {
                Some(at) => at + 2,
                None => break,
            },
            "nix-shell" => {
                let run = |w: &String| w == "--run" || w == "--command";
                let value = args.iter().position(run).and_then(|at| args.get(at + 1));
                match value {
                    Some(script) => return Behind::Script(script.clone()),
                    None => break,
                }
            }
            "su" | "nixos-enter" => match command_flag(args).and_then(|at| args.get(at + 1)) {
                Some(script) => return Behind::Script(script.clone()),
                None => break,
            },
            _ if SHELLS.contains(&name) => match script_of(args) {
                Some(script) => return Behind::Script(script.clone()),
                None => break,
            },
            "find" => {
                left.extend(executed(args).map(|run| (run, reached.remote)));
                break;
            }
            _ => match keyword_len(command).or_else(|| wrapper_len(command)) {
                Some(n) => n,
                None => break,
            },
        };
        reached.command = command.get(skipped..).unwrap_or_default();
    }
    Behind::Command(reached)
}

/// The shell strings a command left behind its wrappers may still hand on.
fn read_reached(seg: &Segment, reached: &Reached, depth: usize, out: &mut Vec<String>) {
    let command = reached.command;
    if reached.remote && command.iter().any(|w| is_shell_syntax(w)) {
        read(seg, &command.join(" "), depth, out);
        // A second hop's shell takes off one more layer of quotes.
        if reached.hops > 1 && command.iter().any(|w| dequoted(w) != w) {
            let words: Vec<&str> = command.iter().map(|w| dequoted(w)).collect();
            read(seg, &words.join(" "), depth, out);
        }
    }
    // What `sudo` or `direnv exec` runs may take a command of its own.
    let takes_command = reached.may_take_flag
        && matches!(
            base_name(&command[0]),
            "runuser" | "flock" | "script" | "sg"
        );
    if let Some(at) = command_flag(command).filter(|_| takes_command) {
        read(seg, &command[at + 1..].join(" "), depth, out);
    }
    // Or run a shell further on, as `systemd-run`, `chroot` or `docker exec` do.
    if let Some(script) = named_script(command).filter(|_| reached.may_take_flag) {
        read(seg, script, depth, out);
    }
}

/// Parsed again, so that `git -C`, `rtk` and the like read as they do without a wrapper.
fn parse_again(seg: &Segment, command: &[String], depth: usize, out: &mut Vec<String>) {
    for run in run_by(seg, command) {
        if run.argv == command || depth >= MAX_DEPTH {
            out.push(run.quoted_text());
        } else {
            unwrap(&run, depth + 1, out);
        }
    }
}

/// `word` without a pair of quotes around all of it.
fn dequoted(word: &str) -> &str {
    let inside = |quote| word.strip_prefix(quote)?.strip_suffix(quote);
    inside('\'').or_else(|| inside('"')).unwrap_or(word)
}

/// The `-c` string of a shell named after the first word. Only the first few such names are
/// tried, which keeps a long row of them cheap.
fn named_script(command: &[String]) -> Option<&String> {
    let shells = command
        .iter()
        .enumerate()
        .skip(1)
        .filter(|(_, word)| SHELLS.contains(&base_name(word)));
    shells
        .take(MAX_DEPTH)
        .find_map(|(at, _)| script_of(&command[at + 1..]))
}

/// The commands of a shell string, unwrapped in their turn.
fn read(seg: &Segment, script: &str, depth: usize, out: &mut Vec<String>) {
    for run in repo_segments(script, &seg.dir) {
        if depth >= MAX_DEPTH {
            out.push(run.quoted_text());
        } else {
            unwrap(&run, depth + 1, out);
        }
    }
}

fn quoted(seg: &Segment, words: &[String]) -> String {
    Segment {
        argv: words.to_vec(),
        ..seg.clone()
    }
    .quoted_text()
}

fn is_shell_syntax(word: &str) -> bool {
    word.contains(|c: char| c.is_whitespace() || ";&|()<>'\"\\".contains(c))
}

/// Where `-c` or `--command` stands in front of any `--`.
fn command_flag(args: &[String]) -> Option<usize> {
    args.iter()
        .take_while(|w| *w != "--")
        .position(|w| matches!(w.as_str(), "-c" | "-lc" | "--command"))
}

/// The commands `find` runs, each up to its `;` or `+`, after the `find` words themselves.
fn executed(args: &[String]) -> impl Iterator<Item = &[String]> {
    let starts = |w: &String| matches!(w.as_str(), "-exec" | "-execdir" | "-ok" | "-okdir");
    args.split(move |w| starts(w))
        .skip(1)
        .map(|run| run.split(|w| w == ";" || w == "+").next().unwrap_or(run))
}
