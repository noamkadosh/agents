//! An agent can't approve itself (ADR 15). The planner keeps its records in a database only its
//! server writes, its click endpoints listen on localhost, and `planner import` can bring a plan in
//! with an approval (ADR 20). So writes to that database, removals and HTTP calls are refused, as is
//! the import, and `planner write` is the only way to change a plan. The old plan folders can still
//! be imported, so their records stay protected. Best effort: ADR 5 lists what gets through.
use std::path::{Component, Path, PathBuf};

use crate::call::Call;
use crate::normalise::{
    base_name, behind, expand_vars, join_dir, join_dir_with, short_flag, without_redirects,
    Segment, Vars,
};
use crate::verdict::Verdict;

use super::held_out_read::wild_match;
use super::launchers::launched;
use super::planner_gate::planner_root;
use super::planner_url::{calls_import, planner_port, posts_click, segments_of};

/// The files in the planner's state folder that only its server writes.
const DATABASE: [&str; 4] = [
    "planner.db",
    "planner.db-wal",
    "planner.db-shm",
    "server.lock",
];

/// The files directly in a plan's folder that only the planner writes. `woken-*.json` too.
const RECORDS: [&str; 11] = [
    "plan.json",
    "approval.json",
    "abandoned.json",
    "signal.json",
    "answered.json",
    "lock.db",
    "shipped.json",
    "tracking.json",
    "answers.json",
    "review.json",
    "repo.json",
];
/// The folders in a plan's folder whose every file is such a record.
const RECORD_DIRS: [&str; 5] = [
    "followups",
    "deployments",
    "rounds",
    "gate-rounds",
    "ready-notes",
];

#[derive(Clone, Copy, PartialEq, Eq)]
enum Hit {
    Plan,
    Record,
    Database,
    Import,
}

pub fn check(call: &Call) -> Option<Verdict> {
    let hit = match call.tool_name.as_str() {
        "Write" | "Edit" | "MultiEdit" => {
            let path = join_dir(&call.cwd, call.input_str("file_path")?);
            written(&path, &planner_root()?)
        }
        "Bash" => bash(call.input_str("command")?, &call.cwd, &planner_root()?),
        _ => None,
    }?;
    Some(Verdict::deny(
        "planner-approval",
        match hit {
            Hit::Plan => {
                "A plan is changed only through `planner write <plan-id>` (JSON on stdin), which \
                 checks it against what the user approved. Don't write, move or remove `plan.json` \
                 yourself: `planner show <plan-id>` reads a plan, and a test runs its own \
                 `planner serve` on its own `PLANNER_ROOT`, asked with `PLANNER_PORT` set to that \
                 server's port."
            }
            Hit::Record => {
                "Approving, abandoning, choosing follow-ups and the planner's other clicks are the \
                 user's, so agents don't write, move or remove the planner's records, or call its \
                 click endpoints. Ask the user to click in the planner. Reading is fine, and a test \
                 runs its own `planner serve` on its own `PLANNER_ROOT`, asked with `PLANNER_PORT` \
                 set to that server's port."
            }
            Hit::Database => {
                "`planner.db` holds every plan and approval, and only the planner server writes it \
                 and its lock file, so agents don't write, move or remove them, or open them with \
                 `sqlite3`. Read a plan with `planner show <plan-id>` and change it with \
                 `planner write <plan-id>`. A test runs its own `planner serve` on its own \
                 `PLANNER_ROOT`, asked with `PLANNER_PORT` set to that server's port."
            }
            Hit::Import => {
                "Importing a plan is the user's, since it can bring an approval with it: agents \
                 don't run `planner import <folder>`, or `planner import` without a folder, or call \
                 its route."
            }
        },
    ))
}

fn bash(command: &str, cwd: &Path, root: &Path) -> Option<Hit> {
    let port = planner_port();
    // `planner root` is retired, but an older planner still answers it, and the folders it names are
    // still protected.
    let command = command.replace("$(planner root)", &root.to_string_lossy());
    let segments = segments_of(&command, cwd, &port);
    let loops: Vec<(&str, &[String])> = segments
        .iter()
        .filter_map(|s| match &s.argv[..] {
            [first, name, word, values @ ..] if first == "for" && word == "in" => {
                Some((name.as_str(), values))
            }
            _ => None,
        })
        .collect();
    segments
        .iter()
        .find_map(|seg| judge(seg, root, &port, &loops))
}

