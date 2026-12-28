//! Turns a Bash command into the segments that actually run, so rules match on what a
//! command does rather than how it was typed. Handles the forms agents type every day:
//! chains (`;` `&&` `||` `|` `&`), env prefixes, `rtk` / `rtk proxy` / `rtk run` (also `err`,
//! `test`, `summary`), `bash -c`, `cd`, and `git -C`, and the commands inside `( … )`, `{ … }`,
//! loops and conditionals. A heredoc body is data unless it may run as a script (see `scripts`); an
//! unquoted one has its substitutions parsed. Otherwise script files, `eval`, variables and
//! `$(…)` are out of reach (ADR 5), except that `repo_segments` also lists what live
//! substitutions run, for the repo, planner and held-out rules alone.

use std::path::{Path, PathBuf};
use std::rc::Rc;

mod argv;
mod follow;
mod heredoc;
mod jobs;
mod lexer;
mod paths;
mod runners;
mod scripts;
mod segment;
#[cfg(test)]
mod tests;
mod unwrap;

pub use argv::{base_name, gh_words, short_flag};
pub use follow::{gate_segments, loop_words};
use jobs::Jobs;
use lexer::{split_commands, Item, Parsed};
use paths::{expand_tilde, MAX_PATH};
pub use paths::{expand_vars, is_mktemp_substitution, join_dir, join_dir_with, toplevel, Vars};
use runners::is_rtk_runner;
use scripts::{blocks_opened, closes_block};
pub use segment::{behind, options_len, without_redirects, Segment, Valued, SUDO};
use unwrap::rtk_run_script;
pub use unwrap::{is_env_assignment, keyword_len, script_of, split_string, wrapper_len};

const MAX_DEPTH: usize = 4;
/// Of one command's prefix assignments, so that a long line stays cheap.
const MAX_PREFIXES: usize = 16;

/// The shell state a command line threads from one command to the next.
struct Shell {
    dir: Rc<Path>,
    vars: Vars,
    /// The state each open `{ … }` group started in: a group's own redirects open there, even
    /// though a `cd` inside it carries on past the `}`.
    groups: Vec<Shell>,
}

impl Shell {
    fn new(dir: Rc<Path>, vars: Vars) -> Self {
        Self {
            dir,
            vars,
            groups: Vec::new(),
        }
    }

    /// A subshell. The groups open here close here, so it starts with none: copying them would
    /// multiply with the nesting.
    fn child(&self) -> Self {
        Self::new(Rc::clone(&self.dir), self.vars.clone())
    }

    /// `cd`, which fails on a path longer than the system allows.
    fn enter(&mut self, dir: PathBuf) {
        if dir.as_os_str().len() <= MAX_PATH {
            self.dir = dir.into();
        }
    }

    fn segment(&self, argv: Vec<String>, redirects: Vec<String>) -> Segment {
        Segment {
            argv,
            dir: Rc::clone(&self.dir),
            redirect_dir: None,
            redirects,
            inherited_redirects: Vec::new(),
            inherited_inputs: Vec::new(),
            inputs: Vec::new(),
            literal: Vec::new(),
            redirect_words: Vec::new(),
            in_process: false,
            vars: self.vars.clone(),
        }
    }
}

/// What one parse of a command line collects.
#[derive(Default)]
struct Out {
    segments: Vec<Segment>,
    /// What the substitutions run; filled only when `whole`.
    substituted: Vec<Segment>,
    /// Keep substitutions in their words, as `split_commands` describes.
    whole: bool,
    /// The done-gate's parse (`follow`), with its `pushd` stack.
    follow: bool,
    /// Which word of each `for` loop the done-gate's parse takes.
    pass: usize,
    pushed: Vec<Rc<Path>>,
}

pub fn segments(command: &str, cwd: &Path) -> Vec<Segment> {
    parse(command, cwd, false).segments
}

/// The segments for the repo, planner and held-out rules: each command with its substitutions kept whole in its words,
/// then the commands run by live `$(…)`, backticks, `<(…)` and `>(…)`, nested ones included.
pub fn repo_segments(command: &str, cwd: &Path) -> Vec<Segment> {
    let mut out = parse(command, cwd, true);
    out.segments.append(&mut out.substituted);
    out.segments
}

