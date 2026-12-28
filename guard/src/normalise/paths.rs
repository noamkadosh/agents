//! Resolving the paths a command line names: `~`, `$PWD` and the variables set earlier on it.

use std::path::{Path, PathBuf};
use std::process::Command;
use std::rc::Rc;

/// The longest path the system takes. Nothing longer names a file, and without a limit
/// `x=$x$x` doubles.
pub(super) const MAX_PATH: usize = 4096;

const MAX_DEFAULTS: usize = 4;

/// The assignments made so far, newest first. Each one links to those before it, so a segment
/// keeps what it saw without a copy.
#[derive(Debug, Default, PartialEq, Eq, Clone)]
pub struct Vars(Option<Rc<Assigned>>);

#[derive(Debug, PartialEq, Eq)]
struct Assigned {
    name: String,
    value: String,
    before: Vars,
}

impl Vars {
    pub fn assign(&mut self, name: &str, value: String) {
        *self = Self(Some(Rc::new(Assigned {
            name: name.to_string(),
            value,
            before: std::mem::take(self),
        })));
    }

    pub fn oldest_first(&self) -> Vec<(&str, &str)> {
        let mut all = Vec::new();
        let mut at = self;
        while let Some(assigned) = &at.0 {
            all.push((assigned.name.as_str(), assigned.value.as_str()));
            at = &assigned.before;
        }
        all.reverse();
        all
    }

    pub fn get(&self, name: &str) -> Option<&str> {
        let mut at = self;
        while let Some(assigned) = &at.0 {
            if assigned.name == name {
                return Some(&assigned.value);
            }
            at = &assigned.before;
        }
        None
    }
}

impl Drop for Vars {
    /// One link at a time: the default drop recurses, and a long command line has enough
    /// assignments to overflow the stack.
    fn drop(&mut self) {
        let mut next = self.0.take();
        while let Some(mut assigned) = next.and_then(Rc::into_inner) {
            next = assigned.before.0.take();
        }
    }
}

/// `target` under `dir`, with a leading `~` / `~/…` and the `$VAR` / `${VAR}` set in the guard's
/// own environment expanded the way the shell would. A variable that is not set stays as written,
/// so a path still containing `$` is one the guard cannot resolve.
pub fn join_dir(dir: &Path, target: &str) -> PathBuf {
    join_dir_with(dir, target, &Vars::default())
}

/// `join_dir` where `$PWD` is `dir` and `vars`, the assignments made earlier on the command
/// line, shadow the environment.
pub fn join_dir_with(dir: &Path, target: &str, vars: &Vars) -> PathBuf {
    dir.join(expand_vars(&expand_tilde(target), dir, vars))
}

/// A target that is only a `$(mktemp …)` substitution creating its file under `$TMPDIR`, the
/// scratch-file idiom. Only `-d`/`-q`/`-u`/`-t` (alone or clustered), `--tmpdir` and a template
/// are recognised; any other word, such as `-p` or an abbreviated `--tmpd=DIR`, may name a
/// directory, so it is judged like any other substitution. A template without `-t`/`--tmpdir`
/// is created relative to the cwd, so it is judged too. Single quotes are not stripped: bash
/// would write a file literally named `$(mktemp)`.
pub fn is_mktemp_substitution(target: &str) -> bool {
    let inner = target.trim_matches('"');
    let Some(args) = inner
        .strip_prefix("$(mktemp")
        .and_then(|rest| rest.strip_suffix(')'))
    else {
        return false;
    };
    if !(args.is_empty() || args.starts_with(char::is_whitespace))
        || args.contains(['$', '`', '(', ')', ';', '&', '|', '<', '>', '/', '\'', '"'])
    {
        return false;
    }
    let (mut in_tmpdir, mut template) = (false, false);
    for word in args.split_whitespace() {
        if word == "--tmpdir" {
            in_tmpdir = true;
        } else if let Some(cluster) = word.strip_prefix('-') {
            if cluster.is_empty() || !cluster.chars().all(|c| "dqut".contains(c)) {
                return false;
            }
            in_tmpdir |= cluster.contains('t');
        } else {
            template = true;
        }
    }
    in_tmpdir || !template
}

/// The top level of the git checkout containing `dir`.
pub fn toplevel(dir: &Path) -> Option<PathBuf> {
    let out = Command::new("git")
        .arg("-C")
        .arg(dir)
        .args(["rev-parse", "--show-toplevel"])
        .output()
        .ok()
        .filter(|o| o.status.success())?;
    Some(PathBuf::from(String::from_utf8(out.stdout).ok()?.trim()))
}

/// A leading `~` / `~/…` as `$HOME`; anything else as written.
pub(super) fn expand_tilde(text: &str) -> String {
    match (text.strip_prefix('~'), std::env::var("HOME")) {
        (Some(rest), Ok(home)) if rest.is_empty() || rest.starts_with('/') => {
            format!("{home}{rest}")
        }
        _ => text.to_string(),
    }
}

