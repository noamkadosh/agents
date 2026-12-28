//! Read-only agents may not edit through Serena, in any checkout and on any platform.
//!
//! Serena's reads and edits stay in the session's checkout. Claude Code can start the Serena
//! server in the root checkout while the session works in a linked worktree, and Serena resolves
//! `relative_path` against its own project, which single-project mode fixes to the server
//! process's cwd. The server is found in `/proc`, so without it (macOS) only the read-only refusal applies.
//! A matching project is not enough for an edit: paths into a checkout nested under it are denied
//! too.
use std::collections::HashMap;
use std::path::{Path, PathBuf};

use serde_json::Value;

use super::readonly_bash::is_read_only;
use super::repo::toplevel;
use crate::call::Call;
use crate::verdict::Verdict;

/// Notes, instructions and configuration, which return none of the checkout's code.
const ALLOWED_ANYWHERE: &[&str] = &[
    "write_memory",
    "read_memory",
    "list_memories",
    "delete_memory",
    "rename_memory",
    "edit_memory",
    "onboarding",
    "initial_instructions",
    "serena_info",
    "activate_project",
    "remove_project",
    "get_current_config",
    "open_dashboard",
    "list_queryable_projects",
    "restart_language_server",
];

/// Every tool in neither list, including one a later Serena adds, counts as an edit.
const LOOKUP_TOOLS: &[&str] = &[
    "get_symbols_overview",
    "find_symbol",
    "find_referencing_symbols",
    "find_implementations",
    "find_declaration",
    "get_diagnostics_for_file",
    "get_diagnostics_for_symbol",
    "read_file",
    "list_dir",
    "find_file",
    "search_for_pattern",
    "query_project",
];

pub fn check(call: &Call) -> Option<Verdict> {
    let tool = call.tool_name.strip_prefix("mcp__serena__")?;
    let dry_run = call.tool_input.get("dry_run").and_then(Value::as_bool) == Some(true);
    if ALLOWED_ANYWHERE.contains(&tool) {
        return None;
    }
    let edits = !LOOKUP_TOOLS.contains(&tool) && !(tool == "replace_in_files" && dry_run);
    if edits && is_read_only(call) {
        return Some(Verdict::deny(
            "serena-read-only",
            format!(
                "`{tool}` edits code through Serena, and this agent is read-only. Read with \
                 Serena's lookup tools and report the change back instead of making it."
            ),
        ));
    }
    let session = checkout(&call.cwd)?;
    let servers: Vec<PathBuf> = server_cwds()?
        .iter()
        .map(|cwd| project_root(cwd))
        .collect::<Option<_>>()?;
    let mut matching = servers
        .iter()
        .filter(|server| checkout(server).as_ref() == Some(&session))
        .peekable();
    if matching.peek().is_some() {
        return edits
            .then(|| matching.find_map(|server| leaving_the_checkout(call, server)))
            .flatten();
    }
    let server = servers.first()?.display();
    let session = session.display();
    let (action, change) = if edits {
        ("edit", " Change files with Edit/Write.")
    } else {
        ("read", "")
    };
    Some(deny(format!(
        "Serena's project is {server} but this session works in {session}, so this would {action} \
         the other checkout. Search and read under {session} with `rg`, `ast-grep` and Read.{change}"
    )))
}

fn deny(reason: String) -> Verdict {
    // An MCP call is not something the user can run in a terminal.
    Verdict::deny("serena-checkout", reason).without_user_override()
}

/// Serena walks into linked worktrees under its own project, and stops ignoring them when the
/// edit starts at their directory.
fn leaving_the_checkout(call: &Call, project: &Path) -> Option<Verdict> {
    let relative = call.tool_input.get("relative_path")?.as_str()?;
    let target = project.join(relative);
    // The target may not exist yet.
    let existing = target.ancestors().find_map(|a| a.canonicalize().ok())?;
    let other = toplevel(&existing)?;
    let checkout = toplevel(project)?;
    let here = checkout.display();
    let problem = if other != checkout {
        format!("{relative} is in {}, another checkout", other.display())
    } else if target
        .canonicalize()
        .is_ok_and(|t| t.ends_with(".claude/worktrees"))
    {
        format!("{relative} holds other checkouts")
    } else {
        return None;
    };
    Some(deny(format!(
        "{problem}, and this session works in {here}. Scope the edit to this checkout's own files, \
         or use Edit/Write for that path."
    )))
}

/// The checkout holding `dir`. A subfolder with a Serena project of its own is still in it.
fn checkout(dir: &Path) -> Option<PathBuf> {
    let dir = dir.canonicalize().ok()?;
    toplevel(&dir)
        .map(Path::to_path_buf)
        .or_else(|| project_root(&dir))
}

/// The project Serena would pick for `dir`.
fn project_root(dir: &Path) -> Option<PathBuf> {
    let dir = dir.canonicalize().ok()?;
    dir.ancestors()
        .find(|d| d.join(".git").exists() || d.join(".serena/project.yml").is_file())
        .map(Path::to_path_buf)
}

/// The cwds of the Serena servers belonging to the nearest ancestor of this process that has any.
fn server_cwds() -> Option<Vec<PathBuf>> {
    let mut children: HashMap<u32, Vec<u32>> = HashMap::new();
    for entry in std::fs::read_dir("/proc").ok()?.flatten() {
        let Some(pid) = entry.file_name().to_str().and_then(|n| n.parse().ok()) else {
            continue;
        };
        if let Some(parent) = parent(pid) {
            children.entry(parent).or_default().push(pid);
        }
    }
    // Tests stop the walk at themselves, so that a real Serena above them stays out of it.
    let top = std::env::var("AGENT_GUARD_PROC_TOP")
        .ok()
        .and_then(|v| v.parse::<u32>().ok());
    let mut pid = std::process::id();
    // Never pid 1: its children are orphans from any session.
    while let Some(ancestor) = parent(pid).filter(|p| *p > 1) {
        let servers: Vec<u32> = children
            .get(&ancestor)?
            .iter()
            .copied()
            .filter(|child| is_serena_server(*child))
            .collect();
        if !servers.is_empty() {
            return servers
                .iter()
                .map(|s| std::fs::read_link(format!("/proc/{s}/cwd")).ok())
                .collect();
        }
        if Some(ancestor) == top {
            break;
        }
        pid = ancestor;
    }
    None
}

/// From `status`, not `stat`, whose command name can hold spaces and parentheses.
fn parent(pid: u32) -> Option<u32> {
    let status = std::fs::read(format!("/proc/{pid}/status")).ok()?;
    String::from_utf8_lossy(&status)
        .lines()
        .find_map(|l| l.strip_prefix("PPid:"))?
        .trim()
        .parse()
        .ok()
}

fn is_serena_server(pid: u32) -> bool {
    let Ok(cmdline) = std::fs::read(format!("/proc/{pid}/cmdline")) else {
        return false;
    };
    let args: Vec<&[u8]> = cmdline.split(|b| *b == 0).collect();
    args.iter()
        .any(|a| a.rsplit(|b| *b == b'/').next() == Some(b"serena"))
        && args.contains(&&b"start-mcp-server"[..])
        && args.contains(&&b"--project-from-cwd"[..])
}
