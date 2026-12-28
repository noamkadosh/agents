//! `agent-log agent-runs`, run as the built program over an invented guard log and transcripts.
// Inside `cfg(test)` so the helpers may unwrap on every clippy version the repo runs.
#[cfg(test)]
mod program {
    use jiff::{SignedDuration, Timestamp};
    use serde_json::{json, Value};
    use std::io::{BufRead, BufReader, Write};
    use std::net::TcpListener;
    use std::path::PathBuf;
    use std::process::Command;
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::sync::{Arc, Mutex};

    /// A stand-in dashboard: answers every request with `body`, and keeps the request lines.
    fn dashboard(body: String) -> (String, Arc<Mutex<Vec<String>>>) {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let url = format!("http://{}", listener.local_addr().unwrap());
        let asked = Arc::new(Mutex::new(Vec::new()));
        let seen = Arc::clone(&asked);
        std::thread::spawn(move || {
            for stream in listener.incoming() {
                let mut stream = stream.unwrap();
                let mut request = BufReader::new(stream.try_clone().unwrap()).lines();
                let first = request.next().unwrap().unwrap();
                while !request.next().unwrap().unwrap().is_empty() {}
                seen.lock().unwrap().push(first);
                let head = format!("HTTP/1.1 200 OK\r\ncontent-length: {}", body.len());
                write!(stream, "{head}\r\nconnection: close\r\n\r\n{body}").unwrap();
            }
        });
        (url, asked)
    }

    /// The Los Angeles date `back` days before today.
    fn day(back: i64) -> String {
        let today = Timestamp::now()
            .in_tz("America/Los_Angeles")
            .unwrap()
            .date();
        today
            .checked_sub(jiff::Span::new().days(back))
            .unwrap()
            .to_string()
    }

    fn saved(days: &[String]) -> String {
        Value::from(
            days.iter()
                .map(|d| json!({"date": d, "todo": 0}))
                .collect::<Vec<_>>(),
        )
        .to_string()
    }

    struct Tmp(PathBuf);

    impl Tmp {
        fn new() -> Self {
            static NEXT: AtomicUsize = AtomicUsize::new(0);
            let dir = std::env::temp_dir().join(format!(
                "agent-log-runs-{}-{}",
                std::process::id(),
                NEXT.fetch_add(1, Ordering::Relaxed)
            ));
            let _ = std::fs::remove_dir_all(&dir);
            std::fs::create_dir_all(dir.join(".claude/projects")).unwrap();
            Self(dir)
        }

        fn write(&self, path: &str, lines: &[Value]) {
            let path = self.0.join(path);
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            let text: String = lines.iter().map(|l| format!("{l}\n")).collect();
            std::fs::write(path, text).unwrap();
        }

        /// The eval runner's own list of the sessions it started.
        fn record(&self, ids: &[&str]) {
            let path = self.0.join("state/agent-log/eval-sessions");
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            let text: String = ids.iter().map(|id| format!("{id}\n")).collect();
            std::fs::write(path, text).unwrap();
        }

        fn log(&self, lines: &[Value]) {
            self.write("state/agent-guard/blocks.jsonl", lines);
        }

        /// Runs over the window, against the dashboard at `url`.
        fn run_with(&self, since: &str, url: Option<&str>) -> Value {
            let mut command = Command::new(env!("CARGO_BIN_EXE_agent-log"));
            command
                .args(["agent-runs", "--since", since])
                .env("HOME", &self.0)
                .env("XDG_STATE_HOME", self.0.join("state"))
                .env_remove("BRIEF_API_URL");
            if let Some(url) = url {
                command.env("BRIEF_API_URL", url);
            }
            let out = command.output().unwrap();
            assert!(
                out.status.success(),
                "{}",
                String::from_utf8_lossy(&out.stderr)
            );
            serde_json::from_slice(&out.stdout).unwrap()
        }

        /// Runs over the last day, whose brief is saved.
        fn run(&self) -> Value {
            let (url, _) = dashboard(saved(&[day(1)]));
            self.run_with("24h", Some(&url))
        }

        fn rows(&self) -> Vec<Value> {
            let run = self.run();
            assert_eq!(run["unreadable"], json!([]));
            run["agentRuns"].as_array().unwrap().clone()
        }
    }

    impl Drop for Tmp {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    const MINUTE: i64 = 60;

    /// An ISO timestamp `seconds` before now.
    fn ago(seconds: i64) -> String {
        (Timestamp::now() - SignedDuration::from_secs(seconds)).to_string()
    }

