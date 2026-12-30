//! HTTP: small JSON requests, and downloads that go on where they broke off.

use std::fs::{File, OpenOptions};
use std::io::{Read, Seek, SeekFrom, Write};
use std::path::Path;
use std::sync::LazyLock;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::mpsc::{Receiver, RecvTimeoutError, sync_channel};
use std::time::{Duration, Instant};

use parking_lot::Mutex;
use serde::de::DeserializeOwned;
use ureq::http::Response;
use ureq::{Agent, ResponseExt};

use crate::error::{Error, IoContext, Result};
use crate::fsx;

const USER_AGENT: &str =
    concat!("Mozilla/5.0 (Windows NT 10.0; Win64; x64) FlairX-Mod-Manager/", env!("CARGO_PKG_VERSION"));

const STALLED: Duration = Duration::from_secs(if cfg!(test) { 1 } else { 30 });

/// Answers with an error status are no errors to it.
pub static AGENT: LazyLock<Agent> = LazyLock::new(|| {
    let mut config = Agent::config_builder()
        .user_agent(USER_AGENT)
        .http_status_as_error(false)
        .timeout_connect(Some(Duration::from_secs(20)))
        .timeout_recv_response(Some(Duration::from_secs(40)))
        // A connection that went silent. Each piece of data starts it again.
        .timeout_per_read(Some(STALLED))
        // Those of a download are used again for its next piece.
        .max_idle_connections(24)
        .max_idle_connections_per_host(16);
    #[cfg(windows)]
    {
        use ureq::tls::{RootCerts, TlsConfig, TlsProvider};
        // Schannel with the certificate store of the system.
        let tls = TlsConfig::builder().provider(TlsProvider::NativeTls).root_certs(RootCerts::PlatformVerifier);
        config = config.tls_config(tls.build());
    }
    #[cfg(not(windows))]
    {
        use ureq::tls::{RootCerts, TlsConfig};
        config = config.tls_config(TlsConfig::builder().root_certs(RootCerts::PlatformVerifier).build());
    }
    config.build().into()
});

/// Tests of the whole program have a server that plays all others: the host
/// becomes the first folder of its address. A release has nothing of this.
#[cfg(debug_assertions)]
fn address(url: &str) -> String {
    static SERVER: LazyLock<Option<String>> = LazyLock::new(|| std::env::var("FLAIRX_TEST_SERVER").ok());
    match (&*SERVER, url.strip_prefix("https://")) {
        (Some(server), Some(rest)) => format!("{server}/{rest}"),
        _ => url.to_owned(),
    }
}

#[cfg(not(debug_assertions))]
fn address(url: &str) -> &str {
    url
}

fn get(url: &str, range: Option<(u64, u64)>) -> Result<Response<ureq::Body>> {
    let start = Instant::now();
    let r = ask(url, range);
    if let Ok(r) = &r {
        log::debug!("HTTP {} in {} ms for {url}", r.status().as_u16(), start.elapsed().as_millis());
    }
    r
}

fn ask(url: &str, range: Option<(u64, u64)>) -> Result<Response<ureq::Body>> {
    let mut request = AGENT.get(address(url));
    if let Some((from, to)) = range {
        // Compressed transfers would change the byte positions.
        request = request.header("Range", format!("bytes={from}-{to}")).header("Accept-Encoding", "identity");
        // As version 4 asked for files, which it got fast.
        request = request.header("User-Agent", concat!("FlairX-Mod-Manager/", env!("CARGO_PKG_VERSION")));
    }
    request.call().map_err(|e| {
        log::warn!("{e} for {url}");
        Error::Unreachable(host(url).to_owned(), e.to_string())
    })
}

fn host(url: &str) -> &str {
    url.split('/').nth(2).unwrap_or(url)
}

fn ok(url: &str, r: Response<ureq::Body>) -> Result<Response<ureq::Body>> {
    if r.status().is_success() {
        return Ok(r);
    }
    let host = host(url).to_owned();
    log::warn!("HTTP {} for {url}", r.status());
    let kind = r.headers().get("content-type").and_then(|v| v.to_str().ok()).unwrap_or_default();
    // GitHub says so when it was asked too often.
    let used_up = r.headers().get("x-ratelimit-remaining").is_some_and(|v| v.as_bytes() == b"0");
    Err(match r.status().as_u16() {
        403 if used_up => Error::Refused(host),
        404 | 410 => Error::Gone(host),
        // GameBanana says so of a mod that is private. Its bot check answers
        // with a page instead.
        403 if kind.contains("json") => Error::Gone(host),
        403 | 429 | 503 => Error::Refused(host),
        code => Error::Http(format!("{host}: HTTP {code}")),
    })
}

