//! The ways of naming a directory that only the done-gate follows: `export` and `declare`,
//! `pushd` and `popd`, `env -C`, `for` over literal words. The command rules do not, so their
//! verdicts stay as they are.
use std::path::Path;
use std::rc::Rc;

use super::paths::{expand_tilde, expand_vars};
use super::unwrap::{is_env_assignment, keyword_len, wrapper_len};
use super::{base_name, join_dir_with, parse_into, Out, Segment, Shell, Vars};

/// As `repo_segments`, following the above, with each `for` loop on word `pass` of its own,
/// counted round.
pub fn gate_segments(command: &str, cwd: &Path, pass: usize) -> Vec<Segment> {
    let mut out = Out {
        whole: true,
        follow: true,
        pass,
        ..Out::default()
    };
    parse_into(
        command,
        &mut Shell::new(cwd.into(), Vars::default()),
        &mut out,
        0,
    );
    out.segments.append(&mut out.substituted);
    out.segments
}

/// Applies what `words` does to `sh` before it is parsed. Returns the directory to go back to
/// afterwards, for `env -C`, which moves only its own command.
pub(super) fn apply(
    words: &[String],
    sh: &mut Shell,
    pass: usize,
    pushed: &mut Vec<Rc<Path>>,
) -> Option<Rc<Path>> {
    let (words, wrapper) = command_of(words)?;
    if let Some(to) = wrapper {
        let back = Rc::clone(&sh.dir);
        sh.enter(join_dir_with(&sh.dir, to, &sh.vars));
        return Some(back);
    }
    match base_name(words.first()?) {
        "for" => {
            if let Some((name, values)) = loop_words(words) {
                sh.vars.assign(name, values[pass % values.len()].clone());
            }
        }
        "export" | "declare" | "typeset" | "local" | "readonly" => assign(&words[1..], sh),
        "pushd" => {
            if let Some(to) = words.get(1).filter(|w| !w.starts_with(['-', '+'])) {
                pushed.push(Rc::clone(&sh.dir));
                sh.enter(join_dir_with(&sh.dir, to, &sh.vars));
            }
        }
        "popd" => {
            if let Some(dir) = pushed.pop() {
                sh.dir = dir;
            }
        }
        _ => {}
    }
    None
}

/// The name and words of a `for` loop over words that need no expansion.
pub fn loop_words(argv: &[String]) -> Option<(&str, &[String])> {
    let [first, name, keyword, words @ ..] = argv else {
        return None;
    };
    let literal = !words.is_empty() && words.iter().all(|w| !w.contains(['$', '`', '*', '?', '{']));
    (first == "for" && keyword == "in" && literal).then_some((name.as_str(), words))
}

/// `words` from the command on, past assignments, keywords and wrappers, or the directory of an
/// `env -C` among them.
fn command_of(mut words: &[String]) -> Option<(&[String], Option<&str>)> {
    loop {
        let env = words.iter().take_while(|w| is_env_assignment(w)).count();
        words = &words[env..];
        if base_name(words.first()?) == "env" {
            let to = chdir_of(&words[..wrapper_len(words)?])?;
            return Some((words, Some(to)));
        }
        match keyword_len(words).or_else(|| wrapper_len(words)) {
            Some(n) => words = &words[n.min(words.len())..],
            None => return Some((words, None)),
        }
    }
}

fn assign(args: &[String], sh: &mut Shell) {
    for (name, value) in args
        .iter()
        .filter(|w| is_env_assignment(w))
        .filter_map(|w| w.split_once('='))
    {
        let value = expand_vars(&expand_tilde(value), &sh.dir, &sh.vars);
        sh.vars.assign(name, value);
    }
}

fn chdir_of(env: &[String]) -> Option<&str> {
    let mut words = env.iter().skip(1);
    while let Some(word) = words.next() {
        if word == "-C" || word == "--chdir" {
            return words.next().map(String::as_str);
        }
        if let Some(dir) = word.strip_prefix("--chdir=") {
            return Some(dir);
        }
    }
    None
}
