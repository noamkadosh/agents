//! Which `cd`s are undone: the shell runs a pipeline member and a background job in subshells.

use std::path::Path;
use std::rc::Rc;

use super::lexer::Separator;

/// Where the running `&&`/`||` list and pipeline member of one block started.
struct Starts {
    list: Rc<Path>,
    member: Rc<Path>,
}

impl Starts {
    fn at(dir: &Rc<Path>) -> Self {
        Self {
            list: Rc::clone(dir),
            member: Rc::clone(dir),
        }
    }
}

/// One `Starts` for each open `{ … }`, loop or conditional, whose own separators do not end
/// the member or list around it.
pub(super) struct Jobs {
    block: Starts,
    around: Vec<Starts>,
}

impl Jobs {
    pub(super) fn new(dir: &Rc<Path>) -> Self {
        Self {
            block: Starts::at(dir),
            around: Vec::new(),
        }
    }

    pub(super) fn open(&mut self, dir: &Rc<Path>) {
        self.around
            .push(std::mem::replace(&mut self.block, Starts::at(dir)));
    }

    pub(super) fn close(&mut self) {
        if let Some(block) = self.around.pop() {
            self.block = block;
        }
    }

    /// Moves `dir` back where `separator` shows that what ran was a subshell.
    pub(super) fn separate(&mut self, separator: Separator, dir: &mut Rc<Path>) {
        match separator {
            // The last member of a pipeline is left to move the shell: agents' Bash runs zsh
            // here, where it does.
            Separator::Pipe => *dir = Rc::clone(&self.block.member),
            Separator::Background => *dir = Rc::clone(&self.block.list),
            Separator::AndOr | Separator::Next => {}
        }
        self.block.member = Rc::clone(dir);
        if matches!(separator, Separator::Background | Separator::Next) {
            self.block.list = Rc::clone(dir);
        }
    }
}
