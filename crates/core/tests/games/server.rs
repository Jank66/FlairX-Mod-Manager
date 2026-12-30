//! Plays gamebanana.com, api.github.com and gitlab.com. The answers have the
//! form of real ones; what they tell is made up.

use std::collections::HashMap;
use std::io::{BufRead, BufReader, Write};
use std::net::{TcpListener, TcpStream};
use std::sync::LazyLock;

use flairx_core::install::starter_pack_key;
use flairx_core::{Game, archive};
use serde_json::{Value, json};

/// The number of a mod that was removed.
pub const REMOVED: u64 = 900;
pub const MODS: u64 = 120;
pub const AUTHOR: u64 = 77;
pub const BIG: usize = 9 << 20;
/// Among them names no folder can have as they are.
pub const CHARACTERS: [&str; 5] = ["Amber", "Briar", "Celeste", "Dan Heng • Lunae", "Rover: Who?"];

/// Mod `n` of a game, from 1.
pub fn mod_id(game: Game, n: u64) -> u64 {
    game.index() as u64 * 1000 + n
}

pub fn big() -> Vec<u8> {
    let mut x = 1_u32;
    let mut next = || {
        x = x.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
        (x >> 24) as u8
    };
    (0..BIG).map(|_| next()).collect()
}

pub fn png(w: u32, h: u32) -> Vec<u8> {
    let img = image::RgbImage::from_fn(w, h, |x, y| image::Rgb([(x % 256) as u8, (y % 256) as u8, 90]));
    let mut out = std::io::Cursor::new(Vec::new());
    img.write_to(&mut out, image::ImageFormat::Png).unwrap();
    out.into_inner()
}

fn packed(name: &str, options: &[&str], files: &[(&str, &[u8])]) -> Vec<u8> {
    let t = tempfile::tempdir().unwrap();
    let files: Vec<_> = files
        .iter()
        .enumerate()
        .map(|(i, (name, data))| {
            let path = t.path().join(i.to_string());
            std::fs::write(&path, data).unwrap();
            ((*name).to_owned(), path)
        })
        .collect();
    archive::create(&t.path().join(name), options, &files).unwrap();
    std::fs::read(t.path().join(name)).unwrap()
}

pub fn starter_pack(key: Option<&str>) -> Vec<u8> {
    let key = key.map(|k| format!("-p{k}"));
    let options: Vec<&str> = key.iter().map(String::as_str).collect();
    packed("pack.7z", &options, &[("Amber/DISABLED_Starter/s.ini", b"[KeyS]\nkey = s\n")])
}

static FILES: LazyLock<HashMap<&str, Vec<u8>>> = LazyLock::new(|| {
    let ini: &[u8] = b"[KeyHat]\nkey = h\n[KeyCoat]\nkey = VK_F6\n";
    let script: &[u8] = b"#!/bin/sh\necho \"$@\" > ran.txt\n";
    HashMap::from([
        ("one", packed("a.zip", &[], &[("Coat/coat.ini", ini), ("Coat/first.buf", b"1")])),
        ("two", packed("a.7z", &[], &[("Coat/coat.ini", ini), ("Coat/second.buf", b"2")])),
        ("big", packed("a.zip", &["-mx=0"], &[("mesh.buf", &big())])),
        ("pack", starter_pack(None)),
        ("locked", starter_pack(starter_pack_key(Game::Zzz).as_deref())),
        ("xxmi", packed("a.zip", &[], &[("Resources/Bin/XXMI Launcher.exe", script), ("Themes/x.txt", b"x")])),
        // Notes how it was called. Asked for XXMI without a window by the game
        // of the prefix `broken`, it fails.
        ("umu", packed("a.tar", &[], &[("umu/umu-run", b"#!/bin/sh\necho \"$WINEPREFIX|$PROTONPATH|$GAMEID|$WINEDLLOVERRIDES|$*\" >> \"$(dirname \"$0\")/ran.txt\"\ncase \"$WINEPREFIX\" in *broken) echo no such luck >&2; exit 3;; esac\n")])),
        ("picture", png(960, 720)),
    ])
});

fn game_of(id: u64) -> Option<Game> {
    Game::ALL.into_iter().find(|g| u64::from(g.gamebanana().0) == id)
}

/// Characters have the numbers `game * 100 + n`.
fn character(game: Game, n: u64) -> Value {
    let i = (n as usize - 1) % CHARACTERS.len();
    json!({"_idRow": game.index() * 100 + i, "_sName": CHARACTERS[i], "_sIconUrl": "https://images.gamebanana.com/picture"})
}