fn judge(seg: &Segment, root: &Path, port: &str, loops: &[(&str, &[String])]) -> Option<Hit> {
    if imports(seg) || calls_import(seg, port) {
        return Some(Hit::Import);
    }
    if posts_click(seg, port) {
        return Some(Hit::Record);
    }
    Targets { seg, root, loops }.hit().or_else(|| {
        behind(seg)
            .or_else(|| launched(seg))?
            .iter()
            .find_map(|run| judge(run, root, port, loops))
    })
}

/// `planner import`, also as the server's script run by hand. Listing what was skipped counts too:
/// one rule for the command is harder to get around than one for its argument.
fn imports(seg: &Segment) -> bool {
    let words: Vec<String> = without_redirects(&seg.argv)
        .into_iter()
        .map(|word| expand_vars(word, &seg.dir, &seg.vars))
        .collect();
    let Some((tool, args)) = words.split_first() else {
        return false;
    };
    // Bun finds the script from `--cwd`.
    let cwd = args
        .iter()
        .enumerate()
        .find_map(|(at, arg)| match arg.strip_prefix("--cwd")? {
            "" => args.get(at + 1).map(String::as_str),
            rest => rest.strip_prefix('='),
        });
    let dir = cwd.map_or_else(|| seg.dir.clone(), |cwd| join_dir(&seg.dir, cwd).into());
    let verb = match base_name(tool) {
        "planner" => args.first(),
        // Looked for among all the words: options that take a value, and `bun run`, come before it.
        "node" | "nodejs" | "bun" => args
            .iter()
            .position(|script| {
                let path = join_dir(&dir, script);
                path.ends_with("local/main.ts") && path.to_string_lossy().contains("planner")
            })
            .and_then(|at| args.get(at + 1)),
        _ => None,
    };
    verb.is_some_and(|verb| verb == "import")
}

/// The components of `path` below the planner root, lexically or through symlinks.
fn below(path: &Path, root: &Path) -> Option<Vec<String>> {
    let strip = |path: PathBuf, root: PathBuf| {
        let rest = path.strip_prefix(root).ok()?;
        Some(
            rest.components()
                .map(|c| c.as_os_str().to_string_lossy().into_owned())
                .collect(),
        )
    };
    strip(clean(path), clean(root)).or_else(|| strip(resolved(path), resolved(root)))
}

/// Writing `path` would change one of the planner's records.
fn written(path: &Path, root: &Path) -> Option<Hit> {
    let parts = below(path, root)?;
    if let [file] = &parts[..] {
        return DATABASE.contains(&file.as_str()).then_some(Hit::Database);
    }
    let is_record = match &parts[..] {
        [_, file] => {
            RECORDS.contains(&file.as_str())
                || (file.starts_with("woken-") && file.ends_with(".json"))
        }
        [_, dir, file] => RECORD_DIRS.contains(&dir.as_str()) && file.ends_with(".json"),
        _ => false,
    };
    is_record.then(|| {
        if parts.last().is_some_and(|f| f == "plan.json") {
            Hit::Plan
        } else {
            Hit::Record
        }
    })
}

/// Whether the shell could expand the glob `path` to one of the database's files.
fn may_match_database(path: &Path, root: &Path) -> bool {
    // A `[…]` stands for one character, read here as any.
    let any_in_brackets = |part: &str| {
        let mut out = String::new();
        let mut rest = part;
        while let Some((head, class)) = rest.split_once('[') {
            let Some((_, tail)) = class.split_once(']') else {
                break;
            };
            out.push_str(head);
            out.push('?');
            rest = tail;
        }
        out + rest
    };
    let matches = |glob: PathBuf, file: PathBuf| {
        glob.components().count() == file.components().count()
            && glob.components().zip(file.components()).all(|(g, f)| {
                let glob = any_in_brackets(&g.as_os_str().to_string_lossy());
                wild_match(glob.as_bytes(), f.as_os_str().as_encoded_bytes())
            })
    };
    DATABASE.iter().any(|name| {
        let file = root.join(name);
        matches(clean(path), clean(&file)) || matches(resolved(path), resolved(&file))
    })
}

/// Removing or moving `path` away would take records with it.
fn removed(path: &Path, root: &Path) -> Option<Hit> {
    if clean(root).starts_with(clean(path)) {
        return Some(Hit::Record);
    }
    let parts = below(path, root)?;
    let holds_records = match &parts[..] {
        [_] => true,
        [_, dir] if RECORD_DIRS.contains(&dir.as_str()) => true,
        _ => parts.iter().any(|p| p.contains(['*', '?', '['])),
    };
    written(path, root).or_else(|| holds_records.then_some(Hit::Record))
}

