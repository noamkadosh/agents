//! The days with no saved brief, asked of the dashboard at `$BRIEF_API_URL`.

use super::Row;
use crate::{http, time};
use serde_json::Value;
/// How many days one row names.
const NAMED: usize = 7;

/// One row naming every day from the window's start to yesterday that has no brief.
pub fn missed(base: Option<&str>, since: i64) -> Result<Option<Row>, String> {
    let base = base.ok_or("BRIEF_API_URL is not set")?;
    let base = base.trim_end_matches('/');
    let saved: Value = serde_json::from_str(&http::get(base, "/api/briefs")?)
        .map_err(|e| format!("{base} sent no JSON: {e}"))?;
    let saved: Vec<&str> = saved
        .as_array()
        .ok_or_else(|| format!("{base} sent no list of briefs"))?
        .iter()
        .filter_map(|brief| brief["date"].as_str())
        .collect();
    let missing: Vec<String> = time::days_before_today(since)?
        .into_iter()
        .filter(|day| !saved.contains(&day.as_str()))
        .collect();
    if missing.is_empty() {
        return Ok(None);
    }
    let mut days = missing
        .iter()
        .take(NAMED)
        .map(String::as_str)
        .collect::<Vec<_>>()
        .join(", ");
    if missing.len() > NAMED {
        days += &format!(", +{} more", missing.len() - NAMED);
    }
    Ok(Some(Row {
        kind: "missed-brief",
        what: format!("No saved brief for {days}"),
        action: "Open that day's daily-brief session to see why it did not save".to_owned(),
    }))
}
