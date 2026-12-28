//! GameBanana for the panel. The browser names mods and files by their
//! numbers. What is downloaded, and from where, FlairX asks the service
//! itself, so an address of somebody else never gets here.

use flairx_core::gamebanana::{self as gb, Author, Browse, Comment, Entry, Image, Order};
use flairx_core::install::Request as Install;
use flairx_core::library::Mod;
use flairx_core::{Game, fsx, net};
use serde_json::{Value, json};

use crate::api::{Api, Result, refuse};
use crate::http::{Answer, Request};

/// All pictures of the service are there.
const PICTURES: &str = "https://images.gamebanana.com/";
const ORDERS: [&str; 7] = ["updated", "newest", "oldest", "likes", "views", "downloads", "comments"];

/// The number of the mod an address of GameBanana is for.
pub fn mod_id(url: &str) -> Option<u64> {
    gb::parse_url(url).filter(|(kind, _)| kind == "Mod").map(|(_, id)| id)
}

/// A picture of the service by what follows its host.
fn picture(url: &str) -> Option<&str> {
    url.strip_prefix(PICTURES).filter(|p| is_picture(p))
}

fn is_picture(path: &str) -> bool {
    let plain = |c: u8| c.is_ascii_alphanumeric() || b"/._-".contains(&c);
    (1..300).contains(&path.len()) && path.bytes().all(plain) && !path.contains("..") && !path.starts_with('/')
}

/// What a file is by its first bytes, whatever its server calls it.
fn kind(data: &[u8]) -> Option<&'static str> {
    match data {
        [0x89, b'P', b'N', b'G', ..] => Some("image/png"),
        [0xFF, 0xD8, 0xFF, ..] => Some("image/jpeg"),
        [b'G', b'I', b'F', b'8', ..] => Some("image/gif"),
        [b'R', b'I', b'F', b'F', _, _, _, _, b'W', b'E', b'B', b'P', ..] => Some("image/webp"),
        _ => None,
    }
}

fn author(a: &Author) -> Value {
    json!({ "id": a.id, "name": a.name, "avatar": a.avatar.as_deref().and_then(picture), "mods": a.mods })
}

fn comment(c: &Comment) -> Value {
    json!({ "id": c.id, "name": c.poster.name, "avatar": c.poster.avatar.as_deref().and_then(picture),
        "text": gb::html_to_text(&c.text), "added": c.added, "replies": c.reply_count })
}

