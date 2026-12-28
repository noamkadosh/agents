//! Where a subagent's tool calls wrote, before any of it is looked up on disk.
use std::path::{Component, Path, PathBuf};

use regex::{Captures, Regex};

use crate::log;
use crate::normalise::{
    base_name, gate_segments, is_mktemp_substitution, join_dir_with, loop_words, toplevel, Segment,
};
use crate::rules::writes::{
    gate_targets, git_write, is_dry_run, landing, resolve, runs_stdin_script, Landing,
};

use super::transcript::ToolUse;
use super::{in_temp, nearest_dir};

/// The most words of a `for` loop that are tried.
const MAX_LOOP_WORDS: usize = 64;

/// A file or directory written to.
pub struct Write {
    pub path: PathBuf,
    /// The call's own directory, when the command's was not there: a failed `cd` leaves the
    /// shell in it.
    pub lost_cwd: Option<PathBuf>,
    /// A file the shell wrote, which is no evidence when git ignores it.
    pub shell_file: bool,
}

#[derive(Default)]
pub struct Writes {
    pub at: Vec<Write>,
    /// Where a script fed to an interpreter ran. It may have written nothing, so it counts only
    /// when `at` shows no gated write.
    pub scripts: Vec<Write>,
    /// The worktrees a `git worktree add` or `remove` named.
    pub worktrees: Vec<PathBuf>,
}

impl Writes {
    fn push(&mut self, path: PathBuf) {
        self.at.push(Write {
            path,
            lost_cwd: None,
            shell_file: false,
        });
    }

    fn push_from(&mut self, path: PathBuf, seg: &Segment, call_cwd: &Path) {
        self.at.push(Write::from(path, seg, call_cwd));
    }
}

impl Write {
    fn from(path: PathBuf, seg: &Segment, call_cwd: &Path) -> Self {
        let lost_cwd = (!seg.dir.is_dir()).then(|| call_cwd.to_path_buf());
        Self {
            path,
            lost_cwd,
            shell_file: false,
        }
    }
}

pub fn collect(uses: &[ToolUse]) -> Writes {
    let mut writes = Writes::default();
    for tool_use in uses {
        let input = |key: &str| tool_use.input[key].as_str();
        match tool_use.name.as_str() {
            "Edit" | "Write" | "MultiEdit" | "NotebookEdit" => {
                for file in ["file_path", "notebook_path"].into_iter().filter_map(input) {
                    writes.push(tool_use.cwd.join(file));
                }
            }
            // Serena's tools carry symbol paths rather than a file the hook can resolve.
            "mcp__serena__replace_symbol_body"
            | "mcp__serena__insert_after_symbol"
            | "mcp__serena__insert_before_symbol"
            | "mcp__serena__rename_symbol"
            | "mcp__serena__replace_content"
            | "mcp__serena__replace_in_files"
            | "mcp__serena__safe_delete_symbol" => writes.push(tool_use.cwd.clone()),
            "Bash" => {
                let command = input("command").unwrap_or_default();
                for seg in segments(command, &tool_use.cwd) {
                    collect_segment(&mut writes, &seg, &tool_use.cwd);
                }
            }
            _ => {}
        }
    }
    writes
}

/// The segments of `command`, parsed once for each word its `for` loops take.
fn segments(command: &str, cwd: &Path) -> Vec<Segment> {
    let command = name_mktemp_dirs(&without_comparisons(command));
    let segments = gate_segments(&command, cwd, 0);
    let loops = segments.iter().filter_map(|seg| loop_words(&seg.argv));
    let Some(passes) = loops.map(|(_, words)| words.len()).max() else {
        return segments;
    };
    if passes > MAX_LOOP_WORDS {
        log::warn_coded(
            "subagent-stop-long-loop",
            "subagent-stop: a `for` loop has too many words; the rest are not checked",
        );
    }
    (0..passes.min(MAX_LOOP_WORDS))
        .flat_map(|pass| gate_segments(&command, cwd, pass))
        .collect()
}

/// `[[ 3 > 2 ]]` and `(( 3 > 2 ))` compare; the parser would read a redirect.
fn without_comparisons(command: &str) -> String {
    match Regex::new(r"\[\[[^\]\n]*\]\]|\$?\(\([^()\n]*\)\)") {
        Ok(comparison) => comparison.replace_all(command, "true").into_owned(),
        Err(e) => {
            log::error(&format!("subagent-stop: bad comparison pattern: {e}"));
            command.to_string()
        }
    }
}

/// `D=$(mktemp -d); cd "$D"` leaves the current directory for one under the temp directory; left
/// as a substitution, the commit that follows would gate the call's own.
fn name_mktemp_dirs(command: &str) -> String {
    let substitution = match Regex::new(r"\$\(mktemp(?:[ \t][^()$`;&|<>\n]*)?\)") {
        Ok(substitution) => substitution,
        Err(e) => {
            log::error(&format!("subagent-stop: bad mktemp pattern: {e}"));
            return command.to_string();
        }
    };
    let named = |found: &Captures| match made_in_temp(&found[0]) {
        Some(made) => made.to_string_lossy().into_owned(),
        None => found[0].to_string(),
    };
    substitution.replace_all(command, named).into_owned()
}

