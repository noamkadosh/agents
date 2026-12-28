//! The words that stand in front of the command that really runs: wrappers, shell keywords,
//! assignments and the script-carrying forms of `rtk run` and `bash -c`.

use super::base_name;

/// The word in command position, past assignments, shell keywords and transparent wrappers.
pub(super) fn command_word(mut words: &[String]) -> &str {
    loop {
        let env = words.iter().take_while(|w| is_env_assignment(w)).count();
        words = &words[env..];
        match keyword_len(words).or_else(|| wrapper_len(words)) {
            Some(n) => words = &words[n.min(words.len())..],
            None => return words.first().map_or("", String::as_str),
        }
    }
}

/// How many leading words a transparent wrapper (`env`, `command`, `exec`, `nohup`, `nice`,
/// `timeout`, `as-agent`) takes up with its own options, so the command it runs can be judged
/// instead.
pub fn wrapper_len(words: &[String]) -> Option<usize> {
    let (value_flags, operands): (&[&str], usize) = match base_name(words.first()?) {
        "as-agent" => return as_agent_len(words),
        // A string holding several words stays, for the repo rules to split as `env` does.
        "env"
            if split_string(&words[1..]).is_some_and(|(s, _)| {
                // Assignments alone, as in `env -S 'A=1 B=2' cmd`, name no command of their own.
                s.contains(char::is_whitespace) && !s.split_whitespace().all(is_env_assignment)
            }) =>
        {
            return None
        }
        "env" => (&["-u", "--unset", "-C", "--chdir"], 0),
        "command" => (&[], 0),
        "exec" => (&["-a"], 0),
        "nohup" => (&[], 0),
        "nice" => (&["-n", "--adjustment"], 0),
        "timeout" => (&["-s", "--signal", "-k", "--kill-after"], 1),
        _ => return None,
    };
    let is_command = base_name(&words[0]) == "command";
    let mut i = 1;
    while let Some(word) = words.get(i).filter(|w| w.starts_with('-')) {
        if is_command && matches!(word.as_str(), "-v" | "-V") {
            return None;
        }
        i += 1;
        if word == "--" {
            break;
        }
        if value_flags.contains(&word.as_str()) {
            i += 1;
        }
    }
    Some((i + operands).min(words.len()))
}

/// `as-agent <role>`, up to the `gh` or `git` it runs, so a mistyped, missing or extra word hides
/// nothing. It runs no other program, and `as-agent whoami` runs none.
fn as_agent_len(words: &[String]) -> Option<usize> {
    if words.get(1)? == "whoami" {
        return None;
    }
    let program = words
        .iter()
        .skip(1)
        .position(|w| matches!(base_name(w), "gh" | "git"));
    Some(program.map_or(2, |at| at + 1).min(words.len()))
}

/// `words` without the redirects and their targets, which the lexer keeps among the words.
/// `redirect_words` marks them for the whole command; `words` are its last ones.
pub(super) fn without_redirects<'a>(
    words: &'a [String],
    redirect_words: &'a [bool],
) -> impl Iterator<Item = &'a String> {
    words
        .iter()
        .zip(&redirect_words[redirect_words.len() - words.len()..])
        .filter_map(|(word, &redirect)| (!redirect).then_some(word))
}

/// The script of `rtk run`, `err`, `test` or `summary`: the `-c` / `--command` value, else one
/// word as it is or several rejoined the way rtk hands an argv to a shell. Its own `--skip-env`
/// and `--shell` are skipped, up to the first word of the command.
pub(super) fn rtk_run_script(args: &[String], redirect_words: &[bool]) -> String {
    let mut args = without_redirects(args, redirect_words);
    let mut rest = Vec::new();
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--skip-env" => {}
            "--shell" => {
                args.next();
            }
            "-c" | "--command" => return args.next().cloned().unwrap_or_default(),
            "--" => rest.extend(args.by_ref()),
            _ if arg.starts_with("--shell=") => {}
            _ => match arg.strip_prefix("--command=") {
                Some(script) => return script.to_string(),
                None => {
                    rest.push(arg);
                    rest.extend(args.by_ref());
                }
            },
        }
    }
    match rest.as_slice() {
        [one] => (*one).clone(),
        rest => rest
            .iter()
            .map(|w| shell_quote(w))
            .collect::<Vec<_>>()
            .join(" "),
    }
}

