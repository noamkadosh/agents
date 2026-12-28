//! Whether a `git config` command changes anything.
use super::git::verb_and_args;

/// `git config` flags that only say where to read, what to match or how to show it.
const CONFIG_READ_FLAGS: &[&str] = &[
    "--global",
    "--system",
    "--local",
    "--worktree",
    "--includes",
    "--no-includes",
    "--all",
    "--regexp",
    "--fixed-value",
    "--null",
    "--name-only",
    "--show-origin",
    "--show-scope",
    "--show-names",
    "--no-show-names",
    "--no-type",
    "--bool",
    "--int",
    "--bool-or-int",
    "--bool-or-str",
    "--path",
    "--expiry-date",
    "--help",
    "-h",
];

/// The reading modes of the older syntax, after which further words are what to look for.
const CONFIG_GETS: &[&str] = &[
    "--list",
    "--get",
    "--get-all",
    "--get-regexp",
    "--get-urlmatch",
    "--get-color",
    "--get-colorbool",
];

const CONFIG_VALUE_FLAGS: &[&str] = &[
    "--file",
    "--blob",
    "--type",
    "--default",
    "--value",
    "--url",
];

/// Whether `argv` is a `git config` that changes something. Any flag not known to read counts,
/// which covers `-e`, `--unset` and the abbreviations git accepts for them.
pub fn git_config_write(argv: &[String]) -> bool {
    let Some(("config", args)) = argv.get(1..).and_then(verb_and_args) else {
        return false;
    };
    let mut args = args.into_iter();
    let mut gets = false;
    while let Some(arg) = args.next() {
        let (flag, attached) = match arg.split_once('=') {
            Some((flag, _)) => (flag, true),
            None => (arg, false),
        };
        if CONFIG_GETS.contains(&flag) {
            gets = true;
        } else if CONFIG_VALUE_FLAGS.contains(&flag) {
            if !attached {
                args.next();
            }
        } else if flag == "--" || CONFIG_READ_FLAGS.contains(&flag) {
        } else if let Some(cluster) = arg.strip_prefix('-') {
            // `-l`, `-z` and `-f <file>`, alone or clustered.
            let rest = cluster.trim_start_matches(['l', 'z']);
            gets |= cluster[..cluster.len() - rest.len()].contains('l');
            match rest.strip_prefix('f') {
                Some("") => {
                    args.next();
                }
                Some(_) => {}
                None if rest.is_empty() && !cluster.is_empty() => {}
                None => return true,
            }
        } else {
            // The first word is a subcommand or, in the older syntax, a name, which a further
            // word would set.
            return match arg {
                "list" | "get" => false,
                "set" | "unset" | "edit" | "rename-section" | "remove-section" => true,
                _ => !gets && args.next().is_some(),
            };
        }
    }
    false
}
