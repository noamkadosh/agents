//! The guard runs beside everything else on the machine, so no input may make it use much memory.
//! macOS refuses `ulimit -v`, so Linux only.
#![cfg(target_os = "linux")]
#![expect(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    reason = "integration-test helpers sit outside #[test] fns, so clippy treats them as production; a failed setup should fail the test"
)]
#[path = "common/unique.rs"]
mod unique;

use serde_json::{json, Value};
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};
use unique::unique;

/// Whether the guard judges `command` within 256 MB. An aborted allocation fails it, so the cap
/// also keeps a regression here from taking the machine down.
fn fits(name: &str, command: &str) -> bool {
    let dir = std::env::temp_dir().join(format!("agent-guard-memory-{}-{name}", unique()));
    std::fs::create_dir_all(dir.join(".git")).unwrap();
    std::fs::create_dir_all(dir.join(".claude")).unwrap();
    // Any rule makes the guard list what the substitutions run.
    let rule =
        "[[rule]]\npattern = '^never$'\nafter_wrappers = true\ndecision = 'ask'\nreason = 'x'\n";
    std::fs::write(dir.join(".claude/agent-guard.toml"), rule).unwrap();
    let mut guard = Command::new("sh")
        .args([
            "-c",
            "ulimit -v 262144 && ulimit -c 0 && exec \"$0\" pre-tool-use",
        ])
        .arg(env!("CARGO_BIN_EXE_agent-guard"))
        .env("XDG_STATE_HOME", &dir)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .unwrap();
    let event = json!({"tool_name": "Bash", "cwd": dir, "tool_input": {"command": command}});
    let sent = guard
        .stdin
        .take()
        .unwrap()
        .write_all(event.to_string().as_bytes());
    let out = guard.wait_with_output().unwrap();
    std::fs::remove_dir_all(&dir).unwrap();
    // The guard's own cap ends it with success too, so its refusal has to fail the row.
    let capped = String::from_utf8_lossy(&out.stdout).contains("memory-limit");
    sent.is_ok() && out.status.success() && !capped
}

#[test]
fn repeated_shapes_do_not_multiply_memory() {
    let times = |unit: &str| unit.repeat(48_000 / unit.len());
    let names = |unit: &str| {
        (0..48_000 / (unit.len() + 3))
            .map(|n| unit.replace('N', &n.to_string()))
            .collect::<String>()
    };
    let long = "a".repeat(4_000);
    for (name, command) in [
        ("groups", times("{ ")),
        ("subshells", times("{ ( ")),
        ("assigned", times("x=$(a);")),
        ("growing", times("x=$x$(a);")),
        ("doubling", format!("x=aa;{}", times("x=$x$x;"))),
        ("copied", format!("x={long};{}", names("xN=$x;"))),
        ("names", names("xN=1;echo $(c);")),
        ("substituted", times("$(a) `b` <(c) ")),
        ("grouped", times("{ x=$(a); ")),
        ("deeper", format!("x={long};{}", times("cd $x;"))),
        ("long-dir", format!("cd /{long};{}", times("( a;"))),
        ("wrapped", times("ssh h sudo nix -c ")),
        ("remote-scripts", times("ssh h 'a;b';")),
    ] {
        assert!(fits(name, &command), "{name}");
    }
}

fn scratch(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("agent-guard-memory-{}-{name}", unique()));
    std::fs::create_dir_all(dir.join(".git")).unwrap();
    dir
}

/// What `agent-guard <hook>` prints for `event`. Fails unless it takes the whole event and exits 0
/// in time. The 1 GB outer cap protects the machine and leaves the guard's own cap to act first.
fn run(hook: &str, event: &Value, state: &Path) -> String {
    let mut guard = Command::new("sh")
        .args([
            "-c",
            "ulimit -v 1048576 && ulimit -c 0 && exec \"$0\" \"$1\"",
        ])
        .arg(env!("CARGO_BIN_EXE_agent-guard"))
        .arg(hook)
        .env("XDG_STATE_HOME", state)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    let mut stdin = guard.stdin.take().unwrap();
    let event = event.to_string();
    let sender = std::thread::spawn(move || stdin.write_all(event.as_bytes()));
    let deadline = Instant::now() + Duration::from_secs(120);
    let status = loop {
        if let Some(status) = guard.try_wait().unwrap() {
            break status;
        }
        if Instant::now() >= deadline {
            guard.kill().unwrap();
            panic!("{hook} hung");
        }
        std::thread::sleep(Duration::from_millis(20));
    };
    let (mut out, mut err) = (String::new(), String::new());
    guard.stdout.unwrap().read_to_string(&mut out).unwrap();
    guard.stderr.unwrap().read_to_string(&mut err).unwrap();
    assert!(status.success(), "{hook}: {status} {err}");
    sender
        .join()
        .unwrap()
        .expect("the guard takes the whole event");
    out
}

