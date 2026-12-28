//! `agent-log candidates` and the `candidates` field of `agent-runs`, run as the built program
//! over an invented candidates log and a stand-in dashboard.
// Inside `cfg(test)` so the helpers may unwrap on every clippy version the repo runs.
#[cfg(test)]
mod program {
    use jiff::{SignedDuration, Timestamp};
    use serde_json::{json, Value};
    use std::io::{BufRead, BufReader, Write};
    use std::net::TcpListener;
    use std::path::PathBuf;
    use std::process::{Command, Output, Stdio};
    use std::sync::atomic::{AtomicUsize, Ordering};

    /// A stand-in dashboard with these ticks and no saved briefs.
    fn dashboard(ticks: Value) -> String {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let url = format!("http://{}", listener.local_addr().unwrap());
        std::thread::spawn(move || {
            for stream in listener.incoming() {
                let mut stream = stream.unwrap();
                let mut request = BufReader::new(stream.try_clone().unwrap()).lines();
                let first = request.next().unwrap().unwrap();
                while !request.next().unwrap().unwrap().is_empty() {}
                let body = if first.starts_with("GET /api/candidate-ticks ") {
                    ticks.to_string()
                } else {
                    "[]".to_owned()
                };
                let head = format!("HTTP/1.1 200 OK\r\ncontent-length: {}", body.len());
                write!(stream, "{head}\r\nconnection: close\r\n\r\n{body}").unwrap();
            }
        });
        url
    }

    struct Tmp(PathBuf);

    impl Tmp {
        fn new() -> Self {
            static NEXT: AtomicUsize = AtomicUsize::new(0);
            let dir = std::env::temp_dir().join(format!(
                "agent-log-candidates-{}-{}",
                std::process::id(),
                NEXT.fetch_add(1, Ordering::Relaxed)
            ));
            let _ = std::fs::remove_dir_all(&dir);
            std::fs::create_dir_all(dir.join(".claude/projects")).unwrap();
            Self(dir)
        }

        fn log(&self) -> PathBuf {
            self.0.join("state/agent-log/candidates.jsonl")
        }

        fn seed(&self, lines: &[Value]) {
            std::fs::create_dir_all(self.log().parent().unwrap()).unwrap();
            let text: String = lines.iter().map(|l| format!("{l}\n")).collect();
            std::fs::write(self.log(), text).unwrap();
        }

        fn command(&self, args: &[&str], url: Option<&str>) -> Command {
            let mut command = Command::new(env!("CARGO_BIN_EXE_agent-log"));
            command
                .args(args)
                .env("HOME", &self.0)
                .env("XDG_STATE_HOME", self.0.join("state"))
                .env_remove("BRIEF_API_URL");
            if let Some(url) = url {
                command.env("BRIEF_API_URL", url);
            }
            command
        }

        fn run(&self, args: &[&str]) -> Output {
            self.command(args, None).output().unwrap()
        }

        /// The id `add` printed.
        fn add(&self, text: &str) -> String {
            let out = self.run(&add_args(text));
            assert!(out.status.success(), "{}", stderr(&out));
            String::from_utf8(out.stdout).unwrap().trim().to_owned()
        }

        fn json(&self, args: &[&str], url: Option<&str>) -> Value {
            let out = self.command(args, url).output().unwrap();
            assert!(out.status.success(), "{}", stderr(&out));
            serde_json::from_slice(&out.stdout).unwrap()
        }

        fn list(&self) -> Value {
            self.json(&["candidates", "list"], Some(&dashboard(json!([]))))
        }
    }

    impl Drop for Tmp {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    fn add_args(text: &str) -> [&str; 10] {
        [
            "candidates",
            "add",
            "--kind",
            "lint-rule",
            "--home",
            "apps/agents/lint-rules",
            "--repo",
            "homelab",
            "--text",
            text,
        ]
    }

    fn stderr(out: &Output) -> String {
        String::from_utf8_lossy(&out.stderr).into_owned()
    }

    fn texts(report: &Value) -> Vec<String> {
        report["candidates"]
            .as_array()
            .unwrap()
            .iter()
            .map(|c| c["text"].as_str().unwrap().to_owned())
            .collect()
    }