fn entry(game: Game, n: u64) -> Value {
    let now = chrono::Utc::now().timestamp();
    let ago = |days: u64| now - days as i64 * 86_400 + 3_600;
    let shot = |i: u32| json!({"_sType": "screenshot", "_sBaseUrl": "https://images.gamebanana.com/img", "_sFile": format!("{i}.png"), "_sFile220": format!("220-{i}.png"), "_sFile530": format!("530-{i}.png")});
    let (id, name) = if n % 3 == 1 { (AUTHOR, "lumen") } else { (AUTHOR + 1, "other") };
    // Every second one never had an update; then the date is missing.
    let updated = if n % 2 == 1 { json!(ago(n)) } else { Value::Null };
    json!({
        "_idRow": mod_id(game, n), "_sModelName": "Mod", "_sName": format!("Coat {n}"),
        "_sProfileUrl": format!("https://gamebanana.com/mods/{}", mod_id(game, n)),
        "_tsDateAdded": ago(n), "_tsDateModified": ago(n), "_tsDateUpdated": updated,
        "_nLikeCount": n * 37 % 101, "_nViewCount": n * 53 % 997, "_nDownloadCount": n * 71 % 499, "_nPostCount": n * 13 % 17,
        "_aPreviewMedia": {"_aImages": [shot(1), shot(2)]},
        "_aSubmitter": {"_idRow": id, "_sName": name, "_sAvatarUrl": "https://images.gamebanana.com/picture"},
        "_bHasContentRatings": n.is_multiple_of(5), "_sVersion": "1.0",
    })
}

fn listing(all: Vec<Value>, page: usize, per_page: usize) -> Value {
    let count = all.len();
    let part: Vec<_> = all.into_iter().skip((page - 1) * per_page).take(per_page).collect();
    json!({"_aMetadata": {"_nRecordCount": count, "_nPerpage": per_page, "_bIsComplete": page * per_page >= count}, "_aRecords": part})
}

struct Answer {
    status: u16,
    kind: &'static str,
    count: Option<usize>,
    body: Vec<u8>,
}

fn json_answer(v: &Value) -> Answer {
    Answer { status: 200, kind: "application/json", count: None, body: v.to_string().into_bytes() }
}

fn file(name: &str) -> Answer {
    match FILES.get(name) {
        Some(b) => Answer { status: 200, kind: "application/octet-stream", count: None, body: b.clone() },
        None => Answer { status: 404, kind: "text/plain", count: None, body: Vec::new() },
    }
}

