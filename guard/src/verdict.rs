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
    /// Whether a denial tells the agent to hand the user the command to run themselves. A rule
    /// turns it off where that would hand over protected data or contradict its own route, and
    /// `evaluate` turns it off for read-only agents.
    pub user_override: bool,
}

impl Verdict {
    pub fn deny(rule: &str, reason: impl Into<String>) -> Self {
        Self {
            rule: rule.into(),
            decision: Decision::Deny,
            reason: reason.into(),
            user_override: true,
        }
    }

    pub fn ask(rule: &str, reason: impl Into<String>) -> Self {
        Self {
            rule: rule.into(),
            decision: Decision::Ask,
            reason: reason.into(),
            user_override: true,
        }
    }

    pub fn without_user_override(mut self) -> Self {
        self.user_override = false;
        self
    }
}
