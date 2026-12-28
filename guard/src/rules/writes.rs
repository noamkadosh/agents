//! What a command writes, and where that lands. Shared by the read-only rule, which refuses such
//! writes, and the done-gate, which checks the repos they land in.
use std::collections::HashSet;
use std::path::{Component, Path, PathBuf};

use crate::normalise::{
    base_name, is_mktemp_substitution, join_dir_with, short_flag, toplevel, Segment,
};

use super::git::verb_and_args;

const GIT_WRITES: &[&str] = &[
    "add",
    "am",
    "apply",
    "checkout",
    "cherry-pick",
    "clean",
    "commit",
    "merge",
    "mv",
    "pull",
    "push",
    "rebase",
    "reset",
    "restore",
    "revert",
    "rm",
    "stash",
    "switch",
];

/// Where a write target ends up.
pub enum Landing {
    At(PathBuf),
    /// Named by a command substitution, so it can be anywhere.
    Unknown,
}

/// The files `seg` writes: the operands of the commands that change files, and its redirects.
pub fn file_targets(seg: &Segment) -> Vec<String> {
    let cmd = seg.argv.first().map_or("", |w| base_name(w));
    let args = without_processes(seg.plain_words().skip(1));
    let operands: Vec<&str> = match cmd {
        "rm" | "mv" | "tee" => positional(&args),
        "cp" => copy_targets(&args),
        "sed" => sed_in_place_targets(&args).unwrap_or_default(),
        _ => Vec::new(),
    };
    let closing = closing_words(&seg.argv);
    // An operand that closes a backtick an earlier word opened is that substitution's output,
    // and stays unknown.
    let operands = operands.into_iter().map(|operand| {
        if closing.contains(operand) {
            operand.to_string()
        } else {
            without_last_backtick(operand, false)
        }
    });
    let redirects = seg.redirects.iter().chain(&seg.inherited_redirects);
    operands
        .chain(redirects.map(|target| {
            let closes = closing.iter().any(|word| word.ends_with(target.as_str()));
            without_last_backtick(target, closes)
        }))
        .filter(|target| !is_process(target) && target != "/dev/null")
        .collect()
}

fn odd_backticks(word: &str) -> bool {
    word.matches('`').count() % 2 == 1
}

/// The words holding the backtick that closes one an earlier word opened.
fn closing_words(argv: &[String]) -> HashSet<&str> {
    let mut open = false;
    let mut closing = HashSet::new();
    for word in argv.iter().filter(|w| odd_backticks(w)) {
        if open {
            closing.insert(word.as_str());
        }
        open = !open;
    }
    closing
}

/// `target` cut at the backtick that closes the substitution around it, which stays on it where
/// that substitution is split. That is one at its end or, when `closes`, one further in.
fn without_last_backtick(target: &str, closes: bool) -> String {
    let cut = target
        .rfind('`')
        .filter(|at| odd_backticks(target) && *at > 0 && (closes || at + 1 == target.len()));
    target[..cut.unwrap_or(target.len())].to_string()
}

/// `words` without those of a `>(…)` or `<(…)`, which may be split at its spaces. It ends at the
/// first word closing a parenthesis: ending too early only leaves a word to be judged.
fn without_processes<'a>(words: impl Iterator<Item = &'a String>) -> Vec<String> {
    let mut inside = false;
    words
        .filter(|word| {
            let skipped = inside || is_process(word);
            if skipped {
                inside = !word.ends_with(')');
            }
            !skipped
        })
        .cloned()
        .collect()
}

/// `>(…)` or `<(…)`, which names a process rather than a file.
fn is_process(target: &str) -> bool {
    target.starts_with(">(") || target.starts_with("<(")
}

/// `file_targets` plus what only the done-gate counts: the read-only rule does not refuse these.
/// `patch` naming no file writes under the directory it is given.
pub fn gate_targets(seg: &Segment) -> Vec<String> {
    let cmd = seg.argv.first().map_or("", |w| base_name(w));
    let args = seg.argv.get(1..).unwrap_or_default();
    let plain: Vec<String> = seg.plain_words().skip(1).cloned().collect();
    let more: Vec<String> = match cmd {
        "sd" => sd_targets(&plain),
        "perl" => perl_in_place_targets(&plain),
        "patch" => patch_target(&plain).into_iter().collect(),
        "touch" => operands(&plain, |a| {
            matches!(a, "-d" | "-r" | "-t" | "--date" | "--reference")
        }),
        "cp" => {
            if let Some(dir) = args
                .iter()
                .find_map(|a| a.strip_prefix("--target-directory="))
            {
                // The other operands are only read.
                let redirects = seg.redirects.iter().chain(&seg.inherited_redirects);
                return std::iter::once(dir.to_string())
                    .chain(redirects.cloned())
                    .collect();
            }
            Vec::new()
        }
        _ => Vec::new(),
    };
    let mut targets = file_targets(seg);
    targets.extend(more);
    targets
}