/// What a program that runs its argv, such as `sudo`, runs from `words`, parsed as `seg`'s own
/// command would be. Unlike a re-parse of the joined words, it keeps their quoting.
pub fn run_by(seg: &Segment, words: &[String]) -> Vec<Segment> {
    let mut out = Out {
        whole: true,
        ..Out::default()
    };
    let parsed = Parsed {
        words: words.to_vec(),
        redirects: Vec::new(),
        inputs: Vec::new(),
        redirect_words: vec![false; words.len()],
        // `words` no longer shows how they were quoted.
        literal: vec![false; words.len()],
        piped: false,
        substitutions: Vec::new(),
    };
    let mut sh = Shell::new(Rc::clone(&seg.dir), seg.vars.clone());
    simple(parsed, &mut sh, &mut out, 0);
    out.segments.append(&mut out.substituted);
    out.segments
}

fn parse(command: &str, cwd: &Path, whole: bool) -> Out {
    let mut out = Out {
        whole,
        ..Out::default()
    };
    let mut sh = Shell::new(cwd.into(), Vars::default());
    parse_into(command, &mut sh, &mut out, 0);
    out
}

fn parse_into(command: &str, sh: &mut Shell, out: &mut Out, depth: usize) {
    let mut saved: Vec<(Shell, Jobs)> = Vec::new();
    let mut jobs = Jobs::new(&sh.dir);
    for item in split_commands(command, out.whole) {
        match item {
            Item::Cmd(mut parsed) => {
                // The shell expands them before the command runs, each in a subshell.
                for (script, process) in std::mem::take(&mut parsed.substitutions) {
                    if depth < MAX_DEPTH {
                        let mut inner = Out {
                            whole: true,
                            follow: out.follow,
                            pass: out.pass,
                            ..Out::default()
                        };
                        parse_into(&script, &mut sh.child(), &mut inner, depth + 1);
                        inner.segments.append(&mut inner.substituted);
                        for seg in &mut inner.segments {
                            seg.in_process |= process;
                        }
                        out.substituted.append(&mut inner.segments);
                    }
                }
                let back = out
                    .follow
                    .then(|| follow::apply(&parsed.words, sh, out.pass, &mut out.pushed))
                    .flatten();
                // `env -C` moves its command, not the shell that opens the redirects.
                if let Some(dir) = &back {
                    let redirects = std::mem::take(&mut parsed.redirects);
                    parsed.redirects = opened_in(dir, &sh.vars, redirects);
                }
                for _ in 0..blocks_opened(&parsed.words) {
                    jobs.open(&sh.dir);
                }
                let closes = closes_block(&parsed.words);
                simple(parsed, sh, out, depth);
                if let Some(dir) = back {
                    sh.dir = dir;
                }
                if closes {
                    jobs.close();
                }
            }
            Item::Separator(separator) => jobs.separate(separator, &mut sh.dir),
            // Each level queues both the body and its substitutions, so uncapped nesting doubles.
            Item::Script(script) if depth < MAX_DEPTH => {
                parse_wrapped(&script, Vec::new(), Vec::new(), &mut sh.child(), out, depth);
            }
            Item::Script(_) => {}
            Item::Open => {
                let inner = sh.child();
                let outer = std::mem::replace(sh, inner);
                saved.push((outer, std::mem::replace(&mut jobs, Jobs::new(&sh.dir))));
            }
            Item::Close => {
                if let Some(outer) = saved.pop() {
                    (*sh, jobs) = outer;
                }
            }
        }
    }
}

/// Redirect targets or input files made absolute against where `start` runs, so a later `cd`
/// cannot move them.
fn redirects_from(start: &Shell, redirects: Vec<String>) -> Vec<String> {
    redirects
        .iter()
        .map(|r| {
            join_dir_with(&start.dir, r, &start.vars)
                .to_string_lossy()
                .into_owned()
        })
        .collect()
}

/// `redirects` as a shell in `dir` opens them, for a command that itself runs elsewhere. A
/// `mktemp` file is under `$TMPDIR` from anywhere, and is told by its spelling.
fn opened_in(dir: &Path, vars: &Vars, redirects: Vec<String>) -> Vec<String> {
    redirects
        .into_iter()
        .map(|r| {
            if is_mktemp_substitution(&r) {
                return r;
            }
            join_dir_with(dir, &r, vars).to_string_lossy().into_owned()
        })
        .collect()
}

