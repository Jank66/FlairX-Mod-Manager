use std::fs;
use std::path::Path;

use flairx_core::{net, update};
use serde_json::{Value, json};
use ureq::http::Response;

use crate::{Result, VERSION, package};

const API: &str = "https://gitlab.com/api/v4";
const PROJECT: &str = "Jank8%2Fflairx-mod-manager";

pub struct GitLab {
    api: String,
    token: String,
    dry_run: bool,
}

impl GitLab {
    /// `api` is another server, to try things out.
    pub fn new(api: Option<String>, dry_run: bool) -> Result<Self> {
        let token = std::env::var("GITLAB_TOKEN").unwrap_or_default();
        if token.is_empty() && !dry_run {
            return Err("GITLAB_TOKEN is not set: it needs a token with the scope \"api\"".into());
        }
        Ok(Self { api: api.unwrap_or_else(|| API.into()), token, dry_run })
    }

    fn url(&self, path: &str) -> String {
        format!("{}/projects/{PROJECT}{path}", self.api)
    }

    /// `None` if there is no such thing.
    fn get(&self, path: &str) -> Result<Option<Value>> {
        if self.dry_run {
            return Ok(None);
        }
        let request = net::AGENT.get(self.url(path)).header("PRIVATE-TOKEN", &self.token);
        let answer = request.call()?;
        if answer.status() == 404 { Ok(None) } else { read(path, answer).map(Some) }
    }

    /// Changes something. Only says so in a dry run.
    fn send(&self, method: &str, path: &str, kind: &str, body: &[u8]) -> Result<Value> {
        let url = self.url(path);
        if self.dry_run {
            let text = if kind.starts_with("application/json") { String::from_utf8_lossy(body) } else { kind.into() };
            println!("{method} {url}\n    {text}");
            return Ok(json!({ "full_path": format!("/(the address of the upload)") }));
        }
        let agent = &net::AGENT;
        let answer = match method {
            "DELETE" => agent.delete(url).header("PRIVATE-TOKEN", &self.token).call()?,
            _ => {
                let request = if method == "PUT" { agent.put(url) } else { agent.post(url) };
                request.header("PRIVATE-TOKEN", &self.token).header("Content-Type", kind).send(body)?
            }
        };
        read(path, answer)
    }

    fn send_json(&self, method: &str, path: &str, body: Value) -> Result<Value> {
        self.send(method, path, "application/json", body.to_string().as_bytes())
    }

    /// Returns the address the file can be downloaded from.
    fn upload(&self, file: &Path) -> Result<String> {
        const EDGE: &str = "----flairx-5b1f0c0a7e4d";
        let name = file.file_name().unwrap_or_default().to_string_lossy();
        let mut body = format!(
            "--{EDGE}\r\nContent-Disposition: form-data; name=\"file\"; filename=\"{name}\"\r\n\
             Content-Type: application/octet-stream\r\n\r\n"
        )
        .into_bytes();
        body.extend(fs::read(file).map_err(|e| format!("{}: {e}", file.display()))?);
        body.extend(format!("\r\n--{EDGE}--\r\n").bytes());
        println!("{name}: {} MB", body.len() >> 20);
        let answer = self.send("POST", "/uploads", &format!("multipart/form-data; boundary={EDGE}"), &body)?;
        let path = answer["full_path"].as_str().ok_or("GitLab does not say where the upload is")?;
        Ok(format!("{}{path}", self.api.trim_end_matches("/api/v4")))
    }
}

fn read(path: &str, mut answer: Response<ureq::Body>) -> Result<Value> {
    let (status, text) = (answer.status(), answer.body_mut().read_to_string()?);
    if !status.is_success() {
        return Err(format!("{path}: {status} {text}").into());
    }
    Ok(serde_json::from_str(&text).unwrap_or_default())
}

/// The last release with a package for the updater of version 4. That one
/// leads to 5.0.0, which then offers the newest version by itself.
const FOR_V4: &str = "5.0.0";

/// Its address, and its line for the checksums. Nothing is uploaded again.
fn package_for_v4(gitlab: &GitLab) -> Result<Option<(String, String)>> {
    let Some(old) = gitlab.get(&format!("/releases/{FOR_V4}"))? else { return Ok(None) };
    let links = update::assets(&old);
    let url = |name: &str| links.iter().find(|(n, _)| *n == name).map(|(_, url)| url.clone());
    let (Some(package), Some(sums)) = (url(update::V4_PACKAGE), url(update::CHECKSUMS)) else { return Ok(None) };
    let sums = net::text(&sums)?;
    let line = sums.lines().map(str::trim_end).find(|l| l.ends_with(update::V4_PACKAGE));
    Ok(line.map(|line| (package, line.to_owned())))
}

