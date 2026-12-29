//! Installs go through the lockfile or Nix: one-shot runners need the documented
//! scaffolding exception, and global installs never happen.
use crate::call::Call;
use crate::normalise::{behind, Segment};
use crate::verdict::Verdict;

const JS_MANAGERS: &[&str] = &["npm", "pnpm", "yarn", "bun"];
const INSTALL_VERBS: &[&str] = &["i", "install", "add"];
/// Verbs whose arguments may spell a runner, so nothing after one is the verb.
const SUBCOMMANDS: &[&str] = &[
    "add",
    "ci",
    "create",
    "exec",
    "i",
    "init",
    "install",
    "remove",
    "run",
    "run-script",
    "start",
    "test",
];

fn program(segment: &Segment) -> &str {
    let first = segment.argv.first().map_or("", String::as_str);
    first.rsplit('/').next().unwrap_or(first)
}

fn arg(segment: &Segment, index: usize) -> Option<&str> {
    segment.argv.get(index).map(String::as_str)
}

/// Common options that take no value, so the word after one is the verb.
const SWITCHES: &[&str] = &[
    "-q",
    "-s",
    "-y",
    "--bun",
    "--dry-run",
    "--frozen-lockfile",
    "--hot",
    "--if-present",
    "--ignore-scripts",
    "--json",
    "--long",
    "--offline",
    "--prefer-offline",
    "--quiet",
    "--silent",
    "--verbose",
    "--watch",
    "--workspaces",
    "--yes",
];

/// Whether the verb is one of `runners`. An option in neither `takes_value` nor `SWITCHES` may
/// take a value, so an unknown word after it is passed over.
fn verb_is_one_of(segment: &Segment, takes_value: &[&str], runners: &[&str]) -> bool {
    let mut words = segment.plain_words().skip(1).map(String::as_str);
    let (mut may_be_value, mut after_switch) = (false, false);
    while let Some(word) = words.next() {
        if matches!(word, "-h" | "--help") {
            return false;
        }
        if word.starts_with('-') {
            let listed = takes_value.contains(&word);
            if listed {
                words.next();
            }
            after_switch = SWITCHES.contains(&word) || word.starts_with("--no-");
            may_be_value = !(listed || after_switch || word.contains('='));
            continue;
        }
        if runners.contains(&word) {
            return true;
        }
        let switch_value = after_switch && matches!(word, "true" | "false");
        if !switch_value && (!may_be_value || SUBCOMMANDS.contains(&word)) {
            return false;
        }
        (may_be_value, after_switch) = (false, false);
    }
    false
}

fn is_ephemeral(segment: &Segment) -> bool {
    let (takes_value, runners): (&[&str], &[&str]) = match program(segment) {
        "npx" | "bunx" | "pnpx" => return true,
        "npm" => (
            &[
                "-C",
                "--prefix",
                "-w",
                "--workspace",
                "--registry",
                "--cache",
                "--userconfig",
                "--loglevel",
            ],
            &["exec", "x"],
        ),
        "pnpm" => (
            &[
                "-C",
                "--dir",
                "-F",
                "--filter",
                "--filter-prod",
                "--loglevel",
                "--reporter",
                "--store-dir",
            ],
            &["dlx"],
        ),
        "yarn" => (&["--cwd", "--cache-folder", "--registry"], &["dlx"]),
        "bun" => (
            &["--cwd", "-c", "--config", "--env-file", "-F", "--filter"],
            &["x"],
        ),
        _ => return false,
    };
    verb_is_one_of(segment, takes_value, runners)
}

fn is_global(segment: &Segment) -> bool {
    let program = program(segment);
    if program == "brew" {
        return arg(segment, 1) == Some("install");
    }
    if !JS_MANAGERS.contains(&program) {
        return false;
    }
    if program == "yarn" && arg(segment, 1) == Some("global") {
        return true;
    }
    let installs = segment
        .argv
        .iter()
        .skip(1)
        .any(|a| INSTALL_VERBS.contains(&a.as_str()));
    installs && segment.argv.iter().any(|a| a == "-g" || a == "--global")
}

/// Whether `is` holds for the command, as written or behind `sudo` and redirects.
fn runs(segment: &Segment, is: fn(&Segment) -> bool) -> bool {
    is(segment) || behind(segment).is_some_and(|run| run.iter().any(|s| runs(s, is)))
}

pub fn check(call: &Call) -> Option<Verdict> {
    let segments = call.segments();
    if segments.iter().any(|s| runs(s, is_global)) {
        return Some(Verdict::deny(
            "install-global",
            "Tools are Nix-managed: add the package to home-manager in the homelab repo and \
             rebuild instead of installing it globally.",
        ));
    }
    if segments.iter().any(|s| runs(s, is_ephemeral)) {
        let verdict = Verdict::ask(
            "install-ephemeral",
            "`npx`, `npm exec`, `pnpx`, `pnpm dlx`, `yarn dlx`, `bunx` and `bun x` bypass the \
             lockfile and resolve uncontrolled versions. Scaffold with `npm create` or `npm init`. \
             Otherwise run the project's pinned dependency through `pnpm exec`, `yarn exec` or \
             `pnpm run`, adding it first with `--save-exact` if it is missing.",
        );
        return Some(
            verdict.with_question("Allow it only for scaffolding that `npm create` can't do."),
        );
    }
    None
}
