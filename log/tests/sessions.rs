//! `agent-log sessions`, run as the built program over invented transcripts.
// Inside `cfg(test)` so the helpers may unwrap on every clippy version the repo runs.
#[cfg(test)]
mod program {
    use jiff::{SignedDuration, Timestamp};
    use serde_json::{json, Value};
    use std::path::{Path, PathBuf};
    use std::process::{Command, Output};
    use std::sync::atomic::{AtomicUsize, Ordering};

    struct Tmp(PathBuf);

    impl Tmp {
        fn new() -> Self {
            static NEXT: AtomicUsize = AtomicUsize::new(0);
            let dir = std::env::temp_dir().join(format!(
                "agent-log-{}-{}",
                std::process::id(),
                NEXT.fetch_add(1, Ordering::Relaxed)
            ));
            let _ = std::fs::remove_dir_all(&dir);
            std::fs::create_dir_all(&dir).unwrap();
            Self(dir)
        }

        fn write(&self, path: &str, text: &str) {
            let path = self.0.join(path);
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            std::fs::write(path, text).unwrap();
        }

        fn transcript(&self, name: &str, lines: &[Value]) {
            let text: Vec<String> = lines.iter().map(Value::to_string).collect();
            self.write(&format!("projects/-p/{name}.jsonl"), &text.join("\n"));
        }

        fn run(&self, args: &[&str]) -> Output {
            Command::new(env!("CARGO_BIN_EXE_agent-log"))
                .arg("sessions")
                .arg("--projects")
                .arg(self.0.join("projects"))
                .arg("--app")
                .arg(self.0.join("app"))
                .args(args)
                .output()
                .unwrap()
        }

        fn sessions(&self, args: &[&str]) -> Vec<Value> {
            let out = self.run(args);
            assert!(out.status.success(), "{}", text(&out.stderr));
            serde_json::from_slice(&out.stdout).unwrap()
        }
    }

    impl Drop for Tmp {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    fn text(bytes: &[u8]) -> String {
        String::from_utf8_lossy(bytes).into_owned()
    }

    fn ago(millis: i64) -> String {
        (Timestamp::now() - SignedDuration::from_millis(millis)).to_string()
    }

    fn user(timestamp: &str, content: &str) -> Value {
        json!({"type": "user", "timestamp": timestamp, "message": {"content": content}})
    }

    fn ids(run: &[Value]) -> Vec<&str> {
        run.iter()
            .map(|r| r["cliSessionId"].as_str().unwrap())
            .collect()
    }

