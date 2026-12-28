//! What `scorecard update` takes from transcripts, over invented sessions.

use crate::program::{pr, record, text, Github, MERGED};
use serde_json::{json, Value};
use std::path::PathBuf;

const REPO: &str = "noamkadosh/homelab";

/// Appends records to a session's transcript, one per line.
fn session(github: &Github, id: &str, lines: &[Value]) -> PathBuf {
    let dir = github.0.join(".claude/projects/project");
    std::fs::create_dir_all(&dir).unwrap();
    let file = dir.join(format!("{id}.jsonl"));
    let mut text = std::fs::read_to_string(&file).unwrap_or_default();
    for line in lines {
        text.push_str(&line.to_string());
        text.push('\n');
    }
    std::fs::write(&file, text).unwrap();
    file
}

fn cwd(github: &Github, folder: &str) -> String {
    github.0.join(folder).to_string_lossy().into_owned()
}

/// A message a person typed in the homelab checkout.
fn said(github: &Github, uuid: &str, at: &str) -> Value {
    json!({
        "type": "user", "uuid": uuid, "timestamp": at, "cwd": cwd(github, "Developer/homelab"),
        "origin": {"kind": "human"}, "turnOrigin": "human",
        "message": {"role": "user", "content": format!("secret words {uuid}")},
    })
}

/// A message typed while the agent was working.
fn queued(github: &Github, uuid: &str, source: &str, at: &str, origin: &str) -> Value {
    json!({
        "type": "attachment", "uuid": uuid, "timestamp": at,
        "cwd": cwd(github, "Developer/homelab"),
        "attachment": {
            "type": "queued_command", "commandMode": "prompt", "prompt": "secret words",
            "source_uuid": source, "origin": {"kind": origin},
        },
    })
}

fn cost(usd: f64, start: u64) -> Value {
    json!({"type": "cost-state", "totalCostUSD": usd, "startTime": start})
}

fn link(repo: &str, number: u64) -> Value {
    json!({"type": "pr-link", "prRepository": repo, "prNumber": number})
}

fn merged(github: &Github, numbers: &[u64]) {
    github.prs(&numbers.iter().map(|n| pr(*n, MERGED)).collect::<Vec<_>>());
}

/// A week's PR list as number, cost and messages.
fn listed(github: &Github) -> Vec<[String; 3]> {
    let out = github.ok(&["show", "--week", "2026-12-17"]);
    out.lines()
        .skip(1)
        .filter(|line| line.starts_with('#'))
        .map(|line| {
            let words: Vec<&str> = line.split_whitespace().collect();
            [words[0], words[7], words[8]].map(str::to_owned)
        })
        .collect()
}

/// The weekly table's Monday, median, total, known cost and typed messages.
fn weekly(github: &Github) -> Vec<Vec<String>> {
    github
        .rows(&["show"])
        .into_iter()
        .filter(|row| row[0].starts_with("20"))
        .map(|row| {
            let mut kept = vec![row[0].clone()];
            kept.extend_from_slice(&row[8..]);
            kept
        })
        .collect()
}

#[test]
fn a_pr_costs_the_highest_total_of_each_of_its_sessions() {
    let github = Github::new();
    merged(&github, &[1, 2]);
    session(
        &github,
        "a",
        &[cost(3.0, 1), link(REPO, 1), cost(5.0, 1), cost(4.0, 1)],
    );
    session(&github, "b", &[link(REPO, 1), link(REPO, 1), cost(0.5, 2)]);
    session(&github, "c", &[link(REPO, 2)]);

    let saved = github.update();

    assert_eq!(record(&saved, 1)["cost_micros"], 5_500_000);
    assert_eq!(record(&saved, 1)["estimate"], false);
    assert_eq!(record(&saved, 2)["cost_micros"], Value::Null);
    assert_eq!(
        listed(&github),
        [["#1", "$5.50", "0.0"], ["#2", "-", "0.0"]]
    );
    assert_eq!(
        weekly(&github),
        [["2026-12-14", "$5.50", "$5.50", "1", "0"]]
    );
}

