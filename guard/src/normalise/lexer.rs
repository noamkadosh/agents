//! Splits a command line into its commands, subshell edges and the heredoc bodies that run.

use std::collections::HashSet;

use self::redirect::{is_descriptor, unclosed, word_redirects, Wait};
use super::heredoc;
use super::scripts::{add_scripts, Redirected};

mod quotes;
mod redirect;
mod substitution;

/// One command's words (quotes and backslash escapes resolved) and its file-redirect targets.
pub(super) struct Parsed {
    pub words: Vec<String>,
    pub redirects: Vec<String>,
    /// Targets of the unquoted input redirects (`<`, `<>`).
    pub inputs: Vec<String>,
    /// For each word, whether it is an unquoted redirect operator or the target of one.
    pub redirect_words: Vec<bool>,
    /// The command reads from a `|`.
    pub piped: bool,
    /// For each word, whether all of it was single-quoted, where nothing is substituted.
    pub literal: Vec<bool>,
    /// What the live substitutions among the words run, when `split_commands` takes them whole,
    /// each with whether it is a `<(…)` or `>(…)`.
    pub substitutions: Vec<(String, bool)>,
}

/// What `split_commands` found: a command, or the edge of a `( … )` subshell, which runs in a
/// copy of the shell so a `cd` inside it does not outlast it.
pub(super) enum Item {
    Cmd(Parsed),
    Open,
    Close,
    /// A heredoc body, or a substitution in one, that runs.
    Script(String),
    /// What ends a command or a `( … )`. Never two in a row, so a newline after an operator is
    /// not taken for a separator of its own.
    Separator(Separator),
}

#[derive(Clone, Copy)]
pub(super) enum Separator {
    /// `|` or `|&`.
    Pipe,
    /// A single `&`.
    Background,
    AndOr,
    /// `;` or a newline.
    Next,
}

/// Splits on `;` `&&` `||` `|` `&` and newlines outside quotes; returns each command's words,
/// quotes and backslash escapes resolved, and its redirect targets.
///
/// With `whole` each outermost live substitution stays in its word and its inside is listed on the
/// command; without it the commands in an unquoted one are split like any others.
pub(super) fn split_commands(command: &str, whole: bool) -> Vec<Item> {
    let mut lexer = Lexer::new(command);
    if whole {
        lexer.reading = Substitutions::Whole;
    }
    while let Some(c) = lexer.next() {
        lexer.read(c);
    }
    lexer.finish()
}

/// What has been read of the current word.
#[derive(Clone, Copy, PartialEq, Eq)]
enum WordState {
    NotStarted,
    Started,
    /// Started, with a `$(` or backtick inside single quotes, where it is literal text.
    QuotedSubstitution,
}

/// How live substitutions are read.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Substitutions {
    /// Split into commands like the rest.
    Split,
    /// Each outermost one taken whole, into `found`.
    Whole,
    /// As `Whole`, past one that never closed, which the shell rejects; no more are looked for.
    Unbalanced,
}

struct Lexer<'a> {
    /// What is still to be read.
    rest: &'a str,
    commands: Vec<Item>,
    words: Vec<String>,
    redirects: Vec<String>,
    inputs: Vec<String>,
    redirect_words: Vec<bool>,
    word: String,
    word_state: WordState,
    /// How many bytes of `word` were single-quoted.
    single_quoted_len: usize,
    literal: Vec<bool>,
    /// Offsets in `word` where an unquoted `>`, `&>` or `<` starts.
    ops: Vec<usize>,
    /// Where the last of them ends.
    op_end: usize,
    waiting: Wait,
    /// Open `$(`, `<(` and `>(` not taken whole; their `)` stays in the word.
    substitutions: usize,
    /// Heredocs whose bodies start at the next newline.
    pending: Vec<Redirected>,
    /// Heredocs already read, with their bodies.
    bodies: Vec<(Redirected, String)>,
    piped: bool,
    reading: Substitutions,
    found: Vec<(String, bool)>,
    /// Open parentheses of a `(( … ))`, where a `<<` is not a heredoc.
    arithmetic: usize,
    // The rest keep the lexer linear: each spares a scan to the end of the command.
    /// The length of what is left below which a `"$(` may hold a heredoc again.
    scan_substitutions_from: usize,
    /// The length of what is left at the last `<<`.
    last_heredoc: usize,
    /// The length of what is left below which a `$((…))` already measured has ended.
    arithmetic_until: usize,
    /// Delimiters with no terminator ahead, keyed as `heredoc::body` reads them.
    unterminated: HashSet<(String, bool, bool)>,
}

