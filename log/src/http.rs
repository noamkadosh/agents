//! A GET from the dashboard at `$BRIEF_API_URL`.

use std::io::{Read, Write};
use std::net::{TcpStream, ToSocketAddrs};
use std::time::{Duration, Instant};

const TIMEOUT: Duration = Duration::from_secs(3);

/// The dashboard's address, when the session names one.
pub fn api_url() -> Option<String> {
    std::env::var("BRIEF_API_URL")
        .ok()
        .filter(|u| !u.is_empty())
}

/// The body of `GET <base><path>`. HTTP/1.0, so the answer comes whole and then the connection
/// closes. Only plain http is supported, which suits framework16, where the dashboard is on
/// loopback; an https address, as on macOS, is reported as unreadable.
pub fn get(base: &str, path: &str) -> Result<String, String> {
    let rest = base
        .strip_prefix("http://")
        .ok_or_else(|| format!("BRIEF_API_URL is not a plain http URL: {base}"))?;
    let authority = rest.split('/').next().unwrap_or(rest);
    let prefix = rest.get(authority.len()..).unwrap_or_default();
    let fail = |e: std::io::Error| format!("could not reach {base}: {e}");
    let address = authority
        .to_socket_addrs()
        .map_err(fail)?
        .next()
        .ok_or_else(|| format!("could not resolve {authority}"))?;
    let deadline = Instant::now() + TIMEOUT;
    let mut stream = TcpStream::connect_timeout(&address, TIMEOUT).map_err(fail)?;
    stream.set_write_timeout(Some(TIMEOUT)).map_err(fail)?;
    write!(
        stream,
        "GET {}{path} HTTP/1.0\r\nhost: {authority}\r\n\r\n",
        prefix.trim_end_matches('/')
    )
    .map_err(fail)?;

    let mut answer = Vec::new();
    let mut chunk = [0; 8192];
    loop {
        let left = deadline
            .checked_duration_since(Instant::now())
            .filter(|left| !left.is_zero())
            .ok_or_else(|| format!("{base} did not answer in time"))?;
        stream.set_read_timeout(Some(left)).map_err(fail)?;
        match stream.read(&mut chunk).map_err(fail)? {
            0 => break,
            n => answer.extend_from_slice(chunk.get(..n).unwrap_or_default()),
        }
    }
    let answer = String::from_utf8_lossy(&answer);
    let (head, body) = answer
        .split_once("\r\n\r\n")
        .ok_or_else(|| format!("{base} sent no HTTP answer"))?;
    match head.split_whitespace().nth(1) {
        Some("200") => Ok(body.to_owned()),
        status => Err(format!("{base} answered {}", status.unwrap_or("nothing"))),
    }
}