#[test]
fn a_session_with_several_prs_is_split_evenly_and_marked_across_repos() {
    let github = Github::new();
    merged(&github, &[1, 2, 3, 4]);
    session(
        &github,
        "a",
        &[cost(8.0, 1), link(REPO, 1), link(REPO, 2), link("o/r", 1)],
    );
    session(&github, "a", &[link("o/r", 2)]);
    session(&github, "b", &[cost(10.0, 2), link(REPO, 3)]);
    let typed = [
        said(&github, "m1", MERGED),
        said(&github, "m2", MERGED),
        link(REPO, 3),
        link(REPO, 4),
    ];
    session(&github, "c", &typed);
    session(&github, "c", &[cost(1.0, 3)]);

    github.update();

    assert_eq!(
        listed(&github),
        [
            ["#1", "~$2.00", "~0.0"],
            ["#2", "~$2.00", "~0.0"],
            ["#3", "~$10.50", "~1.0"],
            ["#4", "~$0.50", "~1.0"],
        ]
    );
    // Four known costs: the median is halfway between the middle two.
    assert_eq!(
        weekly(&github),
        [["2026-12-14", "$2.00", "$15.00", "4", "2"]]
    );
    assert!(github.ok(&["show"]).contains("Est. total"));
    assert!(github
        .ok(&["show", "--week", "2026-12-17"])
        .contains("~ marks an estimate"));
}

/// What Claude Code writes in a fork, naming each session it was forked from.
fn forked_from(parent: &str) -> Value {
    json!({"type": "derived-from", "v": 1, "sessions": [
        {"type": "claude_code_session", "id": parent, "via": "fork"},
    ]})
}

#[test]
fn a_fork_adds_what_it_spent_beyond_a_parent_that_stopped_there() {
    let github = Github::new();
    merged(&github, &[1, 2, 3]);
    session(&github, "parent", &[cost(10.0, 7), link(REPO, 1)]);
    // The copy carries the parent's start, running total and messages.
    let child = [forked_from("parent"), cost(16.0, 7), link(REPO, 2)];
    session(&github, "child", &child);
    // An unlinked ancestor's spend stays with the fork that reached a PR.
    session(&github, "early", &[cost(2.0, 8)]);
    session(&github, "later", &[cost(9.0, 8), link(REPO, 3)]);
    session(&github, "parent", &[said(&github, "m1", MERGED)]);
    session(&github, "child", &[said(&github, "m1", MERGED)]);

    github.update();

    assert_eq!(
        listed(&github),
        [
            ["#1", "$10.00", "1.0"],
            ["#2", "~$6.00", "~0.0"],
            ["#3", "$9.00", "0.0"],
        ]
    );
    assert_eq!(weekly(&github)[0][4], "1");
}

#[test]
fn a_parent_that_went_on_past_the_fork_keeps_its_total_and_messages() {
    let github = Github::new();
    merged(&github, &[1, 2]);
    session(&github, "parent", &[cost(20.0, 7), link(REPO, 1)]);
    session(&github, "parent", &[said(&github, "m1", MERGED)]);
    // Forked at $10 and ended at $12. No record says $10, so the fork's $2 reads as nothing.
    let child = [forked_from("parent"), cost(12.0, 7), link(REPO, 2)];
    session(&github, "child", &child);
    session(&github, "child", &[said(&github, "m1", MERGED)]);

    github.update();

    assert_eq!(
        listed(&github),
        [["#1", "$20.00", "1.0"], ["#2", "~$0.00", "~0.0"]]
    );
}

