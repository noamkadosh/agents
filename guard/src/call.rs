use std::cell::OnceCell;
use std::path::PathBuf;

use serde::Deserialize;
use serde_json::Value;

use crate::normalise::{self, Segment};

#[derive(Deserialize)]
struct Raw {
    tool_name: String,
    #[serde(default)]
    tool_input: Value,
    #[serde(default)]
    cwd: Option<PathBuf>,
    #[serde(default)]
    agent_type: Option<String>,
    #[serde(default)]
    session_id: Option<String>,
    #[serde(default)]
    agent_id: Option<String>,
}

/// One tool call as the hook sees it.
pub struct Call {
    pub tool_name: String,
    pub tool_input: Value,
    pub cwd: PathBuf,
    pub agent_type: Option<String>,
    pub session_id: Option<String>,
    /// Set only when a subagent or teammate made the call.
    pub agent_id: Option<String>,
    segments: OnceCell<Vec<Segment>>,
    repo_segments: OnceCell<Vec<Segment>>,
}

impl Call {
    pub fn parse(json: &str) -> Result<Self, serde_json::Error> {
        let raw: Raw = serde_json::from_str(json)?;
        Ok(Self {
            session_id: raw.session_id,
            agent_id: raw.agent_id,
            ..Self::new(raw.tool_name, raw.tool_input, raw.cwd, raw.agent_type)
        })
    }

    pub fn new(
        tool_name: String,
        tool_input: Value,
        cwd: Option<PathBuf>,
        agent_type: Option<String>,
    ) -> Self {
        let cwd = cwd
            .or_else(|| std::env::current_dir().ok())
            .unwrap_or_else(|| PathBuf::from("/"));
        Self {
            tool_name,
            tool_input,
            cwd,
            agent_type,
            session_id: None,
            agent_id: None,
            segments: OnceCell::new(),
            repo_segments: OnceCell::new(),
        }
    }

    pub fn input_str(&self, key: &str) -> Option<&str> {
        self.tool_input.get(key).and_then(Value::as_str)
    }

    /// The Bash command, normalised; empty for any other tool.
    pub fn segments(&self) -> &[Segment] {
        self.segments.get_or_init(|| {
            if self.tool_name == "Bash" {
                normalise::segments(self.input_str("command").unwrap_or(""), &self.cwd)
            } else {
                Vec::new()
            }
        })
    }

    /// The Bash command with what its substitutions run, as the rules that judge them see it.
    pub fn repo_segments(&self) -> &[Segment] {
        self.repo_segments.get_or_init(|| {
            if self.tool_name == "Bash" {
                normalise::repo_segments(self.input_str("command").unwrap_or(""), &self.cwd)
            } else {
                Vec::new()
            }
        })
    }

    /// What the log records as the thing acted on.
    pub fn subject(&self) -> String {
        for key in ["command", "file_path", "pattern", "path"] {
            if let Some(v) = self.input_str(key) {
                return v.to_string();
            }
        }
        if self.tool_name.starts_with("mcp__serena__") {
            if let Some(v) = self.input_str("relative_path") {
                return v.to_string();
            }
        }
        self.tool_name.clone()
    }
}
