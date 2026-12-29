#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Decision {
    Deny,
    Ask,
}

impl Decision {
    pub fn as_str(self) -> &'static str {
        match self {
            Decision::Deny => "deny",
            Decision::Ask => "ask",
        }
    }
}

#[derive(Debug)]
pub struct Verdict {
    pub rule: String,
    pub decision: Decision,
    pub reason: String,
    /// What follows the reason when the decision is put to the user, and only then.
    pub question: Option<&'static str>,
    /// Set on what would have been a question, had a user been there to answer it.
    pub unanswerable: bool,
    /// Whether a denial tells the agent to hand the user the command to run themselves. A rule
    /// turns it off where that would hand over protected data or contradict its own route, and
    /// `evaluate` turns it off for read-only agents and for a refused question.
    pub user_override: bool,
}

impl Verdict {
    pub fn deny(rule: &str, reason: impl Into<String>) -> Self {
        Self {
            rule: rule.into(),
            decision: Decision::Deny,
            reason: reason.into(),
            question: None,
            unanswerable: false,
            user_override: true,
        }
    }

    pub fn ask(rule: &str, reason: impl Into<String>) -> Self {
        Self {
            rule: rule.into(),
            decision: Decision::Ask,
            reason: reason.into(),
            question: None,
            unanswerable: false,
            user_override: true,
        }
    }

    pub fn with_question(mut self, question: &'static str) -> Self {
        self.question = Some(question);
        self
    }

    /// The denial a subagent gets in place of a question.
    pub fn refused_in_subagent(mut self) -> Self {
        self.decision = Decision::Deny;
        self.reason.push_str(
            " Nobody can approve this in a subagent: use the alternative, not another \
             form of the same call, or report the exact command to your caller.",
        );
        self.question = None;
        self.unanswerable = true;
        self.without_user_override()
    }

    pub fn without_user_override(mut self) -> Self {
        self.user_override = false;
        self
    }
}
