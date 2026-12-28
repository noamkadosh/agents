//! `agent-guard`: the PreToolUse hook that enforces agent rules (ADR 5). Best effort, not a sandbox.
mod call;
mod cap;
mod compare;
mod log;
mod normalise;
mod post_tool_use;
mod report;
mod rules;
mod subagent_stop;
mod util;
mod verdict;

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    match args.first().map(String::as_str) {
        Some("pre-tool-use") => pre_tool_use(),
        Some("fp") => match args.get(1) {
            Some(id) => {
                log::false_positive(id, &args[2..].join(" "));
                println!("marked {id} as a false positive");
            }
            None => {
                eprintln!("usage: agent-guard fp <id> [note]");
                std::process::exit(2);
            }
        },
        Some("fixed") => match args.get(1) {
            Some(rule) => fixed(rule),
            None => {
                eprintln!("usage: agent-guard fixed <rule>");
                std::process::exit(2);
            }
        },
        Some("post-tool-use") => post_tool_use(),
        Some("subagent-stop") => subagent_stop(),
        Some("report") => report::run(),
        Some("compare") => std::process::exit(compare::run(&args[1..])),
        _ => {
            eprintln!("usage: agent-guard pre-tool-use | post-tool-use | subagent-stop | fp <id> [note] | fixed <rule> | report | compare <old> <new>");
            std::process::exit(2);
        }
    }
}

/// Only a rule with a logged block is known: repo rules are named by each repo's file, so
/// no list in the binary could hold them.
fn fixed(rule: &str) {
    if !log::read_all()
        .iter()
        .any(|e| e["id"].is_string() && e["rule"] == rule)
    {
        eprintln!("unknown rule {rule}: no logged block names it (see `agent-guard report`)");
        std::process::exit(2);
    }
    log::fixed(rule);
    println!("marked {rule}'s false positives so far as fixed");
}

/// Reads hook JSON on stdin. Anything that goes wrong allows the call and logs why.
fn pre_tool_use() {
    cap::arm(cap::Hook::PreToolUse);
    let Some(input) = util::read_stdin() else {
        return;
    };
    let call = match call::Call::parse(&input) {
        Ok(call) => call,
        Err(e) => {
            log::error_coded(
                "malformed-hook-input",
                &format!("malformed hook input: {e}"),
            );
            return;
        }
    };
    cap::judging(&call);
    let verdict = rules::evaluate(&call);
    cap::settle();
    if let Some(verdict) = verdict {
        println!("{}", log::record_and_render(&call, &verdict));
    }
}

/// Reads hook JSON on stdin; see `post_tool_use`.
fn post_tool_use() {
    cap::arm(cap::Hook::PostToolUse);
    if let Some(input) = util::read_stdin() {
        post_tool_use::run(&input);
    }
    cap::settle();
}

/// Reads hook JSON on stdin; see `subagent_stop`.
fn subagent_stop() {
    cap::arm(cap::Hook::SubagentStop);
    if let Some(input) = util::read_stdin() {
        subagent_stop::run(&input);
    }
    cap::settle();
}