fn clean(path: &Path) -> PathBuf {
    let mut out = PathBuf::new();
    for part in path.components() {
        match part {
            Component::CurDir => {}
            Component::ParentDir => {
                out.pop();
            }
            part => out.push(part),
        }
    }
    out
}

/// `path` with its deepest existing ancestor canonicalized.
fn resolved(path: &Path) -> PathBuf {
    let path = clean(path);
    path.ancestors()
        .find_map(|a| Some(a.canonicalize().ok()?.join(path.strip_prefix(a).ok()?)))
        .unwrap_or(path)
}

/// The words the shell makes of `word`'s `{a,b}` groups, up to a cap.
fn brace_expanded(word: &str) -> Vec<String> {
    let mut words = vec![word.to_string()];
    let mut at = 0;
    while at < words.len() && words.len() < 64 {
        match split_braces(&words[at]) {
            Some(expanded) => drop(words.splice(at..=at, expanded)),
            None => at += 1,
        }
    }
    words
}

/// `word` with its first `{…,…}` group replaced by each choice in turn. `${VAR}` is not one. One
/// pass, since a search from each `{` in turn is quadratic in a long row of them.
fn split_braces(word: &str) -> Option<Vec<String>> {
    // Each open `{` with the commas directly inside it.
    let mut open = Vec::new();
    let mut first: Option<Vec<usize>> = None;
    for (at, c) in word.char_indices() {
        match c {
            '{' => open.push(vec![at]),
            ',' => {
                if let Some(group) = open.last_mut() {
                    group.push(at);
                }
            }
            '}' => {
                let Some(mut group) = open.pop() else {
                    continue;
                };
                let leftmost = first.as_ref().is_none_or(|f| group[0] < f[0]);
                if group.len() > 1 && leftmost && !word[..group[0]].ends_with('$') {
                    group.push(at);
                    first = Some(group);
                }
            }
            _ => {}
        }
    }
    let cuts = first?;
    let (head, tail) = (&word[..cuts[0]], &word[cuts[cuts.len() - 1] + 1..]);
    let choice = |w: &[usize]| format!("{head}{}{tail}", &word[w[0] + 1..w[1]]);
    Some(cuts.windows(2).map(choice).collect())
}

/// Whether a `-name` or `-iname` keeps `find … -delete` off every record. Only one that comes
/// before `-delete` counts, and none under a negation or an "or".
fn spares_records(args: &[&str]) -> bool {
    if args
        .iter()
        .any(|a| matches!(*a, "!" | "-not" | "-o" | "-or" | ","))
    {
        return false;
    }
    let before = args.iter().take_while(|a| **a != "-delete");
    before
        .clone()
        .zip(before.skip(1))
        .any(|(flag, name)| matches!(*flag, "-name" | "-iname") && !names_a_record(name))
}

/// Whether the glob can match a record's file name: one of `RECORDS` or `DATABASE`, or any
/// `*.json`, which the record folders and `woken-` files use. With a wildcard only the literal ending is compared.
fn names_a_record(glob: &str) -> bool {
    let glob = glob.to_ascii_lowercase();
    let wildcards = ['*', '?', '[', ']', '\\'];
    if !glob.contains(wildcards) {
        let glob = glob.as_str();
        return glob.ends_with(".json") || RECORDS.contains(&glob) || DATABASE.contains(&glob);
    }
    let ending = glob.rsplit(wildcards).next().unwrap_or_default();
    [".json", "lock.db"]
        .iter()
        .chain(&DATABASE)
        .any(|record| record.ends_with(ending) || ending.ends_with(record))
}

/// One segment, with what is needed to resolve the paths it names.
struct Targets<'a> {
    seg: &'a Segment,
    root: &'a Path,
    loops: &'a [(&'a str, &'a [String])],
}