#[test]
fn forks_of_an_unlinked_parent_count_its_spend_once() {
    let github = Github::new();
    merged(&github, &[1, 2, 3]);
    session(&github, "parent", &[cost(10.0, 7)]);
    session(&github, "parent", &[said(&github, "m1", MERGED)]);
    for (id, usd, pr) in [("one", 14.0, 1), ("two", 16.0, 2)] {
        let fork = [forked_from("parent"), cost(usd, 7), link(REPO, pr)];
        session(&github, id, &fork);
        session(&github, id, &[said(&github, "m1", MERGED)]);
    }
    // Started in the same millisecond by another process: not a fork, so nothing of it is taken.
    session(&github, "beside", &[cost(3.0, 9)]);
    session(&github, "linked", &[cost(5.0, 9), link(REPO, 3)]);

    let saved = github.update();

    assert_eq!(
        listed(&github),
        [
            ["#1", "~$14.00", "~1.0"],
            ["#2", "~$6.00", "~0.0"],
            ["#3", "$5.00", "0.0"],
        ]
    );
    assert!(saved["sessions"].get("beside").is_none());
}

#[test]
fn a_fork_takes_no_more_from_an_unlinked_parent_than_its_own_total() {
    let github = Github::new();
    merged(&github, &[1]);
    // Forked at $10, went on to $30.
    session(&github, "parent", &[cost(30.0, 7)]);
    let child = [forked_from("parent"), cost(14.0, 7), link(REPO, 1)];
    session(&github, "child", &child);

    github.update();

    assert_eq!(listed(&github), [["#1", "~$14.00", "~0.0"]]);
}

#[test]
fn a_fork_of_a_fork_goes_by_the_one_it_was_made_from() {
    let github = Github::new();
    merged(&github, &[1, 2, 3]);
    session(&github, "first", &[cost(30.0, 7), link(REPO, 1)]);
    let second = [forked_from("first"), cost(15.0, 7), link(REPO, 2)];
    session(&github, "second", &second);
    let third = [forked_from("first"), forked_from("second")];
    session(&github, "third", &third);
    session(&github, "third", &[cost(20.0, 7), link(REPO, 3)]);

    github.update();

    assert_eq!(
        listed(&github),
        [
            ["#1", "$30.00", "0.0"],
            ["#2", "~$0.00", "~0.0"],
            ["#3", "~$5.00", "~0.0"],
        ]
    );
}

#[test]
fn a_parent_is_an_estimate_when_its_own_cost_was_guessed() {
    let github = Github::new();
    merged(&github, &[1, 2, 3]);
    session(&github, "a", &[cost(10.0, 7), link(REPO, 1)]);
    session(&github, "b", &[cost(20.0, 7), link(REPO, 2)]);
    let fork = [forked_from("b"), cost(25.0, 7), link(REPO, 3)];
    session(&github, "c", &fork);

    github.update();

    assert_eq!(
        listed(&github),
        [
            ["#1", "~$10.00", "~0.0"],
            ["#2", "~$10.00", "~0.0"],
            ["#3", "~$5.00", "~0.0"],
        ]
    );
}

#[test]
fn a_fork_whose_parent_is_gone_is_an_estimate() {
    let github = Github::new();
    merged(&github, &[1, 2, 3]);
    for (id, usd, pr) in [("one", 14.0, 1), ("two", 16.0, 2)] {
        let fork = [forked_from("gone"), cost(usd, 7), link(REPO, pr)];
        session(&github, id, &fork);
    }
    let alone = [forked_from("gone too"), cost(9.0, 8), link(REPO, 3)];
    session(&github, "alone", &alone);

    github.update();

    assert_eq!(
        listed(&github),
        [
            ["#1", "~$14.00", "~0.0"],
            ["#2", "~$2.00", "~0.0"],
            ["#3", "~$9.00", "~0.0"],
        ]
    );
}

#[test]
fn a_parent_saved_before_its_transcript_went_is_still_subtracted() {
    let github = Github::new();
    merged(&github, &[1]);
    let parent = session(&github, "parent", &[cost(10.0, 7)]);
    session(&github, "one", &[forked_from("parent"), cost(14.0, 7)]);
    github.update();
    std::fs::remove_file(parent).unwrap();
    session(&github, "one", &[link(REPO, 1)]);
    session(
        &github,
        "two",
        &[forked_from("parent"), cost(16.0, 7), link(REPO, 1)],
    );

    github.update();

    assert_eq!(listed(&github), [["#1", "~$20.00", "~0.0"]]);
}

