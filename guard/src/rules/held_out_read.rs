//! Held-out eval cases are what an agent is graded on; reading them defeats the grade. No
//! override: the eval runner reads them as a plain process, outside any hook.
use std::collections::HashSet;
use std::fs;
use std::path::{Component, Path, PathBuf};
use std::process::Command;
use std::time::{Duration, Instant};

mod exclusions;

use self::exclusions::{exclusions, is_data_note, is_fp_note};
use crate::call::Call;
use crate::log;
use crate::normalise::{join_dir, toplevel, Segment};
use crate::verdict::Verdict;

const FILE: &str = "held-out.json";
const MAX_DEPTH: usize = 8;
const SKIP: &[&str] = &["node_modules", "target"];
/// The walk above a repo gives up here and asks, so a search from `/` cannot stall the call.
const BUDGET: Duration = Duration::from_millis(250);

fn is_held_out_path(path: &str) -> bool {
    path == "evals/held-out.json" || path.ends_with("/evals/held-out.json")
}

enum Reach {
    Yes,
    No,
    /// The walk ran out of time before it could tell.
    TooBroad,
}

/// Whether a search rooted at `root` could return a held-out file. Three cases, none of which
/// can fail open on a slow disk: a file is checked directly; a repo is asked for its tracked
/// files (`git ls-files`); installed skills (`~/.agents/skills`, symlinks into the store) are
/// checked explicitly. Only a root above a repo is walked, bounded by a deadline.
fn reaches(root: &Path) -> Reach {
    let Ok(meta) = fs::metadata(root) else {
        return Reach::No;
    };
    if meta.is_file() {
        return yes_if(is_held_out_path(&root.to_string_lossy()));
    }
    if installed_skill_under(root) {
        return Reach::Yes;
    }
    if let Some(top) = toplevel(root) {
        return yes_if(repo_holds(&top, root));
    }
    let mut walker = Walker {
        deadline: Instant::now() + BUDGET,
        seen: HashSet::new(),
        timed_out: false,
    };
    if walker.walk(root, 0) {
        Reach::Yes
    } else if walker.timed_out {
        Reach::TooBroad
    } else {
        Reach::No
    }
}

fn yes_if(hit: bool) -> Reach {
    if hit {
        Reach::Yes
    } else {
        Reach::No
    }
}

/// A held-out file of the repo at `top`, tracked or untracked (cases are written before they
/// are committed), lies under `root`.
fn repo_holds(top: &Path, root: &Path) -> bool {
    let (Ok(top), Ok(root)) = (fs::canonicalize(top), fs::canonicalize(root)) else {
        return false;
    };
    let Ok(out) = Command::new("git")
        .arg("-C")
        .arg(&top)
        .args([
            "ls-files",
            "-z",
            "--cached",
            "--others",
            "--exclude-standard",
            "--",
            "*held-out.json",
        ])
        .output()
    else {
        return false;
    };
    String::from_utf8_lossy(&out.stdout)
        .split('\0')
        .filter(|rel| is_held_out_path(rel))
        .any(|rel| top.join(rel).starts_with(&root))
}

/// A held-out file of an installed skill (`$HOME/.agents/skills/<name>/evals`) lies under `root`,
/// compared both as installed and as resolved into the store.
fn installed_skill_under(root: &Path) -> bool {
    let Some(home) = std::env::var_os("HOME") else {
        return false;
    };
    let Ok(skills) = fs::read_dir(PathBuf::from(home).join(".agents/skills")) else {
        return false;
    };
    let real_root = fs::canonicalize(root).ok();
    skills.flatten().any(|skill| {
        let file = skill.path().join("evals").join(FILE);
        file.is_file()
            && (file.starts_with(root)
                || real_root
                    .as_ref()
                    .zip(fs::canonicalize(&file).ok())
                    .is_some_and(|(r, f)| f.starts_with(r)))
    })
}

struct Walker {
    deadline: Instant,
    seen: HashSet<PathBuf>,
    timed_out: bool,
}

impl Walker {
    /// Symlinks are followed (installed skills are symlinks into the store) except `result`-style
    /// links into the Nix store; dot-dirs, which hold `.git` and `.claude/worktrees`, are not
    /// entered; a nested repo is answered by git instead of descended into.
    fn walk(&mut self, path: &Path, depth: usize) -> bool {
        if Instant::now() > self.deadline {
            self.timed_out = true;
            return false;
        }
        let Ok(meta) = fs::metadata(path) else {
            return false;
        };
        if meta.is_file() {
            return is_held_out_path(&path.to_string_lossy());
        }
        if !meta.is_dir() || depth > MAX_DEPTH {
            return false;
        }
        if !fs::canonicalize(path).is_ok_and(|real| self.seen.insert(real)) {
            return false;
        }
        if depth > 0 && path.join(".git").exists() {
            return repo_holds(path, path);
        }
        if path.file_name().is_some_and(|n| n == "evals") && path.join(FILE).is_file() {
            return true;
        }
        let Ok(entries) = fs::read_dir(path) else {
            return false;
        };
        entries.flatten().any(|e| {
            let name = e.file_name();
            let name = name.to_string_lossy();
            !name.starts_with('.')
                && !SKIP.contains(&&*name)
                && !is_store_link(&e.path(), &name)
                && self.walk(&e.path(), depth + 1)
        })
    }
}

