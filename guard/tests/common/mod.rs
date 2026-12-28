use std::io::Write;
use std::process::{Command, Stdio};

use serde_json::Value;

mod fake_planner;
use fake_planner::path_with_fake_planner;
mod unique;
pub use unique::unique;

/// A guard process with its own state directory, which is also its `HOME`.
pub struct Guard {
    state: std::path::PathBuf,
    env: Vec<(String, String)>,
}

pub struct Output {
    pub stdout: String,
    pub stderr: String,
    pub status: i32,
}

impl Output {
    pub fn is_allow(&self) -> bool {
        self.status == 0 && self.stdout.is_empty()
    }

    fn json(&self) -> Value {
        serde_json::from_str(&self.stdout).expect("decision JSON")
    }

    pub fn decision(&self) -> Option<String> {
        if self.stdout.is_empty() {
            return None;
        }
        let out = &self.json()["hookSpecificOutput"];
        assert_eq!(out["hookEventName"], "PreToolUse");
        out["permissionDecision"].as_str().map(String::from)
    }

    pub fn reason(&self) -> String {
        self.json()["hookSpecificOutput"]["permissionDecisionReason"]
            .as_str()
            .unwrap_or_default()
            .to_string()
    }
}

impl Guard {
    pub fn new() -> Self {
        let state = std::env::temp_dir().join(format!("agent-guard-test-{}", unique()));
        std::fs::create_dir_all(&state).unwrap();
        Self {
            state,
            env: Vec::new(),
        }
    }

    /// An extra environment variable for every guard process this instance spawns.
    pub fn with_env(mut self, key: &str, value: &str) -> Self {
        self.env.push((key.into(), value.into()));
        self
    }

    pub fn run(&self, args: &[&str], stdin: &str) -> Output {
        let mut child = Command::new(env!("CARGO_BIN_EXE_agent-guard"))
            .args(args)
            .env("XDG_STATE_HOME", &self.state)
            .env("HOME", &self.state)
            .env("PATH", path_with_fake_planner())
            .env_remove("PLANNER_ROOT")
            // Set in the settings of an agent's own session, where it names the real key.
            .env_remove("AGENT_GUARD_KEY_FILE")
            .env_remove("AGENT_GUARD_OP_REF")
            .envs(self.env.iter().map(|(k, v)| (k, v)))
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .unwrap();
        child
            .stdin
            .take()
            .unwrap()
            .write_all(stdin.as_bytes())
            .unwrap();
        let out = child.wait_with_output().unwrap();
        Output {
            stdout: String::from_utf8(out.stdout).unwrap(),
            stderr: String::from_utf8(out.stderr).unwrap(),
            status: out.status.code().unwrap_or(-1),
        }
    }

    pub fn hook(&self, tool: &str, input: Value, agent_type: Option<&str>) -> Output {
        let mut event = serde_json::json!({
            "tool_name": tool,
            "tool_input": input,
            "cwd": "/tmp",
            "session_id": "s",
        });
        if let Some(agent) = agent_type {
            event["agent_type"] = agent.into();
        }
        self.run(&["pre-tool-use"], &event.to_string())
    }

    pub fn log(&self) -> Vec<Value> {
        std::fs::read_to_string(self.state.join("agent-guard/blocks.jsonl"))
            .unwrap_or_default()
            .lines()
            .map(|l| serde_json::from_str(l).unwrap())
            .collect()
    }
}

impl Drop for Guard {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.state);
    }
}