pub fn expand_vars(text: &str, dir: &Path, vars: &Vars) -> String {
    expand(text, dir, vars, 0)
}

/// `depth` caps the `${A:-${B:-…}}` nesting that is followed.
fn expand(text: &str, dir: &Path, vars: &Vars, depth: usize) -> String {
    let mut out = String::new();
    let mut rest = text;
    while let Some(at) = rest.find('$') {
        out.push_str(&rest[..at]);
        rest = &rest[at + 1..];
        let (word, after) = match rest.strip_prefix('{') {
            Some(braced) => match closing_brace(braced) {
                Some(at) => (&braced[..at], &braced[at + 1..]),
                None => ("", rest),
            },
            None => {
                let end = rest.find(|c| !is_name(c)).unwrap_or(rest.len());
                (&rest[..end], &rest[end..])
            }
        };
        let (name, operator) = word.split_at(word.find(|c| !is_name(c)).unwrap_or(word.len()));
        // `:-` and `:=` also replace an empty value.
        let (colon, operator) = match operator.strip_prefix(':') {
            Some(operator) => (true, operator),
            None => (false, operator),
        };
        let default = operator.strip_prefix(['-', '=']);
        let set = match name {
            "" => None,
            _ if default.is_none() && !operator.is_empty() => None,
            "PWD" => Some(dir.display().to_string()),
            _ => match vars.get(name) {
                Some(value) => (out.len() + value.len() <= MAX_PATH).then(|| value.to_string()),
                None => std::env::var(name).ok(),
            },
        };
        let value = match default {
            Some(default) if !name.is_empty() && depth < MAX_DEFAULTS => set
                .filter(|v| !(colon && v.is_empty()))
                .or_else(|| Some(expand(&expand_tilde(default), dir, vars, depth + 1)))
                .filter(|v| out.len() + v.len() <= MAX_PATH),
            _ => set,
        };
        match value {
            Some(value) => {
                out.push_str(&value);
                rest = after;
            }
            None => out.push('$'),
        }
    }
    out.push_str(rest);
    out
}

fn is_name(c: char) -> bool {
    c.is_ascii_alphanumeric() || c == '_'
}

/// Where the `}` of an already opened `${` is, past any nested in it.
fn closing_brace(text: &str) -> Option<usize> {
    let mut open = 0;
    text.char_indices().find_map(|(at, c)| match c {
        '{' => {
            open += 1;
            None
        }
        '}' if open == 0 => Some(at),
        '}' => {
            open -= 1;
            None
        }
        _ => None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::normalise::segments;

    #[test]
    fn home_is_expanded_in_cd_and_git_dash_c() {
        let home = std::env::var("HOME").unwrap();
        let dir = |c: &str| segments(c, Path::new("/tmp"))[0].dir.display().to_string();
        assert_eq!(dir("cd ~ && git status"), home);
        assert_eq!(dir("cd ~/x/y"), format!("{home}/x/y"));
        assert_eq!(dir("cd $HOME/x"), format!("{home}/x"));
        assert_eq!(dir("git -C ~/x commit -m m"), format!("{home}/x"));
        assert_eq!(dir("git -C $HOME status"), home);
        assert_eq!(dir("cd ${HOME}/x"), format!("{home}/x"));
        assert_eq!(dir("cd $HOME"), home);
        assert_eq!(dir("cd ~other"), "/tmp/~other");
    }

    #[test]
    fn set_variables_are_expanded_and_unset_ones_are_left_as_written() {
        let path = std::env::var("CARGO_MANIFEST_DIR").unwrap();
        let dir = |c: &str| segments(c, Path::new("/tmp"))[0].dir.display().to_string();
        assert_eq!(dir("cd $CARGO_MANIFEST_DIR"), path);
        assert_eq!(dir("cd ${CARGO_MANIFEST_DIR}/x"), format!("{path}/x"));
        assert_eq!(
            dir("cd $AGENT_GUARD_UNSET_VAR/x"),
            "/tmp/$AGENT_GUARD_UNSET_VAR/x"
        );
        assert_eq!(dir("cd $"), "/tmp/$");
    }

    #[test]
    fn same_line_assignments_and_pwd_expand_in_later_targets() {
        let segs = segments("f=a/b; d=$f/c; (g=x); cd /w && ls $PWD", Path::new("/repo"));
        let last = segs.last().unwrap();
        assert_eq!(last.vars.get("f"), Some("a/b"));
        assert_eq!(last.vars.get("d"), Some("a/b/c"));
        assert_eq!(last.vars.get("g"), None);
        assert_eq!(
            join_dir_with(&last.dir, "$PWD/$d", &last.vars),
            Path::new("/w/a/b/c")
        );
    }
}