/// Uploads the packages in `dist` and makes or changes the release. Running it
/// again after a failure is fine.
pub fn run(gitlab: &GitLab, dist: &Path, notes: &str, branch: Option<String>) -> Result<()> {
    let mut files = vec![update::CHECKSUMS, update::LINUX_PACKAGE, update::WINDOWS_PACKAGE];
    if let Some(missing) = files[1..].iter().find(|f| !dist.join(f).is_file()) {
        let missing = dist.join(missing);
        return Err(format!("{} is missing: run `cargo xtask package` for both systems", missing.display()).into());
    }
    package::checksums(dist)?;
    let v4 = package_for_v4(gitlab)?;
    if let Some((_, line)) = &v4 {
        let sums = dist.join(update::CHECKSUMS);
        fs::write(&sums, fs::read_to_string(&sums)? + line + "\n")?;
    }
    let mut uploads = files.iter().map(|f| gitlab.upload(&dist.join(f))).collect::<Result<Vec<_>>>()?;
    match &v4 {
        // GitLab lists the newest link first, and version 4 takes the first zip.
        Some((url, _)) => {
            files.push(update::V4_PACKAGE);
            uploads.push(url.clone());
        }
        None if gitlab.dry_run => println!("{}: its link comes from the release {FOR_V4}", update::V4_PACKAGE),
        None => println!("The release {FOR_V4} has no {}, so 4.x cannot update to this one", update::V4_PACKAGE),
    }

    let path = format!("/releases/{VERSION}");
    let mut release = json!({ "name": format!("Release {VERSION}"), "description": notes });
    if let Some(old) = gitlab.get(&path)? {
        gitlab.send_json("PUT", &path, release)?;
        let links = old["assets"]["links"].as_array().into_iter().flatten();
        for link in links.filter(|l| files.iter().any(|f| l["name"] == *f)) {
            gitlab.send("DELETE", &format!("{path}/assets/links/{}", link["id"]), "", &[])?;
        }
    } else {
        release["tag_name"] = VERSION.into();
        // For the tag, if there is none yet.
        release["ref"] = match branch {
            Some(branch) => branch.into(),
            None => gitlab.get("")?.map_or("main".into(), |project| project["default_branch"].clone()),
        };
        gitlab.send_json("POST", "/releases", release)?;
    }
    for (name, url) in files.iter().zip(uploads) {
        let kind = if *name == update::CHECKSUMS { "other" } else { "package" };
        let link = json!({ "name": name, "url": url, "link_type": kind });
        gitlab.send_json("POST", &format!("{path}/assets/links"), link)?;
    }
    if gitlab.dry_run {
        return Ok(());
    }
    let published = gitlab.get(&path)?.ok_or("the release is not there")?;
    update::check_published(&published, VERSION, v4.is_some(), net::text).map_err(|e| format!("published, but {e}"))?;
    println!("Release {VERSION} is published and offered to 5.x{}", if v4.is_some() { " and 4.x" } else { "" });
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::{BufRead, BufReader, Read, Write};
    use std::net::TcpListener;
    use std::sync::{Arc, Mutex};

    /// The part of GitLab that is needed. Remembers what was asked.
    fn mock() -> (String, Arc<Mutex<Vec<String>>>) {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let host = format!("http://{}", listener.local_addr().unwrap());
        let asked = Arc::new(Mutex::new(vec![]));
        let (log, address) = (asked.clone(), host.clone());
        std::thread::spawn(move || {
            let (mut release, mut uploads) = (None::<Value>, Vec::<String>::new());
            for mut stream in listener.incoming().flatten() {
                let mut reader = BufReader::new(stream.try_clone().unwrap());
                let head = reader.by_ref().lines().map_while(|l| l.ok().filter(|l| !l.is_empty()));
                let head: Vec<String> = head.collect();
                let field = |name: &str| {
                    let found = head.iter().find_map(|l| l.split_once(": ").filter(|h| h.0.eq_ignore_ascii_case(name)));
                    found.map(|h| h.1.to_owned())
                };
                let mut body = vec![0; field("content-length").and_then(|n| n.parse().ok()).unwrap_or(0)];
                reader.read_exact(&mut body).unwrap();
                let (method, path) = head[0].split_once(' ').unwrap();
                let path = path.split(' ').next().unwrap();
                let api = path.strip_prefix(&format!("/api/v4/projects/{PROJECT}"));
                if api.is_some() {
                    assert_eq!(field("private-token").as_deref(), Some("secret"));
                }
                log.lock().unwrap().push(format!("{method} {}", api.unwrap_or(path)));
                let json: Value = serde_json::from_slice(&body).unwrap_or_default();
                let links = |r: &mut Option<Value>, f: &mut dyn FnMut(&mut Vec<Value>)| {
                    f(r.as_mut().unwrap()["assets"]["links"].as_array_mut().unwrap());
                };
                let answer = match (method, api) {
                    ("GET", None) if path == "/old-sums" => {
                        Some(format!("{}  {}\n{}  {}\n", "a".repeat(64), update::WINDOWS_PACKAGE, "b".repeat(64), update::V4_PACKAGE))
                    }
                    ("GET", Some("/releases/5.0.0")) => {
                        let link = |name: &str, file: &str| json!({ "name": name, "url": format!("{address}/{file}") });
                        let links = [link(update::V4_PACKAGE, "old-package"), link(update::CHECKSUMS, "old-sums")];
                        Some(json!({ "assets": { "links": links } }).to_string())
                    }
                    ("GET", None) => Some(uploads[path[1..].parse::<usize>().unwrap()].clone()),
                    ("GET", Some("")) => Some(json!({ "default_branch": "trunk" }).to_string()),
                    ("GET", Some(_)) => release.as_ref().map(Value::to_string),
                    ("POST", Some("/uploads")) => {
                        let start = body.windows(4).position(|w| w == b"\r\n\r\n").unwrap() + 4;
                        let end = body.windows(4).rposition(|w| w == b"\r\n--").unwrap();
                        uploads.push(String::from_utf8_lossy(&body[start..end]).into_owned());
                        Some(json!({ "full_path": format!("/{}", uploads.len() - 1) }).to_string())
                    }
                    ("POST", Some("/releases")) => {
                        assert_eq!(json["ref"], "trunk");
                        let mut new = json;
                        new["assets"] = json!({ "links": [] });
                        release = Some(new);
                        Some("{}".into())
                    }
                    ("POST", Some(_)) => {
                        let mut link = json;
                        link["id"] = log.lock().unwrap().len().into();
                        links(&mut release, &mut |l| l.insert(0, link.clone()));
                        Some("{}".into())
                    }
                    ("DELETE", Some(p)) => {
                        let id: u64 = p.rsplit('/').next().unwrap().parse().unwrap();
                        links(&mut release, &mut |l| l.retain(|x| x["id"] != id));
                        Some(String::new())
                    }
                    _ => Some("{}".into()),
                };
                let (status, text) = answer.map_or(("404 Not Found", String::new()), |a| ("200 OK", a));
                let head = format!("HTTP/1.1 {status}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n", text.len());
                stream.write_all((head + &text).as_bytes()).unwrap();
            }
        });
        (format!("{host}/api/v4"), asked)
    }

    #[test]
    fn publishes_twice() {
        let t = tempfile::tempdir().unwrap();
        let (api, asked) = mock();
        let gitlab = GitLab { api, token: "secret".into(), dry_run: false };
        assert!(run(&gitlab, t.path(), "notes", None).unwrap_err().to_string().contains("missing"));
        for name in [update::WINDOWS_PACKAGE, update::LINUX_PACKAGE] {
            fs::write(t.path().join(name), name).unwrap();
        }
        // A dry run asks for nothing.
        run(&GitLab { api: gitlab.api.clone(), token: String::new(), dry_run: true }, t.path(), "notes", None).unwrap();
        assert!(asked.lock().unwrap().is_empty());
        for _ in 0..2 {
            run(&gitlab, t.path(), "notes", None).unwrap();
        }
        // The old package is there with its own checksum, and first.
        let sums = fs::read_to_string(t.path().join(update::CHECKSUMS)).unwrap();
        assert!(sums.lines().count() == 3 && sums.contains(&format!("{}  {}", "b".repeat(64), update::V4_PACKAGE)));
        let release = gitlab.get(&format!("/releases/{VERSION}")).unwrap().unwrap();
        let first = &release["assets"]["links"][0];
        assert!(first["name"] == update::V4_PACKAGE && first["url"].as_str().unwrap().ends_with("/old-package"));
        let asked = asked.lock().unwrap();
        let count = |what: &str| asked.iter().filter(|a| a.starts_with(what)).count();
        assert_eq!((count("POST /uploads"), count("POST /releases/"), count("DELETE"), count("PUT")), (6, 8, 4, 1));
        assert_eq!(asked.iter().filter(|a| *a == "POST /releases").count(), 1);
    }
}