/// An inner command list inherits the redirects and inputs of the wrapper that ran it. The
/// wrapper's shell opens them where it starts, so they are resolved there, not in the directory an
/// inner `cd` leaves behind.
fn parse_wrapped(
    script: &str,
    redirects: Vec<String>,
    inputs: Vec<String>,
    sh: &mut Shell,
    out: &mut Out,
    depth: usize,
) {
    let redirects = redirects_from(sh, redirects);
    let inputs = redirects_from(sh, inputs);
    let mut bare = sh.segment(Vec::new(), Vec::new());
    let before = out.segments.len();
    parse_into(script, sh, out, depth + 1);
    match out.segments[before..].last_mut() {
        Some(last) => {
            last.inherited_redirects.extend(redirects);
            last.inherited_inputs.extend(inputs);
        }
        None if !(redirects.is_empty() && inputs.is_empty()) => {
            bare.inherited_redirects = redirects;
            bare.inherited_inputs = inputs;
            out.segments.push(bare);
        }
        None => {}
    }
}

/// Peels what stands in front of the command, then records what it runs.
fn simple(mut parsed: Parsed, sh: &mut Shell, out: &mut Out, depth: usize) {
    // `NAME=value` in front of a command, which only a script it runs sees.
    let mut prefix = Vars::default();
    loop {
        let words = &mut parsed.words;
        let env = words.iter().take_while(|w| is_env_assignment(w)).count();
        // A line of bare assignments sets shell variables for the commands after it.
        if env == words.len() {
            assign(words, &sh.dir, &sh.vars.clone(), &mut sh.vars);
        } else {
            assign(&words[..env], &sh.dir, &sh.vars, &mut prefix);
        }
        words.drain(..env);
        let Some(first) = words.first() else { return };
        if first == "{" {
            sh.groups.push(sh.child());
        } else if first == "}" {
            let start = sh.groups.pop().unwrap_or_else(|| sh.child());
            let redirects = redirects_from(&start, parsed.redirects);
            out.segments.push(sh.segment(parsed.words, redirects));
            return;
        }
        if let Some(n) = wrapper_len(words).or_else(|| keyword_len(words)) {
            words.drain(..n);
            continue;
        }
        match base_name(first) {
            "rtk" => {
                let global = |w: &String| {
                    matches!(w.as_str(), "--verbose" | "--skip-env")
                        || (w.starts_with("-v") && w[1..].bytes().all(|b| b == b'v'))
                };
                let at = 1 + words[1..].iter().take_while(|w| global(w)).count();
                let sub = words.get(at).map(String::as_str);
                if sub.is_some_and(is_rtk_runner) && depth < MAX_DEPTH {
                    let script = rtk_run_script(&words[at + 1..], &parsed.redirect_words);
                    parse_wrapped(&script, parsed.redirects, parsed.inputs, sh, out, depth);
                    return;
                }
                let sub_len = if matches!(sub, Some("proxy" | "bypass")) {
                    at + 1
                } else {
                    at
                };
                words.drain(..sub_len);
                while words.first().is_some_and(|w| w == "--skip-env") {
                    words.remove(0);
                }
            }
            "bash" | "sh" | "zsh" if depth < MAX_DEPTH => {
                run_shell(parsed, &prefix, sh, out, depth);
                return;
            }
            "cd" => {
                change_dir(parsed, &prefix, sh, out);
                return;
            }
            "export" | "declare" | "typeset" | "local" | "readonly" => {
                out.segments
                    .push(sh.segment(words.clone(), parsed.redirects));
                assign(&words[1..], &sh.dir, &sh.vars.clone(), &mut sh.vars);
                return;
            }
            "git" => {
                out.segments.push(git_segment(parsed, sh));
                return;
            }
            _ => {
                out.segments.push(program_segment(parsed, sh));
                return;
            }
        }
    }
}