impl<'a> Lexer<'a> {
    fn new(command: &'a str) -> Self {
        Self {
            rest: command,
            commands: Vec::new(),
            words: Vec::new(),
            redirects: Vec::new(),
            inputs: Vec::new(),
            redirect_words: Vec::new(),
            word: String::new(),
            word_state: WordState::NotStarted,
            single_quoted_len: 0,
            literal: Vec::new(),
            ops: Vec::new(),
            op_end: usize::MAX,
            waiting: Wait::No,
            substitutions: 0,
            pending: Vec::new(),
            bodies: Vec::new(),
            piped: false,
            reading: Substitutions::Split,
            found: Vec::new(),
            arithmetic: 0,
            scan_substitutions_from: command.len(),
            last_heredoc: command
                .rfind("<<")
                .map_or(usize::MAX, |at| command.len() - at),
            arithmetic_until: usize::MAX,
            unterminated: HashSet::new(),
        }
    }

    fn finish(mut self) -> Vec<Item> {
        self.end_command();
        add_scripts(&mut self.commands, self.bodies);
        self.commands
    }

    fn peek(&self) -> Option<char> {
        self.rest.chars().next()
    }

    fn next(&mut self) -> Option<char> {
        let c = self.peek()?;
        self.skip_bytes(c.len_utf8());
        Some(c)
    }

    fn skip_bytes(&mut self, bytes: usize) {
        self.rest = self.rest.get(bytes..).unwrap_or("");
    }

    /// Keeps what single quotes already put in a word under way.
    fn start_word(&mut self) {
        if self.word_state == WordState::NotStarted {
            self.word_state = WordState::Started;
        }
    }

    fn read(&mut self, c: char) {
        if c == '#' && self.word_state == WordState::NotStarted {
            self.comment();
            return;
        }
        if self.reading == Substitutions::Whole && self.take_substitution(c, false) {
            return;
        }
        let next = self.peek();
        heredoc::track_arithmetic(&mut self.arithmetic, c, next);
        match c {
            '<' if self.peek() == Some('<') => self.double_less(),
            '\'' => self.single_quoted(),
            '"' => self.double_quoted(),
            // A continued line carries on as if the two were one.
            '\\' if next == Some('\n') => self.skip_bytes(1),
            '\\' => {
                self.start_word();
                if let Some(n) = self.next() {
                    self.word.push(n);
                }
            }
            // `<(…)` and `>(…)` are arguments, not redirects.
            '<' | '>' if next != Some('(') => self.operator(c),
            ';' | '\n' | '|' | '&' => self.separator(c),
            '(' if self.word.ends_with(['$', '<', '>']) => {
                self.substitutions += 1;
                self.word.push(c);
            }
            ')' if self.substitutions > 0 => {
                self.substitutions -= 1;
                // It may open a word of its own, on the line after the substitution's last.
                self.start_word();
                self.word.push(c);
            }
            // A subshell: the commands inside run like any other, in a copy of the directory.
            '(' => {
                self.end_command();
                self.commands.push(Item::Open);
            }
            ')' => {
                self.end_command();
                self.commands.push(Item::Close);
            }
            c if c.is_whitespace() => self.end_word(),
            c => {
                self.start_word();
                self.word.push(c);
            }
        }
    }

    /// Skips to the end of the line. In a one-line `` `ls # list` `` the comment ends at the
    /// backtick, which is then the only one left on the line without a partner.
    fn comment(&mut self) {
        let line = self.rest.split('\n').next().unwrap_or_default();
        let end = match line.find('`') {
            // Taken whole, a backtick substitution never reaches this.
            Some(at)
                if self.reading == Substitutions::Split && line.matches('`').count() % 2 == 1 =>
            {
                at
            }
            _ => line.len(),
        };
        self.skip_bytes(end);
    }

    /// A character of an unquoted redirect operator.
    fn operator(&mut self, c: char) {
        self.start_word();
        if self.word.len() != self.op_end {
            self.ops.push(self.word.len());
        }
        self.word.push(c);
        self.op_end = self.word.len();
    }

    fn end_word(&mut self) {
        if self.word_state == WordState::NotStarted {
            return;
        }
        let found = self.redirects.len();
        let waited = std::mem::replace(&mut self.waiting, Wait::No);
        let writes = match waited {
            Wait::File => !self.word.starts_with('&'),
            Wait::Dup => !is_descriptor(unclosed(&self.word)),
            Wait::Both => true,
            Wait::No | Wait::Input | Wait::Operand => false,
        };
        if self.ops.is_empty() {
            if writes && self.word != "/dev/null" {
                self.redirects.push(self.word.clone());
            }
            if matches!(waited, Wait::Input | Wait::Both) {
                self.inputs.push(self.word.clone());
            }
        }
        // `2>x` starts with its operator; the descriptor's digits belong to it.
        let starts_with_operator = self
            .ops
            .first()
            .is_some_and(|&at| self.word[..at].bytes().all(|b| b.is_ascii_digit()));
        self.redirect_words
            .push(waited != Wait::No || starts_with_operator);
        self.waiting = word_redirects(&self.word, &self.ops, &mut self.redirects, &mut self.inputs);
        // Escaped, so a target that only looks like a substitution is not judged as one.
        if self.word_state == WordState::QuotedSubstitution {
            for target in &mut self.redirects[found..] {
                *target = target.replace("$(", "\\$(").replace('`', "\\`");
            }
        }
        self.ops.clear();
        self.op_end = usize::MAX;
        let single_quoted = std::mem::take(&mut self.single_quoted_len);
        self.literal.push(single_quoted == self.word.len());
        self.words.push(std::mem::take(&mut self.word));
        self.word_state = WordState::NotStarted;
    }

