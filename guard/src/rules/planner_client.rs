//! Asks `planner gate` which unfinished plans may publish (ADR 17). Anything but a whole, valid
//! answer in time is an error. A machine with neither the command nor a plans folder has no plans.
use std::io::Read;
use std::os::unix::fs::PermissionsExt;
use std::os::unix::process::CommandExt;
use std::path::PathBuf;
use std::process::{Child, Command, ExitStatus, Stdio};
use std::sync::mpsc::{self, Receiver};
use std::time::{Duration, Instant};

use serde::{Deserialize, Deserializer};
use serde_json::Value;

use crate::util::kill_group;

/// Claude Code lets the call through when a hook times out (600 s by default), and `planner`
/// itself waits 30 s for its server.
const TIMEOUT: Duration = Duration::from_secs(5);
const ANSWER_BYTES: u64 = 4 << 20;
const SCHEMA: &str = "local-gate.v1";

/// One plan of the answer. Every field is required, a nullable one too.
#[derive(Deserialize)]
pub struct Plan {
    pub id: String,
    pub repo: PathBuf,
    #[serde(deserialize_with = "nullable")]
    pub branch: Option<String>,
    pub stage: String,
    #[serde(deserialize_with = "nullable")]
    pub blocked_from: Option<String>,
    pub gate: bool,
    pub may_publish: bool,
    /// How a part plan differs from what its main plan's approval now says.
    #[serde(default)]
    pub stale: Option<String>,
}

/// Named as a `deserialize_with`, so serde takes a missing field for an error, not for `null`.
fn nullable<'de, D: Deserializer<'de>>(value: D) -> Result<Option<String>, D::Error> {
    Option::deserialize(value)
}

/// An approved part of an unfinished main plan, whose branch every worktree of its repository
/// shares (ADR 21).
#[derive(Deserialize)]
pub struct Part {
    pub main: String,
    pub part: String,
    pub branch: String,
    pub git_common_dir: PathBuf,
    #[serde(deserialize_with = "nullable")]
    pub plan: Option<String>,
    pub may_publish: bool,
    /// Its main plan was abandoned with the part unfinished.
    #[serde(default)]
    pub abandoned: bool,
    /// The same as [`Plan::stale`], of the plan in `plan`.
    #[serde(default)]
    pub stale: Option<String>,
}

#[derive(Default, Deserialize)]
pub struct Answer {
    pub plans: Vec<Plan>,
    /// A planner from before parts sends none.
    #[serde(default)]
    pub parts: Vec<Part>,
}

/// Why the planner could not say, which decides what gets it answering.
pub enum Unanswered {
    /// No `planner` to ask, although there are plans.
    Missing(String),
    Failed(String),
}

/// The plans and parts holding a branch, or why the planner could not say.
pub fn holds() -> Result<Answer, Unanswered> {
    let Some(planner) = installed() else {
        return match super::planner_gate::planner_root().filter(|root| root.is_dir()) {
            Some(root) => Err(Unanswered::Missing(format!(
                "the guard has no `planner` on its PATH, although there are plans in `{}`",
                root.display()
            ))),
            None => Ok(Answer::default()),
        };
    };
    ask(planner)
        .and_then(|answer| parse(&answer))
        .map_err(Unanswered::Failed)
}

fn installed() -> Option<PathBuf> {
    std::env::split_paths(&std::env::var_os("PATH")?)
        // A relative entry would let the checkout pushed from supply its own `planner`.
        .filter(|dir| dir.is_absolute())
        .map(|dir| dir.join("planner"))
        .find(|path| {
            path.metadata()
                .is_ok_and(|m| m.is_file() && m.permissions().mode() & 0o111 != 0)
        })
}

/// The stdout of `planner gate`, within `TIMEOUT` whatever it or its children do with the pipes.
fn ask(planner: PathBuf) -> Result<Vec<u8>, String> {
    let deadline = Instant::now() + TIMEOUT;
    let mut child = Command::new(planner)
        .arg("gate")
        // With it, `planner` refuses to ask the running planner, and no push could be judged.
        .env_remove("PLANNER_ROOT")
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .process_group(0)
        .spawn()
        .map_err(|e| format!("`planner gate` did not start: {e}"))?;
    let stdout = drain(child.stdout.take());
    let stderr = drain(child.stderr.take());
    let answered = wait(&mut child, deadline).and_then(|status| {
        let left = || deadline.saturating_duration_since(Instant::now());
        let out = stdout.recv_timeout(left()).ok()?;
        let err = stderr.recv_timeout(left()).ok()?;
        Some((status, out, err))
    });
    let Some((status, out, err)) = answered else {
        kill_group(&mut child);
        return Err(format!(
            "`planner gate` gave no answer within {} s",
            TIMEOUT.as_secs()
        ));
    };
    if status.success() {
        Ok(out)
    } else {
        Err(format!(
            "`planner gate` failed ({status}): {}",
            said(&String::from_utf8_lossy(&err))
        ))
    }
}

fn wait(child: &mut Child, deadline: Instant) -> Option<ExitStatus> {
    while Instant::now() < deadline {
        if let Some(status) = child.try_wait().ok()? {
            return Some(status);
        }
        std::thread::sleep(Duration::from_millis(5));
    }
    None
}

/// Reads on a thread, so a full pipe never stalls the writer and an open one never stalls us.
fn drain(pipe: Option<impl Read + Send + 'static>) -> Receiver<Vec<u8>> {
    let (send, receive) = mpsc::channel();
    std::thread::spawn(move || {
        let mut bytes = Vec::new();
        if let Some(pipe) = pipe {
            if pipe.take(ANSWER_BYTES).read_to_end(&mut bytes).is_ok() {
                let _ = send.send(bytes);
            }
        }
    });
    receive
}

/// The planner's own line of its stderr, else the first one, cut short.
fn said(stderr: &str) -> String {
    let mut lines = stderr.lines().filter(|l| !l.trim().is_empty());
    let first = lines.clone().next();
    lines
        .find(|l| l.starts_with("planner:"))
        .or(first)
        .unwrap_or("it printed nothing")
        .chars()
        .take(300)
        .collect()
}

fn parse(answer: &[u8]) -> Result<Answer, String> {
    let value: Value = serde_json::from_slice(answer)
        .map_err(|_| "`planner gate` printed what is not JSON".to_string())?;
    if value["schema"] != SCHEMA {
        return Err(format!("`planner gate` did not answer in `{SCHEMA}`"));
    }
    serde_json::from_value(value)
        .map_err(|e| format!("`planner gate` answered without what the guard needs: {e}"))
}