/// `bash -c` and its like: the `-c` string is parsed as the shell it starts reads it, with the
/// prefix assignments. A shell without one is a command like any other.
fn run_shell(parsed: Parsed, prefix: &Vars, sh: &mut Shell, out: &mut Out, depth: usize) {
    let args = unwrap::without_redirects(&parsed.words[1..], &parsed.redirect_words);
    let Some(script) = script_of(args).cloned() else {
        out.segments
            .push(sh.segment(parsed.words, parsed.redirects));
        return;
    };
    let (redirects, inputs) = (parsed.redirects, parsed.inputs);
    if *prefix == Vars::default() {
        parse_wrapped(&script, redirects, inputs, sh, out, depth);
        return;
    }
    let mut child = sh.child();
    for (name, value) in prefix.oldest_first() {
        child.vars.assign(name, value.to_string());
    }
    parse_wrapped(&script, redirects, inputs, &mut child, out, depth);
}

/// Moves the shell. The redirects open where it was, and `cd -` is not followed.
fn change_dir(parsed: Parsed, prefix: &Vars, sh: &mut Shell, out: &mut Out) {
    let redirects = redirects_from(sh, parsed.redirects);
    match parsed.words.get(1).map(String::as_str) {
        Some("-") => {}
        Some(target) => {
            let vars = seen_by_cd(target, &sh.vars, prefix);
            sh.enter(join_dir_with(&sh.dir, target, &vars));
        }
        None => sh.enter(join_dir(&sh.dir, "~")),
    }
    out.segments.push(sh.segment(parsed.words, redirects));
}

/// Any other program, which also keeps what is known of each word.
fn program_segment(parsed: Parsed, sh: &Shell) -> Segment {
    let Parsed {
        words,
        redirects,
        inputs,
        mut literal,
        mut redirect_words,
        ..
    } = parsed;
    // Words are only ever dropped from the front.
    let literal = literal.split_off(literal.len() - words.len());
    let redirect_words = redirect_words.split_off(redirect_words.len() - words.len());
    let mut segment = sh.segment(words, redirects);
    segment.inputs = inputs;
    segment.literal = literal;
    segment.redirect_words = redirect_words;
    segment
}

/// The variables `cd`'s target is expanded with. The shell expands it before the prefix
/// assigns, so a name set nowhere else is empty there.
fn seen_by_cd(target: &str, vars: &Vars, prefix: &Vars) -> Vars {
    let mut seen = vars.clone();
    if target.contains('$') {
        for (name, _) in prefix.oldest_first().into_iter().take(MAX_PREFIXES) {
            if vars.get(name).is_none() && std::env::var_os(name).is_none() {
                seen.assign(name, String::new());
            }
        }
    }
    seen
}

/// The `NAME=value` words of `words`, expanded with `seen` and added to `to`.
fn assign(words: &[String], dir: &Path, seen: &Vars, to: &mut Vars) {
    let mut seen = seen.clone();
    for word in words.iter().filter(|w| is_env_assignment(w)) {
        if let Some((name, value)) = word.split_once('=') {
            let value = expand_vars(&expand_tilde(value), dir, &seen);
            seen.assign(name, value.clone());
            to.assign(name, value);
        }
    }
}

/// `git -C <path> …` runs in `<path>`; the flag is dropped from argv so rules see `git <verb> …`.
fn git_segment(parsed: Parsed, sh: &Shell) -> Segment {
    let Parsed {
        words,
        redirects,
        mut redirect_words,
        ..
    } = parsed;
    // Words are only ever dropped from the front.
    let redirect_words = redirect_words.split_off(redirect_words.len() - words.len());
    let mut argv = vec!["git".to_string()];
    let mut kept = vec![false];
    let mut effective = Rc::clone(&sh.dir);
    let mut rest = words.into_iter().zip(redirect_words).skip(1);
    while let Some((word, redirect)) = rest.next() {
        if word == "-C" {
            if let Some((path, _)) = rest.next() {
                effective = join_dir_with(&effective, &path, &sh.vars).into();
            }
        } else {
            argv.push(word);
            kept.push(redirect);
        }
    }
    // The shell opens the redirects before `git` moves.
    let redirect_dir = (effective != sh.dir).then(|| Rc::clone(&sh.dir));
    let redirects = if redirect_dir.is_some() {
        opened_in(&sh.dir, &sh.vars, redirects)
    } else {
        redirects
    };
    Segment {
        argv,
        dir: effective,
        redirect_dir,
        redirects,
        inherited_redirects: Vec::new(),
        inherited_inputs: Vec::new(),
        inputs: Vec::new(),
        literal: Vec::new(),
        redirect_words: kept,
        in_process: false,
        vars: sh.vars.clone(),
    }
}
