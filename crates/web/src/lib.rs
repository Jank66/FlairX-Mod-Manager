//! The panel of FlairX for a phone or another computer.
//!
//! It is for the local network and nothing else, in three ways that do not
//! rely on a firewall: it listens on one private address of this computer and
//! never on all of them, it talks only to addresses of the same network, and
//! it answers only to its own names. Everything goes over TLS 1.3, and a
//! device has to be paired before it sees anything.

mod api;
mod cert;
mod change;
mod doors;
mod gb;
mod http;
mod lan;
mod options;

use std::io::{self, Read, Write};
use std::net::{IpAddr, Ipv4Addr, SocketAddrV4, TcpListener, TcpStream};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicUsize, Ordering};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use flairx_core::Engine;
use parking_lot::{Condvar, Mutex};
use rustls::{ServerConfig, ServerConnection, StreamOwned};

use api::Api;

pub use doors::{Code, Device};
use doors::Doors;
use http::{Answer, Reader};
pub use lan::{Net, nets};

pub const PORT: u16 = 8473;

/// How often it looks whether the computer has another address.
const LOOK: Duration = Duration::from_secs(8);
/// After this the certificate is looked at again.
const RENEW: Duration = Duration::from_secs(12 * 3600);
/// A browser that says nothing for so long opens a new connection.
const QUIET: Duration = Duration::from_secs(60);
const MOST_CONNECTIONS: usize = 96;

#[derive(Clone, Debug, Default, PartialEq)]
pub enum Status {
    #[default]
    Off,
    /// The computer is in no private network now.
    NoNetwork,
    On {
        /// Address without a slash at the end.
        url: String,
        /// The same with the name of the computer, which stays when the
        /// address changes. Not every network knows names.
        by_name: Option<String>,
        /// Of the authority, to compare. `None` with an own certificate.
        fingerprint: Option<String>,
    },
    Failed(String),
}

#[derive(Clone, Debug, PartialEq)]
struct Wanted {
    port: u16,
    /// Empty: the one to the router.
    address: String,
}

struct Inner {
    engine: Engine,
    dir: PathBuf,
    doors: Doors,
    /// `None`: off.
    wanted: Mutex<Option<Wanted>>,
    changed: Condvar,
    works: AtomicBool,
    status: Mutex<Status>,
    accent: AtomicU32,
}

/// Runs the panel as the settings say.
#[derive(Clone)]
pub struct Panel(Arc<Inner>);

impl Panel {
    pub fn new(engine: Engine) -> Self {
        let dir = engine.paths().settings("Web");
        Self(Arc::new(Inner {
            doors: Doors::new(dir.join("devices.json")),
            engine,
            dir,
            wanted: Mutex::default(),
            changed: Condvar::new(),
            works: AtomicBool::new(false),
            status: Mutex::default(),
            accent: AtomicU32::new(0x4aa3df),
        }))
    }

    /// `None` stops it. Returns at once.
    pub fn configure(&self, on: bool, port: i32, address: &str) {
        let port = u16::try_from(port).ok().filter(|p| *p >= 1024).unwrap_or(PORT);
        let new = on.then(|| Wanted { port, address: address.to_owned() });
        let mut wanted = self.0.wanted.lock();
        if *wanted == new {
            return;
        }
        *wanted = new;
        self.0.changed.notify_all();
        if on && !self.0.works.swap(true, Ordering::Relaxed) {
            let inner = self.0.clone();
            std::thread::spawn(move || keep_up(&inner));
        }
    }

    /// The color of the system, for the page.
    pub fn set_accent(&self, rgb: [u8; 3]) {
        self.0.accent.store(u32::from_be_bytes([0, rgb[0], rgb[1], rgb[2]]), Ordering::Relaxed);
    }

    pub fn status(&self) -> Status {
        self.0.status.lock().clone()
    }

    /// The code to pair a device with. Asking for it keeps it good, so do it
    /// only while it is on the screen.
    pub fn code(&self) -> Code {
        self.0.doors.code()
    }

    pub fn devices(&self) -> Vec<Device> {
        self.0.doors.devices()
    }

    pub fn send_away(&self, d: &Device) {
        self.0.doors.send_away(d);
    }

    /// The certificate of the authority, for those who are to trust it.
    pub fn authority(&self) -> Option<Vec<u8>> {
        cert::authority_der(&self.0.dir)
    }

    /// Where the certificates are.
    pub fn dir(&self) -> &Path {
        &self.0.dir
    }
}

/// The dark parts of a QR code, row by row.
pub fn qr(text: &str) -> Vec<Vec<bool>> {
    use qrcodegen::{QrCode, QrCodeEcc};
    let Ok(code) = QrCode::encode_text(text, QrCodeEcc::Medium) else { return Vec::new() };
    let all = 0..code.size();
    all.clone().map(|y| all.clone().map(|x| code.get_module(x, y)).collect()).collect()
}