/// What `substitution` makes, when that is under the temp directory. An absolute template there
/// stands for itself, so one inside a repo still counts for that repo.
fn made_in_temp(substitution: &str) -> Option<PathBuf> {
    let mut template = None;
    let mut rest = Vec::new();
    for word in substitution
        .strip_prefix("$(")?
        .strip_suffix(')')?
        .split_whitespace()
    {
        let word = word.trim_matches(['"', '\'']);
        let path = Path::new(word);
        let climbs = path.components().any(|c| c == Component::ParentDir);
        if template.is_none() && in_temp(path) && !climbs {
            template = Some(path.to_path_buf());
        } else {
            rest.push(word);
        }
    }
    is_mktemp_substitution(&format!("$({})", rest.join(" ")))
        .then(|| template.unwrap_or_else(|| std::env::temp_dir().join("agent-guard-mktemp.XXX")))
}

/// Whether `path` holds a `mktemp` template. The name `mktemp` picks is not known, so such a path
/// is never there, which says nothing about what it stands for.
pub fn is_mktemp_template(path: &Path) -> bool {
    path.to_string_lossy().contains("XXX")
}

fn collect_segment(writes: &mut Writes, seg: &Segment, call_cwd: &Path) {
    writes.worktrees.extend(named_worktree(seg));
    // An unexpanded directory names nothing, not a removed one.
    let known = !seg.dir.to_string_lossy().contains(['$', '`']);
    if changes_tree(&seg.argv) {
        if known {
            writes.push_from(seg.dir.to_path_buf(), seg, call_cwd);
        } else {
            unknown_git_write(writes, &seg.dir, call_cwd);
        }
    }
    if known && runs_stdin_script(seg) {
        let script = Write::from(seg.dir.to_path_buf(), seg, call_cwd);
        writes.scripts.push(script);
    }
    for target in gate_targets(seg) {
        match landing(seg, &target) {
            Some(Landing::At(path)) => writes.at.push(Write {
                shell_file: true,
                ..Write::from(path, seg, call_cwd)
            }),
            // The substitution can name anything below what is spelled out before it.
            Some(Landing::Unknown) if known => {
                let path = literal_prefix(&join_dir_with(&seg.dir, &target, &seg.vars));
                writes.push_from(resolve(&path), seg, call_cwd);
            }
            _ => {}
        }
    }
}

fn literal_prefix(path: &Path) -> PathBuf {
    path.components()
        .take_while(|c| !c.as_os_str().to_string_lossy().contains(['$', '`']))
        .collect()
}

/// The commit may have gone anywhere, the call's own directory included. One spelled under the
/// temp directory, such as `/tmp/$NAME`, with no repo above it, is throwaway.
fn unknown_git_write(writes: &mut Writes, dir: &Path, call_cwd: &Path) {
    let prefix = literal_prefix(dir);
    if in_temp(&prefix) && nearest_dir(&prefix).and_then(toplevel).is_none() {
        return;
    }
    log::warn_coded(
        "subagent-stop-unknown-directory",
        "subagent-stop: cannot tell where a git write ran; checking the call's directory",
    );
    writes.push(call_cwd.to_path_buf());
    writes.push(prefix);
}

/// A git write that touches the working tree or its commits; `git worktree add` or `git push`
/// run from the session's tree must not count as work there.
fn changes_tree(argv: &[String]) -> bool {
    argv.first().is_some_and(|w| base_name(w) == "git")
        && !is_dry_run(argv)
        && git_write(argv).is_some_and(|verb| {
            !matches!(&*verb, "branch" | "tag" | "remote" | "worktree" | "push")
        })
}

/// The path a `git worktree add` or `remove` names. One added under a `mktemp` template is left
/// out: it is missing only because its name is not known.
fn named_worktree(seg: &Segment) -> Option<PathBuf> {
    if base_name(seg.argv.first()?) != "git" {
        return None;
    }
    let at = seg.argv.iter().position(|a| a == "worktree")?;
    let verb = seg.argv.get(at + 1)?.as_str();
    if !matches!(verb, "add" | "remove") {
        return None;
    }
    let mut args = seg.argv[at + 2..].iter();
    while let Some(arg) = args.next() {
        if matches!(arg.as_str(), "-b" | "-B" | "--reason") {
            args.next();
        } else if !arg.starts_with('-') {
            let path = resolve(&join_dir_with(&seg.dir, arg, &seg.vars));
            return (verb == "remove" || !is_mktemp_template(&path)).then_some(path);
        }
    }
    None
}
