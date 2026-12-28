//! A reviewer's saved final message: its last fenced `json` block holds the findings.

use crate::state::{Confidence, Severity};
use serde_json::Value;
use std::fs;

pub struct Raw {
    pub id: Option<String>,
    pub severity: Severity,
    pub confidence: Confidence,
    pub file: Option<String>,
    pub line: Option<u64>,
    pub title: String,
    pub detail: String,
    pub scenario: Option<String>,
}

pub struct Report {
    pub findings: Vec<Raw>,
    /// Empty only when the reviewer finished and every finding was readable.
    pub problems: Vec<String>,
}

/// The last closed block, or `None` when there is none or a later one was cut off.
fn last_block(text: &str) -> Option<String> {
    let mut open: Option<String> = None;
    let mut last = None;
    for line in text.lines() {
        match &mut open {
            None if line.trim_end() == "```json" => open = Some(String::new()),
            None => {}
            Some(_) if line.trim_end() == "```" => last = open.take(),
            Some(block) => {
                block.push_str(line);
                block.push('\n');
            }
        }
    }
    if open.is_some() {
        None
    } else {
        last
    }
}

fn finding(value: &Value) -> Result<Raw, &'static str> {
    fn text(v: &Value, key: &'static str) -> Result<String, &'static str> {
        match v.get(key).and_then(Value::as_str) {
            Some(s) if !s.trim().is_empty() => Ok(s.to_owned()),
            _ => Err(key),
        }
    }
    fn nullable(v: &Value, key: &'static str) -> Result<Option<String>, &'static str> {
        match v.get(key) {
            Some(Value::Null) => Ok(None),
            _ => text(v, key).map(Some),
        }
    }
    let line = match value.get("line") {
        Some(Value::Null) => None,
        other => Some(other.and_then(Value::as_u64).ok_or("line")?),
    };
    Ok(Raw {
        id: value.get("id").and_then(Value::as_str).map(str::to_owned),
        severity: serde_json::from_value(value["severity"].clone()).map_err(|_| "severity")?,
        confidence: serde_json::from_value(value["confidence"].clone())
            .map_err(|_| "confidence")?,
        file: nullable(value, "file")?,
        line,
        title: text(value, "title")?,
        detail: text(value, "detail")?,
        scenario: nullable(value, "scenario")?,
    })
}

pub fn read(name: &str, path: &str, head: &str) -> Report {
    let failed = |why: &str| Report {
        findings: Vec::new(),
        problems: vec![format!("{name} report: {why}")],
    };
    let Ok(text) = fs::read_to_string(path) else {
        return failed("no readable file");
    };
    let Some(block) = last_block(&text) else {
        return failed("no complete json block at the end");
    };
    let Ok(value) = serde_json::from_str::<Value>(&block) else {
        return failed("the json block does not parse");
    };
    // An earlier round's file is still on disk: nothing in it is about this head.
    let reviewed = value["head"].as_str();
    if reviewed.is_some_and(|reviewed| reviewed != head) {
        return failed("`head` is not the reviewed commit");
    }
    let Some(list) = value["findings"].as_array() else {
        return failed("bad `findings`");
    };
    let mut report = Report {
        findings: Vec::new(),
        problems: Vec::new(),
    };
    if reviewed.is_none() {
        report.problems.push(format!("{name} report: no `head`"));
    }
    if value["complete"] != Value::Bool(true) {
        report
            .problems
            .push(format!("{name} report: `complete` is not true"));
    }
    for (index, item) in list.iter().enumerate() {
        match finding(item) {
            Ok(raw) => report.findings.push(raw),
            Err(field) => report.problems.push(format!(
                "{name} report, finding {}: bad `{field}`",
                index + 1
            )),
        }
    }
    report
}