/// A leading shell keyword or `{` / `!` that precedes the command it introduces
/// (`then git push`, `{ git push; }`, `time -p git push`).
pub fn keyword_len(words: &[String]) -> Option<usize> {
    match words.first()?.as_str() {
        "{" | "!" | "if" | "then" | "elif" | "else" | "do" | "while" | "until" => Some(1),
        "time" => Some(1 + usize::from(words.get(1).is_some_and(|w| w == "-p"))),
        _ => None,
    }
}

/// A word holding whitespace in quotes, around the value alone for `NAME=value` and
/// `--flag=value`, so patterns still see the name. Nothing is escaped, as the patterns match plain
/// quoted runs, so one holding both quotes stays bare.
pub(super) fn quote_spaced(word: &str) -> String {
    let flag = |name: &str| name.starts_with('-') && !name.contains(char::is_whitespace);
    let at = match word.split_once('=') {
        Some((name, _)) if flag(name) || is_env_assignment(word) => name.len() + 1,
        _ => 0,
    };
    let (name, value) = word.split_at(at);
    let quote = match (value.contains('"'), value.contains('\'')) {
        _ if !value.contains(char::is_whitespace) => return word.to_string(),
        (false, _) => '"',
        (true, false) => '\'',
        (true, true) => return word.to_string(),
    };
    format!("{name}{quote}{value}{quote}")
}

pub(super) fn shell_quote(word: &str) -> String {
    let plain = |c: char| c.is_ascii_alphanumeric() || "_@%+=:,./-".contains(c);
    if !word.is_empty() && word.chars().all(plain) {
        word.to_string()
    } else {
        format!("'{}'", word.replace('\'', "'\\''"))
    }
}
/// The string `env -S` splits into words, and the words after it.
pub fn split_string(args: &[String]) -> Option<(&str, &[String])> {
    let mut at = 0;
    while let Some(word) = args.get(at) {
        at += 1;
        if is_env_assignment(word) {
            continue;
        }
        let attached = if let Some(long) = word.strip_prefix("--split-string") {
            match long {
                "" => "",
                _ => long.strip_prefix('=')?,
            }
        } else if matches!(word.as_str(), "--unset" | "--chdir") {
            at += 1;
            continue;
        } else if word.starts_with("--") {
            continue;
        } else {
            let cluster = word.strip_prefix('-')?;
            let Some(i) = cluster.find(['S', 'u', 'C']) else {
                continue;
            };
            if !cluster[i..].starts_with('S') {
                at += usize::from(i + 1 == cluster.len());
                continue;
            }
            &cluster[i + 1..]
        };
        return if attached.is_empty() {
            Some((args.get(at)?, args.get(at + 1..)?))
        } else {
            Some((attached, args.get(at..)?))
        };
    }
    None
}

/// The command string of a shell's `-c`, also `-lc` and the like, from the words after the
/// shell's name. Only its own options count: what follows a script's name is the script's.
pub fn script_of<'a>(args: impl IntoIterator<Item = &'a String>) -> Option<&'a String> {
    let mut args = args.into_iter();
    while let Some(arg) = args.next() {
        // `bash $OPTS -c …`: a variable alone holds options, not the script's name.
        if arg.starts_with('$') && !arg.contains('/') {
            continue;
        }
        let flags = arg.strip_prefix(['-', '+'])?;
        if flags == "-" {
            return None;
        }
        let long = flags.starts_with('-');
        let valued = matches!(arg.as_str(), "--rcfile" | "--init-file" | "--emulate")
            || (!long && flags.ends_with(['o', 'O']));
        if valued {
            args.next();
        }
        if !long && arg.starts_with('-') && flags.contains('c') {
            return args.next();
        }
    }
    None
}

pub fn is_env_assignment(word: &str) -> bool {
    match word.split_once('=') {
        Some((name, _)) => {
            !name.is_empty()
                && !name.starts_with(|c: char| c.is_ascii_digit())
                && name.chars().all(|c| c.is_ascii_alphanumeric() || c == '_')
        }
        None => false,
    }
}
