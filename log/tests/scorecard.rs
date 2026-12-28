//! `agent-log scorecard`, run as the built program with a stand-in `gh`.
// Inside `cfg(test)` so the helpers may unwrap on every clippy version the repo runs.
#[cfg(test)]
#[path = "scorecard/notify.rs"]
mod notify;
#[cfg(test)]
#[path = "scorecard/transcripts.rs"]
mod transcripts;

#[cfg(test)]
mod program {
    use serde_json::{json, Value};
    use std::os::unix::fs::PermissionsExt;
    use std::path::PathBuf;
    use std::process::{Command, Output};
    use std::sync::atomic::{AtomicUsize, Ordering};

    const RUNS: &str = "actions_workflows_pr-ci.yml_runs";

    pub struct Github(pub PathBuf);

    impl Github {
        pub fn new() -> Self {
            static NEXT: AtomicUsize = AtomicUsize::new(0);
            let dir = std::env::temp_dir().join(format!(
                "agent-log-scorecard-{}-{}",
                std::process::id(),
                NEXT.fetch_add(1, Ordering::Relaxed)
            ));
            let _ = std::fs::remove_dir_all(&dir);
            std::fs::create_dir_all(dir.join("gh")).unwrap();
            std::fs::create_dir_all(dir.join(".claude/projects")).unwrap();
            let github = Self(dir);
            github.prs(&[]);
            github.runs(&[]);
            github.comments(&[]);
            github.commits(&[]);
            github
        }

        fn answer(&self, name: &str, value: &Value) {
            std::fs::write(
                self.0.join(format!("gh/{name}.json")),
                serde_json::to_string(value).unwrap(),
            )
            .unwrap();
        }

        pub fn forget(&self, name: &str) {
            std::fs::remove_file(self.0.join(format!("gh/{name}.json"))).unwrap();
        }

        pub fn prs(&self, prs: &[Value]) {
            self.answer("pulls.1", &json!(prs));
        }

        fn runs(&self, runs: &[Value]) {
            self.answer(
                RUNS,
                &json!([{"total_count": runs.len(), "workflow_runs": runs}]),
            );
        }

        fn jobs(&self, run: u64, jobs: &[(&str, &str)]) {
            let jobs: Vec<Value> = jobs
                .iter()
                .map(|(name, conclusion)| json!({"name": name, "conclusion": conclusion}))
                .collect();
            self.answer(
                &format!("actions_runs_{run}_attempts_1_jobs"),
                &json!([{"total_count": jobs.len(), "jobs": jobs}]),
            );
        }

        fn comments(&self, pages: &[Value]) {
            self.answer("pulls_comments", &json!([pages]));
        }

        fn commits(&self, commits: &[(&str, &str)]) {
            let commits: Vec<Value> = commits
                .iter()
                .map(|(sha, message)| json!({"sha": sha, "commit": {"message": message}}))
                .collect();
            self.answer("commits", &json!([commits]));
        }

        pub fn file(&self) -> PathBuf {
            self.0.join("state/scorecard.json")
        }

        pub fn run(&self, args: &[&str]) -> Output {
            let path = format!(
                "{}/tests/stand-in:{}",
                env!("CARGO_MANIFEST_DIR"),
                std::env::var("PATH").unwrap()
            );
            Command::new(env!("CARGO_BIN_EXE_agent-log"))
                .arg("scorecard")
                .args(args)
                .arg("--file")
                .arg(self.file())
                .env("PATH", path)
                .env("GH_FIXTURES", self.0.join("gh"))
                .env("HOME", &self.0)
                .output()
                .unwrap()
        }

        pub fn ok(&self, args: &[&str]) -> String {
            let out = self.run(args);
            assert!(out.status.success(), "{}", text(&out.stderr));
            text(&out.stdout)
        }

        pub fn update(&self) -> Value {
            self.ok(&["update"]);
            self.saved()
        }

        pub fn saved(&self) -> Value {
            serde_json::from_slice(&std::fs::read(self.file()).unwrap()).unwrap()
        }

        /// The table's rows as words, header left out.
        pub fn rows(&self, args: &[&str]) -> Vec<Vec<String>> {
            self.ok(args)
                .lines()
                .skip(1)
                .map(|line| line.split_whitespace().map(str::to_owned).collect())
                .collect()
        }

        fn calls(&self) -> String {
            std::fs::read_to_string(self.0.join("gh/calls")).unwrap_or_default()
        }
    }

    impl Drop for Github {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    pub fn text(bytes: &[u8]) -> String {
        String::from_utf8_lossy(bytes).into_owned()
    }

