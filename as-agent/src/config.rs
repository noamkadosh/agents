use serde::Deserialize;
use std::io::ErrorKind;
use std::path::PathBuf;

#[derive(Clone, Copy)]
pub enum Role {
    Author,
    Reviewer,
}

impl Role {
    pub fn name(self) -> &'static str {
        match self {
            Self::Author => "author",
            Self::Reviewer => "reviewer",
        }
    }
}

#[derive(Deserialize, Clone)]
#[serde(deny_unknown_fields)]
pub struct Settings {
    pub app_id: String,
    pub key_file: PathBuf,
}

/// Unknown keys are refused: a misspelt role would otherwise run as the user.
#[derive(Deserialize, Default)]
#[serde(deny_unknown_fields)]
pub struct Config {
    author: Option<Settings>,
    reviewer: Option<Settings>,
}

impl Config {
    pub fn role(&self, role: Role) -> Option<Settings> {
        match role {
            Role::Author => self.author.clone(),
            Role::Reviewer => self.reviewer.clone(),
        }
    }
}

pub fn load() -> Result<Config, String> {
    let set = |name| std::env::var_os(name).filter(|v| !v.is_empty());
    let named = set("AS_AGENT_CONFIG").map(PathBuf::from);
    let is_named = named.is_some();
    let path = named
        .or_else(|| {
            set("XDG_CONFIG_HOME")
                .map(PathBuf::from)
                .or_else(|| set("HOME").map(|home| PathBuf::from(home).join(".config")))
                .map(|dir| dir.join("as-agent/config.json"))
        })
        .ok_or("neither AS_AGENT_CONFIG nor HOME is set")?;
    let failed = |e: String| format!("{}: {e}", path.display());
    match std::fs::read_to_string(&path) {
        Ok(text) => serde_json::from_str(&text).map_err(|e| failed(e.to_string())),
        // A link that leads nowhere is a broken setup, not an absent one.
        Err(e)
            if e.kind() == ErrorKind::NotFound && !is_named && path.symlink_metadata().is_err() =>
        {
            Ok(Config::default())
        }
        Err(e) => Err(failed(e.to_string())),
    }
}