/// The words that are neither flags nor the value of a `valued` flag.
fn operands(args: &[String], valued: impl Fn(&str) -> bool) -> Vec<String> {
    let mut found = Vec::new();
    let mut args = args.iter();
    let mut after_dashes = false;
    while let Some(arg) = args.next() {
        if after_dashes || !arg.starts_with('-') || arg == "-" {
            found.push(arg.clone());
        } else if arg == "--" {
            after_dashes = true;
        } else if valued(arg) {
            args.next();
        }
    }
    found
}

/// `sd FIND REPLACE FILE…` rewrites the files unless it only previews.
fn sd_targets(args: &[String]) -> Vec<String> {
    if args.iter().any(|a| a == "-p" || a == "--preview") {
        return Vec::new();
    }
    let valued = |a: &str| matches!(a, "-f" | "--flags" | "-n" | "--max-replacements");
    operands(args, valued).into_iter().skip(2).collect()
}

/// The files of `perl -i`, in any cluster such as `-pi`, `-0pi` or `-i.bak`.
fn perl_in_place_targets(args: &[String]) -> Vec<String> {
    let in_place = |arg: &String| {
        arg.strip_prefix('-')
            .filter(|flags| !flags.starts_with('-'))
            // What follows these letters is their argument, not more flags.
            .and_then(|flags| flags.chars().find(|c| "ieEmMIFxCDV".contains(*c)))
            == Some('i')
    };
    if !args.iter().any(in_place) {
        return Vec::new();
    }
    // `-e`, also at the end of a cluster such as `-lpe`; `-i…e` is a backup suffix.
    let script = |a: &str| {
        a.starts_with('-')
            && !a.starts_with("--")
            && !a.starts_with("-i")
            && a.ends_with(['e', 'E'])
    };
    let scripted = args.iter().any(|a| script(a));
    let files = operands(args, |a| script(a) || matches!(a, "-I" | "-M"));
    files.into_iter().skip(usize::from(!scripted)).collect()
}

fn patch_target(args: &[String]) -> Option<String> {
    if args
        .iter()
        .any(|a| matches!(a.as_str(), "--dry-run" | "--help" | "--version" | "-v"))
    {
        return None;
    }
    let dir = args.iter().enumerate().find_map(|(i, a)| {
        if a == "-d" || a == "--directory" {
            return args.get(i + 1).cloned();
        }
        a.strip_prefix("--directory=").map(String::from)
    });
    let valued = |a: &str| {
        matches!(
            a,
            "-d" | "-i" | "-o" | "-p" | "-r" | "-F" | "-B" | "-D" | "--input"
        )
    };
    let file = operands(args, valued).into_iter().next();
    Some(match (dir, file) {
        (Some(dir), Some(file)) => format!("{dir}/{file}"),
        (dir, file) => file.or(dir).unwrap_or_else(|| ".".to_string()),
    })
}

/// Whether a git write only reports what it would do.
pub fn is_dry_run(argv: &[String]) -> bool {
    let Some((verb, rest)) = argv.get(1..).and_then(verb_and_args) else {
        return false;
    };
    let rest = rest.split(|a| *a == "--").next().unwrap_or_default();
    let has = |flag: &str| rest.contains(&flag);
    if rest.first().is_some_and(|a| matches!(*a, "-h" | "--help")) {
        return true;
    }
    match verb {
        "add" | "clean" | "mv" | "rm" => {
            has("--dry-run") || rest.iter().any(|a| short_flag(a, 'n'))
        }
        // `commit -n` skips the hooks.
        "commit" => has("--dry-run"),
        "apply" => {
            !has("--apply")
                && ["--check", "--stat", "--numstat", "--summary"]
                    .into_iter()
                    .any(has)
        }
        _ => false,
    }
}

/// `None` for a scratch file from `mktemp` or a path under its directory, and for a target holding a variable the guard cannot
/// expand, which is outside what it can judge.
pub fn landing(seg: &Segment, target: &str) -> Option<Landing> {
    let expanded = join_dir_with(&seg.dir, target, &seg.vars);
    let text = expanded.to_string_lossy();
    if text.contains("$(") || text.contains('`') {
        let bare = expanded.strip_prefix(&seg.dir).unwrap_or(&expanded);
        return (!is_scratch(&bare.to_string_lossy())).then_some(Landing::Unknown);
    }
    (!text.contains('$')).then(|| Landing::At(resolve(&expanded)))
}

/// A `$(mktemp …)` file, or a path under such a directory that stays under it.
fn is_scratch(target: &str) -> bool {
    // The substitution holds no `)` of its own where it is trusted.
    let end = target.find(')').map_or(target.len(), |at| at + 1);
    let (made, under) = target.split_at(end);
    is_mktemp_substitution(made)
        && (under.is_empty() || under.starts_with('/'))
        && !under.contains(['$', '`'])
        && under.split('/').all(|part| part != "..")
}

