//! As much HTTP/1.1 as browsers need: small requests, whole answers, several
//! after each other on one connection.

use std::io::{self, Read, Write};
use std::time::{Duration, Instant};

const MOST_HEAD: usize = 16 << 10;
const MOST_BODY: usize = 64 << 10;
/// A request that takes longer to arrive is not one of a browser.
const PATIENCE: Duration = Duration::from_secs(20);

#[derive(Debug, Default)]
pub struct Request {
    pub method: String,
    pub path: String,
    query: String,
    headers: Vec<(String, String)>,
    pub body: Vec<u8>,
}

impl Request {
    pub fn header(&self, name: &str) -> &str {
        self.headers.iter().find(|(n, _)| n.eq_ignore_ascii_case(name)).map_or("", |(_, v)| v)
    }

    pub fn query(&self, name: &str) -> Option<String> {
        self.query.split('&').filter_map(|p| p.split_once('=')).find(|(n, _)| *n == name).map(|(_, v)| decoded(v))
    }

    pub fn cookie(&self, name: &str) -> Option<&str> {
        let all = self.headers.iter().filter(|(n, _)| n.eq_ignore_ascii_case("cookie"));
        all.flat_map(|(_, v)| v.split(';')).filter_map(|c| c.trim().split_once('=')).find(|(n, _)| *n == name).map(|c| c.1)
    }
}

fn decoded(text: &str) -> String {
    let (bytes, mut out, mut i) = (text.as_bytes(), Vec::with_capacity(text.len()), 0);
    while i < bytes.len() {
        let hex = (bytes[i] == b'%').then(|| text.get(i + 1..i + 3)).flatten();
        if let Some(b) = hex.and_then(|h| u8::from_str_radix(h, 16).ok()) {
            out.push(b);
            i += 3;
        } else {
            out.push(if bytes[i] == b'+' { b' ' } else { bytes[i] });
            i += 1;
        }
    }
    String::from_utf8_lossy(&out).into_owned()
}

fn bad(why: &str) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, why)
}

/// Reads requests from `from`. What came too much belongs to the next one.
pub struct Reader<S> {
    pub from: S,
    rest: Vec<u8>,
}

impl<S: Read> Reader<S> {
    pub fn new(from: S) -> Self {
        Self { from, rest: Vec::new() }
    }

    fn more(&mut self, since: Option<Instant>) -> io::Result<bool> {
        if since.is_some_and(|s| s.elapsed() > PATIENCE) {
            return Err(bad("too slow"));
        }
        let mut piece = [0; 4096];
        let n = self.from.read(&mut piece)?;
        self.rest.extend_from_slice(&piece[..n]);
        Ok(n > 0)
    }

    /// `None` when the other side is done.
    pub fn next(&mut self) -> io::Result<Option<Request>> {
        let mut since = None;
        let (mut r, head, length) = loop {
            if let Some(found) = parse(&self.rest)? {
                break found;
            }
            if self.rest.len() > MOST_HEAD {
                return Err(bad("a head that long"));
            }
            if !self.more(since)? {
                return if self.rest.is_empty() { Ok(None) } else { Err(bad("half a request")) };
            }
            since = since.or(Some(Instant::now()));
        };
        while self.rest.len() < head + length {
            if !self.more(since)? {
                return Err(bad("half a request"));
            }
        }
        r.body = self.rest[head..head + length].to_vec();
        self.rest.drain(..head + length);
        Ok(Some(r))
    }
}

/// The request with the lengths of its head and body, once the head is there.
fn parse(data: &[u8]) -> io::Result<Option<(Request, usize, usize)>> {
    let mut headers = [httparse::EMPTY_HEADER; 64];
    let mut p = httparse::Request::new(&mut headers);
    let head = match p.parse(data).map_err(|e| bad(&e.to_string()))? {
        httparse::Status::Complete(n) => n,
        httparse::Status::Partial => return Ok(None),
    };
    let (path, query) = p.path.unwrap_or("/").split_once('?').unwrap_or((p.path.unwrap_or("/"), ""));
    let headers = p.headers.iter().map(|h| (h.name.to_owned(), String::from_utf8_lossy(h.value).trim().to_owned()));
    let r = Request {
        method: p.method.unwrap_or_default().to_owned(),
        path: path.to_owned(),
        query: query.to_owned(),
        headers: headers.collect(),
        body: vec![],
    };
    // Browsers say how long it is. Anything else could mean two things.
    let lengths = r.headers.iter().filter(|(n, _)| n.eq_ignore_ascii_case("content-length")).count();
    if lengths > 1 || !r.header("transfer-encoding").is_empty() {
        return Err(bad("no clear length"));
    }
    let length = if lengths == 0 { 0 } else { r.header("content-length").parse().map_err(|_| bad("no length"))? };
    if length > MOST_BODY {
        return Err(bad("a body that long"));
    }
    Ok(Some((r, head, length)))
}