#[test]
fn sessions_that_share_a_start_without_naming_each_other_are_all_estimates() {
    let github = Github::new();
    merged(&github, &[1, 2]);
    // As forks made before Claude Code recorded what they were forked from.
    session(&github, "a", &[cost(10.0, 7), link(REPO, 1)]);
    session(&github, "b", &[cost(16.0, 7), link(REPO, 2)]);
    session(&github, "a", &[said(&github, "m1", MERGED)]);
    session(&github, "b", &[said(&github, "m1", MERGED)]);

    github.update();

    assert_eq!(
        listed(&github),
        [["#1", "~$10.00", "~1.0"], ["#2", "~$6.00", "~0.0"]]
    );
}

#[test]
fn later_runs_add_sessions_cost_links_and_messages() {
    let github = Github::new();
    merged(&github, &[1, 2]);
    session(&github, "a", &[cost(4.0, 1), link(REPO, 1)]);
    github.update();

    session(
        &github,
        "a",
        &[cost(6.0, 1), link(REPO, 2), said(&github, "m1", MERGED)],
    );
    session(&github, "b", &[cost(1.0, 2), link(REPO, 1)]);
    github.update();

    assert_eq!(
        listed(&github),
        [["#1", "~$4.00", "~0.5"], ["#2", "~$3.00", "~0.5"]]
    );
}

#[test]
fn a_deleted_transcript_keeps_its_cost_and_messages() {
    let github = Github::new();
    merged(&github, &[1]);
    let file = session(
        &github,
        "a",
        &[cost(4.0, 1), link(REPO, 1), said(&github, "m1", MERGED)],
    );
    github.update();
    let before = std::fs::read(github.file()).unwrap();

    std::fs::remove_file(&file).unwrap();
    github.ok(&["update"]);

    assert_eq!(std::fs::read(github.file()).unwrap(), before);
    // A rewritten transcript with a lower total does not lower it either.
    session(&github, "a", &[cost(1.0, 1), link(REPO, 1)]);
    github.ok(&["update"]);
    assert_eq!(std::fs::read(github.file()).unwrap(), before);
}

#[test]
fn counts_each_typed_message_once_and_saves_no_text() {
    let github = Github::new();
    merged(&github, &[1]);
    let at = "2026-12-17T20:00:00Z";
    let wrapped = |uuid: &str, content: Value, extra: Value| {
        let mut entry = said(&github, uuid, at);
        entry["message"]["content"] = content;
        for (key, value) in extra.as_object().unwrap() {
            entry[key] = value.clone();
        }
        entry
    };
    // What Claude Code writes on its own behalf carries no human origin.
    let none = |uuid: &str, content: &str| {
        wrapped(
            uuid,
            json!(content),
            json!({"origin": null, "turnOrigin": null}),
        )
    };
    session(
        &github,
        "a",
        &[
            link(REPO, 1),
            said(&github, "typed", at),
            said(&github, "typed", at),
            // A slash command with the person's own words.
            wrapped(
                "slash",
                json!("<command-message>x</command-message><command-args>y</command-args>"),
                json!({}),
            ),
            queued(&github, "q1", "while-working", at, "human"),
            queued(&github, "q2", "typed", at, "human"),
            queued(&github, "q3", "peer", at, "peer"),
            queued(&github, "q4", "notice", at, "task-notification"),
            wrapped(
                "tool",
                json!([{"type": "tool_result", "content": "ok"}]),
                json!({}),
            ),
            wrapped(
                "task",
                json!("done"),
                json!({"origin": {"kind": "task-notification"}, "turnOrigin": null}),
            ),
            wrapped("side", json!("sub"), json!({"isSidechain": true})),
            wrapped("meta", json!("meta"), json!({"isMeta": true})),
            none("compact", "This session is being continued"),
            none("local", "<command-name>/clear</command-name>"),
            none("interrupt", "[Request interrupted by user]"),
            none("headless", "a script's prompt"),
        ],
    );
    // A resumed copy keeps the uuid.
    session(&github, "b", &[said(&github, "typed", at)]);

    let saved = github.update();

    let mut ids: Vec<&String> = saved["messages"].as_object().unwrap().keys().collect();
    ids.sort();
    assert_eq!(ids, ["slash", "typed", "while-working"]);
    assert_eq!(saved["messages"]["typed"]["at"], at);
    assert_eq!(record(&saved, 1)["messages"], 3.0);
    assert_eq!(weekly(&github)[0][4], "3");
    let file = std::fs::read_to_string(github.file()).unwrap();
    assert!(!file.contains("secret words"), "{file}");
}