    /// A PR on branch `b<number>`, opened on 2026-12-01.
    pub fn pr(number: u64, merged_at: &str) -> Value {
        json!({
            "number": number, "title": format!("change {number}"),
            "created_at": "2026-12-01T00:00:00Z", "updated_at": merged_at, "merged_at": merged_at,
            "merge_commit_sha": format!("{number:040}"),
            "head": {"ref": format!("b{number}"), "repo": {"full_name": "noamkadosh/homelab"}},
        })
    }

    fn run(id: u64, branch: &str, created_at: &str) -> Value {
        json!({
            "id": id, "event": "pull_request", "head_branch": branch, "created_at": created_at,
            "head_repository": {"full_name": "noamkadosh/homelab"}, "conclusion": "cancelled",
        })
    }

    fn comment(pr: u64, review: u64, reply_to: Option<u64>) -> Value {
        let mut comment = json!({
            "pull_request_url": format!("https://api.github.com/repos/noamkadosh/homelab/pulls/{pr}"),
            "pull_request_review_id": review,
        });
        if let Some(id) = reply_to {
            comment["in_reply_to_id"] = json!(id);
        }
        comment
    }

    pub fn record(saved: &Value, number: u64) -> &Value {
        &saved["prs"][number.to_string()]
    }

    pub const MERGED: &str = "2026-12-17T20:00:00Z";

    #[test]
    fn reads_the_first_push_verdict_from_the_jobs_of_the_earliest_run() {
        let github = Github::new();
        github.prs(&(1..=7).map(|n| pr(n, MERGED)).collect::<Vec<_>>());
        github.runs(&[
            // Newest first, as GitHub lists them.
            run(19, "b1", "2026-12-03T00:00:00Z"),
            run(11, "b1", "2026-12-02T00:00:00Z"),
            run(12, "b2", "2026-12-02T00:00:00Z"),
            run(13, "b3", "2026-12-02T00:00:00Z"),
            run(14, "b4", "2026-12-02T00:00:00Z"),
            run(16, "b6", "2026-12-02T00:00:00Z"),
            // Outside the PR's life: an earlier PR that used the same branch name.
            run(17, "b7", "2026-11-30T00:00:00Z"),
        ]);
        github.jobs(
            11,
            &[
                ("nixfmt", "failure"),
                ("root", "cancelled"),
                ("ci", "failure"),
            ],
        );
        github.jobs(
            12,
            &[
                ("changes", "success"),
                ("root", "cancelled"),
                ("ci", "failure"),
            ],
        );
        github.jobs(
            13,
            &[
                ("changes", "success"),
                ("root", "skipped"),
                ("ci", "success"),
            ],
        );
        github.jobs(14, &[("changes", "success"), ("ci", "failure")]);
        github.jobs(16, &[("changes", "skipped"), ("ci", "skipped")]);

        let saved = github.update();

        let verdicts: Vec<&Value> = (1..=7).map(|n| &record(&saved, n)["verdict"]).collect();
        assert_eq!(
            json!(verdicts),
            json!(["fail", null, "pass", null, null, null, null])
        );
        // Week, PRs, passed, no verdict, comments, rounds, reverted.
        assert_eq!(
            github.rows(&["show"]),
            [[
                "2026-12-14",
                "7",
                "1/2",
                "50%",
                "5",
                "0",
                "0",
                "0",
                "-",
                "-",
                "0",
                "0"
            ]]
        );
    }

    #[test]
    fn counts_top_level_review_comments_and_the_reviews_that_carried_them() {
        let github = Github::new();
        github.prs(&[pr(1, MERGED), pr(2, MERGED)]);
        github.answer(
            "pulls_comments",
            &json!([
                [
                    comment(1, 100, None),
                    comment(1, 100, None),
                    comment(1, 101, Some(1))
                ],
                [comment(1, 102, None), comment(9, 103, None)],
            ]),
        );

        let saved = github.update();

        assert_eq!(record(&saved, 1)["review_comments"], 3);
        assert_eq!(record(&saved, 1)["review_rounds"], 2);
        assert_eq!(record(&saved, 2)["review_comments"], 0);
        assert_eq!(
            github.rows(&["show"]),
            [[
                "2026-12-14",
                "2",
                "0/0",
                "-",
                "2",
                "3",
                "2",
                "0",
                "-",
                "-",
                "0",
                "0"
            ]]
        );
        assert!(github
            .calls()
            .contains("--paginate --slurp repos/noamkadosh/homelab/pulls/comments"));
    }