    fn block(id: &str, rule: &str, at: &str) -> Value {
        json!({"ts": at, "id": id, "rule": rule, "decision": "deny", "session_id": "s-one",
               "agent_id": null, "agent_type": null, "repo": "/work/shop", "tool": "Bash",
               "subject": "curl SECRET-SUBJECT"})
    }

    fn fp(id: &str) -> Value {
        json!({"ts": ago(1), "kind": "fp", "ref": id, "note": "SECRET-NOTE"})
    }

    fn fixed(rule: &str) -> Value {
        json!({"ts": ago(1), "kind": "fixed", "rule": rule})
    }

    fn whats(rows: &[Value], kind: &str) -> Vec<String> {
        rows.iter()
            .filter(|r| r["kind"] == kind)
            .map(|r| r["what"].as_str().unwrap().to_owned())
            .collect()
    }

    #[test]
    fn false_positives_are_one_row_per_rule_until_fixed_however_old() {
        let tmp = Tmp::new();
        let old = ago(90 * 24 * 60 * MINUTE);
        tmp.log(&[
            block("a1", "git", &old),
            block("a2", "git", &old),
            block("b1", "install", &old),
            block("c1", "mail-read", &old),
            // Logged before its rule's fix and marked only after it.
            block("b2", "install", &old),
            fp("a1"),
            fp("a2"),
            fp("b1"),
            fp("c1"),
            fixed("install"),
            fixed("mail-read"),
            fp("b2"),
            // A second mark of a closed block does not reopen it; a new block's mark does.
            fp("b1"),
            block("c2", "mail-read", &old),
            fp("c2"),
        ]);

        let rows = tmp.rows();

        assert_eq!(
            whats(&rows, "false-positive"),
            [
                "`git`: 2 open false positives",
                "`mail-read`: 1 open false positive"
            ]
        );
        assert_eq!(
            rows[0]["action"],
            "Fix the rule, then run `agent-guard fixed git`"
        );
        assert!(!Value::from(rows).to_string().contains("SECRET"));
    }

    /// A block by `rule` in one agent's run.
    fn denial(id: &str, rule: &str, at: &str, session: &str, agent: Option<&str>) -> Value {
        let mut entry = block(id, rule, at);
        entry["session_id"] = json!(session);
        entry["agent_id"] = json!(agent);
        entry["agent_type"] = json!(agent.map(|_| "developer"));
        entry
    }

    /// Denials by one agent's run at each of these seconds before now.
    fn burst(rule: &str, session: &str, agent: Option<&str>, seconds: &[i64]) -> Vec<Value> {
        // One `now`, so the gaps are exact.
        let now = Timestamp::now();
        seconds
            .iter()
            .map(|&s| {
                let at = (now - SignedDuration::from_secs(s)).to_string();
                denial(&format!("{rule}-{session}-{s}"), rule, &at, session, agent)
            })
            .collect()
    }

    #[test]
    fn three_denials_by_one_rule_in_ten_minutes_are_a_row_and_two_are_not() {
        let tmp = Tmp::new();
        let mut log = Vec::new();
        log.extend(burst("two", "s-one", None, &[60, 120]));
        log.extend(burst("edge", "s-one", None, &[60, 360, 660]));
        log.extend(burst("apart", "s-one", None, &[60, 360, 661]));
        // Two agents and a second session are each counted alone.
        log.extend(burst("shared", "s-one", None, &[60, 70]));
        log.extend(burst("shared", "s-one", Some("a1"), &[80]));
        log.extend(burst("shared", "s-two", None, &[90]));
        log.extend(burst("sub", "s-one", Some("a1"), &[60, 61, 62, 63]));
        // An ask is no denial, and a block without a session belongs to no run.
        let mut asks = burst("asked", "s-one", None, &[60, 70, 80]);
        asks.iter_mut().for_each(|b| b["decision"] = json!("ask"));
        log.extend(asks);
        let mut old_build = burst("no-session", "s-one", None, &[60, 70, 80]);
        old_build.iter_mut().for_each(|b| {
            b.as_object_mut().unwrap().remove("session_id");
        });
        log.extend(old_build);
        log.extend(burst("marked", "s-one", None, &[60, 70, 80]));
        log.push(fp("marked-s-one-60"));
        log.push(fixed("marked"));
        // Before the window.
        let day = 24 * 60 * MINUTE;
        log.extend(burst(
            "stale",
            "s-one",
            None,
            &[day + 60, day + 70, day + 80],
        ));
        tmp.log(&log);

        let rows = tmp.rows();

        let whats = whats(&rows, "repeated-denial");
        assert_eq!(whats.len(), 2, "{whats:?}");
        assert!(
            whats[0].starts_with("`sub` denied a developer subagent 4 times in 10 minutes (shop, "),
            "{}",
            whats[0]
        );
        assert!(
            whats[1].starts_with("`edge` denied the main agent 3 times in 10 minutes (shop, "),
            "{}",
            whats[1]
        );
        let action = rows[0]["action"].as_str().unwrap();
        assert_eq!(
            action,
            "Post-mortem session `s-one` to see why it kept trying"
        );
        assert!(!Value::from(rows).to_string().contains("SECRET"));
    }