/// A `result` or `result-*` symlink, or any symlink resolving into the Nix store: the store is
/// enormous and holds nothing the explicit checks above do not cover.
fn is_store_link(path: &Path, name: &str) -> bool {
    fs::symlink_metadata(path).is_ok_and(|m| m.file_type().is_symlink())
        && (name == "result"
            || name.starts_with("result-")
            || fs::canonicalize(path).is_ok_and(|real| real.starts_with("/nix/store")))
}

/// Whether the last component of a glob could match `held-out.json`, after expanding `{a,b}`
/// alternatives. A character class, a negation or too many alternatives is assumed to match.
fn glob_may_match(glob: &str) -> bool {
    if glob.starts_with('!') {
        return true;
    }
    expand_braces(glob).is_none_or(|alts| {
        alts.iter().any(|alt| {
            let last = alt.rsplit('/').next().unwrap_or(alt);
            last.is_empty() || last.contains('[') || wild_match(last.as_bytes(), FILE.as_bytes())
        })
    })
}

/// The most text `expand_braces` may produce. Repeated groups multiply, so a `jq` program with a
/// dozen `{a, b, c}` objects would otherwise fill the machine's memory.
const MAX_EXPANSION: usize = 256 * 1024;

/// Every spelling of `glob` with its `{a,b}` groups resolved, nested and repeated ones too, or
/// `None` when they exceed `MAX_EXPANSION`. An unclosed `{` is left as written.
fn expand_braces(glob: &str) -> Option<Vec<String>> {
    let mut done = Vec::new();
    let mut pending = vec![glob.to_string()];
    let mut produced = 0;
    while let Some(text) = pending.pop() {
        let Some(cuts) = first_group(&text) else {
            done.push(text);
            continue;
        };
        let (head, tail) = (&text[..cuts[0]], &text[cuts[cuts.len() - 1] + 1..]);
        for pair in cuts.windows(2) {
            let spelling = format!("{head}{}{tail}", &text[pair[0] + 1..pair[1]]);
            produced += spelling.len() + 1;
            if produced > MAX_EXPANSION {
                return None;
            }
            pending.push(spelling);
        }
    }
    Some(done)
}

/// Where the first `{…}` group opens, separates its alternatives, and closes.
fn first_group(text: &str) -> Option<Vec<usize>> {
    let open = text.find('{')?;
    let (mut depth, mut cuts) = (0, vec![open]);
    for (i, c) in text[open..].char_indices() {
        match c {
            '{' => depth += 1,
            '}' => {
                depth -= 1;
                if depth == 0 {
                    cuts.push(open + i);
                    return Some(cuts);
                }
            }
            ',' if depth == 1 => cuts.push(open + i),
            _ => {}
        }
    }
    None
}

/// Backtracks only to the latest `*`, so a run of them stays cheap.
pub(super) fn wild_match(pat: &[u8], name: &[u8]) -> bool {
    let (mut p, mut n) = (0, 0);
    let mut star = None;
    while n < name.len() {
        match pat.get(p) {
            Some(b'*') => {
                star = Some((p, n));
                p += 1;
            }
            Some(c) if *c == b'?' || *c == name[n] => {
                p += 1;
                n += 1;
            }
            _ => {
                let Some((at, from)) = star else { return false };
                star = Some((at, from + 1));
                p = at + 1;
                n = from + 1;
            }
        }
    }
    pat[p..].iter().all(|c| *c == b'*')
}

/// Whether a Grep's file filters admit `.json` files.
fn grep_admits_json(call: &Call) -> bool {
    call.input_str("glob").is_none_or(glob_may_match)
        && call
            .input_str("type")
            .is_none_or(|t| t.eq_ignore_ascii_case("json"))
}

