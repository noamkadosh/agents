//! What a command names without reading it: the words of a false-positive note, and what a
//! search leaves out.
use crate::normalise::{base_name, Segment};

/// `rg`'s short flags that take a value: what follows one in a cluster is that value.
const RG_VALUE_FLAGS: &str = "ABCEMTdefgjmrt";
/// Git commands that name paths without reading their contents.
const NO_READ: &[&str] = &["add", "commit", "rm", "mv", "restore"];

pub(super) fn is_fp_note(seg: &Segment) -> bool {
    matches!(seg.argv.as_slice(), [tool, sub, ..] if tool == "agent-guard" && sub == "fp")
}

/// The words of a false-positive note are data, unless one of them runs something. Then all are
/// judged: a `)` or `;` inside a substitution can leave its commands in later words.
pub(super) fn is_data_note(seg: &Segment) -> bool {
    is_fp_note(seg)
        && seg
            .argv
            .iter()
            .enumerate()
            .all(|(at, word)| seg.literal.get(at) == Some(&true) || !substitutes(word))
}

/// Whether an unquoted or double-quoted `word` holds any spelling of a command substitution.
fn substitutes(word: &str) -> bool {
    let word = word.replace("\\\n", "");
    ["$(", "`", "${|", "<(", ">("]
        .iter()
        .any(|opening| word.contains(opening))
        // `${ cmd; }`, where `${name}` only expands.
        || word
            .split("${")
            .skip(1)
            .any(|rest| rest.chars().next().is_none_or(char::is_whitespace))
}

/// For each word, whether it is only named: a path `git` does not read, the text of a message, or
/// what a search leaves out.
pub(super) fn exclusions(argv: &[String]) -> Vec<bool> {
    let tool = argv.first().map_or("", |a| base_name(a));
    let git_sub = if tool == "git" {
        git_subcommand(argv)
    } else {
        None
    };
    if git_sub.is_some_and(|c| NO_READ.contains(&c)) {
        return vec![true; argv.len()];
    }
    let mut excluded = vec![false; argv.len()];
    mark_message_values(argv, tool, git_sub, &mut excluded);
    match tool {
        "git" => mark_excluding_pathspecs(argv, &mut excluded),
        "rg" => mark_excluding_globs(argv, &mut excluded),
        _ => {}
    }
    excluded
}

/// The text of a `gh` title or body, or of a `git` message.
fn mark_message_values(argv: &[String], tool: &str, git_sub: Option<&str>, excluded: &mut [bool]) {
    // `-m` takes a message only on the subcommands that write one; on `show` or `log` it is a
    // diff flag and the next word is a path.
    let message_value = matches!(git_sub, Some("tag" | "merge" | "stash" | "notes"));
    let mut at = 1;
    while let Some(word) = argv.get(at) {
        let takes_text = match word.as_str() {
            "--body" | "--title" | "-b" | "-t" => tool == "gh",
            "-m" | "--message" => message_value,
            _ => false,
        };
        if takes_text {
            if let Some(value) = excluded.get_mut(at + 1) {
                *value = true;
            }
            at += 1;
        }
        at += 1;
    }
}

fn mark_excluding_pathspecs(argv: &[String], excluded: &mut [bool]) {
    for (word, skip) in argv.iter().zip(excluded) {
        let prefixed = [":!", ":^", ":(exclude"]
            .iter()
            .any(|p| word.starts_with(p));
        *skip |= prefixed && is_inert(word);
    }
}

fn mark_excluding_globs(argv: &[String], excluded: &mut [bool]) {
    let mut at = 1;
    while let Some(word) = argv.get(at) {
        if word == "--" {
            break;
        }
        let (glob_at, glob) = match rg_option(word) {
            RgOption::Glob(Some(glob)) => (at, Some(glob)),
            RgOption::Glob(None) => (at + 1, argv.get(at + 1).map(String::as_str)),
            RgOption::ValueNext => (at + 1, None),
            RgOption::Other => (at, None),
        };
        if glob.is_some_and(|g| g.starts_with('!') && is_inert(g)) {
            excluded[glob_at] = true;
        }
        at = glob_at + 1;
    }
}

/// A substitution or redirect inside a word still runs, and `git submodule foreach` or
/// `rebase -x` hand a word to a shell, so a word holding shell syntax is judged.
fn is_inert(word: &str) -> bool {
    !word.contains(|c: char| c.is_whitespace() || "$`<>;&|".contains(c))
}

enum RgOption<'a> {
    /// A glob option, with its value when attached.
    Glob(Option<&'a str>),
    /// An option whose value is the next word.
    ValueNext,
    Other,
}

/// Of the long options only the pattern sources are tracked as taking a value: misreading
/// another's value as `-g` can only skip a word that starts with `!`.
fn rg_option(word: &str) -> RgOption<'_> {
    if let Some(long) = word.strip_prefix("--") {
        return match long.split_once('=') {
            Some(("glob" | "iglob", value)) => RgOption::Glob(Some(value)),
            None if matches!(long, "glob" | "iglob") => RgOption::Glob(None),
            None if matches!(long, "regexp" | "file") => RgOption::ValueNext,
            _ => RgOption::Other,
        };
    }
    let Some(cluster) = word.strip_prefix('-') else {
        return RgOption::Other;
    };
    let Some(at) = cluster.find(|c| RG_VALUE_FLAGS.contains(c)) else {
        return RgOption::Other;
    };
    let (flag, value) = cluster[at..].split_at(1);
    let value = (!value.is_empty()).then(|| value.strip_prefix('=').unwrap_or(value));
    match (flag, value) {
        ("g", value) => RgOption::Glob(value),
        (_, None) => RgOption::ValueNext,
        _ => RgOption::Other,
    }
}

/// `git`'s subcommand: the first word that is not an option or an option's value.
fn git_subcommand(argv: &[String]) -> Option<&str> {
    let mut args = argv.iter().skip(1);
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "-C" | "-c" | "--git-dir" | "--work-tree" | "--namespace" => {
                args.next();
            }
            a if a.starts_with('-') => {}
            a => return Some(a),
        }
    }
    None
}
