//! A desktop notification of how an update went, through a `notify-send`.

use std::process::Command;

const LIMIT: usize = 200;

/// `Ok` is last week's numbers and `Err` why the run failed. A notification that cannot be shown
/// is only logged, so that the run keeps its own result.
pub fn send(program: &str, outcome: Result<&str, &str>) {
    let (urgency, summary, body) = match outcome {
        Ok(numbers) => (None, "PR scorecard", numbers),
        Err(reason) => (Some("--urgency=critical"), "PR scorecard failed", reason),
    };
    let body = plain(body);
    // Logged too, so the journal has it when the notification is missed.
    eprintln!("notification: {summary}: {body}");
    let sent = Command::new(program)
        .arg("--app-name=agent-log")
        .args(urgency)
        .args(["--", summary, &body])
        .status();
    match sent {
        Ok(status) if status.success() => {}
        Ok(status) => eprintln!("notification not shown: {program}: {status}"),
        Err(e) => eprintln!("notification not shown: {program}: {e}"),
    }
}

/// One bounded line, without tokens and without what a notification server reads as markup or
/// `notify-send` as an escape.
fn plain(text: &str) -> String {
    let words: Vec<String> = crate::redact(text)
        .split(|c: char| c.is_whitespace() || c.is_control())
        .filter(|word| !word.is_empty())
        .map(|word| {
            word.replace('<', "(")
                .replace('>', ")")
                .replace('&', "+")
                .replace('\\', "/")
        })
        .collect();
    let line = words.join(" ");
    if line.chars().count() <= LIMIT {
        return line;
    }
    let kept: String = line.chars().take(LIMIT - 1).collect();
    format!("{kept}…")
}