#[test]
fn weekly_messages_cover_homelab_sessions_by_the_week_typed() {
    let github = Github::new();
    merged(&github, &[1]);
    let inside = |uuid: &str, folder: &str, at: &str| {
        let mut entry = said(&github, uuid, at);
        entry["cwd"] = json!(cwd(&github, folder));
        entry
    };
    // Sunday 23:59 PST, then Monday 00:00 PST. Before the start: not collected.
    session(
        &github,
        "root",
        &[
            said(&github, "sunday", "2026-12-14T07:59:00Z"),
            said(&github, "monday", "2026-12-14T08:00:00Z"),
            said(&github, "early", "2026-11-24T07:59:00Z"),
        ],
    );
    for (id, folder) in [
        ("tree", "Developer/homelab/.claude/worktrees/w"),
        ("other-tree", "Developer/.worktrees/homelab/feat/x"),
        ("lookalike", "Developer/homelab-old"),
        ("elsewhere", "Developer/gents"),
    ] {
        session(&github, id, &[inside(id, folder, MERGED)]);
    }
    // Started elsewhere and moved in: the whole session is homelab's.
    session(
        &github,
        "moved",
        &[
            inside("before", "scratch", MERGED),
            inside("after", "Developer/homelab", MERGED),
        ],
    );
    // Opened a homelab PR from somewhere else.
    session(
        &github,
        "linked",
        &[inside("far", "Developer/gents", MERGED), link(REPO, 1)],
    );

    github.update();

    assert_eq!(
        weekly(&github),
        [
            vec!["2026-12-07", "-", "-", "0", "1"],
            vec!["2026-12-14", "-", "-", "0", "6"],
        ]
    );
}

#[test]
fn a_failing_github_still_saves_what_the_transcripts_hold() {
    let github = Github::new();
    github.forget("pulls.1");
    session(&github, "a", &[said(&github, "m1", MERGED)]);

    let out = github.run(&["update"]);

    assert_eq!(out.status.code(), Some(1));
    assert!(text(&out.stderr).contains("not collected: GitHub"));
    assert!(github.saved()["messages"]["m1"].is_object());
}

#[test]
fn missing_transcripts_are_named_and_github_is_still_saved() {
    let github = Github::new();
    merged(&github, &[1]);
    std::fs::remove_dir_all(github.0.join(".claude/projects")).unwrap();

    let out = github.run(&["update"]);

    assert_eq!(out.status.code(), Some(1));
    let error = text(&out.stderr);
    assert!(error.contains("not collected: transcripts"), "{error}");
    assert_eq!(record(&github.saved(), 1)["title"], "change 1");
}