#[derive(Debug)]
pub struct Answer {
    pub status: u16,
    pub headers: Vec<(&'static str, String)>,
    pub body: Vec<u8>,
}

impl Answer {
    pub fn new(status: u16, kind: &str, body: impl Into<Vec<u8>>) -> Self {
        Self { status, headers: vec![("Content-Type", kind.to_owned())], body: body.into() }
    }

    pub fn json(status: u16, value: &serde_json::Value) -> Self {
        Self::new(status, "application/json", value.to_string())
    }

    pub fn with(mut self, name: &'static str, value: impl Into<String>) -> Self {
        self.headers.push((name, value.into()));
        self
    }

    pub fn write(&self, to: &mut impl Write, keep: bool) -> io::Result<()> {
        let reason = match self.status {
            200 => "OK",
            301 => "Moved Permanently",
            400 => "Bad Request",
            401 => "Unauthorized",
            403 => "Forbidden",
            404 => "Not Found",
            405 => "Method Not Allowed",
            409 => "Conflict",
            421 => "Misdirected Request",
            429 => "Too Many Requests",
            _ => "Error",
        };
        let mut text = format!("HTTP/1.1 {} {reason}\r\nContent-Length: {}\r\n", self.status, self.body.len());
        for (name, value) in &self.headers {
            // A line break would begin another header.
            let value: String = value.chars().filter(|c| !c.is_control()).collect();
            text += &format!("{name}: {value}\r\n");
        }
        text += if keep { "\r\n" } else { "Connection: close\r\n\r\n" };
        let mut all = text.into_bytes();
        all.extend_from_slice(&self.body);
        to.write_all(&all)?;
        to.flush()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Gives a few bytes at a time.
    struct Slow<'a>(&'a [u8]);
    impl Read for Slow<'_> {
        fn read(&mut self, to: &mut [u8]) -> io::Result<usize> {
            let n = self.0.len().min(7);
            to[..n].copy_from_slice(&self.0[..n]);
            self.0 = &self.0[n..];
            Ok(n)
        }
    }

    #[test]
    fn requests_after_each_other() {
        let text = "POST /api/x?id=Raiden%7CRed+one&v=2 HTTP/1.1\r\nHost: a\r\nCookie: b=1; __Host-c=two\r\nContent-Length: 4\r\n\r\nbodyGET / HTTP/1.1\r\n\r\n";
        let mut r = Reader::new(Slow(text.as_bytes()));
        let one = r.next().unwrap().unwrap();
        assert_eq!((&*one.method, &*one.path, &*one.body), ("POST", "/api/x", &b"body"[..]));
        assert_eq!(one.query("id").as_deref(), Some("Raiden|Red one"));
        assert_eq!((one.cookie("__Host-c"), one.cookie("c"), one.header("host")), (Some("two"), None, "a"));
        assert_eq!(r.next().unwrap().unwrap().path, "/");
        assert!(r.next().unwrap().is_none());
    }

    #[test]
    fn strange_requests_end_the_connection() {
        let long = format!("GET /{} HTTP/1.1\r\n\r\n", "a".repeat(MOST_HEAD));
        for text in [
            "GET / HTTP/1.1\r\nContent-Length: 1\r\nContent-Length: 2\r\n\r\nab",
            "POST / HTTP/1.1\r\nTransfer-Encoding: chunked\r\n\r\n0\r\n\r\n",
            "POST / HTTP/1.1\r\nContent-Length: 999999\r\n\r\n",
            "GET / HTTP/1.1\r\nHost",
            "\u{16}\u{3}\u{1}",
            &long,
        ] {
            assert!(Reader::new(Slow(text.as_bytes())).next().is_err(), "{:.40}", text);
        }
    }

    #[test]
    fn an_answer_has_no_header_of_somebody_else() {
        let mut out = Vec::new();
        Answer::new(200, "text/plain", "hi").with("X", "a\r\nSet-Cookie: b").write(&mut out, true).unwrap();
        let text = String::from_utf8(out).unwrap();
        assert!(text.contains("X: aSet-Cookie: b\r\n") && text.ends_with("\r\n\r\nhi"));
    }
}