    fn warn(message: &str) -> Value {
        json!({"ts": ago(60), "kind": "warn", "message": message})
    }

    fn coded(code: &str, message: &str) -> Value {
        json!({"ts": ago(60), "kind": "warn", "code": code, "message": message})
    }

    fn error(message: &str) -> Value {
        json!({"ts": ago(60), "kind": "error", "message": message})
    }

    #[test]
    fn identical_checks_that_did_not_run_are_one_row_with_a_count() {
        let tmp = Tmp::new();
        let unscanned = coded(
            "secret-scan-no-key",
            "secret-scan: no key; commit not scanned",
        );
        let searched = |path: &str| {
            coded(
                "held-out-search-too-broad",
                &format!("held-out-read: search under {path}"),
            )
        };
        let mut old = warn("secret-scan: ggshield exited 3; commit allowed");
        old["ts"] = json!(ago(25 * 60 * MINUTE));
        let mut malformed = block("r1", "repo:config", &ago(60));
        malformed["decision"] = json!("ask");
        tmp.log(&[
            unscanned.clone(),
            unscanned.clone(),
            unscanned,
            searched("/home/SECRET-PATH"),
            searched("/srv/SECRET-TOO"),
            error("a rule panicked"),
            json!({"ts": ago(60), "kind": "error", "rule": "git", "message": "rule git panicked"}),
            coded(
                "malformed-hook-input",
                "malformed hook input: string \"SECRET-INPUT\"",
            ),
            malformed,
            // A fix of a repo rule file's ask is no malformed file.
            json!({"ts": ago(60), "kind": "fixed", "rule": "repo:config"}),
            old,
        ]);

        let rows = tmp.rows();

        assert_eq!(
            whats(&rows, "check-skipped"),
            [
                "secret-scan: no key; commit not scanned (3 times)",
                "held-out-read: a search was too broad to check in time (2 times)",
                "A guard rule crashed, name not logged",
                "The `git` rule crashed",
                "The guard could not read a hook's input",
                "`shop`: .claude/agent-guard.toml is malformed",
            ]
        );
        assert!(rows
            .iter()
            .all(|r| !r["action"].as_str().unwrap().is_empty()));
        assert!(!Value::from(rows).to_string().contains("SECRET"));
    }

    #[test]
    fn each_cause_of_a_skipped_check_has_its_own_row_with_nothing_from_its_message() {
        let tmp = Tmp::new();
        let lines: Vec<Value> = [
            "subagent-stop-no-tree",
            "subagent-stop-no-transcript",
            "subagent-stop-worktree-gone",
            "subagent-stop-long-loop",
            "subagent-stop-unknown-directory",
            "check-fast-not-started",
            "check-fast-timed-out",
            "check-fast-killed",
            "check-fast-failed",
            "memory-limit",
        ]
        .iter()
        .map(|code| coded(code, "SECRET-LEAD: SECRET-DETAIL"))
        .collect();
        tmp.log(&lines);

        let rows = tmp.rows();

        let mut whats = whats(&rows, "check-skipped");
        whats.sort_unstable();
        whats.dedup();
        assert_eq!(whats.len(), lines.len(), "{whats:?}");
        assert!(rows
            .iter()
            .all(|r| !r["action"].as_str().unwrap().is_empty()));
        assert!(!Value::from(rows).to_string().contains("SECRET"));
    }