/// How often and how long to wait for a server that has too much to do.
const WAITS: [Duration; 3] =
    if cfg!(test) { [Duration::from_millis(5); 3] } else { [Duration::from_secs(1), Duration::from_secs(3), Duration::from_secs(6)] };
/// Longer than this nobody waits; the error is shown.
const LONGEST: Duration = Duration::from_secs(20);

/// For small requests. Downloads have a patience of their own.
fn patient(url: &str) -> Result<Response<ureq::Body>> {
    for usual in WAITS {
        let r = get(url, None)?;
        match time_to_wait(&r, usual) {
            Some(time) => {
                log::info!("{} is busy, again in {} ms", host(url), time.as_millis());
                std::thread::sleep(time);
            }
            None => return ok(url, r),
        }
    }
    ok(url, get(url, None)?)
}

/// `None` if asking again is no use, or the server wants a long break.
fn time_to_wait(r: &Response<ureq::Body>, usual: Duration) -> Option<Duration> {
    let header = |name: &str| r.headers().get(name).and_then(|v| v.to_str().ok());
    // A check for a human at a browser does not go away by itself.
    if !matches!(r.status().as_u16(), 429 | 503) || header("cf-mitigated").is_some() {
        return None;
    }
    let asked = header("retry-after").and_then(|t| t.trim().parse().ok()).map(Duration::from_secs);
    Some(asked.unwrap_or_default().max(usual)).filter(|t| *t <= LONGEST)
}

pub fn text(url: &str) -> Result<String> {
    let mut r = patient(url)?;
    r.body_mut().with_config().limit(64 << 20).read_to_string().map_err(|e| Error::Http(e.to_string()))
}

pub fn json<T: DeserializeOwned>(url: &str) -> Result<T> {
    parse(url, &text(url)?)
}

/// GameBanana also answers with an error instead of what was asked for.
fn parse<T: DeserializeOwned>(url: &str, text: &str) -> Result<T> {
    #[derive(serde::Deserialize)]
    struct Refusal {
        #[serde(rename = "_sErrorCode")]
        code: String,
        #[serde(rename = "_sErrorMessage", default)]
        message: String,
    }
    if let Ok(r) = serde_json::from_str::<Refusal>(text) {
        log::warn!("{} {} for {url}", r.code, r.message);
        return Err(Error::Http(if r.message.is_empty() { r.code } else { r.message }));
    }
    serde_json::from_str(text).map_err(|e| {
        log::warn!("{e} in the answer to {url}");
        e.into()
    })
}

/// The body and one response header.
pub fn json_with_header<T: DeserializeOwned>(url: &str, header: &str) -> Result<(T, Option<String>)> {
    let mut r = patient(url)?;
    let value = r.headers().get(header).and_then(|v| v.to_str().ok()).map(str::to_owned);
    let text = r.body_mut().with_config().limit(64 << 20).read_to_string().map_err(|e| Error::Http(e.to_string()))?;
    Ok((parse(url, &text)?, value))
}

pub fn bytes(url: &str) -> Result<Vec<u8>> {
    let mut r = patient(url)?;
    r.body_mut().with_config().limit(64 << 20).read_to_vec().map_err(|e| Error::Http(e.to_string()))
}

/// Percent-encodes a query value.
pub fn encode(text: &str) -> String {
    text.bytes()
        .map(|b| match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => (b as char).to_string(),
            _ => format!("%{b:02X}"),
        })
        .collect()
}

pub struct Progress<'a> {
    /// Bytes done and, if known, bytes in total.
    pub report: &'a (dyn Fn(u64, Option<u64>) + Sync),
    pub cancelled: &'a (dyn Fn() -> bool + Sync),
}

/// Downloads to `path` over up to `connections` connections. The file
/// appears under its name only when it is complete.
pub fn download(url: &str, path: &Path, connections: usize, p: &Progress) -> Result<()> {
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir).at(dir)?;
    }
    let part = path.with_file_name(format!("{}.part", fsx::name_of(path)));
    let result = download_part(url, &part, connections, p).and_then(|()| std::fs::rename(&part, path).at(path));
    if result.is_err() {
        let _ = std::fs::remove_file(&part);
    }
    result
}

