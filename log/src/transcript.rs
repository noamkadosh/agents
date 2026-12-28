//! Reading a Claude Code transcript. Its text is untrusted data: callers only ever copy it.

use serde_json::Value;
use std::fs::File;
use std::io::{BufRead, BufReader};
use std::path::Path;

/// The transcript's entries in file order; lines that are not a JSON object are left out.
pub fn read(path: &Path) -> std::io::Result<Vec<Value>> {
    let mut entries = Vec::new();
    each_line(path, |line| entries.extend(parse(line)))?;
    Ok(entries)
}

/// One line at a time, so a large transcript is never held whole.
pub fn each_line(path: &Path, mut line: impl FnMut(&str)) -> std::io::Result<()> {
    let mut reader = BufReader::new(File::open(path)?);
    let mut bytes = Vec::new();
    while reader.read_until(b'\n', &mut bytes)? > 0 {
        line(String::from_utf8_lossy(&bytes).trim_end_matches('\n'));
        bytes.clear();
    }
    Ok(())
}

pub fn parse(line: &str) -> Option<Value> {
    let value: Value = serde_json::from_str(line)
        .or_else(|_| serde_json::from_str(&replace_unpaired_surrogates(line)))
        .ok()?;
    value.is_object().then_some(value)
}

/// Claude Code can cut text in the middle of a character, leaving a `\ud83c` escape with no
/// partner. JavaScript reads that; `serde_json` rejects the whole line.
fn replace_unpaired_surrogates(line: &str) -> String {
    let unit = |at: usize| {
        line.get(at..at + 6)
            .and_then(|s| s.strip_prefix("\\u"))
            .and_then(|hex| u16::from_str_radix(hex, 16).ok())
    };
    let mut out = String::with_capacity(line.len());
    let mut copied = 0;
    let mut at = 0;
    while let Some(found) = line.get(at..).and_then(|rest| rest.find('\\')) {
        at += found;
        match unit(at) {
            Some(0xD800..=0xDBFF) if matches!(unit(at + 6), Some(0xDC00..=0xDFFF)) => at += 12,
            Some(0xD800..=0xDFFF) => {
                out.push_str(line.get(copied..at).unwrap_or_default());
                out.push_str("\\ufffd");
                at += 6;
                copied = at;
            }
            // Skips the escaped character too, so `\\ud83c` stays literal text.
            _ => at += 2,
        }
    }
    out.push_str(line.get(copied..).unwrap_or_default());
    out
}

/// JavaScript truthiness, which these records were written to be read with.
pub fn truthy(value: &Value) -> bool {
    match value {
        Value::Null => false,
        Value::Bool(b) => *b,
        Value::Number(n) => n.as_f64() != Some(0.0),
        Value::String(s) => !s.is_empty(),
        Value::Array(_) | Value::Object(_) => true,
    }
}

fn flag(entry: &Value, key: &str) -> bool {
    entry.get(key).is_some_and(truthy)
}

fn text_blocks(blocks: &[Value]) -> Option<String> {
    let text = blocks
        .iter()
        .filter(|b| b["type"] == "text")
        .map(|b| b["text"].as_str().unwrap_or_default())
        .collect::<Vec<_>>()
        .join("\n");
    (!text.is_empty()).then_some(text)
}

/// The text of a message the user really typed. Tool results, meta turns, subagent turns,
/// and peer and task notifications are not the user.
pub fn typed_text(entry: &Value) -> Option<String> {
    if entry["type"] != "user" || flag(entry, "isMeta") || flag(entry, "isSidechain") {
        return None;
    }
    if flag(entry, "turnOrigin") && entry["turnOrigin"] != "human" {
        return None;
    }
    match &entry["message"]["content"] {
        Value::String(text) => (!text.is_empty()).then(|| text.clone()),
        Value::Array(blocks) if !blocks.iter().any(|b| b["type"] == "tool_result") => {
            text_blocks(blocks)
        }
        _ => None,
    }
}

/// The id of a message a person typed, for counting it once. Stricter than [`typed_text`], which
/// the daily brief lists by and which also lets through what Claude Code writes itself: compaction
/// summaries, local command wrappers, interrupts and scripted prompts. None of those is marked as
/// human. A message typed while the agent was working is only an attachment.
pub fn typed_message(entry: &Value) -> Option<&str> {
    if entry["type"] != "attachment" {
        let typed = entry["origin"]["kind"] == "human" && typed_text(entry).is_some();
        return entry["uuid"].as_str().filter(|_| typed);
    }
    let queued = &entry["attachment"];
    let typed = queued["type"] == "queued_command"
        && queued["commandMode"] == "prompt"
        && queued["origin"]["kind"] == "human"
        && !flag(entry, "isMeta")
        && !flag(entry, "isSidechain");
    // The id it keeps should Claude Code also write it as a user entry.
    queued["source_uuid"]
        .as_str()
        .or_else(|| entry["uuid"].as_str())
        .filter(|_| typed)
}

/// The text the main agent wrote in this entry.
pub fn reply_text(entry: &Value) -> Option<String> {
    if entry["type"] != "assistant" || flag(entry, "isSidechain") {
        return None;
    }
    text_blocks(entry["message"]["content"].as_array()?)
}