impl Targets<'_> {
    /// The paths `word` may name: more than one where it uses a `for` variable.
    fn paths(&self, word: &str) -> Vec<PathBuf> {
        let mut word = word.replace("${PLANNER_ROOT}", "$PLANNER_ROOT");
        // An assignment on the line wins, and an unset one is the real root.
        if self.seg.vars.get("PLANNER_ROOT").is_none() && std::env::var_os("PLANNER_ROOT").is_none()
        {
            word = word.replace("$PLANNER_ROOT", &self.root.to_string_lossy());
        }
        let mut vars: Vec<Vars> = vec![self.seg.vars.clone()];
        for (name, values) in self.loops {
            if word.contains(&format!("${name}")) || word.contains(&format!("${{{name}}}")) {
                vars = values
                    .iter()
                    .map(|value| {
                        let mut vars = self.seg.vars.clone();
                        let value = expand_vars(value, &self.seg.dir, &vars);
                        vars.assign(name, value);
                        vars
                    })
                    .collect();
            }
        }
        vars.iter()
            .map(|vars| join_dir_with(&self.seg.dir, &word, vars))
            .collect()
    }

    fn writes(&self, word: &str) -> Option<Hit> {
        self.paths(word).iter().find_map(|p| written(p, self.root))
    }

    /// `sqlite3` can write any database it is told of: as its argument, in a URI, or inside an
    /// `attach` or `.open`. So every word of its arguments is taken for a path.
    fn opens_database(&self, args: &[&str]) -> Option<Hit> {
        // The shell expands a glob only in a word of its own, which quoted SQL is not.
        let globbed = args
            .iter()
            .filter(|a| a.contains(['*', '?', '[']) && !a.contains(char::is_whitespace))
            .flat_map(|a| self.paths(a))
            .any(|path| may_match_database(&path, self.root));
        if globbed {
            return Some(Hit::Database);
        }
        args.iter()
            .flat_map(|a| a.split(|c: char| c.is_whitespace() || "'\";()=".contains(c)))
            .map(|word| word.strip_prefix("file:").unwrap_or(word))
            .map(|word| word.split('?').next().unwrap_or(word))
            .filter(|word| !word.is_empty())
            .find_map(|word| self.writes(word).filter(|hit| *hit == Hit::Database))
    }

    fn removes(&self, word: &str) -> Option<Hit> {
        self.paths(word).iter().find_map(|p| removed(p, self.root))
    }

    fn hit(&self) -> Option<Hit> {
        let redirected = self
            .seg
            .redirects
            .iter()
            .chain(&self.seg.inherited_redirects);
        if let Some(hit) = redirected.into_iter().find_map(|t| self.writes(t)) {
            return Some(hit);
        }
        let argv = &self.seg.argv;
        let tool = argv.first().map_or("", |w| base_name(w));
        let args: Vec<String> = without_redirects(argv.get(1..).unwrap_or_default())
            .into_iter()
            .flat_map(brace_expanded)
            .collect();
        let args: Vec<&str> = args.iter().map(String::as_str).collect();
        let positional: Vec<&str> = args
            .iter()
            .copied()
            .filter(|a| !a.starts_with('-'))
            .collect();
        let written = || positional.iter().find_map(|t| self.writes(t));
        let in_place = || {
            args.iter()
                .any(|a| a.starts_with("--in-place") || short_flag(a, 'i'))
        };
        match tool {
            "tee" | "sponge" | "touch" | "truncate" | "sd" => written(),
            "sed" | "perl" | "yq" if in_place() => written(),
            "dd" => args
                .iter()
                .filter_map(|a| a.strip_prefix("of="))
                .find_map(|t| self.writes(t)),
            "rm" | "unlink" | "rmdir" | "shred" => positional.iter().find_map(|t| self.removes(t)),
            "find" if args.contains(&"-delete") && !spares_records(&args) => {
                positional.iter().find_map(|t| self.removes(t))
            }
            "cp" | "mv" | "ln" | "install" | "rsync" => self.copies(tool, &args, positional),
            "sqlite3" | "sqlite" => self.opens_database(&args),
            _ => None,
        }
    }

    /// `cp`, `mv` and the like: the destination, the names they create in it, and for `mv` what
    /// they take away.
    fn copies(&self, tool: &str, args: &[&str], mut sources: Vec<&str>) -> Option<Hit> {
        let flagged = args.iter().enumerate().find_map(|(i, a)| {
            a.strip_prefix("--target-directory=").or_else(|| {
                (*a == "--target-directory" || short_flag(a, 't') && tool != "rsync")
                    .then(|| args.get(i + 1).copied())
                    .flatten()
            })
        });
        let dest = match flagged {
            Some(dest) => {
                sources.retain(|s| *s != dest);
                dest
            }
            None => sources.pop()?,
        };
        let taken = (tool == "mv")
            .then(|| sources.iter().find_map(|s| self.removes(s)))
            .flatten();
        taken.or_else(|| self.writes(dest)).or_else(|| {
            sources
                .iter()
                .filter_map(|s| Path::new(s).file_name())
                .find_map(|name| {
                    self.paths(dest)
                        .iter()
                        .find_map(|d| written(&d.join(name), self.root))
                })
        })
    }
}