/// The thread that starts and stops the server.
fn keep_up(inner: &Arc<Inner>) {
    let mut server: Option<Server> = None;
    let mut wanted = inner.wanted.lock();
    loop {
        let Some(w) = wanted.clone() else {
            // Under the lock, so nobody counts on this thread any more.
            inner.works.store(false, Ordering::Relaxed);
            drop(wanted);
            drop(server.take());
            // It may be on again by now.
            if !inner.works.load(Ordering::Relaxed) {
                inner.says(Status::Off);
            }
            return;
        };
        drop(wanted);
        let nets = nets();
        let net = nets.iter().find(|n| n.ip.to_string() == w.address).or(nets.first()).cloned();
        let fits = |s: &Server| Some(&s.net) == net.as_ref() && s.port == w.port && s.started.elapsed() < RENEW;
        if !server.as_ref().is_some_and(fits) {
            drop(server.take());
            match net {
                None => inner.says(Status::NoNetwork),
                Some(net) => match Server::start(inner, net, w.port) {
                    Ok((s, status)) => {
                        server = Some(s);
                        inner.says(status);
                    }
                    Err(e) => inner.says(Status::Failed(e.to_string())),
                },
            }
        }
        wanted = inner.wanted.lock();
        if *wanted == Some(w) {
            inner.changed.wait_for(&mut wanted, LOOK);
        }
    }
}

impl Inner {
    fn says(&self, new: Status) {
        let mut status = self.status.lock();
        if *status != new {
            match &new {
                Status::Failed(e) => log::error!("panel: {e}"),
                Status::On { url, .. } => log::info!("panel at {url}"),
                Status::NoNetwork => log::warn!("panel: no private network"),
                Status::Off => log::info!("panel off"),
            }
            *status = new;
            drop(status);
            self.engine.wake();
        }
    }
}

type Problem = Box<dyn std::error::Error + Send + Sync>;

struct Server {
    net: Net,
    port: u16,
    started: Instant,
    ends: Arc<AtomicBool>,
    thread: Option<JoinHandle<()>>,
}

/// What every connection needs.
struct Shared {
    inner: Arc<Inner>,
    net: Net,
    /// The names it answers to, with the port where there is one.
    hosts: Vec<String>,
    url: String,
    config: Arc<ServerConfig>,
    ends: Arc<AtomicBool>,
    open: AtomicUsize,
}

impl Server {
    fn start(inner: &Arc<Inner>, net: Net, port: u16) -> Result<(Self, Status), Problem> {
        let host = lan::host();
        let names: Vec<String> = [Some(net.ip.to_string()), host.clone()].into_iter().flatten().collect();
        let cert = cert::get(&inner.dir, &names)?;
        // One address, never all of them.
        let listener = TcpListener::bind(SocketAddrV4::new(net.ip, port))?;
        let at = |name: &str| format!("https://{name}:{port}");
        let own = cert.names.iter().find(|n| !n.starts_with('*'));
        let url = at(own.unwrap_or(&names[0]));
        let status = Status::On {
            url: url.clone(),
            by_name: host.as_deref().filter(|_| own.is_none()).map(at),
            fingerprint: cert.fingerprint,
        };
        let ends = Arc::new(AtomicBool::new(false));
        let shared = Arc::new(Shared {
            inner: inner.clone(),
            net: net.clone(),
            url,
            hosts: names.into_iter().chain(cert.names).map(|n| format!("{n}:{port}")).collect(),
            config: cert.config,
            ends: ends.clone(),
            open: AtomicUsize::new(0),
        });
        let thread = std::thread::Builder::new().name("panel".into()).spawn(move || shared.listen(&listener))?;
        Ok((Self { net, port, started: Instant::now(), ends, thread: Some(thread) }, status))
    }
}

impl Drop for Server {
    fn drop(&mut self) {
        self.ends.store(true, Ordering::Relaxed);
        // Wakes the thread that waits for a connection.
        let at = SocketAddrV4::new(self.net.ip, self.port).into();
        if TcpStream::connect_timeout(&at, Duration::from_secs(1)).is_ok()
            && let Some(t) = self.thread.take()
        {
            let _ = t.join();
        }
    }
}

impl Shared {
    fn listen(self: Arc<Self>, listener: &TcpListener) {
        for tcp in listener.incoming() {
            if self.ends.load(Ordering::Relaxed) {
                return;
            }
            let tcp = match tcp {
                Ok(t) => t,
                Err(e) => {
                    log::debug!("panel: {e}");
                    // The address is gone, or there are no handles left.
                    std::thread::sleep(Duration::from_millis(200));
                    continue;
                }
            };
            let peer = match tcp.peer_addr().map(|a| a.ip()) {
                Ok(IpAddr::V4(ip)) => ip,
                _ => continue,
            };
            if !self.net.lets_in(peer) {
                log::warn!("panel: {peer} is not of the local network");
                continue;
            }
            if self.open.fetch_add(1, Ordering::Relaxed) >= MOST_CONNECTIONS {
                self.open.fetch_sub(1, Ordering::Relaxed);
                continue;
            }
            let shared = self.clone();
            let spawned = std::thread::Builder::new().name("panel guest".into()).spawn(move || {
                // Also after a panic.
                let _leave = Leave(&shared.open);
                if let Err(e) = shared.talk(tcp, peer) {
                    log::debug!("panel, {peer}: {e}");
                }
            });
            if spawned.is_err() {
                self.open.fetch_sub(1, Ordering::Relaxed);
            }
        }
    }

