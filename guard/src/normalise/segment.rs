//! One simple command, and what rules ask of it.

use std::path::{Path, PathBuf};
use std::rc::Rc;

use super::unwrap::quote_spaced;
use super::{base_name, run_by, toplevel, Vars};

/// One simple command with the directory it runs in.
#[derive(Debug, PartialEq, Eq, Clone)]
pub struct Segment {
    pub argv: Vec<String>,
    /// Shared between the segments that run there, as `vars` is, so neither is copied for each.
    pub dir: Rc<Path>,
    /// The shell's directory, which opens the redirects, where `git -C` moves the command.
    pub redirect_dir: Option<Rc<Path>>,
    /// Targets of the unquoted file redirects (`>`, `>>`, `2>`, `&>`, attached or separate),
    /// found while the quotes were still known. Descriptor duplication (`2>&1`) is not a target.
    pub redirects: Vec<String>,
    /// Redirects of an enclosing wrapper (`bash -c '…' > f`). They write like `redirects`, but
    /// the wrapper's own words are not the inner command's arguments, so they excuse nothing.
    pub inherited_redirects: Vec<String>,
    /// Files an enclosing wrapper reads on its input (`rtk run 'jq .' < f`), absolute. They are
    /// not the inner command's arguments.
    pub inherited_inputs: Vec<String>,
    /// Targets of the command's own unquoted input redirects, as written; they are also among
    /// its words. Not filled for `cd`, `git` or a wrapper.
    pub inputs: Vec<String>,
    /// For each word of `argv`, whether all of it was single-quoted. Filled as `inputs` is.
    pub literal: Vec<bool>,
    /// For each word of `argv`, whether it is an unquoted redirect operator or its target.
    /// Filled as `inputs` is, and for `git`.
    pub redirect_words: Vec<bool>,
    /// Run by a `<(…)` or `>(…)`, directly or further in. Told only by the parse that keeps
    /// substitutions whole.
    pub in_process: bool,
    /// `NAME=value` assignments made earlier on the command line, for expanding the targets the
    /// segment writes.
    pub vars: Vars,
}

impl Segment {
    pub fn text(&self) -> String {
        self.argv.join(" ")
    }

    /// `text` with words holding whitespace re-quoted, so a pattern can tell where they end.
    pub fn quoted_text(&self) -> String {
        let words: Vec<String> = self.argv.iter().map(|w| quote_spaced(w)).collect();
        words.join(" ")
    }

    /// The words that are not redirects or their targets; a quoted `<b>` is not one.
    pub fn plain_words(&self) -> impl Iterator<Item = &String> {
        let plain = |at: &usize| self.redirect_words.get(*at) != Some(&true);
        let words = self.argv.iter().enumerate();
        words.filter(move |(at, _)| plain(at)).map(|(_, word)| word)
    }

    /// The top level of the git checkout this segment runs in.
    pub fn repo_root(&self) -> Option<PathBuf> {
        toplevel(&self.dir)
    }
}

/// The words of `args` that are not redirects or their targets, which stay among them.
pub fn without_redirects(args: &[String]) -> Vec<&str> {
    let mut words = args.iter().map(String::as_str);
    let mut out = Vec::new();
    while let Some(word) = words.next() {
        let operator = word.trim_start_matches(|c: char| c.is_ascii_digit() || c == '&');
        if !operator.starts_with(['<', '>']) {
            out.push(word);
        } else if operator.trim_start_matches(['<', '>', '&', '|']).is_empty() {
            words.next();
        }
    }
    out
}

/// What `seg` runs without its redirect words and any `sudo`, either of which a rule would take
/// for the command; `None` when it has neither. The redirect targets stay on `seg`.
pub fn behind(seg: &Segment) -> Option<Vec<Segment>> {
    let words: Vec<String> = seg.plain_words().cloned().collect();
    let run = past_sudo(&words);
    (run.len() < seg.argv.len()).then(|| run_by(seg, run))
}

/// `argv` without its leading `sudo`s and their options. All go at once, so that rules recursing
/// through `behind` do not copy a long row of them once per word.
fn past_sudo(mut argv: &[String]) -> &[String] {
    while argv.first().map(|w| base_name(w)) == Some("sudo") {
        argv = past_one_sudo(argv);
    }
    argv
}

fn past_one_sudo(argv: &[String]) -> &[String] {
    let mut rest = argv.get(1..).unwrap_or_default();
    loop {
        let at = options_len(rest, SUDO).min(rest.len());
        let ended = rest[..at].last().is_some_and(|w| w == "--");
        rest = &rest[at..];
        match rest.split_first() {
            Some((first, more)) if !ended && first.contains('=') => rest = more,
            _ => return rest,
        }
    }
}

/// The options that take a value, per program, as short letters and long names.
pub type Valued = (&'static str, &'static [&'static str]);
pub const SUDO: Valued = (
    "CDghpRrTtUu",
    &[
        "--user",
        "--group",
        "--host",
        "--prompt",
        "--chdir",
        "--chroot",
        "--role",
        "--type",
        "--other-user",
        "--close-from",
        "--command-timeout",
    ],
);

/// How many words the options in front of `args` take, values and `--` included. A value letter
/// inside a cluster has the rest of the word as its value, and the next word only when last.
pub fn options_len(args: &[String], (short, long): Valued) -> usize {
    let mut at = 0;
    while let Some(word) = args.get(at).filter(|w| w.starts_with('-')) {
        at += 1;
        if word == "--" {
            break;
        }
        let takes_next = if word.starts_with("--") {
            long.contains(&word.as_str())
        } else {
            let cluster = &word[1..];
            cluster
                .find(|c| short.contains(c))
                .is_some_and(|i| i + 1 == cluster.len())
        };
        at += usize::from(takes_next);
    }
    at
}
