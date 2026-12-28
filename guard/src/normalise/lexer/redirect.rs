//! The redirect operators inside a word, found while the quotes are still known.

/// What the next word is to the last redirect operator of the word before it.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Wait {
    No,
    /// `>` and friends: the next word is the file.
    File,
    /// `>&` with nothing after it: the next word is a file unless it is a descriptor or `-`.
    Dup,
    /// `<`: the next word is read.
    Input,
    /// `<>`: the next word is read and written.
    Both,
    /// `<<<` and `<&`: the next word belongs to the operator but names no file.
    Operand,
}

pub(super) fn is_descriptor(word: &str) -> bool {
    word == "-" || (!word.is_empty() && word.bytes().all(|b| b.is_ascii_digit()))
}

/// `word` without the `)` or backtick of a substitution that ends right after it.
pub(super) fn unclosed(word: &str) -> &str {
    word.trim_end_matches([')', '`'])
}

/// The file targets of the unquoted redirect operators inside `word`, which began at the
/// operator offsets `ops`, as what they write (`out`) and read (`inputs`); the returned wait
/// says whether the last operator still needs its target from the next word.
pub(super) fn word_redirects(
    word: &str,
    ops: &[usize],
    out: &mut Vec<String>,
    inputs: &mut Vec<String>,
) -> Wait {
    let mut waiting = Wait::No;
    for (n, &start) in ops.iter().enumerate() {
        let end = ops.get(n + 1).copied().unwrap_or(word.len());
        let op = &word[start..end];
        waiting = Wait::No;
        if let Some(rest) = op.strip_prefix('<') {
            if rest.starts_with(['<', '&']) {
                if matches!(rest, "<<" | "&") {
                    waiting = Wait::Operand;
                }
                continue;
            }
            let (target, both) = match rest.strip_prefix('>') {
                Some(target) => (target, true),
                None => (rest, false),
            };
            if target.is_empty() {
                waiting = if both { Wait::Both } else { Wait::Input };
            } else {
                inputs.push(target.to_string());
                if both && target != "/dev/null" {
                    out.push(target.to_string());
                }
            }
            continue;
        }
        let rest = op
            .strip_prefix('&')
            .unwrap_or(op)
            .trim_start_matches('>')
            .trim_start_matches('|');
        // `>&2` and `2>&1` duplicate a descriptor; `>&file` writes the file.
        let (target, dup) = match rest.strip_prefix('&') {
            Some(target) => (target, true),
            None => (rest, false),
        };
        if target.is_empty() {
            waiting = if dup { Wait::Dup } else { Wait::File };
        } else if !(dup && is_descriptor(unclosed(target))) && target != "/dev/null" {
            out.push(target.to_string());
        }
    }
    waiting
}