    #[test]
    fn a_warning_without_a_code_agent_log_knows_prints_only_what_leads_its_message() {
        let tmp = Tmp::new();
        tmp.log(&[
            warn("held-out-read: search under /home/SECRET-PATH too broad to check in time; asked"),
            error("malformed hook input: invalid type: string \"SECRET-INPUT\""),
            coded("a-later-code", "later-rule: SECRET-DETAIL"),
        ]);

        let rows = tmp.rows();

        assert_eq!(
            whats(&rows, "check-skipped"),
            ["held-out-read", "later-rule", "malformed hook input"]
        );
        assert!(!Value::from(rows).to_string().contains("SECRET"));
    }

    #[test]
    fn a_repo_rule_file_that_is_malformed_or_unreadable_is_named_by_repo() {
        let tmp = Tmp::new();
        let mut malformed = block("r1", "repo:config", &ago(60));
        malformed["decision"] = json!("ask");
        let mut unreadable = coded("repo-config-unreadable", "cannot read /work/SECRET-DIR");
        unreadable["repo"] = json!("/work/depot");
        tmp.log(&[malformed, unreadable]);

        let rows = tmp.rows();

        assert_eq!(
            whats(&rows, "check-skipped"),
            [
                "`depot`: .claude/agent-guard.toml could not be read",
                "`shop`: .claude/agent-guard.toml is malformed",
            ]
        );
        assert_eq!(
            rows[1]["action"],
            "Fix that file in `shop`; rules in it may be off until then"
        );
        assert!(!Value::from(rows).to_string().contains("SECRET"));
    }

    #[test]
    fn eval_sessions_are_left_out_wherever_a_row_can_be_tied_to_one() {
        let tmp = Tmp::new();
        let entry = |entrypoint: &str, cwd: &str| json!({"entrypoint": entrypoint, "cwd": cwd});
        let run_folder = tmp.0.join(".local/share/feature-development/7/gate");
        tmp.record(&["recorded"]);
        tmp.write(
            "projects/-p/recorded.jsonl",
            &[
                json!({"type": "mode"}),
                entry("claude-desktop", "/tmp/tmp.x1"),
            ],
        );
        tmp.write(
            "projects/-p/headless.jsonl",
            &[entry("sdk-cli", "/work/shop")],
        );
        tmp.write(
            "projects/-q/in-run.jsonl",
            &[entry("claude-desktop", run_folder.to_str().unwrap())],
        );
        tmp.write(
            "projects/-p/real.jsonl",
            &[entry("claude-desktop", "/work/shop")],
        );
        let mut log = Vec::new();
        for session in ["recorded", "headless", "in-run", "real", "gone"] {
            log.extend(burst(session, session, None, &[60, 70, 80]));
            log.push(fp(&format!("{session}-{session}-80")));
            let mut broken = block(&format!("{session}-cfg"), "repo:config", &ago(60));
            broken["session_id"] = json!(session);
            broken["decision"] = json!("ask");
            broken["repo"] = json!(format!("/work/{session}"));
            log.push(broken);
        }
        log.extend(burst("kept", "real", None, &[60, 70, 80]));
        tmp.log(&log);
        let out = Command::new(env!("CARGO_BIN_EXE_agent-log"))
            .args(["agent-runs", "--projects"])
            .arg(tmp.0.join("projects"))
            .arg("--guard-log")
            .arg(tmp.0.join("state/agent-guard/blocks.jsonl"))
            .env("HOME", &tmp.0)
            .env("XDG_STATE_HOME", tmp.0.join("state"))
            .output()
            .unwrap();

        let out = String::from_utf8(out.stdout).unwrap();

        for left_in in ["`real`", "`headless`", "`gone`", "`kept` denied"] {
            assert!(out.contains(left_in), "{left_in}: {out}");
        }
        for left_out in ["recorded", "in-run"] {
            assert!(!out.contains(left_out), "{left_out}: {out}");
        }
    }

    /// A session's transcript: who started it, then each record.
    fn session(tmp: &Tmp, id: &str, records: &[Value]) {
        let mut lines = vec![
            json!({"type": "user", "entrypoint": "claude-desktop", "cwd": "/work/shop",
                   "version": "2.1.354", "timestamp": ago(3 * 3600)}),
        ];
        lines.extend_from_slice(records);
        tmp.write(&format!(".claude/projects/-p/{id}.jsonl"), &lines);
    }

    fn title(text: &str) -> Value {
        json!({"type": "custom-title", "customTitle": text})
    }

    fn reply(id: &str, at: &str) -> Value {
        json!({"type": "assistant", "timestamp": at, "uuid": format!("u-{id}"), "version": "2.1.354",
               "message": {"id": id, "model": "claude-opus-5", "content": []}})
    }

