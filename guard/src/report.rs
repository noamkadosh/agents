//! `agent-guard report`: block counts and false positives (open, fixed) per rule, from the decision log.
use std::collections::{BTreeMap, HashMap, HashSet};

use serde_json::Value;

const RECENT: usize = 10;

pub fn run() {
    print!("{}", render(&crate::log::read_all()));
}

/// Each false-positive block, and whether a `fixed` line for its rule came after the block.
fn false_positives(entries: &[Value]) -> HashMap<&str, bool> {
    // Every block so far: its rule, and whether a fix has come since.
    let mut blocks: HashMap<&str, (&Value, bool)> = HashMap::new();
    let mut marked = HashSet::new();
    for entry in entries {
        if let Some(id) = entry["id"].as_str() {
            blocks.insert(id, (&entry["rule"], false));
        } else if entry["kind"] == "fp" {
            marked.extend(entry["ref"].as_str());
        } else if entry["kind"] == "fixed" {
            for (rule, fixed) in blocks.values_mut() {
                *fixed |= entry["rule"] == **rule;
            }
        }
    }
    marked
        .into_iter()
        .map(|id| (id, blocks.get(id).is_some_and(|(_, fixed)| *fixed)))
        .collect()
}

fn render(entries: &[Value]) -> String {
    let marked = false_positives(entries);
    let blocks: Vec<&Value> = entries.iter().filter(|e| e["id"].is_string()).collect();
    if blocks.is_empty() {
        return "no blocks logged\n".into();
    }

    let mut per_rule: BTreeMap<&str, (usize, usize, usize)> = BTreeMap::new();
    for block in &blocks {
        let row = per_rule
            .entry(block["rule"].as_str().unwrap_or("?"))
            .or_default();
        row.0 += 1;
        match marked.get(block["id"].as_str().unwrap_or_default()) {
            Some(false) => row.1 += 1,
            Some(true) => row.2 += 1,
            None => {}
        }
    }

    let mut out = format!(
        "{:<24} {:>6} {:>7} {:>8} {:>8}\n",
        "rule", "blocks", "open fp", "fixed fp", "fp rate"
    );
    for (rule, (n, open, fixed)) in &per_rule {
        out += &format!(
            "{rule:<24} {n:>6} {open:>7} {fixed:>8} {:>7}%\n",
            (open + fixed) * 100 / n
        );
    }

    out += "\nUnmarked blocks, newest first (agent-guard fp <id> marks a false positive):\n";
    let unmarked = blocks
        .iter()
        .rev()
        .filter(|b| !marked.contains_key(b["id"].as_str().unwrap_or_default()))
        .take(RECENT);
    for block in unmarked {
        let field = |k: &str| block[k].as_str().unwrap_or("-");
        out += &format!(
            "{}  {}  {}  {}: {}\n",
            field("id"),
            field("ts"),
            field("rule"),
            field("tool"),
            field("subject").chars().take(100).collect::<String>()
        );
    }
    out
}