fn log(state: &Path) -> Vec<Value> {
    std::fs::read_to_string(state.join("agent-guard/blocks.jsonl"))
        .unwrap()
        .lines()
        .map(|line| serde_json::from_str(line).unwrap())
        .collect()
}

fn bash(dir: &Path, megabytes: usize) -> Value {
    json!({
        "tool_name": "Bash",
        "cwd": dir,
        "session_id": "s1",
        "tool_input": {"command": "a".repeat(megabytes * 1_000_000)},
    })
}

fn assert_refused(printed: &str) -> String {
    let answer: Value = serde_json::from_str(printed).expect("one decision");
    let output = &answer["hookSpecificOutput"];
    assert_eq!(output["permissionDecision"], "deny");
    let reason = output["permissionDecisionReason"].as_str().unwrap();
    for part in [
        "256 MB",
        "Split the command",
        "script file",
        "smaller parts",
    ] {
        assert!(reason.contains(part), "{reason}");
    }
    assert!(!reason.contains("in another form"), "{reason}");
    let (_, id) = reason
        .split_once("[agent-guard memory-limit: block ")
        .unwrap();
    id.split(';').next().unwrap().to_string()
}

/// 100 MB is over the limit once parsed and judged, 220 MB already while it is being read.
#[test]
fn a_call_too_large_to_judge_is_refused_and_logged() {
    for (megabytes, session) in [(100, json!("s1")), (220, Value::Null)] {
        let dir = scratch("refused");
        let id = assert_refused(&run("pre-tool-use", &bash(&dir, megabytes), &dir));
        let log = log(&dir);
        assert_eq!(log.len(), 1, "{log:?}");
        assert_eq!(log[0]["id"], id.as_str());
        assert_eq!(log[0]["rule"], "memory-limit");
        assert_eq!(log[0]["decision"], "deny");
        assert_eq!(log[0]["session_id"], session, "{megabytes}");
        std::fs::remove_dir_all(dir).unwrap();
    }
}

#[test]
fn a_call_is_refused_when_the_log_cannot_be_written() {
    let dir = scratch("unwritable");
    std::fs::create_dir_all(dir.join("agent-guard/blocks.jsonl")).unwrap();
    assert_refused(&run("pre-tool-use", &bash(&dir, 220), &dir));
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn the_checks_after_an_edit_and_at_a_finish_allow_and_warn() {
    let dir = scratch("allowed");
    let edit = json!({
        "tool_name": "Write",
        "cwd": dir,
        "tool_input": {"file_path": dir.join("f"), "content": "a".repeat(220_000_000)},
    });
    // Sparse, so it takes no disk.
    let transcript = dir.join("transcript.jsonl");
    std::fs::File::create(&transcript)
        .unwrap()
        .set_len(300_000_000)
        .unwrap();
    let finish = json!({"cwd": dir, "agent_transcript_path": transcript});
    for (hook, event) in [("post-tool-use", edit), ("subagent-stop", finish)] {
        let state = dir.join(hook);
        assert_eq!(run(hook, &event, &state), "", "{hook}");
        let log = log(&state);
        assert_eq!(log.len(), 1, "{log:?}");
        assert_eq!(log[0]["kind"], "warn");
        assert_eq!(log[0]["code"], "memory-limit");
        assert!(log[0]["message"].as_str().unwrap().contains(hook));
    }
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn reading_the_log_has_no_cap() {
    let dir = scratch("report");
    std::fs::create_dir_all(dir.join("agent-guard")).unwrap();
    std::fs::File::create(dir.join("agent-guard/blocks.jsonl"))
        .unwrap()
        .set_len(300_000_000)
        .unwrap();
    assert_eq!(run("report", &json!(null), &dir), "no blocks logged\n");
    std::fs::remove_dir_all(dir).unwrap();
}
