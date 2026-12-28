//! Signing in as an App. No error here carries a response body, a header or the key: any of them could
//! hold the JWT or a token.

use crate::config::{Role, Settings};
use crate::repo::{Found, Repo};
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use base64::Engine;
use ring::rand::SystemRandom;
use ring::signature::{RsaKeyPair, RSA_PKCS1_SHA256};
use rustls_pki_types::pem::PemObject;
use rustls_pki_types::PrivateKeyDer;
use serde_json::{json, Value};
use std::net::SocketAddr;
use std::path::Path;
use std::time::{Duration, SystemTime, UNIX_EPOCH};
use ureq::RequestBuilder;

pub struct App {
    agent: ureq::Agent,
    base: String,
    jwt: String,
}

/// The JWT GitHub takes as an App's sign-in: RS256, backdated for clock drift, ten minutes at most.
fn sign(settings: &Settings) -> Result<String, String> {
    let path: &Path = &settings.key_file;
    let bad = |why: &str| format!("the App's private key {}: {why}", path.display());
    let pem = std::fs::read(path).map_err(|e| bad(&e.to_string()))?;
    let malformed = || bad("not a usable RSA private key in PEM form");
    let key = match PrivateKeyDer::from_pem_slice(&pem).map_err(|_| malformed())? {
        PrivateKeyDer::Pkcs1(der) => RsaKeyPair::from_der(der.secret_pkcs1_der()),
        PrivateKeyDer::Pkcs8(der) => RsaKeyPair::from_pkcs8(der.secret_pkcs8_der()),
        _ => return Err(malformed()),
    }
    .map_err(|_| malformed())?;

    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_err(|e| e.to_string())?
        .as_secs();
    let encode = |value: Value| URL_SAFE_NO_PAD.encode(value.to_string());
    let signed = format!(
        "{}.{}",
        encode(json!({"alg": "RS256", "typ": "JWT"})),
        encode(json!({"iat": now - 60, "exp": now + 540, "iss": settings.app_id}))
    );
    let mut signature = vec![0; key.public().modulus_len()];
    key.sign(
        &RSA_PKCS1_SHA256,
        &SystemRandom::new(),
        signed.as_bytes(),
        &mut signature,
    )
    .map_err(|_| bad("signing failed"))?;
    Ok(format!("{signed}.{}", URL_SAFE_NO_PAD.encode(signature)))
}

/// Exactly what each role may do, whatever the App was granted.
fn permissions(role: Role) -> Value {
    match role {
        Role::Author => json!({
            "actions": "read", "checks": "read", "contents": "write",
            "issues": "write", "pull_requests": "write", "workflows": "write"
        }),
        Role::Reviewer => json!({"checks": "write", "contents": "read", "pull_requests": "write"}),
    }
}

fn hint(status: u16) -> &'static str {
    match status {
        401 => "check that the app_id and the private key belong to the same App",
        403 => "GitHub refused: the App may be suspended, or rate limited",
        404 => "check the app_id, and that the App is still installed on the repo",
        422 => "check that the App has every permission its role needs, and that the installation accepted them",
        _ => "try again, or check githubstatus.com",
    }
}

/// Only github.com's API, or a stand-in on this machine: the sign-in goes to it.
fn api_base() -> Result<String, String> {
    const GITHUB: &str = "https://api.github.com";
    let Ok(base) = std::env::var("AS_AGENT_API_URL") else {
        return Ok(GITHUB.to_owned());
    };
    let loopback = base
        .strip_prefix("http://")
        .or_else(|| base.strip_prefix("https://"))
        .and_then(|address| address.parse::<SocketAddr>().ok())
        .is_some_and(|address| address.ip().is_loopback());
    if base == GITHUB || loopback {
        Ok(base)
    } else {
        Err(format!(
            "AS_AGENT_API_URL is refused: only {GITHUB} or a loopback address"
        ))
    }
}

fn headers<B>(request: RequestBuilder<B>, bearer: &str) -> RequestBuilder<B> {
    request
        .header("Authorization", bearer)
        .header("Accept", "application/vnd.github+json")
        .header("X-GitHub-Api-Version", "2026-03-10")
}

/// What GitHub answered, and where it sent the request on the way.
struct Answer {
    status: u16,
    /// Read only when the status is the wanted one.
    body: Value,
    redirected_to: Option<String>,
}

impl App {
    pub fn new(settings: &Settings) -> Result<Self, String> {
        let base = api_base()?;
        let agent = ureq::Agent::config_builder()
            .http_status_as_error(false)
            // ureq drops Authorization on a redirect, so they are followed here.
            .max_redirects(0)
            .timeout_global(Some(Duration::from_secs(20)))
            .user_agent("as-agent")
            .build()
            .into();
        Ok(Self {
            agent,
            base,
            jwt: sign(settings)?,
        })
    }

