//! A pretend github.com for a real `git`: an HTTP proxy that ends TLS itself and hands each
//! request to `git http-backend`.

use crate::fixture::{Fixture, Ran, TOKEN};
use base64::engine::general_purpose::STANDARD;
use base64::Engine;
use rustls::pki_types::pem::PemObject;
use rustls::pki_types::{CertificateDer, PrivateKeyDer};
use std::io::{BufRead, BufReader, Read, Write};
use std::net::{TcpListener, TcpStream};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::{Arc, Mutex};

#[derive(Debug)]
pub struct Hit {
    pub path: String,
    pub authorization: Option<String>,
}

pub struct GitHub {
    pub f: Fixture,
    hits: Arc<Mutex<Vec<Hit>>>,
    pub checkout: PathBuf,
    path: String,
}

pub fn app_login() -> String {
    format!(
        "Basic {}",
        STANDARD.encode(format!("x-access-token:{TOKEN}"))
    )
}

/// The App's user name with no password: curl offers it first, as the URL names the user. It says
/// nothing, and is here to keep curl from taking another login out of `~/.netrc`.
pub fn app_name_only() -> String {
    format!("Basic {}", STANDARD.encode("x-access-token:"))
}

fn head(reader: &mut impl BufRead) -> Vec<String> {
    let mut lines = Vec::new();
    loop {
        let mut line = String::new();
        if reader.read_line(&mut line).unwrap_or(0) == 0 || line.trim_end().is_empty() {
            return lines;
        }
        lines.push(line.trim_end().to_owned());
    }
}

fn header<'a>(lines: &'a [String], name: &str) -> Option<&'a str> {
    lines.iter().find_map(|line| {
        let (key, value) = line.split_once(':')?;
        key.eq_ignore_ascii_case(name).then(|| value.trim())
    })
}

fn serve(mut tcp: TcpStream, tls: Arc<rustls::ServerConfig>, root: &Path, hits: &Mutex<Vec<Hit>>) {
    head(&mut BufReader::new(tcp.try_clone().unwrap()));
    tcp.write_all(b"HTTP/1.1 200 OK\r\n\r\n").unwrap();
    let connection = rustls::ServerConnection::new(tls).unwrap();
    let mut reader = BufReader::new(rustls::StreamOwned::new(connection, tcp));
    let lines = head(&mut reader);
    let Some(first) = lines.first() else { return };
    let mut words = first.split(' ');
    let (method, target) = (words.next().unwrap(), words.next().unwrap());
    let (path, query) = target.split_once('?').unwrap_or((target, ""));
    let mut body = vec![0; header(&lines, "content-length").map_or(0, |v| v.parse().unwrap())];
    reader.read_exact(&mut body).unwrap();
    let authorization = header(&lines, "authorization").map(str::to_owned);
    hits.lock().unwrap().push(Hit {
        path: path.to_owned(),
        authorization: authorization.clone(),
    });
    let mut stream = reader.into_inner();
    let answer = if authorization == Some(app_login()) {
        let mut backend = Command::new("git")
            .arg("http-backend")
            .env("GIT_PROJECT_ROOT", root)
            .env("GIT_HTTP_EXPORT_ALL", "1")
            .env("REMOTE_USER", "app")
            .env("REQUEST_METHOD", method)
            .env("PATH_INFO", path)
            .env("QUERY_STRING", query)
            .env("CONTENT_TYPE", header(&lines, "content-type").unwrap_or(""))
            .env("CONTENT_LENGTH", body.len().to_string())
            .env(
                "HTTP_CONTENT_ENCODING",
                header(&lines, "content-encoding").unwrap_or(""),
            )
            .env("GIT_PROTOCOL", header(&lines, "git-protocol").unwrap_or(""))
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()
            .unwrap();
        backend.stdin.take().unwrap().write_all(&body).unwrap();
        let out = backend.wait_with_output().unwrap().stdout;
        let end = out.windows(4).position(|w| w == b"\r\n\r\n").unwrap();
        let headers = String::from_utf8(out[..end].to_vec()).unwrap();
        let mut answer = format!(
            "HTTP/1.1 200 OK\r\n{headers}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
            out.len() - end - 4
        )
        .into_bytes();
        answer.extend(&out[end + 4..]);
        answer
    } else {
        b"HTTP/1.1 401 No\r\nWWW-Authenticate: Basic realm=\"x\"\r\nContent-Length: 0\r\nConnection: close\r\n\r\n".to_vec()
    };
    stream.write_all(&answer).unwrap();
    stream.conn.send_close_notify();
    let _ = stream.flush();
}