/// Whether `seg` is an interpreter that reads its script on its input, so it may write anything
/// where it runs. A shell's heredoc is parsed into its own commands instead.
pub fn runs_stdin_script(seg: &Segment) -> bool {
    let mut words = seg.plain_words().map(String::as_str);
    let Some(command) = words.next() else {
        return false;
    };
    // The flags that name the script or ask for no run, and those that take a value.
    let (instead, valued): (&str, &[&str]) = match base_name(command) {
        name if name.starts_with("python") => ("cmVh", &["-W", "-X"]),
        "node" => ("epcvh", &["-r", "--require", "--import"]),
        "ruby" => ("evh", &["-I", "-r"]),
        "perl" => ("eEvh", &["-I", "-M"]),
        _ => return false,
    };
    while let Some(arg) = words.next() {
        if arg == "-" {
            return true;
        }
        if matches!(
            arg,
            "--version" | "--help" | "--eval" | "--print" | "--check" | "--test"
        ) {
            return false;
        } else if valued.contains(&arg) {
            words.next();
        } else if let Some(flags) = arg.strip_prefix('-') {
            if !flags.starts_with('-') && flags.chars().any(|c| instead.contains(c)) {
                return false;
            }
        } else {
            return false;
        }
    }
    true
}

/// The verb of a git command, skipping global options, when it is a write.
pub fn git_write(argv: &[String]) -> Option<String> {
    let (verb, rest) = verb_and_args(argv.get(1..)?)?;
    let listing = |flags: &[&str]| {
        rest.iter().all(|a| a.starts_with('-')) || rest.iter().any(|a| flags.contains(a))
    };
    let write = match verb {
        "stash" => !matches!(rest.first(), Some(&"list" | &"show")),
        "branch" => !listing(&[
            "-l",
            "--list",
            "--show-current",
            "-a",
            "-r",
            "--contains",
            "--no-contains",
            "--merged",
            "--no-merged",
            "--points-at",
            "--sort",
            "--format",
            "-v",
            "-vv",
            "--column",
        ]),
        "tag" => !listing(&[
            "-l",
            "--list",
            "--contains",
            "--no-contains",
            "--merged",
            "--no-merged",
            "--points-at",
            "-n",
            "--sort",
            "--format",
        ]),
        "worktree" => matches!(rest.first(), Some(&("add" | "remove" | "move" | "prune"))),
        "remote" => matches!(
            rest.first(),
            Some(&("add" | "remove" | "rename" | "set-url"))
        ),
        _ => GIT_WRITES.contains(&verb),
    };
    write.then(|| verb.to_string())
}

/// The target's own repository decides, so `cd /tmp && echo x > <repo>/f` is still a write.
pub fn lands_in_repo(path: &Path) -> bool {
    let nearest_dir = path.ancestors().find(|p| p.is_dir());
    nearest_dir
        .and_then(toplevel)
        .is_some_and(|root| path.starts_with(root))
}

fn positional(args: &[String]) -> Vec<&str> {
    let mut after_dashes = false;
    args.iter()
        .map(String::as_str)
        .filter(|a| {
            if after_dashes {
                return true;
            }
            after_dashes = *a == "--";
            !a.starts_with('-')
        })
        .collect()
}

/// `cp` only writes its destination: the last operand, or the `-t` directory.
fn copy_targets(args: &[String]) -> Vec<&str> {
    if let Some(i) = args
        .iter()
        .position(|a| a == "-t" || a == "--target-directory")
    {
        return args.get(i + 1).map(String::as_str).into_iter().collect();
    }
    positional(args).last().copied().into_iter().collect()
}

/// `None` when `sed` is not editing in place; otherwise the files, past the script operand.
pub fn sed_in_place_targets(args: &[String]) -> Option<Vec<&str>> {
    let in_place = args
        .iter()
        .any(|a| a == "--in-place" || a.starts_with("--in-place=") || short_flag(a, 'i'));
    if !in_place {
        return None;
    }
    let scripted = args
        .iter()
        .any(|a| a == "-e" || a == "-f" || a.starts_with("--expression"));
    let operands = positional(args);
    Some(if scripted {
        operands
    } else {
        operands.into_iter().skip(1).collect()
    })
}

/// An absolute, `..`-free path with symlinks resolved on whatever part exists.
pub fn resolve(expanded: &Path) -> PathBuf {
    let mut clean = PathBuf::new();
    for part in expanded.components() {
        match part {
            Component::ParentDir => {
                clean.pop();
            }
            Component::CurDir => {}
            other => clean.push(other),
        }
    }
    let mut existing = clean.as_path();
    let mut tail = Vec::new();
    while !existing.exists() {
        let (Some(name), Some(parent)) = (existing.file_name(), existing.parent()) else {
            return clean;
        };
        tail.push(name.to_owned());
        existing = parent;
    }
    let mut real = existing
        .canonicalize()
        .unwrap_or_else(|_| existing.to_path_buf());
    real.extend(tail.iter().rev());
    real
}
