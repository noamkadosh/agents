use super::*;

fn argvs(command: &str) -> Vec<String> {
    segments(command, Path::new("/repo"))
        .iter()
        .map(Segment::text)
        .collect()
}

fn dirs(command: &str) -> Vec<String> {
    segments(command, Path::new("/repo"))
        .iter()
        .map(|s| s.dir.display().to_string())
        .collect()
}

#[test]
fn splits_chains_and_pipes() {
    assert_eq!(
        argvs("a x; b && c || d | e & f\ng"),
        ["a x", "b", "c", "d", "e", "f", "g"]
    );
}

#[test]
fn keeps_separators_inside_quotes() {
    assert_eq!(
        argvs(r#"echo "a && b" 'c; d' e\;f"#),
        ["echo a && b c; d e;f"]
    );
}

#[test]
fn keeps_redirects_together() {
    assert_eq!(argvs("make 2>&1 | tail"), ["make 2>&1", "tail"]);
}

#[test]
fn strips_env_prefixes() {
    assert_eq!(argvs("FOO=1 BAR='a b' git status"), ["git status"]);
}

#[test]
fn unwraps_rtk_forms() {
    assert_eq!(argvs("rtk git status"), ["git status"]);
    assert_eq!(argvs("rtk run 'git stash && ls'"), ["git stash", "ls"]);
    assert_eq!(argvs("rtk proxy git push"), ["git push"]);
    assert_eq!(argvs("rtk proxy FOO=1 git push"), ["git push"]);
    assert_eq!(argvs("rtk bypass git push"), ["git push"]);
    assert_eq!(argvs("rtk bypass --skip-env git push"), ["git push"]);
    assert_eq!(argvs("rtk -v git status"), ["git status"]);
    assert_eq!(argvs("rtk -vv --skip-env git status"), ["git status"]);
    assert_eq!(
        argvs("rtk --verbose run 'git stash; ls'"),
        ["git stash", "ls"]
    );
    assert_eq!(argvs("rtk run -c 'git stash && ls'"), ["git stash", "ls"]);
    assert_eq!(argvs("rtk run --command 'git stash'"), ["git stash"]);
    assert_eq!(argvs("rtk run --command='git stash'"), ["git stash"]);
    assert_eq!(
        argvs("rtk run --skip-env --shell bash -c 'git stash'"),
        ["git stash"]
    );
    assert_eq!(argvs("rtk run --shell=bash -c 'git stash'"), ["git stash"]);
    assert_eq!(argvs("rtk run --skip-env git status"), ["git status"]);
    assert_eq!(argvs("rtk err 'git stash; ls'"), ["git stash", "ls"]);
    assert_eq!(argvs("rtk test cargo test"), ["cargo test"]);
    assert_eq!(argvs("rtk summary git -c a=b log"), ["git -c a=b log"]);
    assert_eq!(redirects("rtk run '>x'"), [["x"]]);
    assert_eq!(
        argvs("rtk run 'git push origin x' 2>&1"),
        ["git push origin x"]
    );
    assert_eq!(argvs("rtk run jq . < a"), ["jq ."]);
    assert_eq!(argvs("rtk run grep '>' a"), ["grep > a"]);
}

#[test]
fn unwraps_transparent_wrappers() {
    let cases: &[(&str, &str)] = &[
        (
            "env git push --force origin main",
            "git push --force origin main",
        ),
        ("env -i FOO=1 git status", "git status"),
        ("env -u HOME git status", "git status"),
        ("env -- git status", "git status"),
        ("command git status", "git status"),
        ("command -p git status", "git status"),
        ("exec git status", "git status"),
        ("exec -a name git status", "git status"),
        ("nohup git status", "git status"),
        ("nice git status", "git status"),
        ("nice -n 5 git status", "git status"),
        ("nice -n5 git status", "git status"),
        ("timeout 30 git status", "git status"),
        ("timeout -s KILL -k 5 30 git status", "git status"),
        ("timeout --foreground 30 git status", "git status"),
        (
            "/usr/bin/env nice -n 1 timeout 5 rtk git status",
            "git status",
        ),
        ("command -v git", "command -v git"),
    ];
    for (command, expected) in cases {
        assert_eq!(argvs(command), [*expected], "{command}");
    }
}

#[test]
fn judges_commands_inside_groups_loops_and_conditionals() {
    let cases: &[(&str, &[&str])] = &[
        (
            "(git push --force origin feat)",
            &["git push --force origin feat"],
        ),
        (
            "(cd sub; git reset --hard)",
            &["cd sub", "git reset --hard"],
        ),
        ("{ git push --force; }", &["git push --force", "}"]),
        ("! git push --force", &["git push --force"]),
        ("time git push --force", &["git push --force"]),
        ("time -p git push --force", &["git push --force"]),
        (
            "for f in a; do git reset --hard; done",
            &["for f in a", "git reset --hard", "done"],
        ),
        (
            "if true; then git reset --hard; else git clean -fd; fi",
            &["true", "git reset --hard", "git clean -fd", "fi"],
        ),
        (
            "while true; do git push -f; done",
            &["true", "git push -f", "done"],
        ),
        ("echo $(git push)", &["echo $(git push)"]),
        ("diff <(ls) <(ls x)", &["diff <(ls) <(ls x)"]),
    ];
    for (command, expected) in cases {
        assert_eq!(argvs(command), *expected, "{command}");
    }
}

#[test]
fn rtk_run_rejoins_several_words_quoted() {
    assert_eq!(
        argvs("rtk run git commit -m 'a; b && c'"),
        ["git commit -m a; b && c"]
    );
    assert_eq!(argvs("rtk run git status"), ["git status"]);
}

#[test]
fn gh_words_skip_global_flag_values() {
    let args: Vec<String> = [
        "-R",
        "o/r",
        "pr",
        "--repo=x",
        "create",
        "--hostname",
        "h",
        "-t",
    ]
    .map(String::from)
    .to_vec();
    assert_eq!(gh_words(&args), ["pr", "create"]);
}

#[test]
fn unwraps_shell_dash_c() {
    assert_eq!(argvs("bash -c 'git stash; ls'"), ["git stash", "ls"]);
    assert_eq!(argvs("sh -lc \"git clean -fd\""), ["git clean -fd"]);
    assert_eq!(argvs("/bin/bash -c 'rtk git push'"), ["git push"]);
}

#[test]
fn a_shell_without_dash_c_is_left_alone() {
    assert_eq!(argvs("bash script.sh"), ["bash script.sh"]);
}

#[test]
fn cd_moves_later_segments() {
    assert_eq!(
        dirs("cd sub && git status; cd /tmp; ls"),
        ["/repo/sub", "/repo/sub", "/tmp", "/tmp"]
    );
}

#[test]
fn a_subshell_restores_the_directory_when_it_closes() {
    assert_eq!(dirs("(cd /tmp); ls"), ["/tmp", "/repo"]);
    assert_eq!(
        dirs("(cd a; (cd /tmp); ls); ls"),
        ["/repo/a", "/tmp", "/repo/a", "/repo"]
    );
    assert_eq!(dirs("{ cd /tmp; }; ls"), ["/tmp", "/tmp", "/tmp"]);
    assert_eq!(dirs("cd /tmp); ls"), ["/tmp", "/tmp"]);
}

#[test]
fn cd_inside_a_wrapper_carries_on() {
    assert_eq!(dirs("rtk run 'cd /w && git status'"), ["/w", "/w"]);
}

#[test]
fn git_dash_c_sets_the_directory_and_leaves_argv_clean() {
    let segs = segments("git -C ../other commit -m x", Path::new("/repo/sub"));
    assert_eq!(segs[0].argv, ["git", "commit", "-m", "x"]);
    assert_eq!(*segs[0].dir, *Path::new("/repo/sub/../other"));
    assert_eq!(argvs("cd /w && git -C /abs push"), ["cd /w", "git push"]);
    assert_eq!(dirs("cd /w && git -C /abs push"), ["/w", "/abs"]);
}

fn redirects(command: &str) -> Vec<Vec<String>> {
    segments(command, Path::new("/repo"))
        .into_iter()
        .map(|s| s.redirects)
        .collect()
}

#[test]
fn redirect_targets_are_found_where_the_quotes_are_known() {
    let cases: &[(&str, &[&str])] = &[
        ("echo x > a", &["a"]),
        ("echo x >a", &["a"]),
        ("echo x>a", &["a"]),
        ("echo x >> a", &["a"]),
        ("echo x &> a", &["a"]),
        ("echo x &>>a", &["a"]),
        ("make 2>err.log", &["err.log"]),
        ("make 2> err.log", &["err.log"]),
        ("echo x > 'a b'", &["a b"]),
        ("echo x >a >b", &["a", "b"]),
        ("echo x>a>b", &["a", "b"]),
        ("make 2>&1", &[]),
        ("make >&2", &[]),
        ("make >&-", &[]),
        ("make 2>&-", &[]),
        ("make >& 2", &[]),
        ("echo x >| a", &["a"]),
        ("echo x >|a", &["a"]),
        ("echo x >&a", &["a"]),
        ("echo x 1>&a", &["a"]),
        ("echo x >& a", &["a"]),
        ("echo x 2>|a", &["a"]),
        ("echo x > /dev/null", &[]),
        ("rg '>=' src", &[]),
        ("rg \"a > b\" src", &[]),
        ("echo a\\>b", &[]),
    ];
    for (command, expected) in cases {
        assert_eq!(redirects(command), vec![expected.to_vec()], "{command}");
    }
    assert_eq!(
        redirects("echo a > x; echo b &> y & echo c"),
        [vec!["x"], vec!["y"], vec![]]
    );
    assert_eq!(redirects("echo '>'| cat"), [Vec::<String>::new(), vec![]]);
    let wrapped = segments("bash -c 'echo a' > out", Path::new("/tmp"));
    assert_eq!(wrapped[0].inherited_redirects, ["/tmp/out"]);
    assert!(wrapped[0].redirects.is_empty());
}

/// Every redirect a command line makes, as (directory it is judged in, target).
fn all_redirects(command: &str) -> Vec<(String, String)> {
    segments(command, Path::new("/repo"))
        .into_iter()
        .flat_map(|s| {
            let dir = s.dir.display().to_string();
            s.redirects
                .into_iter()
                .chain(s.inherited_redirects)
                .map(move |t| (dir.clone(), t))
        })
        .collect()
}

#[test]
fn redirects_of_wrappers_groups_and_cd_open_where_the_command_starts() {
    let cases: &[(&str, &str)] = &[
        ("bash -c 'cd /tmp && ls' > sub/x", "/repo/sub/x"),
        ("bash -c 'X=1' > sub/x", "/repo/sub/x"),
        ("cd /tmp > sub/x", "sub/x"),
        ("{ cd /tmp; ls; } > sub/x", "sub/x"),
        ("( cd /tmp; ls ) > sub/x", "sub/x"),
        ("cd /w && { cd /tmp; ls; } > sub/x", "sub/x"),
    ];
    for (command, target) in cases {
        let found = all_redirects(command);
        let (dir, t) = found.last().unwrap_or_else(|| panic!("{command}: dropped"));
        let start = if command.starts_with("cd /w") {
            "/w"
        } else {
            "/repo"
        };
        let landed = join_dir(Path::new(dir), t);
        assert_eq!(
            landed,
            join_dir(Path::new(start), target),
            "{command}: {found:?}"
        );
    }
}

/// The commands the substitutions of `command` run, as (directory, text).
fn substituted(command: &str) -> Vec<(String, String)> {
    parse(command, Path::new("/repo"), true)
        .substituted
        .iter()
        .map(|s| (s.dir.display().to_string(), s.text()))
        .collect()
}

#[test]
fn live_substitutions_are_parsed_as_commands() {
    let cases: &[(&str, &[&str])] = &[
        (r#"echo "$(a x && b | c)""#, &["a x", "b", "c"]),
        ("x=$(a) y `b` <(c) >(d)", &["a", "b", "c", "d"]),
        (
            r#""$(a "$(b ')')")" "`c \"d e\"`""#,
            &["a $(b ')')", "b )", "c d e"],
        ),
        ("echo `a \\`b\\``", &["a `b`", "b"]),
        (
            "echo $(( 1<<2 + $(a) )) \"$(( $(( 2 )) + $(b) ))\"",
            &["a", "b"],
        ),
        ("bash -c 'echo \"$(a)\"'", &["a"]),
        ("rtk run 'x=$(a)'", &["a"]),
        ("cat <<EOF\n$(echo \"$(a)\")\nEOF", &["a"]),
        ("echo \"$(cat <<'EOF'\n$(a)\nEOF\n)\"", &["cat"]),
        ("echo '$(a)' \"\\$(b)\" \\`c\\` \"<(d)\" # $(e) `f`", &[]),
    ];
    for (command, expected) in cases {
        let texts: Vec<_> = substituted(command).into_iter().map(|s| s.1).collect();
        assert_eq!(&texts, expected, "{command}");
    }
}

#[test]
fn a_substitution_runs_where_its_command_does_and_keeps_its_cd_to_itself() {
    let found = substituted("cd /w && echo $(cd a && b) $(c) && d $(e)");
    let at = |dir: &str, text: &str| (dir.to_string(), text.to_string());
    assert_eq!(
        found,
        [
            at("/w/a", "cd a"),
            at("/w/a", "b"),
            at("/w", "c"),
            at("/w", "e")
        ]
    );
}

#[test]
fn malformed_substitutions_do_not_panic() {
    for command in [
        "echo $(",
        "echo \"$(a",
        "`",
        "\"`\\",
        "<(",
        "$((",
        "$(()",
        "é$(é`é",
    ] {
        substituted(command);
    }
}

#[test]
fn many_substitutions_are_handled_quickly() {
    let big = |unit: &str| unit.repeat((1 << 20) / unit.len());
    let started = std::time::Instant::now();
    for command in [
        big("$( "),
        big("\"$( "),
        big("` "),
        big("$(( "),
        big("$((x) "),
        big("$(a) `b` <(c) "),
        format!("{}{}", big("$(( "), big(")) ")),
        format!("{}{}", big("$( "), big(") ")),
        format!("echo \"{}{}\"", big("$(( "), big(")) ")),
    ] {
        substituted(&command);
    }
    assert!(started.elapsed().as_secs() < 20, "{:?}", started.elapsed());
}

#[test]
fn unterminated_quotes_do_not_panic() {
    assert_eq!(argvs("echo 'oops"), ["echo oops"]);
    assert!(argvs("").is_empty());
}

/// The work stays linear however often the shapes that make a scan look ahead repeat.
#[test]
fn a_very_large_heredoc_body_is_handled_quickly() {
    let big = |unit: &str| unit.repeat((1 << 20) / unit.len());
    let started = std::time::Instant::now();
    for body in [
        big("$( it's \"open `\n"),
        big("$((1<<2)) $(( x )\n"),
        big("\"$( \"$( ' <<\n"),
    ] {
        for command in [
            format!("cat <<EOF\n{body}EOF\n"),
            format!("cat <<'EOF'\n{body}EOF\n"),
            format!("bash <<EOF\n{body}EOF\n"),
            body.clone(),
        ] {
            segments(&command, Path::new("/repo"));
        }
    }
    segments(&big("echo \"$(date)\" "), Path::new("/repo"));
    segments(&big("cat <<A\n"), Path::new("/repo"));
    segments(&big("cat <<A\nx\nA\n"), Path::new("/repo"));
    // A trailing `nix` gives every `develop -c` pass something ahead to search for.
    let nix = "develop -c ".repeat(20_000);
    segments(
        &format!("nix develop -c {nix}nix <<A\nx\nA\n"),
        Path::new("/repo"),
    );
    // Heredocs with no command of their own, and a pipeline that is all heredocs.
    segments(&"(cat) <<'A'\nx\nA\n".repeat(4_000), Path::new("/repo"));
    segments(&"cat <<A |\nx\nA\n".repeat(20_000), Path::new("/repo"));
    let env = "env ".repeat(20_000);
    segments(&format!("{env}<<A\nx\nA\n"), Path::new("/repo"));
    assert!(started.elapsed().as_secs() < 20, "{:?}", started.elapsed());
}

/// A script in an unquoted heredoc inside `$(…)`, inside another, `levels` deep.
fn nested_scripts(levels: usize, innermost: &str) -> String {
    (1..=levels).fold(innermost.to_string(), |inner, n| {
        format!("bash <<E{n}\n$({inner}\n)\nE{n}")
    })
}

#[test]
fn deeply_nested_heredoc_scripts_are_cut_off_quickly() {
    assert!(argvs(&nested_scripts(3, "git stash")).contains(&"git stash".to_string()));
    let started = std::time::Instant::now();
    argvs(&nested_scripts(20, "git stash"));
    assert!(started.elapsed().as_secs() < 5, "{:?}", started.elapsed());
}