    fn api_error(uuid: &str, at: &str) -> Value {
        json!({"type": "assistant", "timestamp": at, "uuid": uuid, "isApiErrorMessage": true,
               "error": "rate_limit",
               "message": {"id": uuid, "model": "<synthetic>", "content": []}})
    }

    fn cost(usd: f64, start: u64) -> Value {
        json!({"type": "cost-state", "totalCostUSD": usd, "startTime": start})
    }

    /// A subagent of `session`; `finished` is left out of its record unless true.
    fn subagent(tmp: &Tmp, session: &str, id: &str, finished: bool, records: &[Value]) {
        let path = format!(".claude/projects/-p/{session}/subagents/agent-{id}");
        let mut meta = json!({"agentType": "developer"});
        if finished {
            meta["finished"] = json!(true);
        }
        tmp.write(&format!("{path}.meta.json"), &[meta]);
        tmp.write(&format!("{path}.jsonl"), records);
    }

    /// `turns` replies, each written as two records as Claude Code does.
    fn turns(turns: usize) -> Vec<Value> {
        (0..turns)
            .flat_map(|n| {
                let at = ago(3600);
                [reply(&format!("m{n}"), &at), reply(&format!("m{n}"), &at)]
            })
            .collect()
    }

    /// The rows of one kind, from a run with an empty guard log.
    fn of_kind(tmp: &Tmp, kind: &str) -> Vec<String> {
        tmp.log(&[]);
        whats(&tmp.rows(), kind)
    }

    #[test]
    fn an_unfinished_subagent_shows_only_once_its_session_is_quiet() {
        let tmp = Tmp::new();
        for (id, quiet) in [("busy-one", 29), ("quiet-one", 31)] {
            session(&tmp, id, &[title(id), reply(id, &ago(quiet * MINUTE))]);
            subagent(&tmp, id, "a1", false, &[reply("s", &ago(2 * 3600))]);
        }
        // The subagent itself still writing keeps its session active.
        session(&tmp, "working", &[reply("w", &ago(2 * 3600))]);
        subagent(&tmp, "working", "a1", false, &[reply("s", &ago(60))]);
        session(&tmp, "done", &[reply("d", &ago(2 * 3600))]);
        subagent(&tmp, "done", "a1", true, &[reply("s", &ago(2 * 3600))]);
        // Claude Code before the record had `finished`, and a run the user stopped.
        session(&tmp, "older", &[reply("o", &ago(2 * 3600))]);
        let mut old = reply("s", &ago(2 * 3600));
        old["version"] = json!("2.1.308");
        subagent(&tmp, "older", "a1", false, &[old]);
        session(&tmp, "halted", &[reply("h", &ago(2 * 3600))]);
        subagent(&tmp, "halted", "a1", false, &[reply("s", &ago(2 * 3600))]);
        tmp.write(
            ".claude/projects/-p/halted/subagents/agent-a1.meta.json",
            &[json!({"agentType": "developer", "stoppedByUser": true})],
        );

        let rows = of_kind(&tmp, "stopped-run");

        assert_eq!(rows.len(), 1, "{rows:?}");
        assert!(
            rows[0].starts_with("1 subagent of “quiet-one” (quiet-on) stopped, "),
            "{}",
            rows[0]
        );
    }

    #[test]
    fn runs_that_stopped_within_30_minutes_share_a_row() {
        let tmp = Tmp::new();
        let now = Timestamp::now();
        let at = |seconds: i64| (now - SignedDuration::from_secs(seconds)).to_string();
        let first = 10 * 3600;
        session(&tmp, "one", &[title("First"), reply("r", &at(first))]);
        subagent(&tmp, "one", "a1", false, &[reply("s", &at(first))]);
        subagent(&tmp, "one", "a2", false, &[reply("s", &at(first - 600))]);
        // Another session, exactly 30 minutes after the last stop and 40 after the first.
        session(
            &tmp,
            "two",
            &[title("Second"), api_error("e2", &at(first - 2400))],
        );
        // One second past 30 minutes after the last starts a new row.
        session(
            &tmp,
            "three",
            &[title("Third"), api_error("e3", &at(first - 4201))],
        );

        tmp.log(&[]);
        let rows = tmp.rows();

        let whats = whats(&rows, "stopped-run");
        assert_eq!(whats.len(), 2, "{whats:?}");
        assert!(whats[0].starts_with("“Third” (three) ended in an error (rate_limit), "));
        assert!(
            whats[1].starts_with("3 runs stopped or failed around "),
            "{}",
            whats[1]
        );
        assert!(
            whats[1].ends_with(": “First” (one), “Second” (two)"),
            "{}",
            whats[1]
        );
        assert_eq!(
            rows[0]["action"],
            "Reopen session `three` and ask it to continue"
        );
        assert_eq!(
            rows[1]["action"],
            "Reopen `one`, `two` and restart what stopped"
        );
    }