    fn call(&self, path: &str, body: Option<&Value>, want: u16) -> Result<Answer, String> {
        let mut url = format!("{}{path}", self.base);
        let bearer = format!("Bearer {}", self.jwt);
        let mut redirected_to = None;
        for _ in 0..3 {
            let sent = match body {
                Some(body) => headers(self.agent.post(&url), &bearer).send(body.to_string()),
                None => headers(self.agent.get(&url), &bearer).call(),
            };
            let mut response = sent.map_err(|e| format!("could not reach GitHub at {url}: {e}"))?;
            let status = response.status().as_u16();
            if body.is_none() && matches!(status, 301 | 302 | 307 | 308) {
                let to = response
                    .headers()
                    .get("location")
                    .and_then(|to| to.to_str().ok())
                    // The sign-in goes to the API's own scheme and host only.
                    .and_then(|to| to.strip_prefix(&self.base))
                    .filter(|to| to.starts_with('/'))
                    .ok_or_else(|| {
                        format!("GitHub {path}: a redirect away from the API, not followed")
                    })?;
                url = format!("{}{to}", self.base);
                redirected_to = Some(to.to_owned());
                continue;
            }
            let body = if status == want {
                let text = response
                    .body_mut()
                    .read_to_string()
                    .map_err(|e| format!("GitHub {path}: {e}"))?;
                // serde_json's message can quote the input, which may hold a token.
                serde_json::from_str(&text)
                    .map_err(|_| format!("GitHub {path}: the answer is not JSON"))?
            } else {
                Value::Null
            };
            return Ok(Answer {
                status,
                body,
                redirected_to,
            });
        }
        Err(format!("GitHub {path}: too many redirects"))
    }

    fn refused(path: &str, status: u16) -> String {
        format!("GitHub answered {status} to {path}: {}", hint(status))
    }

    /// `None` when the App is not installed on the repo. A renamed repo it is installed on is an
    /// error: the token and the remote would name different repos.
    pub fn installation(&self, repo: &Repo) -> Result<Option<u64>, String> {
        let path = format!("/repos/{repo}/installation");
        let answer = self.call(&path, None, 200)?;
        match answer.status {
            200 => {
                let id = answer.body["id"]
                    .as_u64()
                    .ok_or_else(|| format!("GitHub {path}: no installation id"))?;
                match answer.redirected_to {
                    Some(to) => Err(self.renamed(repo, id, &to)),
                    None => Ok(Some(id)),
                }
            }
            // A 404 also answers an app_id GitHub has no App for, so sign in once before believing it.
            404 => self.login().map(|_| None),
            status => Err(Self::refused(&path, status)),
        }
    }

    fn renamed(&self, repo: &Repo, installation: u64, to: &str) -> String {
        // The redirect names the repo by id; a token limited to it comes with its name.
        let name = to
            .strip_prefix("/repositories/")
            .and_then(|rest| rest.split('/').next())
            .and_then(|id| id.parse::<u64>().ok())
            .and_then(|id| {
                let body = json!({"repository_ids": [id], "permissions": {"metadata": "read"}});
                let answer = self.mint(installation, &body).ok()?;
                let name = answer["repositories"][0]["full_name"].as_str()?;
                match crate::repo::named(name) {
                    Ok(Found::Repo(new)) => Some(new),
                    _ => None,
                }
            });
        match name {
            Some(new) => {
                let prefix = repo.prefix.as_deref().unwrap_or("https://github.com/");
                format!(
                    "{repo} was renamed to {new}: update origin (`git remote set-url origin {prefix}{new}.git`), or name {new} in the command"
                )
            }
            None => format!("{repo} was renamed or moved: update origin to its new name"),
        }
    }

    fn mint(&self, installation: u64, body: &Value) -> Result<Value, String> {
        let path = format!("/app/installations/{installation}/access_tokens");
        let answer = self.call(&path, Some(body), 201)?;
        match answer.status {
            201 => Ok(answer.body),
            status => Err(Self::refused(&path, status)),
        }
    }

    /// A token for this one repo, which GitHub ends after an hour.
    pub fn token(&self, installation: u64, repo: &Repo, role: Role) -> Result<String, String> {
        let body = json!({"repositories": [repo.name], "permissions": permissions(role)});
        self.mint(installation, &body)?["token"]
            .as_str()
            .filter(|token| !token.is_empty())
            .map(str::to_owned)
            .ok_or_else(|| "GitHub gave no token in its answer".to_owned())
    }

    pub fn login(&self) -> Result<String, String> {
        let answer = self.call("/app", None, 200)?;
        match answer.status {
            200 => answer.body["slug"]
                .as_str()
                .map(|slug| format!("{slug}[bot]"))
                .ok_or_else(|| "GitHub /app: no slug".to_owned()),
            status => Err(Self::refused("/app", status)),
        }
    }
}