fn answer(path: &str, q: &HashMap<String, String>) -> Answer {
    let get = |k: &str| q.get(k).map_or("", String::as_str);
    let number = |k: &str| get(k).parse::<u64>().unwrap_or(0);
    let page = number("_nPage").max(1) as usize;
    let parts: Vec<&str> = path.trim_matches('/').split('/').collect();
    let mods = |g: Game| (1..=MODS).map(move |n| entry(g, n));
    match parts[..] {
        ["images.gamebanana.com", ..] => file("picture"),
        ["gamebanana.com", "dl", name] => file(name),
        ["files.test", name] => file(name),
        ["gamebanana.com", _, "Util", "ModCategory", "NestedStructure"] => {
            let g = game_of(number("_idGameRow")).unwrap();
            let people: Vec<_> = (1..=CHARACTERS.len() as u64).map(|n| character(g, n)).collect();
            let (some, rest) = people.split_at(2);
            // Some are one level deeper, as in groups by element.
            let mut below = rest.to_vec();
            below.push(json!({"_idRow": 5, "_sName": "Group", "_aChildren": some}));
            let skins = json!({"_idRow": g.gamebanana().1, "_sName": "Characters", "_aChildren": below});
            json_answer(&json!([{"_idRow": 1, "_sName": "Skins", "_aChildren": [skins]}, {"_idRow": 2, "_sName": "UI"}]))
        }
        ["gamebanana.com", "apiv6", "Mod", "ByCategory"] => {
            let c = number("_aCategoryRowIds[]");
            let game = Game::ALL.into_iter().find(|g| u64::from(g.gamebanana().1) == c || c / 100 == g.index() as u64);
            let Some(g) = game else { return file("none") };
            let all = c == u64::from(g.gamebanana().1);
            let mut list: Vec<Value> =
                (1..=MODS).filter(|n| all || (n - 1) % CHARACTERS.len() as u64 == c % 100).map(|n| entry(g, n)).collect();
            let (key, way) = get("_sOrderBy").split_once(',').unwrap();
            list.sort_by_key(|e| e[key].as_i64().unwrap_or(0));
            if way == "DESC" {
                list.reverse();
            }
            // This version has a plain list of pictures.
            for e in &mut list {
                e["_aPreviewMedia"] = e["_aPreviewMedia"]["_aImages"].take();
            }
            let per_page = number("_nPerpage") as usize;
            let count = list.len();
            let part: Vec<_> = list.into_iter().skip((page - 1) * per_page).take(per_page).collect();
            Answer { count: Some(count), ..json_answer(&Value::Array(part)) }
        }
        ["gamebanana.com", "apiv11", "Game", id, "Subfeed"] => {
            let g = game_of(id.parse().unwrap()).unwrap();
            let word = get("_sName").to_lowercase();
            let list = mods(g).filter(|e| e["_sName"].as_str().unwrap().to_lowercase().contains(&word)).collect();
            json_answer(&listing(list, page, 15))
        }
        ["gamebanana.com", "apiv11", "Mod", "Index"] => {
            let g = game_of(number("_aFilters[Generic_Game]")).unwrap();
            let author = number("_aFilters[Generic_Submitter]");
            let mut list: Vec<Value> = mods(g).filter(|e| e["_aSubmitter"]["_idRow"] == author).collect();
            let key = match get("_sSort") {
                "" => "_idRow",
                "Generic_LatestUpdated" => "_tsDateUpdated",
                "Generic_Newest" => "_tsDateAdded",
                _ => return Answer { status: 400, ..json_answer(&json!({"_sErrorCode": "UNKNOWN_SORT"})) },
            };
            if key != "_idRow" {
                list.sort_by_key(|e| std::cmp::Reverse(e[key].as_i64().unwrap_or(0)));
            }
            json_answer(&listing(list, page, number("_nPerpage") as usize))
        }
        ["gamebanana.com", "apiv11", "Util", "Search", "Results"] => {
            let one = |id: u64, name: &str| json!({"_idRow": id, "_sName": name, "_aSubmitter": {"_idRow": id, "_sName": name}});
            json_answer(&listing(vec![one(AUTHOR, "lumen"), one(900, "lum nobody")], 1, 15))
        }
        ["api.gamebanana.com", "Core", "Member", "Match"] => {
            json_answer(&json!([{"id": AUTHOR, "name": "lumen", "avatar": "https://images.gamebanana.com/picture"}, {"id": 901, "name": "lumber", "avatar": null}]))
        }
        ["gamebanana.com", "apiv11", "Mod", _, "Posts"] => {
            let post = |id: u64, text: &str, replies: u32| json!({"_idRow": id, "_sText": text, "_nReplyCount": replies, "_tsDateAdded": 1, "_aPoster": {"_idRow": 1, "_sName": "p"}});
            json_answer(&listing(vec![post(1, "<p>Nice</p>", 1)], 1, 15))
        }
        ["gamebanana.com", "apiv11", "Post", _, "Posts"] => {
            json_answer(&listing(vec![json!({"_idRow": 2, "_sText": "Thanks", "_aPoster": {"_idRow": 1, "_sName": "p"}})], 1, 15))
        }
        ["gamebanana.com", "apiv11", "Tool", id] => {
            let name = if id == "20322" { "locked" } else { "pack" };
            json_answer(&json!({"_idRow": 1, "_sText": "Update-GitLab: https://gitlab.com/Other/place", "_aFiles": [{"_idRow": 1, "_sFile": "pack.7z", "_nFilesize": 1, "_sDownloadUrl": format!("https://gamebanana.com/dl/{name}")}]}))
        }
        ["gamebanana.com", "apiv11", "Mod", id] => {
            let id: u64 = id.parse().unwrap();
            if id % 1000 == REMOVED {
                // As the service answers for a mod that was removed.
                return json_answer(&json!({"_bIsPrivate": false, "_tsDateUpdated": null, "_tsDateAdded": null, "_bIsWithheld": false,
                    "_sVersion": null, "_bIsTrashed": true, "_aSubmitter": null}));
            }
            let (g, n) = (Game::from_index((id / 1000) as usize), id % 1000);
            let Some(g) = g.filter(|_| (1..=MODS).contains(&n)) else {
                return Answer { status: 404, ..json_answer(&json!({"_sErrorCode": "RECORD_DOESNT_EXIST"})) };
            };
            let f = |id: u64, name: &str, url: &str, old: bool| json!({"_idRow": id, "_sFile": name, "_nFilesize": 100, "_tsDateAdded": 100 - id, "_bIsArchived": old, "_sDownloadUrl": format!("https://gamebanana.com/dl/{url}")});
            let mut e = entry(g, n);
            let files = [f(1, "coat.zip", if n == 2 { "big" } else { "one" }, false), f(2, "coat.7z", "two", false), f(3, "old.zip", "one", true)];
            e["_aFiles"] = json!(files);
            e["_sText"] = json!("<p>A <b>coat</b></p>");
            e["_aCategory"] = character(g, n);
            e["_aGame"] = json!({"_idRow": g.gamebanana().0, "_sName": g.title()});
            json_answer(&e)
        }
        ["api.github.com", "repos", _, "umu-launcher", ..] => json_answer(&json!({"assets": [
            {"name": "umu-launcher_1.4.4_all.deb", "browser_download_url": "https://files.test/none", "size": 1},
            {"name": "umu-launcher-1.4.4-zipapp.tar", "browser_download_url": "https://files.test/umu", "size": 1}]})),
        ["api.github.com", "repos", _, "FlairX-Mod-Manager", ..] => json_answer(&json!([])),
        ["api.github.com", ..] => json_answer(&json!({"assets": [
            {"name": "XXMI-Installer.msi", "browser_download_url": "https://files.test/none", "size": 1},
            {"name": "XXMI-Launcher-Portable-v1.zip", "browser_download_url": "https://files.test/xxmi", "size": 1}]})),
        ["gitlab.com", ..] => json_answer(&json!([])),
        _ => {
            eprintln!("the server does not know {path}");
            file("none")
        }
    }
}