    #[test]
    fn a_session_that_ended_in_an_error_shows_and_a_recovered_one_does_not() {
        let tmp = Tmp::new();
        let (early, late) = (ago(5 * 3600), ago(4 * 3600));
        session(&tmp, "failed", &[api_error("e1", &early)]);
        // A later note from Claude Code is no recovery.
        let mut note = reply("n", &late);
        note["message"]["model"] = json!("<synthetic>");
        session(&tmp, "failed2", &[api_error("e2", &early), note]);
        session(
            &tmp,
            "recovered",
            &[api_error("e3", &early), reply("r", &late)],
        );
        // A fork's copy of an error is the same error.
        session(&tmp, "forked", &[api_error("e1", &early)]);

        let rows = of_kind(&tmp, "stopped-run");

        assert_eq!(rows.len(), 1, "{rows:?}");
        assert!(
            rows[0].starts_with("2 runs stopped or failed around "),
            "{}",
            rows[0]
        );
        assert!(!rows[0].contains("recovere"), "{}", rows[0]);
    }

    #[test]
    fn outliers_are_sessions_over_20_dollars_by_cost_then_subagents_over_50_turns_at_most_three() {
        let tmp = Tmp::new();
        session(&tmp, "at-limit", &[cost(20.0, 1), reply("a", &ago(60))]);
        session(
            &tmp,
            "big",
            &[title("Big"), cost(90.0, 3), reply("c", &ago(60))],
        );
        // A fork carries its parent's total on: one family, its largest.
        session(&tmp, "big-fork", &[cost(95.0, 3), reply("d", &ago(60))]);
        session(&tmp, "host", &[title("Host"), reply("e", &ago(60))]);
        subagent(&tmp, "host", "fifty", true, &turns(50));
        subagent(&tmp, "host", "long", true, &turns(51));
        subagent(&tmp, "host", "longest", true, &turns(200));

        let rows = of_kind(&tmp, "outlier-run");

        assert_eq!(
            rows,
            [
                "“untitled” (big-fork) cost $95.00",
                "A developer subagent of “Host” (host) took 200 turns",
                "A developer subagent of “Host” (host) took 51 turns",
            ]
        );

        // A session barely over its limit goes before any subagent.
        session(
            &tmp,
            "over",
            &[title("Over"), cost(20.01, 2), reply("b", &ago(60))],
        );

        tmp.log(&[]);
        let rows = tmp.rows();

        assert_eq!(
            whats(&rows, "outlier-run"),
            [
                "“untitled” (big-fork) cost $95.00",
                "“Over” (over) cost $20.01",
                "A developer subagent of “Host” (host) took 200 turns",
            ]
        );
        assert_eq!(rows[0]["action"], "Post-mortem session `big-fork`");
    }

    #[test]
    fn a_session_is_named_by_the_apps_title_with_tokens_redacted() {
        let tmp = Tmp::new();
        session(&tmp, "named", &[title("From transcript"), cost(30.0, 1)]);
        tmp.write(
            ".config/Claude/claude-code-sessions/a/local_1.json",
            &[json!({"cliSessionId": "named", "title": "Rotate ghp_abc123 now"})],
        );

        assert_eq!(
            of_kind(&tmp, "outlier-run"),
            ["“Rotate [token] now” (named) cost $30.00"]
        );
    }