    #[test]
    fn marks_the_pr_a_revert_commit_on_main_names() {
        let github = Github::new();
        github.prs(&(1..=6).map(|n| pr(n, MERGED)).collect::<Vec<_>>());
        let by_sha = format!("revert: drop it\n\nThis reverts commit {:040}.", 2);
        github.commits(&[
            ("f", "Revert \"Revert \"change 4 (#4)\" (#5)\" (#90)"),
            (
                "e",
                "fix: tidy (#6)\n\nA revert of this is safe. Follows #3.",
            ),
            ("d", "undo (#92)\n\nReverts noamkadosh/homelab#3"),
            ("c", "Revert \"change 4 (#4)\" (#5)"),
            ("b", &by_sha),
            ("a", "revert(972): undo #1 (#91)"),
        ]);

        let saved = github.update();

        let by: Vec<&Value> = (1..=6).map(|n| &record(&saved, n)["reverted_by"]).collect();
        assert_eq!(json!(by), json!(["a", "b", "d", "c", "f", null]));
        assert_eq!(github.rows(&["show"])[0][7], "5");
    }

    #[test]
    fn weeks_run_monday_to_sunday_in_los_angeles_across_a_dst_change() {
        let github = Github::new();
        github.prs(&[
            // Sunday 23:59 PST, then Monday 00:00 PST.
            pr(1, "2026-12-14T07:59:00Z"),
            pr(2, "2026-12-14T08:00:00Z"),
            // Clocks spring forward on 2027-03-14, so the next Monday starts at 07:00Z.
            pr(3, "2027-03-15T06:59:00Z"),
            pr(4, "2027-03-15T07:00:00Z"),
        ]);
        github.update();

        let weeks: Vec<String> = github
            .rows(&["show"])
            .into_iter()
            .map(|row| row[0].clone())
            .collect();

        assert_eq!(
            weeks,
            ["2026-12-07", "2026-12-14", "2027-03-08", "2027-03-15"]
        );
    }

    #[test]
    fn lists_the_prs_of_the_week_holding_a_date() {
        let github = Github::new();
        github.prs(&[pr(1, "2026-12-09T20:00:00Z"), pr(2, MERGED)]);
        github.runs(&[run(12, "b2", "2026-12-02T00:00:00Z")]);
        github.jobs(12, &[("changes", "failure")]);
        github.comments(&[comment(2, 100, None)]);
        github.update();

        let out = github.ok(&["show", "--week", "2026-12-20"]);
        let lines: Vec<&str> = out.lines().collect();

        assert_eq!(lines.len(), 2);
        assert_eq!(
            lines[1].split_whitespace().collect::<Vec<_>>(),
            [
                "#2",
                "2026-12-17",
                "12:00",
                "fail",
                "1",
                "1",
                "-",
                "-",
                "-",
                "change",
                "2"
            ]
        );
    }

    #[test]
    fn leaves_out_prs_that_never_merged_or_merged_before_the_start() {
        let github = Github::new();
        let mut closed = pr(2, MERGED);
        closed["merged_at"] = Value::Null;
        github.prs(&[pr(1, MERGED), closed, pr(3, "2026-11-24T07:59:00Z")]);

        let saved = github.update();

        assert_eq!(
            saved["prs"].as_object().unwrap().keys().collect::<Vec<_>>(),
            ["1"]
        );
    }

    #[test]
    fn reads_every_page_of_prs_until_they_are_older_than_the_window() {
        let github = Github::new();
        let first: Vec<Value> = (1..=100).map(|n| pr(n, MERGED)).collect();
        github.prs(&first);
        // A full page whose last entry is too old: there is no third page to ask for.
        let mut second: Vec<Value> = (101..=199).map(|n| pr(n, MERGED)).collect();
        second.push(pr(200, "2026-11-01T00:00:00Z"));
        github.answer("pulls.2", &json!(second));

        let saved = github.update();

        assert_eq!(saved["prs"].as_object().unwrap().len(), 199);
    }

    #[test]
    fn a_later_run_with_nothing_new_leaves_the_file_byte_identical() {
        let github = Github::new();
        github.prs(&[pr(1, MERGED)]);
        github.runs(&[run(11, "b1", "2026-12-02T00:00:00Z")]);
        github.jobs(11, &[("changes", "success")]);
        github.update();
        let before = std::fs::read(github.file()).unwrap();
        let written = std::fs::metadata(github.file())
            .unwrap()
            .modified()
            .unwrap();
        // GitHub forgets the run and a later one passes for the earliest: the verdict stays.
        github.runs(&[run(19, "b1", "2026-12-03T00:00:00Z")]);
        github.jobs(19, &[("changes", "failure")]);

        github.ok(&["update"]);

        assert_eq!(std::fs::read(github.file()).unwrap(), before);
        assert_eq!(
            std::fs::metadata(github.file())
                .unwrap()
                .modified()
                .unwrap(),
            written
        );
    }