fn download_part(url: &str, part: &Path, connections: usize, p: &Progress) -> Result<()> {
    let in_parts = range_size(url, p).and_then(|found| match found {
        Some((size, at)) => segments(&at, part, size, connections, p).map(|()| true),
        None => {
            log::info!("{} sends no parts, so one connection has to do", host(url));
            Ok(false)
        }
    });
    match in_parts {
        Ok(true) => return Ok(()),
        Ok(false) => {}
        Err(e @ (Error::Cancelled | Error::Io { .. })) => return Err(e),
        Err(e) => log::warn!("{e}; trying {url} in one piece"),
    }
    let mut out = File::create(part).at(part)?;
    let mut done = 0;
    let head = receive(open(url, None), p, &mut |data, head| {
        out.write_all(data).at(part)?;
        done += data.len() as u64;
        (p.report)(done, head.length);
        Ok(true)
    })?;
    match head.length {
        Some(t) if t != done => Err(Error::Http(format!("received {done} of {t} bytes"))),
        _ => Ok(()),
    }
}

/// Size of the file if the server can send parts of it, and where it is once
/// all redirects are followed: the parts need not go through them again.
fn range_size(url: &str, p: &Progress) -> Result<Option<(u64, String)>> {
    match next(&open(url, Some((0, 0))), p)? {
        Some(Piece::Head(h, at)) => Ok(h.whole.filter(|size| *size > 0).map(|size| (size, at))),
        _ => Ok(None),
    }
}

/// The bytes a connection has still to get.
#[derive(Clone, Copy)]
struct Part {
    at: u64,
    end: u64,
}

/// Every connection gets a part of the file. Who is done takes over half of
/// what the slowest one has left, so all of them work until the end, with
/// hardly more requests than connections: each request costs a wait.
struct Parts<'a> {
    url: &'a str,
    path: &'a Path,
    size: u64,
    list: Mutex<Vec<Part>>,
    done: AtomicU64,
    /// One has failed, so the others need not go on.
    stop: AtomicBool,
    progress: &'a Progress<'a>,
}

fn segments(url: &str, part: &Path, size: u64, connections: usize, p: &Progress) -> Result<()> {
    const LEAST: u64 = 1 << 20;
    let count = (connections as u64).min(size / LEAST).max(1);
    let step = size.div_ceil(count);
    let file = File::create(part).at(part)?;
    crate::platform::allow_holes(&file);
    file.set_len(size).at(part)?;
    drop(file);
    let part_of = |i: u64| Part { at: i * step, end: ((i + 1) * step).min(size) };
    let parts = Parts {
        url,
        path: part,
        size,
        list: Mutex::new((0..count).map(part_of).collect()),
        done: AtomicU64::new(0),
        stop: AtomicBool::new(false),
        progress: p,
    };
    let start = Instant::now();
    let results: Vec<Result<()>> = std::thread::scope(|s| {
        let parts = &parts;
        let jobs: Vec<_> = (0..count as usize).map(|me| s.spawn(move || parts.work(me))).collect();
        jobs.into_iter()
            .map(|j| j.join().unwrap_or_else(|_| Err(Error::Http("download stopped".into()))))
            .collect()
    });
    if (p.cancelled)() {
        return Err(Error::Cancelled);
    }
    // Those that were stopped only say that they were.
    let mut errors: Vec<Error> = results.into_iter().filter_map(Result::err).collect();
    if let Some(i) = errors.iter().position(|e| !matches!(e, Error::Cancelled)) {
        return Err(errors.swap_remove(i));
    }
    let (mb, time) = (size as f64 / 1e6, start.elapsed().as_secs_f64());
    log::info!("{mb:.1} MB from {} in {time:.1} s, {:.1} MB/s, connections: {count}", host(url), mb / time.max(0.001));
    Ok(())
}

