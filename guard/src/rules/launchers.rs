//! What runs behind a launcher: `nix develop|shell -c`, `nix run …#planner --`, `systemd-run` and
//! `direnv exec`. Only the rule that refuses reads this: `normalise` leaves these words in place,
//! since a launcher runs code of its own that no rule may pass as the command behind it.
use crate::normalise::{base_name, run_by, Segment};

/// The `systemd-run` options whose value may be the next word.
const SYSTEMD_VALUED: [&str; 22] = [
    "-p",
    "--property",
    "-u",
    "--unit",
    "-E",
    "--setenv",
    "-M",
    "--machine",
    "-H",
    "--host",
    "--working-directory",
    "--description",
    "--slice",
    "--uid",
    "--gid",
    "--nice",
    "--service-type",
    "--on-active",
    "--on-boot",
    "--on-calendar",
    "--on-unit-active",
    "--timer-property",
];

/// What `seg` launches, parsed as its own command; `None` when it is no launcher.
pub(super) fn launched(seg: &Segment) -> Option<Vec<Segment>> {
    let words: Vec<&String> = seg.plain_words().collect();
    let (program, args) = words.split_first()?;
    let after = |from: &[&String], wanted: &[&str]| {
        let at = from.iter().position(|w| wanted.contains(&w.as_str()))?;
        Some(from[at + 1..].iter().copied().cloned().collect::<Vec<_>>())
    };
    let run: Vec<String> = match base_name(program) {
        "nix" => {
            let at = args
                .iter()
                .position(|w| matches!(w.as_str(), "develop" | "shell" | "run"))?;
            let rest = &args[at + 1..];
            if args[at].as_str() == "run" {
                let ours = rest
                    .iter()
                    .take_while(|w| w.as_str() != "--")
                    .any(|w| w.ends_with("#planner"));
                let mut run = vec!["planner".to_string()];
                run.extend(after(rest, &["--"]).filter(|_| ours)?);
                run
            } else {
                after(rest, &["-c", "--command"])?
            }
        }
        "systemd-run" => {
            let mut rest = args;
            while let Some((word, tail)) = rest.split_first().filter(|(w, _)| w.starts_with('-')) {
                let valued = SYSTEMD_VALUED.contains(&word.as_str());
                rest = tail.get(usize::from(valued)..).unwrap_or_default();
                if word.as_str() == "--" {
                    break;
                }
            }
            rest.iter().copied().cloned().collect()
        }
        "direnv" if args.first().is_some_and(|w| w.as_str() == "exec") => {
            args.iter().skip(2).copied().cloned().collect()
        }
        _ => return None,
    };
    Some(run_by(seg, &run))
}
