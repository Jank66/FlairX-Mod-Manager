//! What the panel can change besides switches: the tiles a job asks about,
//! the queue, presets, and what is known about a mod. A picture is asked for
//! by its number in the question, never by a path.

use std::collections::HashMap;
use std::sync::Arc;

use flairx_core::engine::{CropAnswer, CropRequest};
use flairx_core::images::{self, Crop, Cut, Plan, TILES};
use flairx_core::queue::{Job, JobState};
use flairx_core::{fsx, library};
use serde_json::{Value, json};

use crate::api::{Api, Result, refuse, send_picture, stamp};
use crate::http::{Answer, Request};

const LONGEST_NOTE: usize = 4000;
const LONGEST_TAG: usize = 60;
const MOST_TAGS: usize = 40;

fn part(c: Crop) -> Value {
    json!([c.x, c.y, c.w, c.h])
}

/// A part of a picture as the page says it, if it is inside.
fn read_part(v: &Value, full: (u32, u32)) -> Option<Crop> {
    let n: Vec<u32> = v.as_array()?.iter().map(|n| n.as_u64().and_then(|n| n.try_into().ok())).collect::<Option<_>>()?;
    let [x, y, w, h] = n[..] else { return None };
    let fits = |at: u32, size: u32, full: u32| size > 0 && at.checked_add(size).is_some_and(|end| end <= full);
    (fits(x, w, full.0) && fits(y, h, full.1)).then_some(Crop { x, y, w, h })
}

/// Whether it has the shape of a tile, but for the rounding.
fn has_shape(c: Crop, tile: usize) -> bool {
    let (tw, th) = (TILES[tile].0 as f32, TILES[tile].1 as f32);
    (c.w as f32 - c.h as f32 * tw / th).abs() <= 2.0 + tw / th
}