fn decode(s: &str) -> String {
    let b = s.as_bytes();
    let mut out = Vec::new();
    let mut i = 0;
    while i < b.len() {
        if b[i] == b'%' {
            out.push(u8::from_str_radix(&s[i + 1..i + 3], 16).unwrap());
            i += 2;
        } else {
            out.push(b[i]);
        }
        i += 1;
    }
    String::from_utf8(out).unwrap()
}

fn serve(mut stream: TcpStream) -> std::io::Result<()> {
    let mut lines = BufReader::new(stream.try_clone()?).lines().map_while(Result::ok);
    let Some(first) = lines.next() else { return Ok(()) };
    let mut range = None;
    for l in lines.by_ref().take_while(|l| !l.is_empty()) {
        if let Some((from, to)) = l.to_lowercase().strip_prefix("range: bytes=").and_then(|r| r.split_once('-').map(|(a, b)| (a.to_owned(), b.to_owned()))) {
            range = Some((from.parse::<usize>().unwrap(), to.parse::<usize>().unwrap_or(usize::MAX)));
        }
    }
    let target = first.split(' ').nth(1).unwrap_or("/");
    let (path, query) = target.split_once('?').unwrap_or((target, ""));
    let q = query.split('&').filter_map(|p| p.split_once('=')).map(|(k, v)| (decode(k), decode(v))).collect();
    let mut a = answer(&decode(path), &q);
    let mut head = String::new();
    if let Some((from, to)) = range.filter(|_| a.status == 200) {
        let whole = a.body.len();
        let to = to.min(whole - 1);
        a.body = a.body[from..=to].to_vec();
        a.status = 206;
        head += &format!("Content-Range: bytes {from}-{to}/{whole}\r\n");
    }
    if let Some(n) = a.count {
        head += &format!("X-GbApi-Metadata_nRecordCount: {n}\r\n");
    }
    let (status, kind, length) = (a.status, a.kind, a.body.len());
    write!(stream, "HTTP/1.1 {status} X\r\nContent-Type: {kind}\r\nContent-Length: {length}\r\n{head}Connection: close\r\n\r\n")?;
    stream.write_all(&a.body)
}

/// Starts the server and tells the program of it.
pub fn start() -> String {
    LazyLock::force(&FILES);
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let address = format!("http://{}", listener.local_addr().unwrap());
    std::thread::spawn(move || {
        for s in listener.incoming().flatten() {
            std::thread::spawn(move || drop(serve(s)));
        }
    });
    // SAFETY: this runs once, before the first request reads it.
    unsafe {
        std::env::set_var("FLAIRX_TEST_SERVER", &address);
        std::env::set_var("no_proxy", "127.0.0.1");
        // No game, Steam or umu of this computer.
        let home = std::env::temp_dir().join(format!("flairx-home-{}", std::process::id()));
        std::fs::create_dir_all(&home).unwrap();
        std::env::set_var("HOME", home);
    }
    address
}