    fn entry(id: &str, at: Timestamp) -> Value {
        json!({"ts": at.to_string(), "id": id, "kind": "skill", "home": "h", "repo": "r", "text": id})
    }

    fn date_of(at: Timestamp) -> String {
        at.in_tz("America/Los_Angeles").unwrap().date().to_string()
    }

    #[test]
    fn an_added_candidate_is_listed_until_it_is_settled() {
        let tmp = Tmp::new();
        assert_eq!(tmp.add("Ban direct fetch"), "c1");
        assert_eq!(tmp.add("A release skill"), "c2");
        assert_eq!(tmp.add("A hook"), "c3");

        let listed = tmp.list();
        assert_eq!(listed["unreadable"], json!([]));
        assert_eq!(
            listed["candidates"][0],
            json!({"id": "c1", "date": date_of(Timestamp::now()), "kind": "lint-rule",
                   "home": "apps/agents/lint-rules", "repo": "homelab", "text": "Ban direct fetch"})
        );

        for args in [
            vec!["candidates", "settle", "c1", "implemented"],
            vec!["candidates", "settle", "c3", "filed", "#12"],
        ] {
            let out = tmp.run(&args);
            assert!(out.status.success(), "{}", stderr(&out));
        }
        assert_eq!(texts(&tmp.list()), ["A release skill"]);
        let log = std::fs::read_to_string(tmp.log()).unwrap();
        assert_eq!(log.lines().count(), 5);
        assert!(
            log.contains(r##""outcome":"filed","issue":"#12""##),
            "{log}"
        );
        assert_eq!(tmp.add("Next"), "c4");
    }

    #[test]
    fn settling_an_unknown_or_settled_id_is_an_error_that_says_so() {
        let tmp = Tmp::new();
        tmp.add("x");
        assert!(tmp
            .run(&["candidates", "settle", "c1", "ignored"])
            .status
            .success());

        for (id, says) in [
            ("c9", "no candidate c9"),
            ("c1", "c1 is already settled: ignored"),
        ] {
            let out = tmp.run(&["candidates", "settle", id, "implemented"]);
            assert_eq!(out.status.code(), Some(1));
            assert!(stderr(&out).contains(says), "{}", stderr(&out));
        }
        assert_eq!(
            std::fs::read_to_string(tmp.log()).unwrap().lines().count(),
            2
        );
    }

    #[test]
    fn a_malformed_call_is_refused_and_writes_nothing() {
        let tmp = Tmp::new();
        for args in [
            &["candidates"][..],
            &["candidates", "add", "--text", "x"],
            &["candidates", "settle", "c1", "filed"],
            &["candidates", "settle", "c1", "done"],
        ] {
            assert_eq!(tmp.run(args).status.code(), Some(2), "{args:?}");
        }
        assert_eq!(tmp.run(&add_args("  ")).status.code(), Some(1));
        assert!(!tmp.log().exists());
    }

    #[test]
    fn parallel_adds_lose_nothing_and_never_share_an_id() {
        let tmp = Tmp::new();
        let texts_sent: Vec<String> = (0..48).map(|n| format!("candidate {n}")).collect();
        let children: Vec<_> = texts_sent
            .iter()
            .map(|text| {
                tmp.command(&add_args(text), None)
                    .stdout(Stdio::piped())
                    .spawn()
                    .unwrap()
            })
            .collect();
        for child in children {
            assert!(child.wait_with_output().unwrap().status.success());
        }

        let log = std::fs::read_to_string(tmp.log()).unwrap();
        let lines: Vec<Value> = log
            .lines()
            .map(|l| serde_json::from_str(l).unwrap())
            .collect();
        let mut ids: Vec<u32> = lines
            .iter()
            .map(|l| l["id"].as_str().unwrap()[1..].parse().unwrap())
            .collect();
        ids.sort_unstable();
        assert_eq!(ids, (1..=48).collect::<Vec<_>>());
        let mut written: Vec<&str> = lines.iter().map(|l| l["text"].as_str().unwrap()).collect();
        written.sort_unstable();
        let mut sent: Vec<&str> = texts_sent.iter().map(String::as_str).collect();
        sent.sort_unstable();
        assert_eq!(written, sent);
    }

    #[test]
    fn a_candidate_expires_at_14_days_and_stays_in_the_log() {
        let tmp = Tmp::new();
        let edge = Timestamp::now() - SignedDuration::from_hours(14 * 24);
        tmp.seed(&[
            entry("c1", edge - SignedDuration::from_secs(1)),
            entry("c2", edge + SignedDuration::from_secs(60)),
        ]);

        assert_eq!(texts(&tmp.list()), ["c2"]);
        // An expired one can still be answered.
        assert!(tmp
            .run(&["candidates", "settle", "c1", "ignored"])
            .status
            .success());
    }

    #[test]
    fn agent_runs_carries_the_open_candidates_without_the_ticked_ones() {
        let tmp = Tmp::new();
        let now = Timestamp::now();
        tmp.seed(&[entry("c1", now), entry("c2", now), entry("c3", now)]);
        // A tick on a c3 added another day is one from before the log was started over.
        let url = dashboard(json!([
            {"id": "c2", "date": date_of(now)},
            {"id": "c3", "date": "2020-01-01"}
        ]));

        let runs = tmp.json(&["agent-runs"], Some(&url));
        assert_eq!(texts(&runs), ["c1", "c3"]);
        assert_eq!(
            texts(&tmp.json(&["candidates", "list"], Some(&url))),
            ["c1", "c3"]
        );
    }

    #[test]
    fn unreadable_ticks_leave_the_candidates_and_report_the_gap() {
        let tmp = Tmp::new();
        tmp.seed(&[entry("c1", Timestamp::now())]);

        for url in [None, Some("http://127.0.0.1:1")] {
            for args in [&["agent-runs"][..], &["candidates", "list"]] {
                let report = tmp.json(args, url);
                assert_eq!(texts(&report), ["c1"]);
                let gaps = report["unreadable"].to_string();
                assert!(gaps.contains("candidate ticks"), "{gaps}");
            }
        }
    }

    #[test]
    fn no_log_is_no_candidates_and_an_unreadable_one_is_left_out() {
        let tmp = Tmp::new();
        let runs = tmp.json(&["agent-runs"], Some(&dashboard(json!([]))));
        assert_eq!(runs["candidates"], json!([]));

        std::fs::create_dir_all(tmp.log()).unwrap();
        let runs = tmp.json(&["agent-runs"], Some(&dashboard(json!([]))));
        assert!(runs.get("candidates").is_none());
        assert!(runs["unreadable"].to_string().contains("candidates log"));
    }

    #[test]
    fn a_broken_line_is_reported_and_costs_only_itself() {
        let tmp = Tmp::new();
        tmp.add("kept");
        let mut file = std::fs::OpenOptions::new()
            .append(true)
            .open(tmp.log())
            .unwrap();
        file.write_all(b"{\"ts\": \"cut off").unwrap();
        tmp.add("after the cut");

        let listed = tmp.list();
        assert_eq!(texts(&listed), ["kept", "after the cut"]);
        assert!(listed["unreadable"].to_string().contains("1 line"));
    }

    #[test]
    fn printed_text_is_redacted_and_fits_the_brief_schema() {
        let tmp = Tmp::new();
        tmp.add("rotate ghp_abc123 in <Fold>\nsoon");
        assert!(!std::fs::read_to_string(tmp.log()).unwrap().contains("ghp_"));

        assert_eq!(texts(&tmp.list()), ["rotate [token] in ‹Fold› soon"]);
    }

    #[test]
    fn a_relative_state_home_is_ignored() {
        let tmp = Tmp::new();
        let out = tmp
            .command(&add_args("kept under the home folder"), None)
            .env("XDG_STATE_HOME", "relative")
            .current_dir(&tmp.0)
            .output()
            .unwrap();

        assert!(out.status.success(), "{}", stderr(&out));
        assert!(tmp
            .0
            .join(".local/state/agent-log/candidates.jsonl")
            .exists());
        assert!(!tmp.0.join("relative").exists());
    }
}
