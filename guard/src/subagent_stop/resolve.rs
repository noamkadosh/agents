//! Which live checkouts the writes landed in, and whether any was in a worktree since removed.
use std::cell::LazyCell;
use std::collections::HashSet;
use std::path::{Path, PathBuf};

use crate::normalise::toplevel;
use crate::post_tool_use::is_executable;
use crate::rules::writes::resolve;
use crate::util::git;

use super::collect::{is_mktemp_template, Write, Writes};
use super::{in_temp, nearest_dir};

#[derive(Default)]
pub struct Written {
    pub roots: Vec<PathBuf>,
    pub gone: bool,
}

/// What shows that a missing directory was a worktree.
#[derive(Default)]
struct Evidence {
    worktrees: Vec<PathBuf>,
    /// The directories that hold the repo's other linked worktrees.
    beside: HashSet<PathBuf>,
}

impl Evidence {
    fn of(writes: &Writes, cwd: &Path) -> Self {
        let mut evidence = Self {
            worktrees: writes.worktrees.clone(),
            beside: HashSet::new(),
        };
        let list = git(cwd, &["worktree", "list", "--porcelain"]).unwrap_or_default();
        let mut listed = list
            .lines()
            .filter_map(|line| line.strip_prefix("worktree "))
            .map(|path| resolve(Path::new(path)));
        let main_parent = listed
            .next()
            .and_then(|m| m.parent().map(Path::to_path_buf));
        let temp = resolve(&std::env::temp_dir());
        for worktree in listed {
            // Next to the main checkout, and in the temp directory, sits everything else kept
            // there too.
            let parent = worktree.parent().map(Path::to_path_buf);
            evidence
                .beside
                .extend(parent.filter(|p| Some(p) != main_parent.as_ref() && *p != temp));
            evidence.worktrees.push(worktree);
        }
        evidence
    }

    /// Whether `path` is in a worktree that is no longer there.
    fn removed(&self, path: &Path) -> bool {
        path.ancestors().filter(|a| !a.exists()).any(|missing| {
            self.worktrees.iter().any(|w| w == missing)
                || (!is_mktemp_template(missing)
                    && missing.parent().is_some_and(|p| self.beside.contains(p)))
        })
    }
}

/// The checkouts to gate. Scripts are read only when the other writes show none, and no removed
/// worktree either.
pub fn written(writes: &Writes, cwd: &Path) -> Written {
    let evidence = LazyCell::new(|| Evidence::of(writes, cwd));
    let found = gated(&writes.at, &evidence);
    if found.gone || !found.roots.is_empty() {
        return found;
    }
    gated(&writes.scripts, &evidence)
}

/// The repos with a `bin/check` that `writes` landed in.
fn gated<F: FnOnce() -> Evidence>(writes: &[Write], evidence: &LazyCell<Evidence, F>) -> Written {
    let mut written = Written::default();
    let mut seen = HashSet::new();
    for write in writes {
        if !seen.insert((&write.path, &write.lost_cwd, write.shell_file)) {
            continue;
        }
        if !write.path.exists() && evidence.removed(&resolve(&write.path)) {
            written.gone = true;
        } else {
            let changes_tree = |root: &PathBuf| !(write.shell_file && ignored(root, &write.path));
            written.roots.extend(root_of(write).filter(changes_tree));
        }
    }
    written
        .roots
        .retain(|r| is_executable(&r.join("bin/check")));
    written.roots.sort();
    written.roots.dedup();
    written
}

/// Whether `path` is untracked and ignored, so writing it leaves the tree hash as it was.
/// `check-ignore` does not report a tracked file.
fn ignored(root: &Path, path: &Path) -> bool {
    path.to_str()
        .is_some_and(|p| git(root, &["check-ignore", "-q", "--", p]).is_some())
}

/// The checkout holding the nearest directory that is still there. Without one, a write whose
/// directory is missing went where the call started, unless it was a discarded throwaway repo.
fn root_of(write: &Write) -> Option<PathBuf> {
    nearest_dir(&write.path).and_then(toplevel).or_else(|| {
        let cwd = write.lost_cwd.as_deref()?;
        (!in_temp(&write.path)).then(|| toplevel(cwd))?
    })
}