impl Parts<'_> {
    fn work(&self, me: usize) -> Result<()> {
        let work = || -> Result<()> {
            let mut out = OpenOptions::new().write(true).open(self.path).at(self.path)?;
            loop {
                self.get(me, &mut out)?;
                if !self.take_over(me) {
                    return Ok(());
                }
            }
        };
        work().inspect_err(|_| self.stop.store(true, Ordering::Relaxed))
    }

    /// Half of the part that has the most left. False if that is not worth
    /// another request.
    fn take_over(&self, me: usize) -> bool {
        const LEAST: u64 = 512 << 10;
        let mut list = self.list.lock();
        let left = |p: &Part| p.end - p.at;
        let Some(most) = list.iter_mut().max_by_key(|p| left(p)).filter(|p| left(p) >= 2 * LEAST) else {
            return false;
        };
        let end = most.end;
        most.end = most.at + left(most) / 2;
        let at = most.end;
        list[me] = Part { at, end };
        true
    }

    /// Downloads the part of `me`. As long as something arrives it goes on
    /// after every break, from where it was.
    fn get(&self, me: usize, out: &mut File) -> Result<()> {
        let stopped = || self.stop.load(Ordering::Relaxed) || (self.progress.cancelled)();
        let p = Progress { report: self.progress.report, cancelled: &stopped };
        let mut failures = 0;
        loop {
            let Part { at: from, end } = self.list.lock()[me];
            if from == end {
                return Ok(());
            }
            out.seek(SeekFrom::Start(from)).at(self.path)?;
            let result = receive(open(self.url, Some((from, end - 1))), &p, &mut |data, _| {
                // The end may have come closer meanwhile.
                let (mine, more) = {
                    let mut list = self.list.lock();
                    let part = &mut list[me];
                    let mine = (data.len() as u64).min(part.end - part.at);
                    part.at += mine;
                    (mine, part.at < part.end)
                };
                out.write_all(&data[..mine as usize]).at(self.path)?;
                (p.report)(self.done.fetch_add(mine, Ordering::Relaxed) + mine, Some(self.size));
                Ok(more)
            });
            let at = self.list.lock()[me].at;
            failures = if at > from { 1 } else { failures + 1 };
            match result {
                Ok(_) if self.list.lock()[me].is_done() => return Ok(()),
                Err(e @ (Error::Cancelled | Error::Io { .. })) => return Err(e),
                Err(e) if failures == 3 => return Err(e),
                Ok(_) if failures == 3 => return Err(Error::Http("connection closed early".into())),
                _ => pause(Duration::from_millis(500 << failures), &p)?,
            }
        }
    }
}

impl Part {
    fn is_done(&self) -> bool {
        self.at >= self.end
    }
}

/// How long to wait before looking whether the user cancelled.
const LOOK: Duration = Duration::from_millis(100);

fn pause(time: Duration, p: &Progress) -> Result<()> {
    let until = Instant::now() + time;
    while Instant::now() < until {
        if (p.cancelled)() {
            return Err(Error::Cancelled);
        }
        std::thread::sleep(LOOK);
    }
    Ok(())
}

#[derive(Clone, Copy, Default)]
struct Head {
    /// Bytes to come.
    length: Option<u64>,
    /// Size of the whole file, if only a part of it was sent.
    whole: Option<u64>,
}

enum Piece {
    /// With the address that answered in the end.
    Head(Head, String),
    Data(Vec<u8>),
}

/// Asks for a file, or the bytes `range` of it. The connection is read on a
/// thread of its own: whoever waits for it can leave at any moment, even
/// while the server says nothing.
fn open(url: &str, range: Option<(u64, u64)>) -> Receiver<Result<Piece>> {
    let (tx, rx) = sync_channel(4);
    let url = url.to_owned();
    std::thread::spawn(move || {
        let read = || -> Result<()> {
            let mut r = ok(&url, get(&url, range)?)?;
            let packed = r.headers().contains_key("content-encoding");
            let whole = r.headers().get("content-range").and_then(|v| v.to_str().ok()?.rsplit('/').next()?.parse().ok());
            let head = Head {
                length: r.body().content_length().filter(|_| !packed),
                whole: whole.filter(|_| r.status() == 206),
            };
            if range.is_some_and(|(from, _)| from > 0) && head.whole.is_none() {
                return Err(Error::Http("the server stopped sending parts".into()));
            }
            let mut piece = Piece::Head(head, r.get_uri().to_string());
            let mut body = r.body_mut().as_reader();
            // Nobody listens any more once sending fails.
            while tx.send(Ok(piece)).is_ok() {
                // A read gives 16 KB at most. Larger pieces are written and
                // counted faster, but nobody shall wait long for them.
                let (mut data, mut len) = (vec![0; 256 << 10], 0);
                let start = Instant::now();
                let ended = loop {
                    match body.read(&mut data[len..]) {
                        Ok(0) => break Some(Ok(())),
                        Ok(n) => len += n,
                        Err(e) => break Some(Err(Error::Http(e.to_string()))),
                    }
                    if len == data.len() || start.elapsed() > LOOK {
                        break None;
                    }
                };
                data.truncate(len);
                piece = Piece::Data(data);
                if let Some(end) = ended {
                    // What came before a break counts.
                    let _ = tx.send(Ok(piece));
                    return end;
                }
            }
            Ok(())
        };
        if let Err(e) = read() {
            let _ = tx.send(Err(e));
        }
    });
    rx
}