impl GitHub {
    /// `acme/widgets` and `other/repo` served, and a checkout of one commit whose origin is the
    /// SSH URL of the first.
    pub fn new() -> Self {
        let f = Fixture::new();
        let out = Command::new("openssl")
            .args([
                "req",
                "-x509",
                "-newkey",
                "rsa:2048",
                "-nodes",
                "-days",
                "1",
                "-subj",
                "/CN=github.com",
                "-addext",
                "subjectAltName=DNS:github.com,DNS:example.invalid",
                "-keyout",
                "tls.key",
                "-out",
                "tls.crt",
            ])
            .current_dir(&f.dir)
            .output()
            .unwrap();
        assert!(out.status.success());
        let certs = vec![CertificateDer::from_pem_file(f.dir.join("tls.crt")).unwrap()];
        let key = PrivateKeyDer::from_pem_file(f.dir.join("tls.key")).unwrap();
        #[expect(
            deprecated,
            reason = "rustls wants a post-quantum provider, which a loopback stand-in has no use for"
        )]
        let tls = Arc::new(
            rustls::ServerConfig::builder()
                .with_no_client_auth()
                .with_single_cert(certs, key)
                .unwrap(),
        );
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let proxy = format!("http://{}", listener.local_addr().unwrap());
        let hits: Arc<Mutex<Vec<Hit>>> = Arc::default();
        let (root, seen) = (f.dir.join("served"), hits.clone());
        std::thread::spawn(move || {
            for stream in listener.incoming() {
                let (tls, root, seen) = (tls.clone(), root.clone(), seen.clone());
                std::thread::spawn(move || serve(stream.unwrap(), tls, &root, &seen));
            }
        });

        let checkout = f.dir.join("checkout");
        // A build sandbox has no ssh, and a real one would read this machine's aliases.
        let ssh = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/stand-in/ssh");
        std::fs::copy(ssh, f.dir.join("ssh")).unwrap();
        let github = Self {
            path: format!("{}:{}", f.dir.display(), std::env::var("PATH").unwrap()),
            f,
            hits,
            checkout,
        };
        std::fs::create_dir_all(&github.checkout).unwrap();
        for repo in ["served/acme/widgets.git", "served/other/repo.git"] {
            github.setup(&["init", "-q", "--bare", "-b", "main", &github.f.path(repo)]);
        }
        github.setup(&["init", "-q", "-b", "main"]);
        github.setup(&["config", "user.name", "Real Person"]);
        github.setup(&["config", "user.email", "person@example.com"]);
        github.setup(&["config", "http.proxy", &proxy]);
        github.setup(&["config", "http.sslCAInfo", &github.f.path("tls.crt")]);
        github.setup(&["remote", "add", "origin", "git@github.com:acme/widgets.git"]);
        github.setup(&["commit", "-q", "--allow-empty", "-m", "one"]);
        github
    }

    fn env(&self, command: &mut Command) {
        command
            .current_dir(&self.checkout)
            .env("PATH", &self.path)
            .env("HOME", &self.f.dir)
            .env("GIT_CONFIG_NOSYSTEM", "1")
            .env_remove("XDG_CONFIG_HOME")
            .env_remove("GIT_DIR");
    }

    /// Plain git, to arrange and to inspect.
    pub fn setup(&self, args: &[&str]) -> String {
        let mut command = Command::new("git");
        command.args(args);
        self.env(&mut command);
        let out = command.output().unwrap();
        assert!(out.status.success(), "git {args:?}: {out:?}");
        String::from_utf8(out.stdout).unwrap()
    }

    pub fn command(&self, args: &[&str]) -> Command {
        let mut full = vec!["author", "git"];
        full.extend(args);
        let mut command = self.f.command(&full);
        self.env(&mut command);
        command
    }

    pub fn run(&self, args: &[&str]) -> Ran {
        Ran::from(self.command(args).output().unwrap())
    }

    pub fn hits(&self) -> Vec<Hit> {
        std::mem::take(&mut self.hits.lock().unwrap())
    }

    /// The head of `branch` as served, if it got there.
    pub fn served(&self, repo: &str, branch: &str) -> Option<String> {
        let dir = self.f.path(&format!("served/{repo}.git"));
        let found = self.setup(&[
            "--git-dir",
            &dir,
            "for-each-ref",
            "--format=%(objectname)",
            &format!("refs/heads/{branch}"),
        ]);
        (!found.is_empty()).then(|| found.trim().to_owned())
    }
}
