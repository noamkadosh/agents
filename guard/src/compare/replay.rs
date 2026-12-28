//! Running the builds: replayed calls are judged, never run. The caps on memory, time and workers
//! are the point: an uncapped replay exhausted the machine.
use std::ffi::OsStr;
use std::fs::File;
use std::io::Read;
use std::os::unix::fs::DirBuilderExt;
use std::os::unix::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use serde_json::Value;

use crate::util::kill_group;

const MEMORY_KB: u32 = 512 * 1024;
const TIMEOUT: Duration = Duration::from_secs(5);
/// What stands for an answer a build never gave.
pub const TIMED_OUT: &str = "timeout";
pub const FAILED: &str = "crash";

pub struct Replay {
    /// Old, then new.
    builds: [PathBuf; 2],
    jobs: usize,
    pub inputs: Vec<PathBuf>,
    /// Private, as it holds what came out of transcripts; also the builds' state directory, so
    /// nothing reaches the real block log. Removed on drop.
    pub temp: PathBuf,
}

impl Replay {
    pub fn new(builds: [PathBuf; 2], jobs: usize, inputs: Vec<PathBuf>) -> Result<Self, String> {
        let capped = Command::new("sh")
            .args(["-c", &format!("ulimit -v {MEMORY_KB}")])
            .status();
        if !capped.is_ok_and(|s| s.success()) {
            return Err("cannot cap memory with `ulimit -v` here".into());
        }
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_or(0, |d| d.as_nanos());
        let temp = std::env::temp_dir().join(format!(
            "agent-guard-compare-{}-{nanos}",
            std::process::id()
        ));
        std::fs::DirBuilder::new()
            .mode(0o700)
            .create(&temp)
            .map_err(|e| format!("{}: {e}", temp.display()))?;
        Ok(Self {
            builds,
            jobs,
            inputs,
            temp,
        })
    }

    /// Both sides' answers for each item, over `--jobs` workers. `answer` gets the side and a
    /// path, its worker's own, to put a hook's input and output beside.
    pub fn each<T: Sync>(
        &self,
        items: &[T],
        answer: impl Fn(&T, usize, &Path) -> String + Sync,
    ) -> Vec<[String; 2]> {
        let next = AtomicUsize::new(0);
        let mut judged: Vec<(usize, [String; 2])> = std::thread::scope(|scope| {
            let workers: Vec<_> = (0..self.jobs)
                .map(|worker| {
                    let (next, answer) = (&next, &answer);
                    scope.spawn(move || {
                        let files = self.temp.join(worker.to_string());
                        let mut judged = Vec::new();
                        loop {
                            let i = next.fetch_add(1, Ordering::Relaxed);
                            let Some(item) = items.get(i) else {
                                return judged;
                            };
                            judged.push((i, [0, 1].map(|side| answer(item, side, &files))));
                        }
                    })
                })
                .collect();
            workers
                .into_iter()
                .flat_map(|w| w.join().unwrap_or_default())
                .collect()
        });
        judged.sort_by_key(|(i, _)| *i);
        judged.into_iter().map(|(_, v)| v).collect()
    }

    /// What one build's hook prints for `event`, or [`TIMED_OUT`] or [`FAILED`]. Its stdin and
    /// stdout are files, so neither side can block the other.
    pub fn hook(
        &self,
        side: usize,
        hook: &str,
        event: &Value,
        files: &Path,
        path: Option<&OsStr>,
    ) -> Result<String, String> {
        self.spawn(side, hook, event, files, path)
            .unwrap_or_else(|_| Err(FAILED.into()))
    }

    fn spawn(
        &self,
        side: usize,
        hook: &str,
        event: &Value,
        files: &Path,
        path: Option<&OsStr>,
    ) -> std::io::Result<Result<String, String>> {
        let (stdin, stdout) = (files.with_extension("in"), files.with_extension("out"));
        std::fs::write(&stdin, event.to_string())?;
        let mut command = Command::new("sh");
        command
            .arg("-c")
            .arg(format!(
                "ulimit -v {MEMORY_KB} || exit 125; exec \"$0\" {hook}"
            ))
            .arg(&self.builds[side])
            // The real block log and planner plans stay out of it, and without a key, a key file
            // or a 1Password reference the secret scan of a replayed `git commit` never reaches
            // the network.
            .env("XDG_STATE_HOME", &self.temp)
            .env_remove("PLANNER_ROOT")
            .env_remove("GITGUARDIAN_API_KEY")
            .env_remove("AGENT_GUARD_KEY_FILE")
            .env_remove("AGENT_GUARD_OP_REF")
            .env("AGENT_GUARD_GGSHIELD", "true")
            .env("AGENT_GUARD_OP", "true");
        if let Some(path) = path {
            command.env("PATH", path);
        }
        let mut child = command
            .stdin(File::open(&stdin)?)
            .stdout(File::create(&stdout)?)
            .stderr(Stdio::null())
            .process_group(0)
            .spawn()?;
        let deadline = Instant::now() + TIMEOUT;
        let status = loop {
            if let Some(status) = child.try_wait()? {
                break status;
            }
            if Instant::now() >= deadline {
                // The whole group, so nothing the build started outlives it.
                kill_group(&mut child);
                return Ok(Err(TIMED_OUT.into()));
            }
            std::thread::sleep(Duration::from_millis(2));
        };
        if !status.success() {
            return Ok(Err(FAILED.into()));
        }
        let mut out = String::new();
        File::open(&stdout)?
            .take(1 << 20)
            .read_to_string(&mut out)?;
        Ok(Ok(out))
    }
}

impl Drop for Replay {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.temp);
    }
}