/// The next piece, `None` at the end.
fn next(from: &Receiver<Result<Piece>>, p: &Progress) -> Result<Option<Piece>> {
    loop {
        if (p.cancelled)() {
            return Err(Error::Cancelled);
        }
        match from.recv_timeout(LOOK) {
            Ok(piece) => return piece.map(Some),
            Err(RecvTimeoutError::Timeout) => {}
            Err(RecvTimeoutError::Disconnected) => return Ok(None),
        }
    }
}

/// Gives what arrives to `take`, until that says it has enough.
fn receive(
    from: Receiver<Result<Piece>>,
    p: &Progress,
    take: &mut dyn FnMut(&[u8], Head) -> Result<bool>,
) -> Result<Head> {
    let mut head = Head::default();
    while let Some(piece) = next(&from, p)? {
        match piece {
            Piece::Head(h, _) => head = h,
            Piece::Data(data) if !take(&data, head)? => break,
            Piece::Data(_) => {}
        }
    }
    Ok(head)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::{BufRead, BufReader};

    /// What the server does with a request for a file.
    #[derive(Clone, Copy, PartialEq)]
    enum Mood {
        Good,
        /// Half of each part, then silence.
        Stalls,
        /// Refuses every part but the first byte.
        HatesParts,
        /// Accepts the connection and says nothing.
        Silent,
        /// Sends what the file starts with at 250 KB a second.
        SlowStart,
    }

    /// A server that knows ranges, for one file.
    fn serve(data: Vec<u8>, mood: Mood) -> String {
        let l = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let url = format!("http://{}/f.bin", l.local_addr().unwrap());
        std::thread::spawn(move || {
            for stream in l.incoming() {
                let (stream, data) = (stream.unwrap(), data.clone());
                std::thread::spawn(move || answer(stream, &data, mood));
            }
        });
        url
    }

    fn answer(mut stream: std::net::TcpStream, data: &[u8], mood: Mood) {
        let mut range = None;
        for line in BufReader::new(stream.try_clone().unwrap()).lines() {
            let line = line.unwrap().to_lowercase();
            if let Some(r) = line.strip_prefix("range: bytes=") {
                let (a, b) = r.split_once('-').unwrap();
                range = Some((a.parse::<usize>().unwrap(), b.parse::<usize>().unwrap()));
            }
            if line.is_empty() {
                break;
            }
        }
        let quiet = || std::thread::sleep(Duration::from_secs(20));
        let (head, body) = match range {
            _ if mood == Mood::Silent => return quiet(),
            Some((_, b)) if mood == Mood::HatesParts && b > 0 => ("500 Broken".into(), &data[..0]),
            Some((a, b)) => (format!("206 Partial Content\r\nContent-Range: bytes {a}-{b}/{}", data.len()), &data[a..=b]),
            None => ("200 OK".into(), data),
        };
        let _ = write!(stream, "HTTP/1.1 {head}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n", body.len());
        if mood == Mood::SlowStart && range.is_some_and(|(a, b)| a < 1 << 20 && b > 0) {
            for piece in body.chunks(25_000) {
                std::thread::sleep(Duration::from_millis(100));
                if stream.write_all(piece).is_err() {
                    return;
                }
            }
            return;
        }
        if mood == Mood::Stalls && body.len() > 1 << 20 {
            let _ = stream.write_all(&body[..body.len() / 2]);
            quiet();
        }
        let _ = stream.write_all(body);
    }

    /// A server with these answers, one after the other, and how many it gave.
    fn answers(list: &'static [&'static str]) -> (String, std::sync::Arc<AtomicU64>) {
        let l = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let url = format!("http://{}/x", l.local_addr().unwrap());
        let count = std::sync::Arc::new(AtomicU64::new(0));
        let given = count.clone();
        std::thread::spawn(move || {
            for (stream, head) in l.incoming().zip(list) {
                let mut stream = stream.unwrap();
                BufReader::new(stream.try_clone().unwrap()).lines().find(|l| l.as_ref().unwrap().is_empty());
                given.fetch_add(1, Ordering::Relaxed);
                write!(stream, "HTTP/1.1 {head}\r\nContent-Length: 2\r\nConnection: close\r\n\r\nok").unwrap();
            }
        });
        (url, count)
    }

    #[test]
    fn a_busy_server_is_asked_again() {
        let ask = |list| {
            let (url, count) = answers(list);
            let got = text(&url);
            (got, count.load(Ordering::Relaxed))
        };
        assert!(matches!(ask(&["429 Slow", "503 Busy", "200 OK"]), (Ok(t), 3) if t == "ok"));
        let busy = &["429 Slow", "429 Slow", "429 Slow", "429 Slow", "200 OK"];
        assert!(matches!(ask(busy), (Err(Error::Refused(_)), 4)));
        // No use, or too long.
        for head in [&["403 No", "200 OK"], &["403 No\r\nContent-Type: application/json\r\nX-RateLimit-Remaining: 0", "200 OK"], &["503 No\r\ncf-mitigated: challenge", "200 OK"], &["429 No\r\nRetry-After: 600", "200 OK"]] {
            assert!(matches!(ask(head), (Err(Error::Refused(_)), 1)));
        }
    }

    fn some_data() -> Vec<u8> {
        (0..9_000_001u32).map(|i| (i * 7 % 251) as u8).collect()
    }

    #[test]
    fn refusals_are_errors() {
        let text = r#"{"_sErrorCode":"INPUT_ERRORS","_aErrorData":{}}"#;
        assert!(parse::<serde_json::Value>("x", text).unwrap_err().to_string().contains("INPUT_ERRORS"));
        assert!(parse::<serde_json::Value>("x", r#"{"_idRow":1}"#).is_ok());
    }

    #[test]
    fn downloads_in_parts_and_whole() {
        let data = some_data();
        let url = serve(data.clone(), Mood::Good);
        let t = tempfile::tempdir().unwrap();
        for n in [1, 4] {
            let path = t.path().join(format!("f{n}"));
            let most = AtomicU64::new(0);
            let report = |d: u64, _: Option<u64>| {
                most.fetch_max(d, Ordering::Relaxed);
            };
            download(&url, &path, n, &Progress { report: &report, cancelled: &|| false }).unwrap();
            assert!(std::fs::read(&path).unwrap() == data);
            assert_eq!(most.into_inner(), data.len() as u64);
        }
        let path = t.path().join("c");
        let r = download(&url, &path, 4, &Progress { report: &|_, _| {}, cancelled: &|| true });
        assert!(matches!(r, Err(Error::Cancelled)));
        assert_eq!(fsx::files(t.path()).len(), 2);
    }
    /// The first part is slow to send. The others take most of it over.
    #[test]
    fn a_slow_connection_does_not_hold_up_the_end() {
        let data = some_data();
        let t = tempfile::tempdir().unwrap();
        let path = t.path().join("f");
        let start = Instant::now();
        let url = serve(data.clone(), Mood::SlowStart);
        download(&url, &path, 4, &Progress { report: &|_, _| {}, cancelled: &|| false }).unwrap();
        assert!(std::fs::read(&path).unwrap() == data);
        // Alone it would take 9 seconds.
        assert!(start.elapsed() < Duration::from_secs(5), "{:?}", start.elapsed());
    }

    #[test]
    fn a_connection_that_breaks_or_goes_silent_is_taken_up_again() {
        let data = some_data();
        let t = tempfile::tempdir().unwrap();
        for mood in [Mood::Stalls, Mood::HatesParts] {
            let path = t.path().join("f");
            download(&serve(data.clone(), mood), &path, 3, &Progress { report: &|_, _| {}, cancelled: &|| false }).unwrap();
            assert!(std::fs::read(&path).unwrap() == data);
        }
    }

    #[test]
    fn cancelling_does_not_wait_for_a_silent_server() {
        let url = serve(vec![1], Mood::Silent);
        let t = tempfile::tempdir().unwrap();
        let start = std::time::Instant::now();
        let cancelled = || start.elapsed() > Duration::from_millis(200);
        let r = download(&url, &t.path().join("f"), 4, &Progress { report: &|_, _| {}, cancelled: &cancelled });
        assert!(matches!(r, Err(Error::Cancelled)) && start.elapsed() < Duration::from_millis(900));
    }
}
