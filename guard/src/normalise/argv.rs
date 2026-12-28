//! Reading a command's words: its name, short-flag clusters, `gh` words.

pub fn base_name(word: &str) -> &str {
    word.rsplit('/').next().unwrap_or(word)
}

/// A short-flag cluster (`-am`, `-fd`) containing `letter`; never a `--long` flag.
pub fn short_flag(arg: &str, letter: char) -> bool {
    arg.starts_with('-') && !arg.starts_with("--") && arg[1..].contains(letter)
}

/// The non-flag words of a `gh` command (its argv after `gh`), skipping the global flags that
/// take a value, so `gh -R o/r pr create` reads as `pr create`.
pub fn gh_words(args: &[String]) -> Vec<&str> {
    let mut words = Vec::new();
    let mut rest = args.iter().map(String::as_str);
    while let Some(arg) = rest.next() {
        if matches!(arg, "-R" | "--repo" | "--hostname") {
            rest.next();
        } else if !arg.starts_with('-') {
            words.push(arg);
        }
    }
    words
}