#[test]
fn an_unreadable_transcript_is_named_and_the_readable_ones_are_saved() {
    let github = Github::new();
    merged(&github, &[1]);
    session(&github, "a", &[cost(4.0, 1), link(REPO, 1)]);
    // Reading a link to nothing fails whoever runs the test.
    let broken = github.0.join(".claude/projects/project/broken.jsonl");
    std::os::unix::fs::symlink("nowhere", &broken).unwrap();

    let out = github.run(&["update"]);

    assert_eq!(out.status.code(), Some(1));
    let error = text(&out.stderr);
    assert!(error.contains("broken.jsonl"), "{error}");
    assert_eq!(record(&github.saved(), 1)["cost_micros"], 4_000_000);
}

/// A record written from a folder with a branch checked out.
fn on(github: &Github, folder: &str, branch: &str, at: &str) -> Value {
    json!({
        "type": "assistant", "timestamp": at, "cwd": cwd(github, folder), "gitBranch": branch,
        "message": {"role": "assistant", "content": "secret words"},
    })
}

/// A record from a homelab worktree on a branch, well before [`MERGED`].
fn worked(github: &Github, branch: &str) -> Value {
    let tree = "Developer/homelab/.claude/worktrees/w";
    on(github, tree, branch, "2026-12-10T12:00:00Z")
}

#[test]
fn a_session_on_a_prs_branch_counts_without_a_link() {
    let github = Github::new();
    merged(&github, &[1, 2]);
    session(&github, "a", &[worked(&github, "b1"), cost(4.0, 1)]);

    let saved = github.update();

    assert_eq!(record(&saved, 1)["cost_micros"], 4_000_000);
    assert_eq!(record(&saved, 1)["estimate"], false);
    assert_eq!(record(&saved, 2)["cost_micros"], Value::Null);
    let file = std::fs::read_to_string(github.file()).unwrap();
    assert!(!file.contains("secret words"), "{file}");
}

#[test]
fn a_session_that_linked_and_was_on_the_branch_counts_once() {
    let github = Github::new();
    merged(&github, &[1]);
    let lines = [link(REPO, 1), worked(&github, "b1"), cost(4.0, 1)];
    session(&github, "a", &lines);
    session(&github, "a", &[said(&github, "m1", MERGED)]);

    github.update();

    assert_eq!(listed(&github), [["#1", "$4.00", "1.0"]]);
}

#[test]
fn a_reused_branch_name_goes_to_the_pr_of_its_time() {
    let github = Github::new();
    github.prs(
        &[
            (1, "2026-12-03T00:00:00Z"),
            (2, "2026-12-08T00:00:00Z"),
            (3, "2026-12-15T00:00:00Z"),
        ]
        .map(|(number, merged_at)| {
            let mut pull = pr(number, merged_at);
            pull["head"]["ref"] = json!("again");
            pull
        }),
    );
    let at = |time: &str| on(&github, "Developer/homelab", "again", time);
    session(
        &github,
        "first",
        &[at("2026-12-03T00:00:00Z"), cost(1.0, 1)],
    );
    session(
        &github,
        "second",
        &[at("2026-12-03T00:00:01Z"), cost(2.0, 2)],
    );
    // Nothing while the second PR's work was done.
    let around = [at("2026-12-02T00:00:00Z"), at("2026-12-10T00:00:00Z")];
    session(&github, "around", &around);
    session(&github, "around", &[cost(8.0, 3)]);
    // After the last merge.
    session(
        &github,
        "late",
        &[at("2026-12-15T00:00:01Z"), cost(16.0, 4)],
    );

    let saved = github.update();

    let costs = [1, 2, 3].map(|n| record(&saved, n)["cost_micros"].clone());
    assert_eq!(json!(costs), json!([5_000_000, 2_000_000, 4_000_000]));
}

#[test]
fn the_default_branch_and_a_detached_head_never_match() {
    let github = Github::new();
    let pulls = ["main", "HEAD", ""].iter().zip(1..).map(|(head, number)| {
        let mut pull = pr(number, MERGED);
        pull["head"]["ref"] = json!(head);
        pull
    });
    github.prs(&pulls.collect::<Vec<_>>());
    for (id, branch) in [("a", "main"), ("b", "HEAD"), ("c", "")] {
        session(&github, id, &[worked(&github, branch), cost(4.0, 1)]);
    }

    let saved = github.update();

    assert_eq!(saved["sessions"], json!({}));
    for number in 1..=3 {
        assert_eq!(record(&saved, number)["cost_micros"], Value::Null);
    }
}

