//! Los Angeles time: the zone every window and label is read in.

use jiff::civil::{Date, DateTime};
use jiff::tz::TimeZone;
use jiff::{Span, Timestamp};

const ZONE: &str = "America/Los_Angeles";

fn zone() -> Result<TimeZone, String> {
    TimeZone::get(ZONE).map_err(|e| e.to_string())
}

/// Milliseconds since the epoch for an ISO timestamp. One without an offset is machine-local.
pub fn parse_iso(value: &str) -> Option<i64> {
    if let Ok(timestamp) = value.parse::<Timestamp>() {
        return Some(timestamp.as_millisecond());
    }
    let local = value.parse::<DateTime>().ok()?;
    let zoned = local.to_zoned_datetime(TimeZone::system()).ok()?;
    Some(zoned.timestamp().as_millisecond())
}

pub fn now() -> i64 {
    Timestamp::now().as_millisecond()
}

/// Where the window starts: `yesterday`, a date, `24h`, `3d` or an ISO timestamp.
pub fn since(value: &str) -> Result<i64, String> {
    let now = Timestamp::now();
    if value == "yesterday" {
        let today = civil(now)?;
        return midnight(today.yesterday().map_err(|e| e.to_string())?);
    }
    if let Some(day) = calendar_day(value) {
        return midnight(day);
    }
    relative(value, now.as_millisecond())
        .or_else(|| parse_iso(value))
        .ok_or_else(|| expected(value))
}

/// Midnight Los Angeles time at the start of a `YYYY-MM-DD` date.
pub fn day_start(value: &str) -> Result<i64, String> {
    midnight(calendar_day(value).ok_or_else(|| format!("not a date: {value}"))?)
}

/// The Monday of the Los Angeles week an ISO timestamp falls in.
pub fn week_of(timestamp: &str) -> Result<Date, String> {
    let millis = parse_iso(timestamp).ok_or_else(|| format!("not a timestamp: {timestamp}"))?;
    let at = Timestamp::from_millisecond(millis).map_err(|e| e.to_string())?;
    monday(civil(at)?)
}

/// The Monday of the week holding a `YYYY-MM-DD` date.
pub fn week_containing(value: &str) -> Result<Date, String> {
    let day = calendar_day(value)
        .ok_or_else(|| format!("--week: expected a date (2026-12-14), got {value}"))?;
    monday(day)
}

/// The Monday of the last week that is over.
pub fn last_week() -> Result<Date, String> {
    let today = civil(Timestamp::now())?;
    monday(
        today
            .checked_sub(Span::new().days(7))
            .map_err(|e| e.to_string())?,
    )
}

fn monday(day: Date) -> Result<Date, String> {
    let back = i64::from(day.weekday().to_monday_zero_offset());
    day.checked_sub(Span::new().days(back))
        .map_err(|e| e.to_string())
}

/// Each Los Angeles date from the one holding `since` to yesterday, oldest first.
pub fn days_before_today(since: i64) -> Result<Vec<String>, String> {
    let today = civil(Timestamp::now())?;
    let mut day = civil(Timestamp::from_millisecond(since).map_err(|e| e.to_string())?)?;
    let mut days = Vec::new();
    while day < today {
        days.push(day.to_string());
        day = day.tomorrow().map_err(|e| e.to_string())?;
    }
    Ok(days)
}

/// The Los Angeles date of an instant.
pub fn date(millis: i64) -> Result<String, String> {
    let at = Timestamp::from_millisecond(millis).map_err(|e| e.to_string())?;
    Ok(civil(at)?.to_string())
}

fn civil(at: Timestamp) -> Result<Date, String> {
    Ok(at.to_zoned_datetime(zone()?).date())
}

/// An ISO timestamp in UTC.
pub fn utc(millis: i64) -> Result<String, String> {
    Timestamp::from_millisecond(millis)
        .map(|at| at.to_string())
        .map_err(|e| e.to_string())
}

fn expected(got: &str) -> String {
    format!(
        "--since: expected yesterday, a date (2026-12-10), 24h, 3d or an ISO timestamp, got {got}"
    )
}

pub fn label(millis: i64) -> Result<String, String> {
    let timestamp = Timestamp::from_millisecond(millis).map_err(|e| e.to_string())?;
    Ok(timestamp
        .to_zoned_datetime(zone()?)
        .strftime("%Y-%m-%d %H:%M")
        .to_string())
}

fn midnight(day: Date) -> Result<i64, String> {
    let zoned = day.to_zoned_datetime(zone()?).map_err(|e| e.to_string())?;
    Ok(zoned.timestamp().as_millisecond())
}

/// `YYYY-MM-DD`, of a day that exists.
fn calendar_day(value: &str) -> Option<Date> {
    let mut parts = value.split('-');
    let mut part = |width: usize| {
        parts
            .next()
            .filter(|p| p.len() == width && p.bytes().all(|b| b.is_ascii_digit()))?
            .parse::<i16>()
            .ok()
    };
    let (year, month, day) = (part(4)?, part(2)?, part(2)?);
    if parts.next().is_some() {
        return None;
    }
    Date::new(year, i8::try_from(month).ok()?, i8::try_from(day).ok()?).ok()
}

fn relative(value: &str, now: i64) -> Option<i64> {
    let (count, unit) = match value.strip_suffix('h') {
        Some(count) => (count, 3_600_000),
        None => (value.strip_suffix('d')?, 86_400_000),
    };
    if count.is_empty() || !count.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    let span = count.parse::<i64>().ok()?.checked_mul(unit)?;
    now.checked_sub(span)
}
