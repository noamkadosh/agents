//! Which commands may run their input as shell commands.

use super::unwrap::{command_word, without_redirects};
use super::{base_name, short_flag};

/// Whether a command with these words may run its input as shell commands. Generous on purpose:
/// any word naming a shell counts, also inside a quoted word (`rtk run 'bash -s'`), so `sudo`,
/// `docker exec` and the like need no list. `eval`, `source`, `parallel` and `nix` are also
/// ordinary words, so they count only as words of their own, or where a quoted word runs.
pub fn runs_input(words: &[String], redirect_words: &[bool]) -> bool {
    if takes_input(command_word(words)) {
        return true;
    }
    let parts = || words.iter().flat_map(|w| w.split_whitespace());
    let sourced = words.iter().any(|w| {
        let mut parts = w.split_whitespace();
        parts.next() == Some(".") && parts.next().is_some()
    });
    let sudo_shell = parts().any(|w| matches!(base_name(w), "sudo" | "doas"))
        && parts().any(|w| {
            matches!(w, "--shell" | "--login") || short_flag(w, 's') || short_flag(w, 'i')
        });
    let nix = nix(words);
    let named = words
        .iter()
        .enumerate()
        .any(|(at, w)| is_runner(substituted(w)) && nix.eval_at != Some(at));
    let in_script = script(words, redirect_words).is_some_and(|script| {
        let mut parts = script.split(|c: char| c.is_whitespace() || ";&|()".contains(c));
        parts.any(is_runner) || self::nix(&split_words(script)).starts_shell
    });
    sourced
        || sudo_shell
        || named
        || in_script
        || nix.starts_shell
        || parts().any(|w| {
            let word = w.trim_end_matches([')', '`']);
            let name = base_name(word.rsplit(['(', '`', '=']).next().unwrap_or(word));
            is_shell(name)
                || matches!(name, "chroot" | "ssh" | "su" | "nix-shell")
                || ["$SHELL", "${SHELL", "$BASH", "${BASH"]
                    .iter()
                    .any(|variable| name.starts_with(variable))
        })
}

/// The word without the `$(` or backtick that opens a substitution in front of it.
fn substituted(word: &str) -> &str {
    // The end of a substitution that an earlier word opened.
    let closed = word.trim_end_matches([')', '`']);
    if !closed.contains("$(") && !closed.contains('`') {
        return closed;
    }
    let opened = word
        .rfind("$(")
        .map(|at| at + 2)
        .or_else(|| word.rfind('`').map(|at| at + 1));
    &word[opened.unwrap_or(0)..]
}

fn is_shell(name: &str) -> bool {
    matches!(
        name,
        "sh" | "bash" | "zsh" | "dash" | "ash" | "ksh" | "csh" | "tcsh" | "fish"
    )
}

fn is_runner(word: &str) -> bool {
    matches!(word, "eval" | "source") || base_name(word) == "parallel"
}

/// Whether the word in command position runs its input whatever its arguments: a substitution or
/// a variable runs what it holds, and the names are too common to be looked for anywhere else.
fn takes_input(command: &str) -> bool {
    is_variable(command)
        || matches!(
            base_name(command),
            "." | "at" | "batch" | "script" | "chroot"
        )
}

/// Whether a command word is a variable or a substitution whose value names the command. A path
/// that ends in a plain name (`$HOME/.venv/bin/python`) is judged by that name.
fn is_variable(command: &str) -> bool {
    if !command.starts_with(['$', '`']) {
        return false;
    }
    let Some((dir, name)) = command.rsplit_once('/') else {
        return true;
    };
    let count = |c: char| dir.matches(c).count();
    let closed = count('(') == count(')') && count('{') == count('}') && count('`') % 2 == 0;
    let plain = |c: char| c.is_ascii_alphanumeric() || "._+-".contains(c);
    !closed || name.is_empty() || !name.chars().all(plain)
}