    #[test]
    fn eval_runs_are_left_out_of_stopped_and_outlier_rows() {
        let tmp = Tmp::new();
        let run_folder = tmp.0.join(".local/share/feature-development/7/gate");
        let start = |entrypoint: &str, cwd: &str| {
            json!({"type": "user", "entrypoint": entrypoint, "cwd": cwd, "version": "2.1.354",
                   "timestamp": ago(7200)})
        };
        tmp.record(&["recorded", "orphan"]);
        // A recorded session whose own transcript is gone; its subagent's is left.
        subagent(&tmp, "orphan", "a1", false, &turns(60));
        for (id, first) in [
            ("recorded", start("claude-desktop", "/tmp/tmp.x1")),
            (
                "in-run",
                start("claude-desktop", run_folder.to_str().unwrap()),
            ),
        ] {
            tmp.write(
                &format!(".claude/projects/-p/{id}.jsonl"),
                &[first, cost(99.0, 1), api_error(id, &ago(3600))],
            );
            subagent(&tmp, id, "a1", false, &turns(60));
        }

        tmp.log(&[]);

        assert_eq!(tmp.rows(), Vec::<Value>::new());
    }

    #[test]
    fn a_headless_session_the_eval_runner_did_not_start_shows() {
        let tmp = Tmp::new();
        tmp.write(
            ".claude/projects/-p/scheduled.jsonl",
            &[
                json!({"type": "user", "entrypoint": "sdk-cli", "cwd": "/work/shop",
                       "version": "2.1.354", "timestamp": ago(7200)}),
                api_error("e1", &ago(3600)),
            ],
        );

        let rows = of_kind(&tmp, "stopped-run");

        assert_eq!(rows.len(), 1, "{rows:?}");
        assert!(
            rows[0].contains("(schedule) ended in an error"),
            "{}",
            rows[0]
        );
    }

    #[test]
    fn an_eval_record_that_cannot_be_read_is_named() {
        let tmp = Tmp::new();
        tmp.log(&[]);
        std::fs::create_dir_all(tmp.0.join("state/agent-log/eval-sessions")).unwrap();

        let run = tmp.run();

        let gaps = run["unreadable"].as_array().unwrap();
        assert_eq!(gaps.len(), 1, "{gaps:?}");
        assert!(
            gaps[0]
                .as_str()
                .unwrap()
                .starts_with("eval sessions record, so eval runs may show: "),
            "{gaps:?}"
        );
    }

    #[test]
    fn an_earlier_day_with_no_saved_brief_shows_and_today_does_not() {
        let tmp = Tmp::new();
        tmp.log(&[]);
        let (url, asked) = dashboard(saved(&[day(2)]));

        let run = tmp.run_with(&day(3), Some(&url));

        assert_eq!(run["unreadable"], json!([]));
        assert_eq!(
            run["agentRuns"],
            json!([{"kind": "missed-brief",
                    "what": format!("No saved brief for {}, {}", day(3), day(1)),
                    "action": "Open that day's daily-brief session to see why it did not save"}])
        );
        assert_eq!(*asked.lock().unwrap(), ["GET /api/briefs HTTP/1.0"]);
    }

    #[test]
    fn a_dashboard_that_cannot_be_asked_is_named_not_reported_as_missed_briefs() {
        let tmp = Tmp::new();
        tmp.log(&[]);
        // Accepts and never answers.
        let silent = TcpListener::bind("127.0.0.1:0").unwrap();
        let silent_url = format!("http://{}", silent.local_addr().unwrap());
        let (wrong, _) = dashboard("not json".to_owned());
        for url in [
            None,
            Some("http://127.0.0.1:1"),
            Some("https://brief.example"),
            Some(silent_url.as_str()),
            Some(wrong.as_str()),
        ] {
            let run = tmp.run_with("3d", url);

            assert_eq!(run.get("agentRuns"), None, "{url:?}");
            let gaps = run["unreadable"].as_array().unwrap();
            assert_eq!(gaps.len(), 1, "{url:?}: {gaps:?}");
            assert!(gaps[0].as_str().unwrap().starts_with("saved briefs: "));
        }
    }

    #[test]
    fn rows_come_in_the_order_that_keeps_the_worst_when_cut() {
        let tmp = Tmp::new();
        let mut log = burst("loop", "s-one", None, &[60, 70, 80]);
        log.extend([block("f1", "git", &ago(60)), fp("f1")]);
        log.push(warn("secret-scan: ggshield exited 3; commit allowed"));
        tmp.log(&log);
        session(&tmp, "dear", &[cost(30.0, 1), reply("r", &ago(60))]);
        session(&tmp, "failed", &[api_error("e1", &ago(3600))]);
        let (url, _) = dashboard(saved(&[]));

        let run = tmp.run_with("24h", Some(&url));

        let kinds: Vec<&str> = run["agentRuns"]
            .as_array()
            .unwrap()
            .iter()
            .map(|r| r["kind"].as_str().unwrap())
            .collect();
        assert_eq!(
            kinds,
            [
                "check-skipped",
                "missed-brief",
                "stopped-run",
                "repeated-denial",
                "outlier-run",
                "false-positive"
            ]
        );
    }

