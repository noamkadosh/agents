use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use base64::Engine;
use serde_json::{json, Value};
use std::io::{BufRead, BufReader, Read, Write};
use std::net::TcpListener;
use std::path::PathBuf;
use std::process::{Command, Output};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, OnceLock};

pub const TOKEN: &str = "ghs_secretInstallationToken";

#[derive(Clone)]
pub struct Request {
    pub line: String,
    pub headers: Vec<String>,
    pub body: String,
}

impl Request {
    pub fn header(&self, name: &str) -> Option<&str> {
        self.headers.iter().find_map(|header| {
            let (key, value) = header.split_once(':')?;
            key.eq_ignore_ascii_case(name).then(|| value.trim())
        })
    }

    pub fn jwt(&self) -> &str {
        self.header("authorization")
            .unwrap()
            .strip_prefix("Bearer ")
            .unwrap()
    }
}

type Routes = Arc<Mutex<Vec<(&'static str, u16, Value)>>>;

/// One scratch directory, its pretend GitHub and its record of what reached it.
pub struct Fixture {
    pub dir: PathBuf,
    pub api: String,
    routes: Routes,
    requests: Arc<Mutex<Vec<Request>>>,
}

/// An RSA key in the form GitHub hands out, made once per test run.
pub fn private_key() -> &'static str {
    static KEY: OnceLock<String> = OnceLock::new();
    KEY.get_or_init(|| {
        let out = Command::new("openssl")
            .args(["genrsa", "-traditional", "2048"])
            .output()
            .unwrap();
        assert!(out.status.success());
        String::from_utf8(out.stdout).unwrap()
    })
}

impl Fixture {
    /// Both Apps configured and installed on the origin repo, `acme/widgets`.
    pub fn new() -> Self {
        static NEXT: AtomicUsize = AtomicUsize::new(0);
        let n = NEXT.fetch_add(1, Ordering::Relaxed);
        let dir = std::env::temp_dir().join(format!("as-agent-{}-{n}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();

        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let api = format!("http://{}", listener.local_addr().unwrap());
        let routes: Routes = Arc::default();
        let requests: Arc<Mutex<Vec<Request>>> = Arc::default();
        let (served, seen) = (routes.clone(), requests.clone());
        std::thread::spawn(move || {
            for stream in listener.incoming() {
                let mut stream = stream.unwrap();
                let mut reader = BufReader::new(stream.try_clone().unwrap());
                let mut lines = Vec::new();
                loop {
                    let mut line = String::new();
                    reader.read_line(&mut line).unwrap();
                    if line.trim_end().is_empty() {
                        break;
                    }
                    lines.push(line.trim_end().to_owned());
                }
                let line = lines.remove(0).replace(" HTTP/1.1", "");
                let mut request = Request {
                    line,
                    headers: lines,
                    body: String::new(),
                };
                let length = request
                    .header("content-length")
                    .map_or(0, |v| v.parse().unwrap());
                let mut body = vec![0; length];
                reader.read_exact(&mut body).unwrap();
                request.body = String::from_utf8(body).unwrap();
                let (status, answer) = served
                    .lock()
                    .unwrap()
                    .iter()
                    .rev()
                    .find(|(route, ..)| *route == request.line)
                    .map_or((404, json!({"message": "Not Found"})), |(_, s, a)| {
                        (*s, a.clone())
                    });
                seen.lock().unwrap().push(request);
                let location = answer["location"]
                    .as_str()
                    .map_or(String::new(), |to| format!("Location: {to}\r\n"));
                let answer = answer.to_string();
                write!(
                    stream,
                    "HTTP/1.1 {status} X\r\n{location}Content-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{answer}",
                    answer.len()
                )
                .unwrap();
            }
        });

        let fixture = Self {
            dir,
            api,
            routes,
            requests,
        };
        fixture.write("key.pem", private_key());
        fixture.write("origin", "git@github.com:acme/widgets.git\n");
        fixture.configure(json!({
            "author": {"app_id": "Iv1.author", "key_file": fixture.path("key.pem")},
            "reviewer": {"app_id": "222", "key_file": fixture.path("key.pem")},
        }));
        fixture.installed("acme/widgets");
        fixture
    }

    pub fn path(&self, name: &str) -> String {
        self.dir.join(name).to_str().unwrap().to_owned()
    }

    pub fn write(&self, name: &str, content: &str) {
        std::fs::write(self.dir.join(name), content).unwrap();
    }

    pub fn configure(&self, config: Value) {
        self.write("config.json", &config.to_string());
    }

    pub fn route(&self, line: &'static str, status: u16, answer: Value) {
        self.routes.lock().unwrap().push((line, status, answer));
    }

    pub fn installed(&self, repo: &str) {
        let line = format!("GET /repos/{repo}/installation").leak();
        self.route(line, 200, json!({"id": 7}));
        self.route(
            "POST /app/installations/7/access_tokens",
            201,
            json!({"token": TOKEN}),
        );
        self.route("GET /app", 200, json!({"slug": "acme-agent"}));
    }

    pub fn command(&self, args: &[&str]) -> Command {
        let stand_in = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/stand-in");
        let mut command = Command::new(env!("CARGO_BIN_EXE_as-agent"));
        command
            .args(args)
            .current_dir(&self.dir)
            .env_clear()
            .env("PATH", stand_in)
            .env("FAKE", &self.dir)
            .env("AS_AGENT_CONFIG", self.path("config.json"))
            .env("AS_AGENT_API_URL", &self.api);
        command
    }

    pub fn run(&self, args: &[&str]) -> Ran {
        Ran::from(self.command(args).output().unwrap())
    }

    /// What the child was run with; empty when it never ran.
    pub fn child(&self) -> String {
        std::fs::read_to_string(self.dir.join("child.log")).unwrap_or_default()
    }

    pub fn requests(&self) -> Vec<Request> {
        self.requests.lock().unwrap().clone()
    }

    pub fn lines(&self) -> Vec<String> {
        self.requests().into_iter().map(|r| r.line).collect()
    }

    /// The JWT's claims, after `openssl` has verified its signature.
    pub fn claims(&self, jwt: &str) -> (Value, Value) {
        let parts: Vec<&str> = jwt.split('.').collect();
        let [header, claims, signature] = parts[..] else {
            unreachable!("not a JWT")
        };
        self.write("signed", &format!("{header}.{claims}"));
        std::fs::write(
            self.dir.join("signature"),
            URL_SAFE_NO_PAD.decode(signature).unwrap(),
        )
        .unwrap();
        let openssl = |args: &[&str]| {
            let out = Command::new("openssl")
                .args(args)
                .current_dir(&self.dir)
                .output()
                .unwrap();
            assert!(out.status.success(), "openssl {args:?} failed");
        };
        openssl(&["rsa", "-in", "key.pem", "-pubout", "-out", "pub.pem"]);
        openssl(&[
            "dgst",
            "-sha256",
            "-verify",
            "pub.pem",
            "-signature",
            "signature",
            "signed",
        ]);
        let read = |part| serde_json::from_slice(&URL_SAFE_NO_PAD.decode(part).unwrap()).unwrap();
        (read(header), read(claims))
    }
}

impl Drop for Fixture {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

pub struct Ran {
    pub code: i32,
    pub out: String,
    pub err: String,
}

impl From<Output> for Ran {
    fn from(output: Output) -> Self {
        Self {
            code: output.status.code().unwrap(),
            out: String::from_utf8(output.stdout).unwrap(),
            err: String::from_utf8(output.stderr).unwrap(),
        }
    }
}