/// The string a command hands to a shell: the `-c` of `flock`, the `-S` of `env`, or the one
/// argument of `rtk run`, `err`, `test` or `summary`, which run several arguments as they are.
/// Only the first `flock` and `env` are searched for their flag, so a line of them stays linear.
fn script<'a>(words: &'a [String], redirect_words: &'a [bool]) -> Option<&'a str> {
    let (mut flock, mut env) = (false, false);
    words.iter().enumerate().find_map(|(at, w)| {
        let rest = &words[at + 1..];
        match base_name(w) {
            "flock" if !std::mem::replace(&mut flock, true) => flag_value(rest, "-c", "--command"),
            "env" if !std::mem::replace(&mut env, true) => flag_value(rest, "-S", "--split-string"),
            "rtk" => rtk_script(after_rtk(rest), redirect_words),
            _ => None,
        }
    })
}

fn flag_value<'a>(args: &'a [String], short: &str, long: &str) -> Option<&'a str> {
    args.iter().enumerate().find_map(|(at, w)| {
        if w == short || w == long {
            args.get(at + 1).map(String::as_str)
        } else {
            w.strip_prefix(long)?.strip_prefix('=')
        }
    })
}

fn rtk_script<'a>(rest: &'a [String], redirect_words: &'a [bool]) -> Option<&'a str> {
    let (sub, args) = rest.split_first()?;
    if !is_rtk_runner(sub) {
        return None;
    }
    let args = rtk_args(args);
    if let [flag, script, ..] = args {
        if flag == "-c" || flag == "--command" {
            return Some(script);
        }
    }
    let mut args = without_redirects(args, redirect_words);
    match (args.next(), args.next()) {
        (Some(one), None) => Some(one.strip_prefix("--command=").unwrap_or(one)),
        _ => None,
    }
}

pub(super) fn is_rtk_runner(sub: &str) -> bool {
    matches!(sub, "run" | "err" | "test" | "summary")
}

/// `args` past the flags rtk reads itself.
fn rtk_args(mut args: &[String]) -> &[String] {
    loop {
        args = match args {
            [flag, rest @ ..] if flag == "--skip-env" || flag.starts_with("--shell=") => rest,
            [flag, _, rest @ ..] if flag == "--shell" => rest,
            [flag, rest @ ..] if flag == "--" => return rest,
            _ => return args,
        }
    }
}

/// What follows `rtk`, past its flags and `proxy` / `bypass`.
fn after_rtk(rest: &[String]) -> &[String] {
    let skipped = rest
        .iter()
        .take_while(|w| w.starts_with('-') || matches!(w.as_str(), "proxy" | "bypass"))
        .count();
    &rest[skipped..]
}

fn split_words(text: &str) -> Vec<String> {
    text.split_whitespace().map(str::to_string).collect()
}

struct Nix {
    starts_shell: bool,
    /// Where `eval` is nix's subcommand, not the shell's `eval`.
    eval_at: Option<usize>,
}

/// `nix develop` and `nix shell` start a shell unless `-c` names another command, and
/// `nix run nixpkgs#bash` is a shell named by its package. Each pass starts past the last, so
/// this stays linear.
fn nix(words: &[String]) -> Nix {
    let is_nix = |w: &String| base_name(w.rsplit(['(', '`', '=']).next().unwrap_or(w)) == "nix";
    let verb = |w: &String| w.trim_end_matches([')', '`']).to_string();
    let find = |from: usize, wanted: &dyn Fn(&String) -> bool| {
        words[from..].iter().position(wanted).map(|n| from + n)
    };
    let shell = |starts_shell| Nix {
        starts_shell,
        eval_at: None,
    };
    let mut from = 0;
    while let Some(nix) = find(from, &is_nix) {
        let Some(at) = find(nix + 1, &|w| {
            matches!(verb(w).as_str(), "develop" | "shell" | "run" | "eval")
        }) else {
            break;
        };
        from = at + 1;
        match verb(&words[at]).as_str() {
            "eval" => {
                return Nix {
                    starts_shell: false,
                    eval_at: Some(at),
                }
            }
            "run" => {
                let packages = words[from..].iter().take_while(|w| !is_nix(w));
                if packages
                    .filter_map(|w| w.split_once('#'))
                    .any(|(_, name)| is_shell(name) || name == "bashInteractive")
                {
                    return shell(true);
                }
            }
            _ => {
                let Some(flag) = find(from, &|w| w == "-c" || w == "--command") else {
                    return shell(true);
                };
                from = flag + 1;
                if from == words.len() || takes_input(command_word(&words[from..])) {
                    return shell(true);
                }
            }
        }
    }
    shell(false)
}
