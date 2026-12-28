//! Keeps a live `$(…)`, backtick, `<(…)` or `>(…)` in its word and notes what it runs. Only the
//! outermost one is found here; parsing its inside finds the nested ones.

use super::{Lexer, Substitutions};
use crate::normalise::heredoc;

impl Lexer<'_> {
    /// Takes the substitution starting at `c`, already read, into the word. False leaves `c` to be
    /// read as usual. `quoted` says it is inside double quotes.
    pub(super) fn take_substitution(&mut self, c: char, quoted: bool) -> bool {
        let opens = match c {
            '`' => true,
            '$' => self.peek() == Some('('),
            '<' | '>' => self.peek() == Some('(') && self.arithmetic == 0,
            _ => false,
        };
        if !opens {
            return false;
        }
        let found = if c == '`' {
            closing_backtick(self.rest).map(|end| (unescape(&self.rest[..end], quoted), end + 1))
        } else {
            let inner = &self.rest[1..];
            if c == '$' && self.arithmetic_ahead(inner) {
                return false;
            }
            heredoc::closing_paren(inner).map(|end| (inner[..end].to_string(), end + 2))
        };
        let Some((script, len)) = found else {
            self.reading = Substitutions::Unbalanced;
            return false;
        };
        self.start_word();
        self.word.push(c);
        self.word.push_str(&self.rest[..len]);
        self.skip_bytes(len);
        self.found.push((script, matches!(c, '<' | '>')));
        true
    }

    /// `$((…))` runs nothing itself; substitutions nested in it are found as it is read.
    fn arithmetic_ahead(&mut self, inner: &str) -> bool {
        if !inner.starts_with('(') {
            return false;
        }
        // Inside one already measured, so that nesting is not measured again at every level.
        if self.rest.len() > self.arithmetic_until {
            return true;
        }
        let Some(end) = heredoc::arithmetic_end(inner) else {
            return false;
        };
        self.arithmetic_until = self.rest.len() - (end + 2);
        true
    }
}

/// The offset of the first backtick that is not escaped.
fn closing_backtick(rest: &str) -> Option<usize> {
    let mut escaped = false;
    rest.char_indices()
        .find(|&(_, c)| {
            let closes = c == '`' && !escaped;
            escaped = c == '\\' && !escaped;
            closes
        })
        .map(|(at, _)| at)
}

/// The command inside backticks, where a backslash escapes `$`, a backtick, itself and, within
/// double quotes, `"`.
fn unescape(inner: &str, quoted: bool) -> String {
    let mut out = String::with_capacity(inner.len());
    let mut chars = inner.chars().peekable();
    while let Some(c) = chars.next() {
        let escapes = |n: &char| matches!(n, '$' | '`' | '\\') || (quoted && *n == '"');
        match chars.next_if(|n| c == '\\' && escapes(n)) {
            Some(escaped) => out.push(escaped),
            None => out.push(c),
        }
    }
    out
}