    #[test]
    fn a_later_run_adds_new_prs_and_keeps_old_ones() {
        let github = Github::new();
        github.prs(&[pr(1, MERGED)]);
        github.update();
        github.prs(&[pr(2, "2027-01-20T00:00:00Z")]);
        github.commits(&[("a", "revert: undo #1")]);

        let saved = github.update();

        assert_eq!(record(&saved, 1)["reverted_by"], "a");
        assert_eq!(record(&saved, 2)["title"], "change 2");
    }

    #[test]
    fn saves_privately_and_leaves_no_temporary_file() {
        let github = Github::new();
        github.prs(&[pr(1, MERGED)]);

        assert_eq!(github.update()["version"], 1);

        let dir = github.file().parent().unwrap().to_owned();
        let mut names: Vec<_> = std::fs::read_dir(&dir)
            .unwrap()
            .map(|entry| entry.unwrap().file_name())
            .collect();
        names.sort();
        assert_eq!(names, ["scorecard.json", "scorecard.json.lock"]);
        let mode = |path: &PathBuf| std::fs::metadata(path).unwrap().permissions().mode() & 0o777;
        assert_eq!(mode(&github.file()), 0o600);
        assert_eq!(mode(&dir), 0o700);
    }

    #[test]
    fn a_failing_github_call_is_an_error_that_keeps_earlier_results() {
        let github = Github::new();
        github.prs(&[pr(1, MERGED)]);
        github.update();
        let before = std::fs::read(github.file()).unwrap();
        github.prs(&[pr(1, MERGED), pr(2, MERGED)]);
        github.forget("commits");

        let out = github.run(&["update"]);

        assert_eq!(out.status.code(), Some(1));
        let error = text(&out.stderr);
        assert!(error.contains("not collected: GitHub"), "{error}");
        assert!(error.contains("HTTP 404"), "{error}");
        assert_eq!(std::fs::read(github.file()).unwrap(), before);
    }

    #[test]
    fn a_failing_first_run_saves_nothing() {
        let github = Github::new();
        github.forget("pulls.1");

        assert_eq!(github.run(&["update"]).status.code(), Some(1));
        assert!(!github.file().exists());
    }

    #[test]
    fn never_replaces_a_saved_file_it_cannot_read() {
        for saved in [
            "{",
            r#"{"version":2,"prs":{}}"#,
            r#"{"version":1,"prs":{},"x":1}"#,
        ] {
            let github = Github::new();
            std::fs::create_dir_all(github.file().parent().unwrap()).unwrap();
            std::fs::write(github.file(), saved).unwrap();

            for action in ["update", "show"] {
                let out = github.run(&[action]);

                assert_eq!(out.status.code(), Some(1), "{saved}");
                assert!(text(&out.stderr).contains("scorecard.json"));
            }
            assert_eq!(std::fs::read_to_string(github.file()).unwrap(), saved);
        }
    }

    #[test]
    fn a_second_update_fails_at_once_while_one_is_running() {
        let github = Github::new();
        github.prs(&[pr(1, MERGED)]);
        github.update();
        let (before, calls) = (std::fs::read(github.file()).unwrap(), github.calls());
        github.prs(&[pr(1, MERGED), pr(2, MERGED)]);
        let lock = std::fs::File::open(github.file().with_extension("json.lock")).unwrap();
        lock.lock().unwrap();

        let out = github.run(&["update"]);

        assert_eq!(out.status.code(), Some(1));
        let error = text(&out.stderr);
        assert!(error.contains("another update is running"), "{error}");
        assert_eq!(std::fs::read(github.file()).unwrap(), before);
        assert_eq!(github.calls(), calls);
        drop(lock);
        github.ok(&["update"]);
    }

    #[test]
    fn rejects_a_week_of_a_date_that_does_not_exist() {
        let github = Github::new();
        github.prs(&[pr(1, MERGED)]);
        github.update();

        let out = github.run(&["show", "--week", "2026-13-01"]);

        assert_eq!(out.status.code(), Some(1));
        assert!(text(&out.stderr).contains("--week: expected a date"));
    }

    #[test]
    fn show_reads_only_the_saved_file() {
        let github = Github::new();
        github.prs(&[pr(1, MERGED)]);
        github.update();
        let calls = github.calls();

        github.ok(&["show"]);
        github.ok(&["show", "--week", "2026-12-14"]);

        assert_eq!(github.calls(), calls);
    }

    #[test]
    fn show_says_to_update_first_when_nothing_is_saved() {
        let out = Github::new().run(&["show"]);

        assert_eq!(out.status.code(), Some(1));
        assert!(text(&out.stderr).contains("scorecard update"));
    }
}
