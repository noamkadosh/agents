//! The tool calls of a subagent's JSONL transcript.
use std::collections::HashSet;
use std::path::{Path, PathBuf};

use serde_json::Value;

/// One tool use that ran, with the directory it ran in.
pub struct ToolUse {
    pub name: String,
    pub input: Value,
    pub cwd: PathBuf,
}

/// The tool uses of a transcript, without those the guard or the user refused.
pub fn tool_uses(transcript: &str, cwd: &Path) -> Vec<ToolUse> {
    let mut uses = Vec::new();
    let mut refused = HashSet::new();
    for record in transcript
        .lines()
        .filter_map(|line| serde_json::from_str::<Value>(line).ok())
    {
        let Some(blocks) = record["message"]["content"].as_array() else {
            continue;
        };
        for block in blocks {
            match block["type"].as_str() {
                Some("tool_use") => uses.push((id(&block["id"]), tool_use(&record, block, cwd))),
                Some("tool_result") if not_run(&record, block) => {
                    refused.extend(id(&block["tool_use_id"]));
                }
                _ => {}
            }
        }
    }
    uses.into_iter()
        .filter(|(id, _)| !id.as_ref().is_some_and(|id| refused.contains(id)))
        .map(|(_, tool_use)| tool_use)
        .collect()
}

fn id(value: &Value) -> Option<String> {
    value.as_str().map(String::from)
}

fn tool_use(record: &Value, block: &Value, cwd: &Path) -> ToolUse {
    ToolUse {
        name: block["name"].as_str().unwrap_or_default().to_string(),
        input: block["input"].clone(),
        cwd: record["cwd"]
            .as_str()
            .map_or_else(|| cwd.to_path_buf(), PathBuf::from),
    }
}

/// Claude Code marks a refused call with `toolDenialKind`; `interrupted` alone may have run in
/// part. A call rejected as invalid carries only the error tag.
fn not_run(record: &Value, result: &Value) -> bool {
    record["toolDenialKind"]
        .as_str()
        .is_some_and(|kind| kind != "interrupted")
        || result["content"]
            .as_str()
            .is_some_and(|text| text.starts_with("<tool_use_error>"))
}