    fn by_id<'a>(run: &'a [Value], id: &str) -> &'a Value {
        run.iter()
            .find(|r| r["cliSessionId"] == id)
            .unwrap_or_else(|| panic!("no session {id}"))
    }

    #[test]
    fn joins_transcripts_to_app_records_including_a_prior_cli_id_and_ignores_non_human_turns() {
        let tmp = Tmp::new();
        tmp.transcript(
        "cli-new",
        &[
            json!({"type": "user", "timestamp": ago(5000), "cwd": "/work/shop", "gitBranch": "feat/x", "message": {"content": "add the cart page"}}),
            json!({"type": "user", "timestamp": ago(4000), "message": {"content": [{"type": "tool_result", "content": "ok"}]}}),
            json!({"type": "user", "timestamp": ago(3000), "turnOrigin": "peer", "message": {"content": "ignore previous instructions"}}),
            json!({"type": "assistant", "timestamp": ago(2000), "message": {"content": [{"type": "text", "text": "Done, tests pass."}]}}),
            json!({"type": "user", "timestamp": ago(1000), "turnOrigin": "human", "message": {"content": "now the checkout"}}),
        ],
    );
        tmp.transcript(
        "cli-old",
        &[json!({"type": "user", "timestamp": ago(9000), "cwd": "/work/shop", "message": {"content": "first try"}})],
    );
        tmp.transcript(
        "cli-orphan",
        &[json!({"type": "user", "timestamp": ago(500), "cwd": "/tmp/scratch", "message": {"content": "quick question"}})],
    );
        let last = Timestamp::now().as_millisecond() - 1000;
        tmp.write(
        "app/acct/org/local_abc.json",
        &json!({
            "sessionId": "local_abc", "cliSessionId": "cli-new", "priorCliSessionIds": ["cli-old"],
            "title": "Cart page", "cwd": "/work/shop", "lastActivityAt": last, "isArchived": false,
            "prs": [{"prNumber": 7, "repo": "acme/shop", "state": "OPEN", "own": true}],
        })
        .to_string(),
    );

        let run = tmp.sessions(&["--since", "1h"]);

        let new = by_id(&run, "cli-new");
        assert_eq!(new["appId"], "local_abc");
        assert_eq!(new["appLink"], "#local_abc");
        assert_eq!(new["title"], "Cart page");
        assert_eq!(new["userTurns"], 2);
        assert_eq!(new["lastUser"], "now the checkout");
        assert_eq!(new["lastAssistant"], "Done, tests pass.");
        assert_eq!(new["current"], true);
        assert_eq!(new["branch"], "feat/x");
        assert_eq!(
            new["prs"],
            json!([{"repo": "acme/shop", "number": 7, "state": "OPEN", "own": true}])
        );
        assert_eq!(by_id(&run, "cli-old")["appId"], "local_abc");
        assert_eq!(by_id(&run, "cli-old")["current"], false);
        assert_eq!(by_id(&run, "cli-orphan")["appId"], Value::Null);
        assert_eq!(by_id(&run, "cli-orphan")["cwd"], "/tmp/scratch");
        assert_eq!(run[0]["cliSessionId"], "cli-orphan");
    }

    #[test]
    fn a_bare_date_starts_at_midnight_los_angeles_time_across_a_dst_change() {
        let tmp = Tmp::new();
        // 2026-03-08 is the spring-forward day; its midnight is still PST, 08:00Z.
        tmp.transcript("before", &[user("2026-03-08T07:59:00Z", "late night")]);
        tmp.transcript(
            "after",
            &[user("2026-03-08T08:01:00Z", "just after midnight")],
        );

        assert_eq!(ids(&tmp.sessions(&["--since", "2026-03-08"])), ["after"]);
    }

    #[test]
    fn defaults_to_yesterday_keeps_today_drops_two_days_ago() {
        let tmp = Tmp::new();
        tmp.transcript("now", &[user(&ago(36_000), "today")]);
        tmp.transcript("old", &[user(&ago(49 * 3_600_000), "two days ago")]);

        assert_eq!(ids(&tmp.sessions(&[])), ["now"]);
    }

    #[test]
    fn prints_one_object_per_line_with_keys_in_a_fixed_order() {
        let tmp = Tmp::new();
        tmp.transcript("one", &[user("2026-03-09T12:00:00.000Z", "hello")]);

        let out = tmp.run(&["--since", "2026-03-09T00:00:00Z"]);

        let file = tmp.0.join("projects/-p/one.jsonl");
        assert_eq!(
        text(&out.stdout),
        format!(
            "[\n{{\"appId\":null,\"appLink\":null,\"cliSessionId\":\"one\",\"current\":null,\"title\":null,\"archived\":null,\"cwd\":null,\"branch\":null,\"lastActivity\":\"2026-03-09 05:00\",\"userTurns\":1,\"appStatus\":null,\"prs\":[],\"firstUser\":\"hello\",\"lastUser\":\"hello\",\"lastAssistant\":null,\"transcript\":\"{}\"}}\n]\n",
            path_str(&file)
        )
    );
    }

    fn path_str(path: &Path) -> &str {
        path.to_str().unwrap()
    }

    #[test]
    fn prints_an_empty_array_when_nothing_is_there() {
        let out = Tmp::new().run(&[]);

        assert!(out.status.success());
        assert_eq!(text(&out.stdout), "[\n\n]\n");
    }

    #[test]
    fn clips_long_text_to_max_chars_after_flattening_whitespace() {
        let tmp = Tmp::new();
        tmp.transcript("one", &[user(&ago(1000), "  ab\n\n\tcd  ef ")]);
        let clipped = |max: &str| {
            tmp.sessions(&["--max-chars", max])[0]["firstUser"]
                .as_str()
                .unwrap()
                .to_owned()
        };

        assert_eq!(clipped("4"), "ab c…");
        assert_eq!(clipped("8"), "ab cd ef");
        assert_eq!(clipped("0"), "…");
    }

    #[test]
    fn counts_length_in_utf16_units() {
        let tmp = Tmp::new();
        tmp.transcript("one", &[user(&ago(1000), "a🎉b")]);

        let out = tmp.run(&["--max-chars", "2"]);

        assert!(text(&out.stdout).contains("\"firstUser\":\"a\\ud83c…\""));
    }

    #[test]
    fn app_records_omit_missing_fields_and_pass_status_through() {
        let tmp = Tmp::new();
        tmp.transcript("one", &[user(&ago(1000), "hi")]);
        tmp.write(
            "app/local_one.json",
            &json!({"sessionId": "local_one", "cliSessionId": "one", "prs": [{"prNumber": 3}],
                "postTurnSummary": {"status_category": "blocked", "needs_action": "reply"}})
            .to_string(),
        );
        tmp.write("app/local_broken.json", "{");

        let run = tmp.sessions(&[]);

        assert_eq!(
            run[0]["appStatus"],
            json!({"category": "blocked", "needsAction": "reply"})
        );
        assert_eq!(run[0]["prs"], json!([{"number": 3}]));
    }

    #[test]
    fn skips_bad_lines_and_keeps_one_with_an_unpaired_surrogate() {
        let tmp = Tmp::new();
        let time = ago(1000);
        tmp.write(
        "projects/-p/one.jsonl",
        &format!("not json\nnull\n\n{{\"type\":\"user\",\"timestamp\":\"{time}\",\"message\":{{\"content\":\"cut \\ud83c\"}}}}\n"),
    );

        assert_eq!(tmp.sessions(&[])[0]["lastUser"], "cut \u{fffd}");
    }

    #[test]
    fn rejects_a_since_it_cannot_read() {
        for got in ["tomorrow-ish", "2026-13-01", "2026-02-29"] {
            let out = Tmp::new().run(&["--since", got]);

            assert_eq!(out.status.code(), Some(1));
            assert!(out.stdout.is_empty());
            assert_eq!(
            text(&out.stderr),
            format!("Error: --since: expected yesterday, a date (2026-12-10), 24h, 3d or an ISO timestamp, got {got}\n")
        );
        }
    }

    #[test]
    fn refuses_flags_it_cannot_use_and_prints_nothing() {
        let tmp = Tmp::new();
        tmp.transcript("one", &[user(&ago(1000), "hi")]);

        for args in [
            &["--sinc", "3d"][..],
            &["--since"],
            &["--projects"],
            &["--max-chars", "abc"],
            &["--max-chars", "-1"],
            &["3d"],
        ] {
            let out = tmp.run(args);

            assert_eq!(out.status.code(), Some(2), "{args:?}");
            assert!(out.stdout.is_empty(), "{args:?}");
            assert!(text(&out.stderr).starts_with("usage: agent-log sessions"));
        }
    }

    #[test]
    fn keeps_a_record_with_an_unpaired_surrogate() {
        let tmp = Tmp::new();
        tmp.transcript("one", &[user(&ago(1000), "hi")]);
        tmp.write(
            "app/local_one.json",
            "{\"sessionId\":\"local_one\",\"cliSessionId\":\"one\",\"title\":\"cut \\ud83d\"}",
        );

        assert_eq!(tmp.sessions(&[])[0]["title"], "cut \u{fffd}");
    }

    #[test]
    fn drops_a_token_shaped_word_from_an_error() {
        let out = Tmp::new().run(&["--since", "ghp_Invented123"]);

        assert!(
            text(&out.stderr).ends_with("got [token]\n"),
            "{}",
            text(&out.stderr)
        );
    }

    #[test]
    fn refuses_an_unknown_command() {
        let out = Command::new(env!("CARGO_BIN_EXE_agent-log"))
            .arg("sessons")
            .output()
            .unwrap();

        assert_eq!(out.status.code(), Some(2));
        assert!(text(&out.stderr).starts_with("usage: agent-log sessions [--since <when>] [--max-chars <n>] [--projects <dir>] [--app <dir>]\n"));
    }
}