#[test]
fn a_same_named_branch_outside_homelab_never_matches() {
    let github = Github::new();
    merged(&github, &[1]);
    let at = "2026-12-10T12:00:00Z";
    let other = on(&github, "Developer/gents", "b1", at);
    session(&github, "other", &[other.clone(), cost(4.0, 1)]);
    // Named a homelab path, but the branch was another repo's.
    let mut quoted = other.clone();
    quoted["message"]["content"] = json!(cwd(&github, "Developer/homelab"));
    session(&github, "quoted", &[quoted, cost(2.0, 2)]);
    // A homelab session whose record on the branch was elsewhere.
    let moved = [worked(&github, "planning"), other, cost(8.0, 3)];
    session(&github, "moved", &moved);

    let saved = github.update();

    assert_eq!(record(&saved, 1)["cost_micros"], Value::Null);
    assert_eq!(
        saved["sessions"]
            .as_object()
            .unwrap()
            .keys()
            .collect::<Vec<_>>(),
        ["moved"]
    );
}

#[test]
fn a_pr_merged_after_its_transcript_went_is_still_matched() {
    let github = Github::new();
    let file = session(&github, "a", &[worked(&github, "b1"), cost(4.0, 1)]);
    github.update();
    std::fs::remove_file(file).unwrap();
    merged(&github, &[1]);

    let saved = github.update();

    assert_eq!(record(&saved, 1)["cost_micros"], 4_000_000);
}

#[test]
fn reading_branches_again_leaves_the_file_byte_identical() {
    let github = Github::new();
    merged(&github, &[1]);
    let tree = "Developer/homelab";
    let at = |time: &str| on(&github, tree, "b1", time);
    let lines = [
        at("2026-12-10T12:00:00Z"),
        at("2026-12-10T15:00:00Z"),
        cost(4.0, 1),
    ];
    let file = session(&github, "a", &lines);
    github.update();
    // Fills the gap, so the two spans become one.
    session(
        &github,
        "a",
        &[at("2026-12-10T13:00:00Z"), at("2026-12-10T14:00:00Z")],
    );
    let joined = github.update();
    assert_eq!(
        joined["sessions"]["a"]["branches"]["b1"],
        json!([[1_796_904_000_000_i64, 1_796_914_800_000_i64]])
    );
    let before = std::fs::read(github.file()).unwrap();

    github.ok(&["update"]);

    assert_eq!(std::fs::read(github.file()).unwrap(), before);
    // A shortened transcript takes nothing away, and leaves the order as it was.
    let days = ["11", "12", "13"].map(|day| at(&format!("2026-12-{day}T12:00:00Z")));
    session(&github, "a", &days);
    github.ok(&["update"]);
    let before = std::fs::read(github.file()).unwrap();
    std::fs::write(&file, format!("{}\n{}\n", days[0], days[1])).unwrap();
    github.ok(&["update"]);
    assert_eq!(std::fs::read(github.file()).unwrap(), before);
}

/// A reply that a fork copied, as Claude Code marks it.
fn copied(mut record: Value) -> Value {
    record["requestSessionId"] = json!("parent");
    record
}

/// What a fork of a session that worked on `b1` until 12:00 holds, with its own records after.
fn fork_of_b1(github: &Github, own: &[(&str, &str)], usd: f64) {
    let mut lines = vec![forked_from("parent"), link(REPO, 1)];
    // Only replies are marked, so a copied record around them looks like the fork's own.
    let unmarked = |time: &str| {
        let mut record = on(github, "Developer/homelab", "b1", time);
        record["type"] = json!("system");
        record
    };
    lines.push(unmarked("2026-12-10T11:00:00Z"));
    lines.push(copied(worked(github, "b1")));
    lines.push(unmarked("2026-12-10T12:00:01Z"));
    // Claude Code writes the latest link again now and then, before and after the first reply.
    lines.push(link(REPO, 1));
    lines.extend(own.iter().map(|(branch, time)| {
        let at = format!("2026-12-{time}:00Z");
        on(github, "Developer/homelab", branch, &at)
    }));
    lines.extend([link(REPO, 1), cost(usd, 7)]);
    session(github, "child", &lines);
}