    #[test]
    fn a_key_file_warning_points_at_the_key_file() {
        let tmp = Tmp::new();
        let key_file = |cause: &str| {
            let message = format!("secret-scan: key file /run/secrets/k: {cause}");
            coded("secret-scan-key-file", &message)
        };
        tmp.log(&[
            key_file("No such file; commit not scanned"),
            key_file("empty; trying the op reference"),
        ]);

        let rows = tmp.rows();

        assert_eq!(rows.len(), 2);
        for row in rows {
            assert_eq!(
                row["action"],
                "Fix the key file it names, then commit again"
            );
        }
    }

    #[test]
    fn every_printed_text_fits_the_brief_schema() {
        let tmp = Tmp::new();
        tmp.log(&[warn("secret-scan: <x> failed"), warn("")]);
        session(
            &tmp,
            "odd",
            &[title("<b>\n"), cost(30.0, 1), reply("r", &ago(60))],
        );
        session(
            &tmp,
            "blank",
            &[title("  "), cost(31.0, 2), reply("q", &ago(60))],
        );

        let run = tmp.run_with("24h", Some("http://<nowhere>:1"));

        let mut texts: Vec<&Value> = run["unreadable"].as_array().unwrap().iter().collect();
        for row in run["agentRuns"].as_array().unwrap() {
            texts.extend([&row["what"], &row["action"]]);
        }
        assert!(texts.len() >= 9, "{run}");
        for text in texts {
            let text = text.as_str().unwrap();
            assert!(!text.is_empty() && !text.contains(['<', '>']), "{text:?}");
        }
        assert!(run.to_string().contains("‹b›"), "{run}");
        assert!(run.to_string().contains("“untitled” (blank)"), "{run}");
    }

    #[test]
    fn a_guard_log_that_cannot_be_read_is_named_not_reported_as_clean() {
        let tmp = Tmp::new();

        let run = tmp.run();

        assert_eq!(run.get("agentRuns"), None);
        let gaps = run["unreadable"].as_array().unwrap();
        assert_eq!(gaps.len(), 1);
        assert!(gaps[0].as_str().unwrap().starts_with("guard log: "));

        // With rows from the other sources, they are printed and the gap stays named.
        session(&tmp, "dear", &[cost(30.0, 1), reply("r", &ago(60))]);
        let run = tmp.run();
        assert_eq!(
            whats(run["agentRuns"].as_array().unwrap(), "outlier-run").len(),
            1
        );
        assert_eq!(run["unreadable"].as_array().unwrap().len(), 1);
    }

    #[test]
    fn guard_log_lines_that_do_not_parse_are_counted_not_reported_as_clean() {
        let tmp = Tmp::new();
        let path = tmp.0.join("state/agent-guard/blocks.jsonl");
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        // Old, torn, windowed, blank, torn, torn: only the last two came after the window began.
        let entry = |at: i64| json!({"ts": ago(at), "kind": "fixed", "rule": "git"});
        let old = entry(25 * 60 * MINUTE);
        let new = entry(60);
        let text = format!("{old}\nold torn\n{new}\n\n  \n{{\"ts\": cut\nnot json\n");
        std::fs::write(&path, text).unwrap();

        let run = tmp.run();

        assert_eq!(run.get("agentRuns"), None);
        assert_eq!(run["unreadable"], json!(["guard log: 2 lines unread"]));
    }

    #[test]
    fn a_guard_log_with_no_readable_line_is_not_reported_as_clean() {
        let tmp = Tmp::new();
        let path = tmp.0.join("state/agent-guard/blocks.jsonl");
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(&path, "torn\nnot json\n").unwrap();

        let run = tmp.run();

        assert_eq!(run.get("agentRuns"), None);
        assert_eq!(run["unreadable"], json!(["guard log: 2 lines unread"]));
    }

    #[test]
    fn unread_candidates_alone_leave_the_empty_rows_in() {
        let tmp = Tmp::new();
        tmp.log(&[]);
        tmp.write("state/agent-log/candidates.jsonl", &[json!("not an entry")]);

        let run = tmp.run();

        assert_eq!(run["agentRuns"], json!([]));
        assert_eq!(run["unreadable"], json!(["candidates log: 1 line unread"]));
    }
}