impl Api<'_> {
    /// The question which part of a picture the tiles show. Not for a mod
    /// that the settings hide.
    fn question(&self) -> Option<Arc<CropRequest>> {
        let r = self.engine.crop_request()?;
        let hides = self.engine.settings().hide_nsfw_mods;
        let dir = r.sources.first()?.parent()?;
        let hidden = hides && self.engine.library().mods.iter().any(|m| m.nsfw && m.path == dir);
        (!hidden).then_some(r)
    }

    fn this_question(&self, id: Option<u64>) -> Result<Arc<CropRequest>> {
        self.question().filter(|r| Some(r.id) == id).ok_or_else(|| refuse(404, ""))
    }

    /// Enough to tell that there is one.
    pub fn crop_news(&self) -> Value {
        self.question().map_or(Value::Null, |r| json!({ "id": r.id, "job": r.job, "name": r.name }))
    }

    pub fn crop_get(&self, r: &Request) -> Result {
        let number = |name: &str| r.query(name).and_then(|v| v.parse::<u64>().ok());
        let q = self.this_question(number("id"))?;
        let size = |p| images::dimensions(p).unwrap_or((1, 1));
        if let (Some(n), Some(tile @ 0..=1)) = (number("n"), number("tile")) {
            let source = q.sources.get(n as usize).ok_or_else(|| refuse(404, ""))?;
            let tile = tile as usize;
            let best = self.engine.suggested_crop(source, tile);
            return Ok(part(best.unwrap_or_else(|| images::center_crop(size(source), TILES[tile]))));
        }
        let tile = |cut: &Option<Cut>| {
            let cut = cut.as_ref()?;
            let n = q.sources.iter().position(|s| *s == cut.source)?;
            Some(json!({ "n": n, "part": part(cut.crop) }))
        };
        let source = |p| {
            let (w, h) = size(p);
            json!([w, h, stamp(p)])
        };
        let sources: Vec<Value> = q.sources.iter().map(|p| source(p)).collect();
        let lib = self.engine.library();
        let blur = self.engine.settings().blur_nsfw_thumbnails;
        let dir = q.sources.first().and_then(|s| s.parent());
        let cover = blur && lib.mods.iter().any(|m| m.nsfw && Some(&*m.path) == dir);
        Ok(json!({
            "id": q.id, "name": q.name, "nth": q.nth.0, "of": q.nth.1, "more": q.more, "previews": q.previews,
            "cover": cover, "sources": sources, "tiles": q.plan.tiles.iter().map(tile).collect::<Vec<_>>(),
            "shapes": TILES.map(|(w, h)| f64::from(w) / f64::from(h)),
        }))
    }

    pub fn crop_picture(&self, r: &Request) -> Result<Answer> {
        let number = |name: &str| r.query(name).and_then(|v| v.parse::<u64>().ok());
        let q = self.this_question(number("id"))?;
        let file = number("n").and_then(|n| q.sources.get(n as usize)).ok_or_else(|| refuse(404, ""))?;
        send_picture(file)
    }

    pub fn crop_answer(&self, body: &Value) -> Result<()> {
        let q = self.this_question(body["id"].as_u64())?;
        let answer = match body["act"].as_str() {
            Some("skip") => CropAnswer::Skip,
            Some("stop") => CropAnswer::Stop,
            Some("use") => CropAnswer::Use(self.crop_plan(&q, body)?),
            Some("go_on") if q.more => CropAnswer::UseAndGoOn(self.crop_plan(&q, body)?),
            _ => return Err(refuse(400, "")),
        };
        self.engine.answer_crop(q.id, answer);
        Ok(())
    }

    /// Only pictures of the question, and only parts that are inside them.
    fn crop_plan(&self, q: &CropRequest, body: &Value) -> Result<Plan> {
        let wrong = || refuse(400, "");
        let source = |n: usize| {
            let p = q.sources.get(n)?;
            Some((p.clone(), images::dimensions(p).ok()?))
        };
        let mut plan = Plan { tiles: q.plan.tiles.clone(), previews: HashMap::new() };
        for (i, tile) in plan.tiles.iter_mut().enumerate().filter(|(_, t)| t.is_some()) {
            let cut = &body["tiles"][i];
            let (path, full) = cut["n"].as_u64().and_then(|n| source(n as usize)).ok_or_else(wrong)?;
            let crop = read_part(&cut["part"], full).filter(|c| has_shape(*c, i)).ok_or_else(wrong)?;
            *tile = Some(Cut { source: path, crop });
        }
        for (n, cut) in body["previews"].as_object().into_iter().flatten().filter(|_| q.previews) {
            let (path, full) = n.parse().ok().and_then(source).ok_or_else(wrong)?;
            let crop = if cut.is_null() { None } else { Some(read_part(cut, full).ok_or_else(wrong)?) };
            plan.previews.insert(path, crop);
        }
        Ok(plan)
    }

    pub fn change_queue(&self, body: &Value) -> Result<()> {
        let queue = self.engine.queue();
        let act = body["act"].as_str();
        if act == Some("clear") {
            queue.clear_finished();
            return Ok(());
        }
        let id = body["id"].as_u64().ok_or_else(|| refuse(400, ""))?;
        match act {
            Some("stop") => queue.cancel(id),
            Some("retry") => queue.retry(id),
            Some("remove") => queue.remove(id),
            Some("now") => queue.start_now(id),
            Some("first") => {
                let waits = |j: &&Job| j.state == JobState::Queued && j.id != id;
                let others: Vec<u64> = queue.jobs().iter().filter(waits).map(|j| j.id).collect();
                queue.arrange(&[&[id], &others[..]].concat());
            }
            _ => return Err(refuse(400, "")),
        }
        Ok(())
    }

    /// Saves what is on. Over one of that name only when told so.
    pub fn save_preset(&self, body: &Value) -> Result<()> {
        let name = body["name"].as_str().unwrap_or_default().trim();
        if !fsx::is_valid_name(name) || name.chars().count() > 80 {
            return Err(refuse(400, self.engine.lang().get("errors.invalid_name")));
        }
        let have = self.engine.presets().into_iter().find(|p| fsx::eq_ci(p, name));
        if have.is_some() && body["over"] != true {
            return Err(Answer::json(409, &json!({ "name": have })));
        }
        self.did(self.engine.save_preset(have.as_deref().unwrap_or(name)))
    }

    /// Name, category, note and tags of a mod. Returns what it is called now.
    pub fn edit_mod(&self, body: &Value) -> Result {
        let e = self.engine;
        let m = self.find(body["id"].as_str().map(str::to_owned))?;
        let bad = |key: &str| refuse(400, e.lang().get(key));
        let name = body["name"].as_str().unwrap_or(&m.name).trim();
        if name != m.name && !fsx::is_valid_name(name) {
            return Err(bad("phone.bad_name"));
        }
        // Into one that is there, and no other folder.
        let category = body["category"].as_str().unwrap_or(&m.category);
        if !e.library().categories.iter().any(|c| c.name == category) {
            return Err(bad("phone.bad_name"));
        }
        if let Some(note) = body["note"].as_str().filter(|n| *n != m.note) {
            let note: String = note.trim().chars().take(LONGEST_NOTE).collect();
            self.did(e.edit_mod(&m.path, |j| j.set("note", note)))?;
        }
        if let Some(tags) = body["tags"].as_array() {
            let wanted: Vec<String> = tags
                .iter()
                .filter_map(|t| t.as_str())
                .map(|t| t.trim().trim_start_matches('#').trim().chars().filter(|c| !c.is_control()).take(LONGEST_TAG).collect())
                .take(MOST_TAGS)
                .collect();
            for (list, others, on) in [(&m.tags, &wanted, false), (&wanted, &m.tags, true)] {
                for tag in list.iter().filter(|t| !fsx::contains_ci(others, t)) {
                    self.did(e.tag_mods(std::slice::from_ref(&m.path), tag, on))?;
                }
            }
        }
        if category != m.category {
            self.did(e.move_mod(&m.path, category))?;
        }
        if name != m.name {
            self.did(e.rename_mod(&m.path, name))?;
        }
        let now = e.now_at(&m.path);
        let id = e.library().mods.iter().find(|m| m.path == now).map(library::Mod::key);
        Ok(json!({ "id": id }))
    }

    /// Asks for the tiles of a mod again, or gets its pictures from its page.
    pub fn renew_pictures(&self, body: &Value) -> Result<()> {
        let m = self.find(body["id"].as_str().map(str::to_owned))?;
        match body["act"].as_str() {
            Some("tiles") => self.engine.remake_tiles(&m.path, false),
            Some(act @ ("add" | "replace")) if crate::gb::mod_id(&m.url).is_some() => {
                self.engine.refetch_previews(&m.path, act == "replace");
            }
            _ => return Err(refuse(400, "")),
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_parts_inside_the_picture() {
        let full = (1000, 500);
        assert_eq!(read_part(&json!([10, 0, 990, 500]), full), Some(Crop { x: 10, y: 0, w: 990, h: 500 }));
        for bad in [json!([11, 0, 990, 500]), json!([0, 0, 0, 5]), json!([-1, 0, 5, 5]), json!([4294967295_u32, 0, 9, 9]),
            json!([0.5, 0, 9, 9]), json!([0, 0, 9]), json!("x"), json!(null)] {
            assert_eq!(read_part(&bad, full), None, "{bad}");
        }
        assert!(has_shape(Crop { x: 0, y: 0, w: 889, h: 500 }, 1) && !has_shape(Crop { x: 0, y: 0, w: 889, h: 500 }, 0));
        assert!(has_shape(Crop { x: 0, y: 0, w: 416, h: 500 }, 0));
    }
}
