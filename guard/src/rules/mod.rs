//! The rule set. A rule is one module exposing `check`; adding one is a `mod` line and a
//! `RULES` entry here, plus its fixture rows in `tests/`.
use std::panic::{catch_unwind, AssertUnwindSafe};

use crate::call::Call;
use crate::verdict::{Decision, Verdict};

mod git;
mod git_config;
mod held_out_read;
mod install;
mod launchers;
mod mail_read;
mod merge_gate;
mod planner_client;
mod planner_gate;
mod planner_url;
mod readonly_bash;
mod repo;
mod secret_scan;
mod self_approval;
mod serena_edit;
mod wrappers;
pub(crate) mod writes;

pub(crate) use planner_gate::toplevel_and_branch;

type Check = fn(&Call) -> Option<Verdict>;

/// The name is what a crash is logged under; a verdict carries its own, finer rule id.
const RULES: &[(&str, Check)] = &[
    ("mail-read", mail_read::check),
    ("held-out-read", held_out_read::check),
    ("git", git::check),
    ("readonly-bash", readonly_bash::check),
    ("install", install::check),
    ("planner-gate", planner_gate::check),
    ("self-approval", self_approval::check),
    ("merge-gate", merge_gate::check),
    ("secret-scan", secret_scan::check),
    ("serena-edit", serena_edit::check),
    // Last, so on a tie a global rule's reason is the one shown.
    ("repo", repo::check),
];

/// The strictest verdict wins: any deny beats any ask, so a repo rule can tighten a
/// global ask but never loosen anything. Ties go to the earlier rule.
/// An ask that wins in a subagent becomes a denial, since nobody is there to answer it.
/// A read-only agent reports back, so no rule's denial offers it the command to hand over.
pub fn evaluate(call: &Call) -> Option<Verdict> {
    let mut verdict = evaluate_with(call, RULES)?;
    // Only the winner is converted, so that a later rule's own denial is still the one shown.
    // `agent_type` won't do as the signal: a main session started with `--agent` has it too.
    if verdict.decision == Decision::Ask && call.agent_id.is_some() {
        verdict = verdict.refused_in_subagent();
    }
    Some(if readonly_bash::is_read_only(call) {
        verdict.without_user_override()
    } else {
        verdict
    })
}

fn evaluate_with(call: &Call, rules: &[(&str, Check)]) -> Option<Verdict> {
    let mut ask = None;
    for (name, check) in rules {
        // One rule's panic must not discard what the others already decided.
        let Ok(verdict) = catch_unwind(AssertUnwindSafe(|| check(call))) else {
            crate::log::rule_panicked(name);
            continue;
        };
        match verdict {
            Some(v) if v.decision == Decision::Deny => return Some(v),
            Some(v) if ask.is_none() => ask = Some(v),
            _ => {}
        }
    }
    ask
}

#[cfg(test)]
mod tests {
    use super::*;

    fn call() -> Call {
        Call::new("Bash".into(), serde_json::json!({}), None, None)
    }

    #[test]
    fn a_later_panic_keeps_an_earlier_ask_and_a_later_deny_still_wins() {
        let ask: Check = |_| Some(Verdict::ask("a", "ask"));
        let boom: Check = |_| panic!("boom");
        let deny: Check = |_| Some(Verdict::deny("d", "deny"));
        let (ask, boom, deny) = (("a", ask), ("boom", boom), ("d", deny));
        let v = evaluate_with(&call(), &[ask, boom]).expect("ask survives the panic");
        assert_eq!(v.decision, Decision::Ask);
        let v = evaluate_with(&call(), &[boom, ask, deny]).unwrap();
        assert_eq!(v.decision, Decision::Deny);
    }

    #[test]
    fn a_panic_is_logged_with_the_rules_name() {
        let boom: Check = |_| panic!("boom");
        evaluate_with(&call(), &[("named-rule", boom)]);
        let logged = crate::log::read_all();
        let entry = logged
            .iter()
            .find(|e| e["rule"] == "named-rule")
            .expect("a line naming the rule");
        assert_eq!(entry["kind"], "error");
        assert_eq!(entry["message"], "rule named-rule panicked");
    }
}