    fn talk(&self, mut tcp: TcpStream, peer: Ipv4Addr) -> io::Result<()> {
        tcp.set_nodelay(true)?;
        tcp.set_write_timeout(Some(Duration::from_secs(20)))?;
        tcp.set_read_timeout(Some(Duration::from_secs(10)))?;
        let mut first = [0];
        if tcp.peek(&mut first)? == 0 {
            return Ok(());
        }
        // The start of TLS. Everything else is somebody who typed http://.
        if first[0] != 0x16 {
            let mut some = [0; 2048];
            let _ = tcp.read(&mut some)?;
            return Answer::new(301, "text/plain", "").with("Location", &*self.url).write(&mut tcp, false);
        }
        let tls = ServerConnection::new(self.config.clone()).map_err(io::Error::other)?;
        let mut stream = StreamOwned::new(tls, tcp);
        while stream.conn.is_handshaking() {
            stream.conn.complete_io(&mut stream.sock)?;
        }
        stream.sock.set_read_timeout(Some(QUIET))?;
        let mut reader = Reader::new(stream);
        while let Some(r) = reader.next()? {
            let ends = || self.ends.load(Ordering::Relaxed);
            let accent = self.inner.accent.load(Ordering::Relaxed).to_be_bytes();
            let api = Api {
                engine: &self.inner.engine,
                doors: &self.inner.doors,
                dir: &self.inner.dir,
                accent: [accent[1], accent[2], accent[3]],
                peer,
                ends: &ends,
            };
            let start = Instant::now();
            // A page elsewhere could give its own name this address.
            let answer = if self.is_own(r.header("host")) { api.answer(&r) } else { Answer::new(421, "text/plain", "") };
            log::debug!("panel, {peer}: {} {} {} in {} ms", r.method, r.path, answer.status, start.elapsed().as_millis());
            let keep = !ends() && !r.header("connection").eq_ignore_ascii_case("close");
            protected(answer).write(&mut reader.from, keep)?;
            if !keep {
                break;
            }
        }
        reader.from.conn.send_close_notify();
        reader.from.flush()
    }

    fn is_own(&self, host: &str) -> bool {
        let host = host.to_lowercase();
        self.hosts.iter().any(|own| {
            // A certificate for `*.home.example` is good for one more name.
            let any = own.strip_prefix('*').and_then(|end| host.strip_suffix(end));
            *own == host || any.is_some_and(|name| !name.is_empty() && !name.contains('.'))
        })
    }
}

/// What browsers may do with every answer.
fn protected(a: Answer) -> Answer {
    let policy = "default-src 'none'; script-src 'self'; style-src 'self'; img-src 'self' data:; font-src 'self'; connect-src 'self'; \
                  manifest-src 'self'; base-uri 'none'; form-action 'none'; frame-ancestors 'none'";
    let cached = a.headers.iter().any(|(n, _)| *n == "Cache-Control");
    let a = if cached { a } else { a.with("Cache-Control", "no-store") };
    a.with("Content-Security-Policy", policy)
        .with("X-Content-Type-Options", "nosniff")
        .with("Referrer-Policy", "no-referrer")
        .with("Cross-Origin-Resource-Policy", "same-origin")
}

struct Leave<'a>(&'a AtomicUsize);

impl Drop for Leave<'_> {
    fn drop(&mut self) {
        self.0.fetch_sub(1, Ordering::Relaxed);
    }
}

