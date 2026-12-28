//! Where a heredoc starts and ends, and which parts of its body still run. A body is data unless
//! a shell reads it; an unquoted one also runs its `$(…)` and backticks.

/// The delimiter of a `<<` operator.
pub struct Heredoc {
    pub delimiter: String,
    /// `<<-`: leading tabs are stripped from the body and the terminator.
    pub strip_tabs: bool,
    /// Any quoting of the delimiter makes the body literal.
    pub quoted: bool,
}

/// Parses what follows `<<`; returns the heredoc and how many bytes its delimiter took.
pub fn opening(rest: &str) -> Option<(Heredoc, usize)> {
    let strip_tabs = rest.starts_with('-');
    let mut at = usize::from(strip_tabs);
    at += rest[at..].len() - rest[at..].trim_start_matches([' ', '\t']).len();
    let mut delimiter = String::new();
    let mut quoted = false;
    let mut chars = rest[at..].chars();
    while let Some(c) = chars.clone().next() {
        if c.is_whitespace() || ";&|<>()".contains(c) {
            break;
        }
        chars.next();
        at += c.len_utf8();
        match c {
            '\'' | '"' => {
                quoted = true;
                for q in chars.by_ref() {
                    at += q.len_utf8();
                    if q == c {
                        break;
                    }
                    delimiter.push(q);
                }
            }
            '\\' => {
                quoted = true;
                if let Some(n) = chars.next() {
                    at += n.len_utf8();
                    delimiter.push(n);
                }
            }
            c => delimiter.push(c),
        }
    }
    let heredoc = Heredoc {
        delimiter,
        strip_tabs,
        quoted,
    };
    (quoted || !heredoc.delimiter.is_empty()).then_some((heredoc, at))
}

/// The body starting at `rest`, and the bytes up to and including its terminator; `None` when it
/// is never terminated. Inside a `$(…)` the terminator may be followed by the closing `)`.
pub fn body(rest: &str, heredoc: &Heredoc, in_substitution: bool) -> Option<(String, usize)> {
    let mut body = String::new();
    let mut at = 0;
    for line in rest.split_inclusive('\n') {
        let text = line.strip_suffix('\n').unwrap_or(line);
        let text = if heredoc.strip_tabs {
            text.trim_start_matches('\t')
        } else {
            text
        };
        if text == heredoc.delimiter {
            return Some((body, at + line.len()));
        }
        if in_substitution
            && text
                .strip_prefix(&heredoc.delimiter)
                .is_some_and(|after| after.starts_with(')'))
        {
            return Some((body, at + line.find(')')?));
        }
        body.push_str(text);
        body.push('\n');
        at += line.len();
    }
    None
}

/// Follows `(( … ))`, where `<<` is a shift. `depth` counts its open parentheses.
pub fn track_arithmetic(depth: &mut usize, c: char, next: Option<char>) {
    match c {
        '(' if *depth > 0 || next == Some('(') => *depth += 1,
        ')' => *depth = depth.saturating_sub(1),
        _ => {}
    }
}

/// The offset of the last `)` when the text after a `$(` is `(…))`. Otherwise it is a
/// substitution that opens a subshell.
pub fn arithmetic_end(inner: &str) -> Option<usize> {
    let expression = inner.strip_prefix('(')?;
    let end = closing_paren(expression)?;
    expression[end + 1..].starts_with(')').then_some(end + 2)
}

/// The byte offset of the `)` that closes a substitution whose text starts `inner`, skipping
/// quotes, comments and heredoc bodies.
pub fn closing_paren(inner: &str) -> Option<usize> {
    let mut depth = 0usize;
    let mut double = false;
    // Depth of each `$(` opened inside double quotes, which resume when it closes.
    let mut resume = Vec::new();
    let mut pending: Vec<Heredoc> = Vec::new();
    let mut previous = ' ';
    let mut arithmetic = 0;
    let mut at = 0;
    while let Some(c) = inner[at..].chars().next() {
        let rest = &inner[at + c.len_utf8()..];
        at += c.len_utf8();
        match c {
            '\\' => at += rest.chars().next().map_or(0, char::len_utf8),
            '"' => double = !double,
            '(' if double && previous == '$' => {
                track_arithmetic(&mut arithmetic, c, rest.chars().next());
                resume.push(depth);
                depth += 1;
                double = false;
            }
            _ if double => {}
            '\'' => at += rest.find('\'')? + 1,
            '#' if previous.is_whitespace() => at += rest.find('\n').unwrap_or(rest.len()),
            '<' if rest.starts_with("<<") => at += 2,
            '<' if arithmetic == 0 && rest.starts_with('<') => {
                at += 1;
                if let Some((heredoc, len)) = opening(&rest[1..]) {
                    at += len;
                    pending.push(heredoc);
                }
            }
            '\n' => {
                for heredoc in pending.drain(..) {
                    at += body(&inner[at..], &heredoc, true)?.1;
                }
            }
            '(' => {
                track_arithmetic(&mut arithmetic, c, rest.chars().next());
                depth += 1;
            }
            ')' if depth == 0 => return Some(at - 1),
            ')' => {
                track_arithmetic(&mut arithmetic, c, rest.chars().next());
                depth -= 1;
                if resume.last() == Some(&depth) {
                    resume.pop();
                    double = true;
                }
            }
            _ => {}
        }
        previous = c;
    }
    None
}

/// The commands an unquoted body runs: the insides of its `$(…)` and backticks.
pub fn substitutions(body: &str) -> Vec<String> {
    let mut found = Vec::new();
    let mut at = 0;
    while let Some(c) = body[at..].chars().next() {
        let rest = &body[at..];
        if c == '\\' {
            at += 1 + rest[1..].chars().next().map_or(0, char::len_utf8);
        } else if rest
            .strip_prefix("$(")
            .is_some_and(|inner| arithmetic_end(inner).is_some())
        {
            // A substitution nested in the arithmetic is still found.
            at += 3;
        } else if let Some(inner) = rest.strip_prefix("$(") {
            let end = closing_paren(inner).unwrap_or(inner.len());
            found.push(inner[..end].to_string());
            at += 2 + end;
        } else if let Some(inner) = rest.strip_prefix('`') {
            let end = inner.find('`').unwrap_or(inner.len());
            found.push(inner[..end].to_string());
            at += (end + 2).min(rest.len());
        } else {
            at += c.len_utf8();
        }
    }
    found
}
