//! The quoted parts of a word.

use super::{Lexer, Substitutions, WordState};
use crate::normalise::heredoc;

impl Lexer<'_> {
    pub(super) fn single_quoted(&mut self) {
        self.start_word();
        while let Some(q) = self.next() {
            if q == '\'' {
                break;
            }
            if q == '`' || (q == '(' && self.word.ends_with('$')) {
                self.word_state = WordState::QuotedSubstitution;
            }
            self.single_quoted_len += q.len_utf8();
            self.word.push(q);
        }
    }

    pub(super) fn double_quoted(&mut self) {
        self.start_word();
        while let Some(q) = self.next() {
            match q {
                '"' => break,
                '$' | '`'
                    if self.reading == Substitutions::Whole && self.take_substitution(q, true) => {}
                // A heredoc inside `$(…)` may hold quotes that do not end this word.
                '$' if self.reading == Substitutions::Split && self.peek() == Some('(') => {
                    self.word.push(q);
                    self.quoted_substitution();
                }
                '\\' => match self.peek() {
                    Some('"' | '\\' | '$' | '`') => {
                        let escaped = self.next();
                        self.word.extend(escaped);
                    }
                    _ => self.word.push('\\'),
                },
                _ => self.word.push(q),
            }
        }
    }

    /// Takes a whole `(…)` that holds a heredoc into the word; any other is read as quoted text.
    fn quoted_substitution(&mut self) {
        let left = self.rest.len();
        if left > self.scan_substitutions_from || left < self.last_heredoc {
            return;
        }
        let inner = &self.rest[1..];
        let Some(end) = heredoc::closing_paren(inner) else {
            // Unbalanced, which the shell rejects too.
            self.scan_substitutions_from = 0;
            return;
        };
        if inner[..end].contains("<<") {
            self.word.push_str(&self.rest[..end + 2]);
            self.skip_bytes(end + 2);
        } else {
            // Nothing nested in it holds one either.
            self.scan_substitutions_from = left - (end + 2);
        }
    }
}