    fn end_command(&mut self) {
        self.end_word();
        self.waiting = Wait::No;
        // A heredoc with no words of its own, as after `(bash)`, still takes a place, so the
        // next command is not taken for its reader.
        let heredoc_alone = self
            .pending
            .last()
            .is_some_and(|p| p.at == self.commands.len());
        if !self.words.is_empty() || heredoc_alone {
            self.commands.push(Item::Cmd(Parsed {
                words: std::mem::take(&mut self.words),
                redirects: std::mem::take(&mut self.redirects),
                inputs: std::mem::take(&mut self.inputs),
                redirect_words: std::mem::take(&mut self.redirect_words),
                piped: std::mem::take(&mut self.piped),
                literal: std::mem::take(&mut self.literal),
                substitutions: std::mem::take(&mut self.found),
            }));
        }
    }

    /// What follows a `<<`: a here-string, a heredoc, or neither.
    fn double_less(&mut self) {
        self.next();
        if self.peek() == Some('<') {
            self.next();
            self.start_word();
            self.ops.push(self.word.len());
            self.word.push_str("<<<");
            self.op_end = self.word.len();
            return;
        }
        let found = heredoc::opening(self.rest).filter(|_| self.arithmetic == 0);
        let Some((heredoc, len)) = found else {
            self.start_word();
            self.word.push_str("<<");
            return;
        };
        // `2<<EOF`: the digits name a descriptor, not an argument.
        if self.word_state != WordState::NotStarted
            && self.ops.is_empty()
            && self.word.bytes().all(|b| b.is_ascii_digit())
        {
            self.word.clear();
            self.single_quoted_len = 0;
            self.word_state = WordState::NotStarted;
        }
        self.end_word();
        self.pending.push(Redirected {
            heredoc,
            at: self.commands.len(),
        });
        self.skip_bytes(len);
    }

    /// `;` `\n` `|` `&`, unless it belongs to a redirect operator.
    fn separator(&mut self, c: char) {
        // `>&2` and `2>&1` redirect; `&>` redirects both streams; only a standalone
        // `&` or `&&` separates.
        if c == '&' && self.word.ends_with(['>', '<']) {
            self.word.push(c);
            return;
        }
        // `>|` forces the redirect past noclobber; the `|` is part of the operator.
        if c == '|' && self.op_end == self.word.len() {
            self.word.push(c);
            return;
        }
        if c == '&' && self.peek() == Some('>') {
            self.end_word();
            self.start_word();
            self.ops.push(self.word.len());
            self.word.push(c);
            self.op_end = self.word.len();
            return;
        }
        let doubled = matches!(c, '|' | '&') && self.peek() == Some(c);
        // The `&` of `|&` backgrounds nothing.
        if doubled || (c == '|' && self.peek() == Some('&')) {
            self.next();
        }
        self.end_command();
        self.piped |= c == '|' && !doubled;
        let follows = matches!(self.commands.last(), Some(Item::Cmd(_) | Item::Close));
        // Inside a substitution it separates none of the shell's own commands.
        if follows && self.substitutions == 0 {
            self.commands.push(Item::Separator(match c {
                _ if doubled => Separator::AndOr,
                '|' => Separator::Pipe,
                '&' => Separator::Background,
                _ => Separator::Next,
            }));
        }
        if c == '\n' {
            self.read_bodies();
        }
    }

    /// The bodies of the pending heredocs. An unterminated one is left to be read as commands.
    fn read_bodies(&mut self) {
        for next in std::mem::take(&mut self.pending) {
            let in_substitution = self.substitutions > 0;
            let key = (
                next.heredoc.delimiter.clone(),
                next.heredoc.strip_tabs,
                in_substitution,
            );
            if self.unterminated.contains(&key) {
                break;
            }
            let Some((body, len)) = heredoc::body(self.rest, &next.heredoc, in_substitution) else {
                self.unterminated.insert(key);
                break;
            };
            self.skip_bytes(len);
            self.bodies.push((next, body));
        }
    }
}