fn parent_on_b1(github: &Github) {
    let lines = [worked(github, "b1"), link(REPO, 1), cost(10.0, 7)];
    session(github, "parent", &lines);
}

#[test]
fn a_fork_that_left_the_branch_adds_nothing_to_its_pr() {
    // At once, after a moment, and long after the parent's last record.
    for own in [
        [("b2", "10T12:01"), ("b2", "10T12:02")],
        [("b1", "10T12:01"), ("b2", "10T12:03")],
        [("b1", "10T12:10"), ("b2", "10T12:11")],
        [("b1", "11T09:00"), ("b2", "11T09:05")],
    ] {
        let github = Github::new();
        merged(&github, &[1, 2]);
        parent_on_b1(&github);
        fork_of_b1(&github, &own, 110.0);

        github.update();

        assert_eq!(
            listed(&github),
            [["#1", "$10.00", "0.0"], ["#2", "~$100.00", "~0.0"]],
            "{own:?}"
        );
    }
}

#[test]
fn a_fork_to_the_default_branch_counts_for_no_pr() {
    let github = Github::new();
    merged(&github, &[1]);
    parent_on_b1(&github);
    session(&github, "parent", &[said(&github, "m1", MERGED)]);
    fork_of_b1(&github, &[("b1", "10T12:10"), ("main", "10T12:11")], 110.0);
    let told = ["m1", "m2"].map(|id| said(&github, id, MERGED));
    session(&github, "child", &told);

    github.update();

    assert_eq!(listed(&github), [["#1", "$10.00", "1.0"]]);
}

#[test]
fn a_fork_that_stayed_on_the_branch_counts() {
    let github = Github::new();
    merged(&github, &[1]);
    parent_on_b1(&github);
    fork_of_b1(&github, &[("b1", "10T12:10"), ("b1", "10T12:20")], 16.0);

    github.update();

    assert_eq!(listed(&github), [["#1", "~$16.00", "~0.0"]]);
}

#[test]
fn a_fork_counts_for_a_pr_it_linked_from_another_folder() {
    let github = Github::new();
    merged(&github, &[1, 2]);
    parent_on_b1(&github);
    fork_of_b1(&github, &[], 110.0);
    let elsewhere = on(&github, "elsewhere", "topic", "2026-12-10T12:10:00Z");
    session(&github, "child", &[elsewhere, link(REPO, 2)]);

    github.update();

    assert_eq!(
        listed(&github),
        [["#1", "$10.00", "0.0"], ["#2", "~$100.00", "~0.0"]]
    );
}

#[test]
fn a_fork_whose_parent_was_never_read_still_drops_what_it_copied() {
    let github = Github::new();
    merged(&github, &[1, 2]);
    fork_of_b1(&github, &[("b1", "10T12:10"), ("b2", "10T12:11")], 16.0);

    let saved = github.update();

    assert_eq!(record(&saved, 1)["cost_micros"], Value::Null);
    assert_eq!(record(&saved, 2)["cost_micros"], 16_000_000);
}

#[test]
fn another_branch_merging_in_between_changes_nothing() {
    let github = Github::new();
    github.prs(&[pr(1, MERGED), pr(2, "2026-12-12T00:00:00Z")]);
    session(&github, "a", &[worked(&github, "b1"), cost(4.0, 1)]);

    let saved = github.update();

    assert_eq!(record(&saved, 1)["cost_micros"], 4_000_000);
}