/// Plays GameBanana.
#[cfg(test)]
#[path = "../../core/tests/games/server.rs"]
#[allow(dead_code)]
mod server;

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::{BufRead, BufReader};

    use crate::cert::AUTHORITY;
    use crate::server;
    use flairx_core::modjson::ModJson;
    use flairx_core::settings::Paths;
    use rustls::pki_types::pem::PemObject;
    use rustls::pki_types::{CertificateDer, ServerName};
    use rustls::{ClientConfig, ClientConnection, RootCertStore};
    use serde_json::{Value, json};

    struct Phone {
        config: Arc<ClientConfig>,
        port: u16,
        host: String,
        cookie: String,
        headers: String,
    }

    impl Phone {
        /// Trusts only the authority of FlairX.
        fn new(dir: &Path, port: u16) -> Self {
            let mut roots = RootCertStore::empty();
            roots.add(CertificateDer::from_pem_file(dir.join(AUTHORITY)).unwrap()).unwrap();
            let provider = cert::provider();
            let config = ClientConfig::builder_with_provider(provider).with_safe_default_protocol_versions().unwrap();
            let config = config.with_root_certificates(roots).with_no_client_auth();
            Self { config: config.into(), port, host: format!("127.0.0.1:{port}"), cookie: String::new(), headers: String::new() }
        }

        fn ask(&self, method: &str, path: &str, body: &str) -> (u16, String, Vec<u8>) {
            let tcp = TcpStream::connect(("127.0.0.1", self.port)).unwrap();
            let tls = ClientConnection::new(self.config.clone(), ServerName::try_from("127.0.0.1").unwrap()).unwrap();
            let mut s = StreamOwned::new(tls, tcp);
            let (host, cookie, more, length) = (&self.host, &self.cookie, &self.headers, body.len());
            write!(s, "{method} {path} HTTP/1.1\r\nHost: {host}\r\nCookie: {cookie}\r\nContent-Length: {length}\r\nConnection: close\r\n{more}\r\n{body}").unwrap();
            let mut r = BufReader::new(s);
            let head: Vec<String> = r.by_ref().lines().map_while(|l| l.ok().filter(|l| !l.is_empty())).collect();
            let mut data = Vec::new();
            r.read_to_end(&mut data).unwrap();
            (head[0][9..12].parse().unwrap(), head.join("\n"), data)
        }

        fn get(&self, path: &str) -> (u16, Value) {
            let (status, _, body) = self.ask("GET", path, "");
            (status, serde_json::from_slice(&body).unwrap_or_default())
        }

        fn post(&self, path: &str, body: &Value) -> (u16, Value) {
            let (status, _, body) = self.ask("POST", path, &body.to_string());
            (status, serde_json::from_slice(&body).unwrap_or_default())
        }
    }

    fn engine(base: &Path) -> Engine {
        for (dir, nsfw) in [("Amber/One", false), ("Amber/DISABLED_Two", false), ("Briar/DISABLED_Secret", true)] {
            let dir = base.join("XXMI/GIMI/Mods").join(dir);
            std::fs::create_dir_all(&dir).unwrap();
            let mut j = ModJson::new_default();
            j.set("isNSFW", nsfw);
            j.set("nsfw", nsfw);
            j.save(&dir).unwrap();
            std::fs::write(dir.join("minitile.jpg"), "a picture").unwrap();
            std::fs::write(dir.join("minitile-wide.jpg"), "a wide one").unwrap();
            let ini = "[KeyHat]\nkey = ctrl shift VK_UP\n[KeyBad]\nkey = alt F4\n[KeyRun]\nkey = VK_LWIN R\n";
            std::fs::write(dir.join("m.ini"), ini).unwrap();
            flairx_core::hotkeys::detect(&dir).unwrap();
        }
        let settings = json!({ "SelectedGameIndex": 1, "SendF10OnModChange": false, "AutoDeactivateConflictingMods": false,
            "HideNsfwMods": true });
        flairx_core::fsx::write_atomic(&base.join("Settings/Settings.json"), settings.to_string()).unwrap();
        let e = Engine::start(Paths { base: base.into() });
        e.edit(|s| s.hide_nsfw_mods = true);
        e.wait_for_library(Duration::from_secs(10));
        e
    }

    fn free_port() -> u16 {
        TcpListener::bind("127.0.0.1:0").unwrap().local_addr().unwrap().port()
    }

    #[test]
    fn keys_a_quantum_computer_cannot_break() {
        use rustls::NamedGroup::{self, X25519, X25519MLKEM768};
        let t = tempfile::tempdir().unwrap();
        let panel = Panel::new(engine(t.path()));
        let net = Net { ip: Ipv4Addr::LOCALHOST, mask: [255, 0, 0, 0].into(), card: String::new() };
        let port = free_port();
        let _server = Server::start(&panel.0, net, port).unwrap();
        let agreed = |known: &[NamedGroup]| {
            let mut roots = RootCertStore::empty();
            roots.add(CertificateDer::from_pem_file(panel.dir().join(AUTHORITY)).unwrap()).unwrap();
            let mut provider = (*cert::provider()).clone();
            provider.kx_groups.retain(|g| known.contains(&g.name()));
            provider.kx_groups.sort_by_key(|g| known.iter().position(|k| *k == g.name()));
            let c = ClientConfig::builder_with_provider(provider.into()).with_safe_default_protocol_versions().unwrap();
            let c = c.with_root_certificates(roots).with_no_client_auth();
            let mut tls = ClientConnection::new(c.into(), ServerName::try_from("127.0.0.1").unwrap()).unwrap();
            let mut tcp = TcpStream::connect(("127.0.0.1", port)).unwrap();
            while tls.is_handshaking() {
                tls.complete_io(&mut tcp).unwrap();
            }
            tls.negotiated_key_exchange_group().unwrap().name()
        };
        assert_eq!(agreed(&[X25519MLKEM768, X25519]), X25519MLKEM768);
        // An old phone still gets in.
        assert_eq!(agreed(&[X25519]), X25519);
    }

    #[test]
    fn a_phone_from_pairing_to_goodbye() {
        let t = tempfile::tempdir().unwrap();
        let panel = Panel::new(engine(t.path()));
        let e = &panel.0.engine;
        let net = Net { ip: Ipv4Addr::LOCALHOST, mask: [255, 0, 0, 0].into(), card: String::new() };
        let port = free_port();
        let (server, status) = Server::start(&panel.0, net, port).unwrap();
        assert!(matches!(&status, Status::On { url, .. } if *url == format!("https://127.0.0.1:{port}")));
        let mut phone = Phone::new(panel.dir(), port);

        // Without a code there is the page and nothing else.
        for (path, status) in [("/", 200), ("/app.js", 200), ("/texts", 200), ("/FlairX-CA.crt", 200), ("/api/state", 401),
            ("/api/news", 401), ("/api/crop?id=1", 401), ("/api/settings", 401), ("/crop/picture?id=1&n=0", 401), ("/picture?id=Amber%7COne", 401), ("/Settings/Web/private/ca.key", 401), ("/../Cargo.toml", 401)] {
            assert_eq!(phone.ask("GET", path, "").0, status, "{path}");
        }
        assert_eq!(phone.post("/api/pair", &json!({ "code": panel.code().digits })).0, 403, "a page elsewhere asks");
        phone.headers = "X-FlairX: 1\r\n".into();
        assert_eq!(phone.post("/api/toggle", &json!({ "id": "Amber|One", "on": false })).0, 401);
        assert_eq!(phone.post("/api/hotkey", &json!({ "id": "Amber|One", "hotkey": "m.ini|keyhat|key" })).0, 401);
        assert_eq!(phone.get("/api/known").0, 401);
        assert_eq!(phone.post("/api/pair", &json!({ "code": "nothing" })).0, 403);
        let (status, head, _) = phone.ask("POST", "/api/pair", &json!({ "code": panel.code().link }).to_string());
        assert_eq!(status, 200);
        let cookie = head.lines().find_map(|l| l.strip_prefix("Set-Cookie: ")).unwrap();
        assert!(["__Host-", "; Secure", "; HttpOnly", "; SameSite=Strict"].iter().all(|p| cookie.contains(p)));
        phone.cookie = cookie.split(';').next().unwrap().into();

        assert_eq!(phone.get("/api/known").0, 200);

        // What the settings hide is hidden here, too.
        let (_, state) = phone.get("/api/state");
        let names: Vec<_> = state["mods"].as_array().unwrap().iter().map(|m| m["name"].as_str().unwrap()).collect();
        assert_eq!((names, &state["game"]), (vec!["One", "Two"], &json!("GIMI")));
        assert_eq!(phone.get("/api/mod?id=Briar%7CSecret").0, 404);
        assert_eq!(phone.ask("GET", "/picture?id=Amber%7COne", "").2, b"a picture");
        assert_eq!(phone.ask("GET", "/picture?id=Amber%7COne&wide=1", "").2, b"a wide one");
        assert!(state["mods"][0]["wide"].is_u64());

        // A shortcut is one the mod has, by its place in there. No game runs
        // here, so whatever gets that far ends with 409.
        let (_, more) = phone.get("/api/mod?id=Amber%7COne");
        let keys = more["hotkeys"].as_array().unwrap();
        assert_eq!((&keys[0]["key"], &keys[0]["id"]), (&json!("CTRL+SHIFT+↑"), &json!("m.ini|keyhat|key")));
        assert!(keys[1]["id"].is_null() && keys[2]["id"].is_null(), "those of Windows");
        let press = |id: &str, hotkey: Value| phone.post("/api/hotkey", &json!({ "id": id, "hotkey": hotkey, "key": "H", "codes": [72] }));
        assert_eq!(press("Amber|One", json!("m.ini|keyhat|key")), (409, json!({ "error": e.lang().get("game.f10_no_game") })));
        assert_eq!(press("Amber|Two", json!("m.ini|keyhat|key")).1["error"], e.lang().get("phone.press_off"));
        for hotkey in ["m.ini|keybad|key", "m.ini|keyrun|key", "H", "ctrl shift VK_UP", "", "../m.ini|keyhat|key", "m.ini|keyhat|key\nVK_LWIN"] {
            assert_eq!(press("Amber|One", json!(hotkey)).0, 404, "{hotkey}");
        }
        assert_eq!(press("Amber|One", json!([72, 13])).0, 404);
        assert_eq!(press("Briar|Secret", json!("m.ini|keyhat|key")).0, 404);

        // The question about the other one, and the news of the change.
        let two = json!({ "id": "Amber|Two", "on": true });
        let (status, why) = phone.post("/api/toggle", &two);
        assert_eq!((status, &why["active"]), (409, &json!(["One"])));
        let revision = &state["revision"];
        let (_, jobs) = phone.get("/api/news?revision=0&jobs=");
        let (news, status) = std::thread::scope(|s| {
            let path = format!("/api/news?revision={revision}&jobs={}", jobs["jobs"].as_str().unwrap());
            let phone = &phone;
            let news = s.spawn(move || phone.get(&path).1);
            std::thread::sleep(Duration::from_millis(400));
            let status = phone.post("/api/toggle", &json!({ "id": "Amber|Two", "on": true, "force": true })).0;
            (news.join().unwrap(), status)
        });
        assert!(status == 200 && news["revision"].as_u64() > revision.as_u64());
        assert!(e.library().mods.iter().filter(|m| m.category == "Amber").all(|m| m.active));
        // Twice the same wish is one.
        phone.post("/api/toggle", &two);
        assert!(e.library().mods.iter().find(|m| m.name == "Two").unwrap().active);

        what_it_changes(e, &phone);

        // Other names, other origins, and no TLS.
        phone.host = format!("evil.example:{port}");
        assert_eq!(phone.get("/api/state").0, 421);
        phone.host = format!("127.0.0.1:{port}");
        phone.headers = "X-FlairX: 1\r\nOrigin: https://evil.example\r\n".into();
        assert_eq!(phone.post("/api/all_off", &json!({})).0, 403);
        phone.headers = format!("X-FlairX: 1\r\nOrigin: https://127.0.0.1:{port}\r\n");
        let mut plain = TcpStream::connect(("127.0.0.1", port)).unwrap();
        plain.write_all(b"GET /api/state HTTP/1.1\r\nHost: a\r\n\r\n").unwrap();
        let mut text = String::new();
        plain.read_to_string(&mut text).unwrap();
        assert!(text.starts_with("HTTP/1.1 301") && text.contains(&format!("Location: https://127.0.0.1:{port}\r\n")));

        assert_eq!(panel.devices().len(), 1);
        assert_eq!(phone.post("/api/leave", &json!({})).0, 200);
        assert_eq!((phone.get("/api/state").0, panel.devices().len()), (401, 0));
        drop(server);
        assert!(TcpStream::connect(("127.0.0.1", port)).is_err(), "it is off");
    }

    /// Tiles, tags, presets and the queue, as the page asks for them.
    fn what_it_changes(e: &Engine, phone: &Phone) {
        let dir = e.library().mods.iter().find(|m| m.name == "One").unwrap().path.clone();
        for n in 1..3 {
            image::RgbImage::from_pixel(400, 300, image::Rgb([9, 99, 60 * n])).save(dir.join(format!("preview{n:03}.png"))).unwrap();
        }
        let begin = || {
            assert_eq!(phone.post("/api/pictures", &json!({ "id": "Amber|One", "act": "tiles" })).0, 200);
            let start = Instant::now();
            loop {
                let q = phone.get("/api/news?revision=0&jobs=").1["crop"].clone();
                if !q.is_null() {
                    return q["id"].as_u64().unwrap();
                }
                assert!(start.elapsed() < Duration::from_secs(10));
            }
        };
        let idle = || {
            let start = Instant::now();
            while e.queue().jobs().iter().any(|j| e.queue().is_open(j.id)) {
                assert!(start.elapsed() < Duration::from_secs(20));
                std::thread::sleep(Duration::from_millis(10));
            }
        };
        let id = begin();
        let (_, q) = phone.get(&format!("/api/crop?id={id}"));
        assert_eq!((&q["name"], q["sources"].as_array().unwrap().len(), &q["sources"][0][0]), (&json!("One"), 2, &json!(400)));
        assert!(phone.ask("GET", &format!("/crop/picture?id={id}&n=1"), "").2.starts_with(b"\x89PNG"));
        for path in [format!("/crop/picture?id={id}&n=2"), format!("/crop/picture?id={}&n=0", id + 1), format!("/api/crop?id={}", id + 1)] {
            assert_eq!(phone.get(&path).0, 404, "{path}");
        }
        assert_eq!(phone.get(&format!("/api/crop?id={id}&n=1&tile=1")).1.as_array().unwrap().len(), 4);
        let answer = |tall: Value, wide: Value| {
            phone.post("/api/crop", &json!({ "id": id, "act": "use", "tiles": [{ "n": 1, "part": tall }, { "n": 0, "part": wide }] })).0
        };
        // Beyond the picture, another shape, no picture.
        for (tall, wide) in [(json!([300, 0, 249, 300]), json!([0, 0, 400, 225])), (json!([0, 0, 400, 300]), json!([0, 0, 400, 225])), (json!([0, 0, 249, 300]), json!(null))] {
            assert_eq!(answer(tall, wide), 400);
        }
        assert_eq!(answer(json!([100, 0, 249, 300]), json!([0, 40, 400, 225])), 200);
        assert_eq!(answer(json!([100, 0, 249, 300]), json!([0, 40, 400, 225])), 404, "it is answered");
        idle();
        let id = begin();
        assert_eq!(phone.post("/api/crop", &json!({ "id": id, "act": "skip" })).0, 200);
        idle();

        assert!(!e.queue().jobs().is_empty());
        assert_eq!(phone.post("/api/queue", &json!({ "act": "clear" })).0, 200);
        assert!(e.queue().jobs().is_empty());

        // A name is a name of a folder, and a category one that is there.
        let edit = |more: Value| {
            let mut body = json!({ "id": "Amber|One" });
            body.as_object_mut().unwrap().extend(more.as_object().unwrap().clone());
            phone.post("/api/edit", &body)
        };
        for bad in [json!({ "name": "../x" }), json!({ "name": "" }), json!({ "category": "../.." }), json!({ "category": "Nowhere" })] {
            assert_eq!(edit(bad).0, 400);
        }
        let (status, now) = edit(json!({ "name": "Uno", "note": " a hat ", "tags": ["#blue", "blue", "a tag"] }));
        assert_eq!((status, &now["id"]), (200, &json!("Amber|Uno")));
        let m = e.library().mods.iter().find(|m| m.name == "Uno").cloned().unwrap();
        assert_eq!((&*m.note, m.tags.len()), ("a hat", 2));
        assert_eq!(phone.post("/api/edit", &json!({ "id": "Amber|Uno", "name": "One", "tags": [] })).0, 200);
        assert!(e.library().mods.iter().any(|m| m.name == "One" && m.tags.is_empty() && m.note == "a hat"));
        assert_eq!(phone.post("/api/edit", &json!({ "id": "Briar|Secret", "note": "x" })).0, 404, "hidden");

        // Settings of the list, with values they can have.
        let set = |id: &str, value: Value| phone.post("/api/setting", &json!({ "id": id, "value": value })).0;
        for (id, value) in [("settings.theme", json!("Pink")), ("settings_gamebanana.max_jobs", json!(99)), ("library.hide_broken", json!("yes"))] {
            assert_eq!(set(id, value), 400, "{id}");
        }
        for id in ["panel.on", "settings.as_admin", "settings_library.xxmi_root", "hide_nsfw_mods", ""] {
            assert_eq!(set(id, json!(false)), 404, "{id}");
        }
        assert_eq!([set("settings.theme", json!("Light")), set("settings_gamebanana.max_jobs", json!(5))], [200, 200]);
        assert_eq!(set("settings_library.auto_deactivate_conflicting_mods", json!(false)), 200);
        assert_eq!(set("settings_library.ask_conflict", json!(false)), 200);
        let names = || phone.get("/api/state").1["mods"].as_array().unwrap().len();
        assert_eq!((names(), set("settings.hide_nsfw", json!(false)), names()), (2, 200, 3));
        assert_eq!((set("settings.hide_nsfw", json!(true)), names()), (200, 2));
        let s = e.settings();
        assert!(s.theme == "Light" && s.max_download_jobs == 5 && s.dont_ask_category_conflict_again);
        assert!(phone.get("/api/settings").1.to_string().contains("ask_conflict"));
        assert_eq!(set("settings_library.ask_conflict", json!(true)), 200);

        let save = |name: &str, over: bool| phone.post("/api/preset/save", &json!({ "name": name, "over": over })).0;
        assert_eq!([save("Mine", false), save("mine", false), save("mine", true), save("../Mine", true), save("", true)], [200, 409, 200, 400, 400]);
        assert_eq!(e.presets(), ["Mine"]);
    }

    /// To look at the page: the address goes into `FLAIRX_TEST_SERVER` of `examples/panel.rs`.
    #[test]
    #[ignore = "runs for an hour"]
    fn a_gamebanana_to_look_at() {
        println!("{}", server::start());
        std::thread::sleep(Duration::from_secs(3600));
    }

    #[test]
    fn a_mod_from_gamebanana() {
        server::start();
        let t = tempfile::tempdir().unwrap();
        let panel = Panel::new(engine(t.path()));
        let e = &panel.0.engine;
        let net = Net { ip: Ipv4Addr::LOCALHOST, mask: [255, 0, 0, 0].into(), card: String::new() };
        let port = free_port();
        let _server = Server::start(&panel.0, net, port).unwrap();
        let mut phone = Phone::new(panel.dir(), port);
        phone.headers = "X-FlairX: 1\r\n".into();
        assert_eq!(phone.get("/api/gb/list").0, 401);
        assert_eq!(phone.get("/gb/picture?of=img%2F1.png").0, 401);
        assert_eq!(phone.post("/api/gb/install", &json!({ "id": 1 })).0, 401);
        let (_, head, _) = phone.ask("POST", "/api/pair", &json!({ "code": panel.code().link }).to_string());
        phone.cookie = head.lines().find_map(|l| l.strip_prefix("Set-Cookie: ")).unwrap().split(';').next().unwrap().into();

        // Every fifth is not for all eyes, and the settings hide those.
        let (_, list) = phone.get("/api/gb/list?skins=1&order=likes");
        let entries = list["entries"].as_array().unwrap();
        assert!(entries.len() > 20 && list["hidden"].as_u64() > Some(0) && list["more"] == true);
        assert!(entries.windows(2).all(|w| w[0]["likes"].as_u64() >= w[1]["likes"].as_u64()));
        let (_, two) = phone.get(&format!("/api/gb/list?skins=1&order=likes&page={}", list["next"]));
        assert_ne!(two["entries"][0]["id"], entries[0]["id"]);
        let (_, found) = phone.get("/api/gb/list?search=coat%2011");
        assert!(!found["entries"].as_array().unwrap().is_empty() && found["authors"].is_array());
        assert_eq!(phone.get("/api/gb/characters").1.as_array().unwrap().len(), server::CHARACTERS.len());

        // Pictures of the service, and of nobody else.
        let of = |path: &str| phone.ask("GET", &format!("/gb/picture?of={path}"), "");
        let (status, head, data) = of(entries[0]["picture"].as_str().unwrap());
        assert!(status == 200 && head.contains("image/png") && data.starts_with(b"\x89PNG"));
        for path in ["https://192.168.0.1/", "..%2Fx", "%2F%2Fevil.example%2Fa.png", "a%3Fb"] {
            assert_eq!(of(path).0, 404, "{path}");
        }

        let game = flairx_core::Game::Genshin;
        let id = server::mod_id(game, 6);
        let (_, page) = phone.get(&format!("/api/gb/mod?id={id}"));
        assert_eq!((&page["name"], &page["category"], &page["text"]), (&json!("Coat 6"), &json!("Amber"), &json!("A coat")));
        assert_eq!((page["files"].as_array().unwrap().len(), page["pictures"].as_array().unwrap().len()), (2, 2));
        assert!(page["copies"].as_array().unwrap().is_empty());
        assert_eq!(phone.get(&format!("/api/gb/mod?id={}", server::mod_id(game, 10))).0, 404, "hidden");
        assert_eq!(phone.get(&format!("/api/gb/comments?id={id}")).1["list"][0]["text"], "Nice");
        assert_eq!(phone.get("/api/gb/replies?id=1").1[0]["text"], "Thanks");

        // Only what the mod has, and only into the library.
        let install = |body: Value| phone.post("/api/gb/install", &body).0;
        assert_eq!(install(json!({ "id": id, "files": [] })), 409);
        assert_eq!(install(json!({ "id": id, "files": [1, 99] })), 409);
        for bad in ["../up", "a/b", "a\\b", "", "..", "C:"] {
            assert_eq!(install(json!({ "id": id, "files": [1], "category": bad })), 409, "{bad}");
            assert_eq!(install(json!({ "id": id, "files": [1], "name": bad })), 409, "{bad}");
        }
        assert_eq!(install(json!({ "id": id, "files": [1], "copy": "Amber|One" })), 404, "another mod");
        let done = || {
            let start = Instant::now();
            while e.queue().jobs().iter().any(|j| e.queue().is_open(j.id)) {
                assert!(start.elapsed() < Duration::from_secs(30), "{:?}", e.queue().jobs());
                std::thread::sleep(Duration::from_millis(20));
            }
            assert!(e.queue().jobs().iter().all(|j| j.state == flairx_core::queue::JobState::Done), "{:?}", e.queue().jobs());
            e.queue().clear_finished();
        };
        let body = json!({ "id": id, "files": [1], "pictures": "add", "name": "My coat", "category": "New",
            "url": "https://evil.example/a.zip", "previews": ["https://evil.example/a.png"] });
        assert_eq!(install(body), 200);
        done();
        let m = e.library().mods.iter().find(|m| m.name == "My coat").cloned().unwrap();
        assert!(m.category == "New" && m.url.ends_with(&id.to_string()) && m.path.join("first.buf").is_file());
        assert!(!flairx_core::library::previews(&m.path).is_empty());
        let (_, state) = phone.get("/api/state");
        assert!(state["mods"].as_array().unwrap().iter().any(|m| m["gb"] == id));

        // And an update of it.
        assert_eq!(phone.get(&format!("/api/gb/mod?id={id}")).1["copies"][0]["id"], m.key());
        assert_eq!(install(json!({ "id": id, "files": [2], "copy": m.key(), "clean": true, "backup": true })), 200);
        done();
        let m = e.library().mods.iter().find(|m| m.name == "My coat").cloned().unwrap();
        assert!(m.path.join("second.buf").is_file() && !m.path.join("first.buf").exists());

        // The name of an author is the one the service says.
        let maker = page["maker"].as_u64().unwrap();
        assert_eq!(phone.post("/api/gb/follow", &json!({ "id": 5, "of": id, "on": true, "name": "evil" })).0, 404);
        assert_eq!(phone.post("/api/gb/follow", &json!({ "id": maker, "of": id, "on": true, "name": "evil" })).0, 200);
        assert_eq!(e.settings().followed_authors.iter().map(|a| (a.id, &*a.name)).collect::<Vec<_>>(), [(maker, "other")]);
        assert!(!phone.get("/api/gb/list?followed=1").1["entries"].as_array().unwrap().is_empty());
        assert_eq!(phone.post("/api/gb/follow", &json!({ "id": maker, "on": false })).0, 200);
        assert_eq!(phone.get("/api/gb/list?followed=1").1["entries"], json!([]));

        // A job that waits for a password hears it from the phone, too.
        let (tx, rx) = std::sync::mpsc::channel();
        e.queue().push("locked", "locked", move |ctx| {
            let _ = tx.send(ctx.ask_password("a.rar", false)?);
            Ok(())
        });
        let start = Instant::now();
        let question = loop {
            let q = phone.get("/api/news?revision=0&jobs=").1["question"].clone();
            if !q.is_null() {
                break q;
            }
            assert!(start.elapsed() < Duration::from_secs(10));
        };
        assert_eq!(question["file"], "a.rar");
        assert_eq!(phone.post("/api/password", &json!({ "id": question["id"], "password": "open" })).0, 200);
        assert_eq!(rx.recv_timeout(Duration::from_secs(5)).as_deref(), Ok("open"));
    }

    #[test]
    fn follows_the_settings() {
        let t = tempfile::tempdir().unwrap();
        let panel = Panel::new(engine(t.path()));
        assert_eq!(panel.status(), Status::Off);
        assert!(!panel.dir().join(AUTHORITY).exists(), "nothing is made before it is wanted");
        let until = |what: &str, fits: &dyn Fn(&Status) -> bool| {
            let start = Instant::now();
            while !fits(&panel.status()) {
                assert!(start.elapsed() < Duration::from_secs(20), "{what}: {:?}", panel.status());
                std::thread::sleep(Duration::from_millis(20));
            }
        };
        let port = free_port();
        panel.configure(true, port.into(), "");
        if nets().is_empty() {
            until("no network", &|s| *s == Status::NoNetwork);
        } else {
            until("on", &|s| matches!(s, Status::On { url, .. } if url.ends_with(&port.to_string())));
            // Not on the other addresses of this computer.
            assert!(TcpStream::connect(("127.0.0.1", port)).is_err());
        }
        panel.configure(false, port.into(), "");
        until("off", &|s| *s == Status::Off);
    }

    #[test]
    fn the_page_has_its_texts() {
        let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../Language");
        for code in ["en", "pl"] {
            let l = flairx_core::lang::Lang::load(&dir, code);
            for key in api::text_keys().map(str::to_owned).chain(options::text_keys()) {
                assert!(!l.english(&key).is_empty() && !l.get(&key).is_empty(), "{key}");
            }
        }
        // Its fonts are there too.
        let fonts = dir.join("../Assets/Fonts");
        let named: Vec<_> = include_str!("../www/app.css").split("url(/fonts/").skip(1).collect();
        assert!(named.len() > 10);
        for font in named {
            assert!(fonts.join(font.split(')').next().unwrap()).is_file(), "{font}");
        }
        let code = qr(&format!("https://192.168.100.100:65535/#{}", "a".repeat(64)));
        assert!(code.len() == code[0].len() && code.len() < 60);
    }
}