impl Api<'_> {
    fn game(&self) -> Result<Game> {
        self.engine.game().ok_or_else(|| refuse(409, self.engine.lang().get("game.no_game")))
    }

    /// What every place shows of a mod.
    fn entry(&self, e: &Entry) -> Value {
        let s = self.engine.settings();
        let images = e.images();
        let [tile, large] = [Image::tile, Image::large].map(|size| images.first().map(size));
        json!({
            "id": e.id, "name": e.name, "author": e.author(), "maker": e.submitter.as_ref().map(|a| a.id),
            "likes": e.likes, "downloads": e.downloads, "views": e.views, "posts": e.posts,
            "changed": e.changed(), "nsfw": e.is_nsfw(), "cover": e.is_nsfw() && s.blur_nsfw_thumbnails,
            "picture": tile.as_deref().and_then(picture), "wide": large.as_deref().and_then(picture),
        })
    }

    pub fn gb_get(&self, what: &str, r: &Request) -> Result {
        let number = |name: &str| r.query(name).and_then(|v| v.parse::<u64>().ok());
        let id = || number("id").ok_or_else(|| refuse(400, ""));
        match what {
            "list" => self.gb_list(r),
            "characters" => {
                let list = self.did(gb::characters(self.game()?))?;
                let one = |c: &gb::Category| json!({ "id": c.id, "name": c.name, "icon": c.icon.as_deref().and_then(picture) });
                Ok(list.iter().map(one).collect())
            }
            "mod" => self.gb_mod(id()?),
            "comments" => {
                let (list, more) = self.did(gb::comments(id()?, number("page").unwrap_or(1).clamp(1, 1000) as u32))?;
                Ok(json!({ "list": list.iter().map(comment).collect::<Vec<_>>(), "more": more }))
            }
            "replies" => Ok(self.did(gb::replies(id()?))?.iter().map(comment).collect()),
            _ => Err(refuse(404, "")),
        }
    }

    fn gb_list(&self, r: &Request) -> Result {
        let (game, s) = (self.game()?, self.engine.settings());
        let number = |name: &str| r.query(name).and_then(|v| v.parse::<u64>().ok());
        let order = r.query("order").and_then(|o| ORDERS.iter().position(|n| *n == o));
        let skins = r.query("skins").map(|_| u64::from(game.gamebanana().1));
        let followed = r.query("followed").is_some();
        let b = Browse {
            category: number("category").or(skins),
            search: r.query("search").unwrap_or_default().trim().to_owned(),
            order: order.map_or(Order::default(), |i| Order::ALL[i]),
            days: number("days").map(|d| d.clamp(1, 365) as u32),
            author: number("author"),
            followed: if followed { s.followed_authors.iter().map(|a| a.id).collect() } else { vec![] },
            page: number("page").unwrap_or(1).clamp(1, 10_000) as u32,
        };
        if followed && b.followed.is_empty() {
            return Ok(json!({ "entries": [], "more": false }));
        }
        let (page, authors) = std::thread::scope(|t| {
            let search = !b.search.is_empty() && b.page == 1;
            let authors = search.then(|| t.spawn(|| gb::authors(game, &b.search)));
            (gb::browse(game, &b, &|_| {}), authors.and_then(|a| a.join().ok()).unwrap_or_default())
        });
        let page = self.did(page)?;
        let (seen, blocked) = (page.entries.len(), &s.game_banana_blacklisted_authors);
        let entries: Vec<Value> = page.entries.iter().filter(|e| !s.blocks(e)).map(|e| self.entry(e)).collect();
        let authors: Vec<Value> = authors.iter().filter(|a| !fsx::contains_ci(blocked, &a.name)).map(author).collect();
        Ok(json!({ "hidden": seen - entries.len(), "entries": entries, "authors": authors, "more": page.more,
            "next": page.next, "reached": page.reached, "sorts": b.can_sort(), "error": page.broken }))
    }

    /// The copies of a mod in the library, without those the settings hide.
    fn copies(&self, id: u64) -> Vec<Mod> {
        let hide = self.engine.settings().hide_nsfw_mods;
        self.engine.library().mods.iter().filter(|m| mod_id(&m.url) == Some(id) && !(hide && m.nsfw)).cloned().collect()
    }

    fn details_of(&self, id: u64) -> Result<Entry> {
        let e = self.did(gb::details(id))?;
        // Another game has other folders.
        let theirs = e.game.as_ref().map(|g| g.id);
        let foreign = theirs.is_some_and(|g| g != 0 && self.engine.game().is_some_and(|own| u64::from(own.gamebanana().0) != g));
        if (foreign || self.engine.settings().blocks(&e)) && self.copies(id).is_empty() {
            return Err(refuse(404, self.engine.lang().get("errors.mod_gone")));
        }
        Ok(e)
    }

    fn gb_mod(&self, id: u64) -> Result {
        let e = self.details_of(id)?;
        let copies = self.copies(id);
        if let Some(m) = copies.first() {
            let (engine, path) = (self.engine.clone(), m.path.clone());
            std::thread::spawn(move || engine.mark_checked(&path));
        }
        let files: Vec<Value> = e.files.iter().flatten().map(|f| {
            json!({ "id": f.id, "name": f.name, "size": f.size, "about": f.description, "added": f.added, "downloads": f.downloads })
        }).collect();
        let images = e.images();
        let pictures: Vec<Value> = images.iter().filter_map(|i| {
            let (full, small) = (i.full(), i.thumb());
            Some(json!({ "full": picture(&full)?, "small": picture(&small)? }))
        }).collect();
        let copies: Vec<Value> = copies.iter().map(|m| json!({ "id": m.key(), "name": m.name, "category": m.category })).collect();
        let mut out = self.entry(&e);
        let more = json!({
            "text": gb::html_to_text(e.text.as_deref().unwrap_or_default()), "version": e.version, "files": files,
            "pictures": pictures, "copies": copies, "category": self.engine.category_of(&e),
            "group": e.category.as_ref().map(|c| json!({ "id": c.id, "name": c.name })),
            "folder": fsx::sanitize(&e.name, "Mod"), "avatar": e.submitter.as_ref().and_then(|a| a.avatar.as_deref()).and_then(picture),
            "url": format!("https://gamebanana.com/mods/{}", e.id),
        });
        if let (Value::Object(out), Value::Object(more)) = (&mut out, more) {
            out.extend(more);
        }
        Ok(out)
    }

    pub fn gb_picture(&self, r: &Request) -> Result<Answer> {
        let path = r.query("of").filter(|p| is_picture(p)).ok_or_else(|| refuse(404, ""))?;
        let data = net::bytes(&format!("{PICTURES}{path}")).map_err(|_| refuse(404, ""))?;
        let kind = kind(&data).ok_or_else(|| refuse(404, ""))?;
        Ok(Answer::new(200, kind, data).with("Cache-Control", "private, max-age=2592000, immutable"))
    }

    /// Puts a download into the queue. Nothing is asked on the computer, where
    /// maybe nobody is.
    pub fn gb_install(&self, body: &Value) -> Result {
        let lang = self.engine.lang();
        let id = body["id"].as_u64().ok_or_else(|| refuse(400, ""))?;
        let e = self.details_of(id)?;
        let mut r = Install::of(&e, self.engine.category_of(&e));
        let wanted: Vec<u64> = body["files"].as_array().into_iter().flatten().filter_map(Value::as_u64).collect();
        r.files.retain(|f| wanted.contains(&f.id));
        let pictures = body["pictures"].as_str().unwrap_or("none");
        if !matches!(pictures, "add" | "replace") {
            r.previews.clear();
        }
        if r.files.len() != wanted.len() || r.files.is_empty() && r.previews.is_empty() {
            return Err(refuse(409, lang.get("browse.no_files_available")));
        }
        let copies = self.copies(id);
        if let Some(copy) = body["copy"].as_str() {
            let m = copies.into_iter().find(|m| m.key() == copy).ok_or_else(|| refuse(404, ""))?;
            r.folder = Some(m.path);
            r.replace_previews = pictures == "replace";
            (r.clean, r.backup) = (body["clean"] == true, body["backup"] == true);
        } else {
            let text = |key: &str, usual: &str| body[key].as_str().map_or(usual, str::trim).to_owned();
            (r.name, r.category) = (text("name", &r.name), text("category", &r.category));
            // Together with the folder of the library this is a path.
            if !fsx::is_valid_name(&r.name) || !fsx::is_valid_name(&r.category) {
                return Err(refuse(409, lang.get("phone.bad_name")));
            }
        }
        r.quiet = true;
        log::info!("the panel installs {} ({id})", r.name);
        self.engine.install(r);
        Ok(json!({}))
    }

    /// The author comes from the service: the page knows only his number.
    pub fn gb_follow(&self, body: &Value) -> Result {
        let id = body["id"].as_u64().ok_or_else(|| refuse(400, ""))?;
        let on = body["on"] == true;
        let mut found = None;
        if on {
            let e = self.did(gb::details(body["of"].as_u64().ok_or_else(|| refuse(400, ""))?))?;
            let s = e.submitter.filter(|s| s.id == id).ok_or_else(|| refuse(404, ""))?;
            found = Some(Author { id, name: s.name, avatar: s.avatar, mods: 0 });
        }
        self.engine.follow_author(id, found);
        Ok(json!({}))
    }

    pub fn followed(&self) -> Vec<Value> {
        self.engine.settings().followed_authors.iter().map(author).collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pictures_come_from_one_place() {
        assert_eq!(picture("https://images.gamebanana.com/img/ss/mods/530-90_ab.jpg"), Some("img/ss/mods/530-90_ab.jpg"));
        for bad in ["http://images.gamebanana.com/a.jpg", "https://images.gamebanana.com.evil.example/a", "https://192.168.0.1/a", ""] {
            assert_eq!(picture(bad), None, "{bad}");
        }
        for bad in ["../a", "a/../b", "/a", "a?b=c", "a#b", "a@b", "a:80/b", "a\\b", "a b", "%2e%2e/a", "", &"a".repeat(300)] {
            assert!(!is_picture(bad), "{bad}");
        }
        assert_eq!(kind(b"<svg onload=alert(1)>"), None);
        assert_eq!(kind(b"\xFF\xD8\xFF\xE0"), Some("image/jpeg"));
    }
}
