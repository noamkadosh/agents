//! Which heredoc bodies run, and where among the commands they do. A body runs when the command it
//! is written on, or a later one in that pipeline, may run its input.

use super::lexer::Item;
use super::unwrap::keyword_len;
use super::{heredoc, runners};

/// A heredoc and the place in the command list of the command it was written on.
pub(super) struct Redirected {
    pub heredoc: heredoc::Heredoc,
    pub at: usize,
}

/// Queues what runs of each body right after the command that reads it.
pub(super) fn add_scripts(commands: &mut Vec<Item>, bodies: Vec<(Redirected, String)>) {
    if bodies.is_empty() {
        return;
    }
    let shell_ahead = shell_ahead(commands);
    let queued: Vec<(usize, Vec<String>)> = bodies
        .into_iter()
        .map(|(to, body)| {
            let mut scripts = if to.heredoc.quoted {
                Vec::new()
            } else {
                heredoc::substitutions(&body)
            };
            if shell_ahead.get(to.at) == Some(&true) {
                scripts.insert(0, body);
            }
            ((to.at + 1).min(commands.len()), scripts)
        })
        .collect();
    // Back to front, so the earlier positions stay where they are.
    for (after, scripts) in queued.into_iter().rev() {
        commands.splice(after..after, scripts.into_iter().map(Item::Script));
    }
}

/// A `( … )`, or a loop, conditional or `{ … }`, that the walk back has entered from its end.
struct Compound {
    subshell: bool,
    /// Its output reaches a shell later in the pipeline.
    into_shell: bool,
}

/// For each command, whether it or a later one in its pipeline may run its input. A compound
/// command is one stage of the pipeline around it, and the commands inside have their own. Built
/// from the back, so a long pipeline of heredocs is read once.
fn shell_ahead(commands: &[Item]) -> Vec<bool> {
    let mut ahead = vec![false; commands.len()];
    let mut entered: Vec<Compound> = Vec::new();
    let mut into_shell = false;
    // A `|` in front of a `(` is marked on the first command inside.
    let mut next_piped = false;
    for (n, item) in commands.iter().enumerate().rev() {
        match item {
            Item::Close => entered.push(Compound {
                subshell: true,
                into_shell: std::mem::take(&mut into_shell),
            }),
            Item::Open => {
                let compound = entered.pop_if(|compound| compound.subshell);
                into_shell = next_piped && compound.is_some_and(|compound| compound.into_shell);
            }
            Item::Cmd(cmd) => {
                ahead[n] = into_shell || runners::runs_input(&cmd.words, &cmd.redirect_words);
                // The redirects of a subshell stand between its `)` and the next `|`.
                let of_subshell = n > 0
                    && matches!(commands[n - 1], Item::Close)
                    && cmd.redirect_words.iter().all(|&redirect| redirect);
                if of_subshell {
                    continue;
                }
                next_piped = cmd.piped;
                if closes_block(&cmd.words) {
                    entered.push(Compound {
                        subshell: false,
                        into_shell: std::mem::take(&mut into_shell),
                    });
                    continue;
                }
                let mut outer_into_shell = false;
                for _ in 0..blocks_opened(&cmd.words) {
                    // The `)` of a `case` pattern closes nothing, so it is passed over.
                    while entered.pop_if(|compound| compound.subshell).is_some() {}
                    outer_into_shell = entered.pop().is_some_and(|compound| compound.into_shell);
                }
                into_shell = cmd.piped && (ahead[n] || outer_into_shell);
            }
            Item::Script(_) | Item::Separator(_) => {}
        }
    }
    ahead
}

/// Also at the end of a substitution (`$(for …; done)`), whose `)` stays in the word.
pub(super) fn closes_block(words: &[String]) -> bool {
    words.first().is_some_and(|word| {
        matches!(
            word.trim_end_matches([')', '`']),
            "}" | "done" | "fi" | "esac"
        )
    })
}

/// How many blocks a command opens: with the keywords in front of it (`while if read -r l` opens
/// two), and at the start of a substitution (`n=$(for i in 1 2`).
pub(super) fn blocks_opened(words: &[String]) -> usize {
    let mut opened = 0;
    let mut rest = words;
    while let Some(len) = keyword_len(rest) {
        opened += usize::from(opens_block(&rest[0]));
        rest = &rest[len.min(rest.len())..];
    }
    opened += usize::from(rest.first().is_some_and(|word| opens_block(word)));
    let substituted = words.iter().enumerate().filter(|(n, word)| {
        let own = word.rfind(['(', '`']).map(|at| &word[at + 1..]);
        let after_opening = *n > 0 && words[n - 1].ends_with(['(', '`']);
        own.is_some_and(opens_block) || (after_opening && opens_block(word))
    });
    opened + substituted.count()
}

fn opens_block(word: &str) -> bool {
    matches!(
        word,
        "{" | "while" | "until" | "if" | "for" | "select" | "case"
    )
}