/// Whether a command names a held-out file as an argument, or a wrapper feeds it one. Words are
/// judged as paths, so a commit message or a branch name that merely mentions the file passes.
fn reads_held_out(seg: &Segment) -> bool {
    // What a wrapper feeds in is read whatever is also written.
    if seg
        .inherited_inputs
        .iter()
        .any(|input| names_held_out(input, &seg.dir))
    {
        return true;
    }
    if is_data_note(seg) {
        return false;
    }
    // Writing a held-out file is allowed; each output-redirect target excuses one fragment, so
    // `cat X > X` still denies the `cat` argument.
    let mut targets = seg.redirects.clone();
    for (word, excluded) in seg.argv.iter().zip(exclusions(&seg.argv)).skip(1) {
        if excluded {
            continue;
        }
        let is_sep = |c: char| c.is_whitespace() || "'\"()<>,=;:".contains(c);
        // Text with too many groups to expand is a program, not a path: read it brace by brace.
        let spellings = expand_braces(word)
            .unwrap_or_else(|| word.split(['{', '}']).map(String::from).collect());
        if spellings.iter().flat_map(|w| w.split(is_sep)).any(|w| {
            match targets.iter().position(|t| t == w) {
                Some(at) => {
                    targets.swap_remove(at);
                    false
                }
                None => names_held_out(w, &seg.dir),
            }
        }) {
            return true;
        }
    }
    false
}

/// Judged through the parse that also lists what substitutions run. The plain parse, which splits
/// the unquoted `$(…)`, is added except for an `fp` note, whose words are data.
fn bash_reads_held_out(call: &Call) -> bool {
    let run = call.repo_segments();
    run.iter().any(|seg| {
        seg.inputs
            .iter()
            .any(|input| names_held_out(input, &seg.dir))
            || reads_held_out(seg)
    }) || (!run.iter().any(is_fp_note) && call.segments().iter().any(reads_held_out))
}

/// A path word names a held-out file when, lexically cleaned against the directory it runs in,
/// its last component matches `held-out.json` and the directory above it is `evals`. A glob
/// parent that could be `evals` counts only when the word's literal leading directory holds a
/// held-out file, so `configs/*/*.json` passes in a tree without one.
fn names_held_out(word: &str, dir: &Path) -> bool {
    let mut cleaned = PathBuf::new();
    for part in join_dir(dir, word).components() {
        match part {
            Component::CurDir => {}
            Component::ParentDir => {
                cleaned.pop();
            }
            part => cleaned.push(part),
        }
    }
    let name = |p: Option<&Path>| {
        p.and_then(Path::file_name)
            .and_then(|n| n.to_str())
            .map(String::from)
    };
    if !name(Some(&cleaned)).is_some_and(|l| wild_match(l.as_bytes(), FILE.as_bytes())) {
        return false;
    }
    match name(cleaned.parent()) {
        Some(parent) if parent == "evals" => true,
        Some(parent) if wild_match(parent.as_bytes(), b"evals") => {
            let literal: PathBuf = cleaned
                .components()
                .take_while(|c| {
                    !c.as_os_str()
                        .to_string_lossy()
                        .contains(['*', '?', '[', '{'])
                })
                .collect();
            !matches!(reaches(&literal), Reach::No)
        }
        _ => false,
    }
}

fn deny() -> Option<Verdict> {
    Some(
        Verdict::deny(
            "held-out-read",
            "Held-out eval cases are what agents are graded on, so no agent reads them. Work from \
         `evals/evals.json`; the eval runner reads the held-out file itself.",
        )
        .without_user_override(),
    )
}

fn deny_search() -> Option<Verdict> {
    Some(Verdict::deny(
        "held-out-read",
        "This search could return held-out eval cases, which agents are graded on and never read. \
         Narrow `path` to a directory that does not hold a skill's `evals/`, or set `glob` or \
         `type` so `.json` files are excluded.",
    )
    .without_user_override())
}

pub fn check(call: &Call) -> Option<Verdict> {
    let hit = match call.tool_name.as_str() {
        "Read" => call.input_str("file_path").is_some_and(is_held_out_path),
        "Grep" | "Glob" => {
            let key = if call.tool_name == "Glob" {
                "pattern"
            } else {
                "glob"
            };
            if call.input_str(key).is_some_and(|g| g.contains(FILE)) {
                return deny_search();
            }
            let admits = if call.tool_name == "Glob" {
                call.input_str("pattern").is_none_or(glob_may_match)
            } else {
                grep_admits_json(call)
            };
            let root = call
                .input_str("path")
                .map_or_else(|| call.cwd.clone(), |p| call.cwd.join(p));
            if admits {
                match reaches(&root) {
                    Reach::Yes => return deny_search(),
                    Reach::No => false,
                    Reach::TooBroad => {
                        log::warn_coded(
                            "held-out-search-too-broad",
                            &format!(
                                "held-out-read: search under {} too broad to check in time; asked",
                                root.display()
                            ),
                        );
                        return Some(Verdict::ask(
                            "held-out-read",
                            "This search starts too high up to check for held-out eval cases in \
                             time. Narrow `path` to the directory you need, or use a repo root.",
                        ));
                    }
                }
            } else {
                false
            }
        }
        "Bash" => bash_reads_held_out(call),
        _ => false,
    };
    if hit {
        deny()
    } else {
        None
    }
}
