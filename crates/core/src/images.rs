//! Pictures: previews, tiles and category images, and what is cut from where.

use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};

use image::{DynamicImage, GenericImageView, Rgba, RgbaImage, imageops::FilterType};

use crate::error::{Error, IoContext, Result};
use crate::queue::{self, parallel};
use crate::settings::{ImageFormat, Settings};
use crate::{archive, fsx, platform};

/// The two tiles of a mod or category, upright and wide.
pub const TILES: [(u32, u32); 2] = [(600, 722), (1280, 720)];
const MOD_TILES: [&str; 2] = ["minitile", "minitile-wide"];
const CATEGORY_TILES: [&str; 2] = ["catmini", "catmini-wide"];
pub const MAX_PREVIEWS: usize = 100;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Crop {
    pub x: u32,
    pub y: u32,
    pub w: u32,
    pub h: u32,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Strategy {
    Center,
    Smart,
    Entropy,
    Attention,
}

impl Strategy {
    pub const ALL: [(Strategy, &'static str); 4] = [
        (Strategy::Center, "Center"),
        (Strategy::Smart, "Smart"),
        (Strategy::Entropy, "Entropy"),
        (Strategy::Attention, "Attention"),
    ];

    pub fn parse(name: &str) -> Self {
        Self::ALL.iter().find(|(_, n)| n.eq_ignore_ascii_case(name)).map_or(Strategy::Center, |(s, _)| *s)
    }
}

#[derive(Clone)]
pub struct Options {
    pub format: ImageFormat,
    pub quality: u8,
    pub strategy: Strategy,
    pub backup: bool,
    pub keep_originals: bool,
    pub redo: bool,
    /// Let the user choose what the tiles show.
    pub ask_tiles: bool,
    /// Let the user cut new previews, too.
    pub ask_previews: bool,
    pub threads: usize,
}

impl Options {
    pub fn from_settings(s: &Settings) -> Self {
        let format = s.image_format();
        let quality = match format {
            ImageFormat::Jpeg => s.image_optimizer_jpeg_quality,
            ImageFormat::Webp => s.image_optimizer_webp_quality,
        };
        Self {
            format,
            quality: quality.clamp(1, i32::from(LOSSLESS)) as u8,
            strategy: Strategy::parse(&s.image_crop_type),
            backup: s.image_optimizer_create_backups,
            keep_originals: s.image_optimizer_keep_originals,
            redo: s.image_optimizer_reoptimize,
            ask_tiles: !s.auto_create_mod_thumbnails,
            ask_previews: s.preview_before_crop,
            threads: queue::threads(),
        }
    }
}

/// A tile to make: from which picture, and which part of it.
#[derive(Clone, Debug, PartialEq)]
pub struct Cut {
    pub source: PathBuf,
    pub crop: Crop,
}

/// What is made of the pictures of a mod.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Plan {
    /// As in [`TILES`]. `None` leaves the tile as it is.
    pub tiles: [Option<Cut>; 2],
    /// Previews that are cut, or removed with `None`. The others stay whole.
    pub previews: HashMap<PathBuf, Option<Crop>>,
}

/// What the user may change before it is done.
pub struct Ask<'a> {
    pub sources: &'a [PathBuf],
    /// What happens without an answer.
    pub plan: &'a Plan,
    /// The sources themselves can be cut or removed.
    pub previews: bool,
}

/// Returns what is to be done.
pub type Asker<'a> = &'a (dyn Fn(&Ask) -> Result<Plan> + Sync);

pub fn is_image(path: &Path) -> bool {
    matches!(fsx::ext_lower(path).as_str(), "jpg" | "jpeg" | "png" | "webp" | "gif" | "bmp")
}

/// A picture tiles can be cut from.
pub fn is_source(path: &Path) -> bool {
    let name = fsx::stem_lower(path);
    is_image(path) && !is_original(path) && (name.starts_with("preview") || name.starts_with("catprev"))
}

/// Opens by content, not by extension: downloads are often misnamed.
pub fn open(path: &Path) -> Result<DynamicImage> {
    let reader = image::ImageReader::open(path).and_then(|r| r.with_guessed_format()).at(path)?;
    Ok(reader.decode()?)
}

/// Width and height, without decoding the picture.
pub fn dimensions(path: &Path) -> Result<(u32, u32)> {
    let reader = image::ImageReader::open(path).and_then(|r| r.with_guessed_format()).at(path)?;
    Ok(reader.into_dimensions()?)
}

/// WebP of this quality keeps every pixel.
pub const LOSSLESS: u8 = 101;

pub fn save(img: &DynamicImage, path: &Path, format: ImageFormat, quality: u8) -> Result<()> {
    let data = match format {
        ImageFormat::Webp => {
            let rgba = img.to_rgba8();
            let (w, h) = rgba.dimensions();
            if quality >= LOSSLESS {
                let mut out = Vec::new();
                image::codecs::webp::WebPEncoder::new_lossless(&mut out)
                    .encode(&rgba, w, h, image::ExtendedColorType::Rgba8)?;
                out
            } else {
                // Method 2 is as good and as fast as libwebp with its defaults.
                let config = webp_lossy::Config::new(f32::from(quality)).with_method(2);
                webp_lossy::Encoder::new(config)
                    .encode_rgba(w, h, &rgba)
                    .map_err(|e| Error::msg(format!("webp: {e}")))?
            }
        }
        ImageFormat::Jpeg => {
            let mut out = Vec::new();
            let encoder = image::codecs::jpeg::JpegEncoder::new_with_quality(&mut out, quality.min(100));
            flatten(img).write_with_encoder(encoder)?;
            out
        }
    };
    fsx::write_atomic(path, data)
}

/// JPEG has no transparency: puts the picture on black.
fn flatten(img: &DynamicImage) -> DynamicImage {
    if !img.color().has_alpha() {
        return DynamicImage::ImageRgb8(img.to_rgb8());
    }
    let rgba = img.to_rgba8();
    DynamicImage::ImageRgb8(image::RgbImage::from_fn(rgba.width(), rgba.height(), |x, y| {
        let Rgba([r, g, b, a]) = *rgba.get_pixel(x, y);
        image::Rgb([r, g, b].map(|c| (u16::from(c) * u16::from(a) / 255) as u8))
    }))
}

// ---- Choosing the crop ----

/// The largest part of a picture that has the shape of `tile`, in its middle.
pub fn center_crop((iw, ih): (u32, u32), (tw, th): (u32, u32)) -> Crop {
    let ratio = f64::from(tw) / f64::from(th);
    let (w, h) = if f64::from(iw) / f64::from(ih) > ratio {
        ((f64::from(ih) * ratio).round() as u32, ih)
    } else {
        (iw, (f64::from(iw) / ratio).round() as u32)
    };
    let (w, h) = (w.clamp(1, iw.max(1)), h.clamp(1, ih.max(1)));
    Crop { x: iw.saturating_sub(w) / 2, y: ih.saturating_sub(h) / 2, w, h }
}

fn suggest(img: &DynamicImage, tile: (u32, u32), strategy: Strategy) -> Crop {
    let (iw, ih) = img.dimensions();
    let center = center_crop((iw, ih), tile);
    let (w, h) = (center.w, center.h);
    if strategy == Strategy::Center || (w == iw && h == ih) {
        return center;
    }
    let (sw, sh) = (iw.min(400), ih.min(400));
    let sample = img.resize_exact(sw, sh, FilterType::Triangle).to_rgba8();
    let map = match strategy {
        Strategy::Smart => center_prior(edges(&sample), 0.22),
        Strategy::Entropy => center_prior(entropy(&sample), 0.15),
        _ => attention(&sample),
    };
    let (kx, ky) = (f64::from(iw) / f64::from(sw), f64::from(ih) / f64::from(sh));
    let (x, y) = map.best((f64::from(w) / kx) as usize, (f64::from(h) / ky) as usize);
    Crop { x: ((x as f64 * kx) as u32).min(iw - w), y: ((y as f64 * ky) as u32).min(ih - h), w, h }
}

/// The part of a picture file a tile would show by itself.
pub fn suggest_for(source: &Path, tile: (u32, u32), strategy: Strategy) -> Result<Crop> {
    if strategy == Strategy::Center {
        return dimensions(source).map(|size| center_crop(size, tile));
    }
    Ok(suggest(&open(source)?, tile, strategy))
}

struct Map {
    w: usize,
    h: usize,
    v: Vec<f64>,
}

impl Map {
    fn new(img: &RgbaImage, f: impl Fn(u32, u32) -> f64) -> Self {
        let (w, h) = img.dimensions();
        let v = (0..h).flat_map(|y| (0..w).map(move |x| (x, y))).map(|(x, y)| f(x, y)).collect();
        Self { w: w as usize, h: h as usize, v }
    }

    /// Distance of a point from the center, 0 to 1.
    fn off_center(&self, i: usize) -> f64 {
        let (cx, cy) = (self.w as f64 / 2.0, self.h as f64 / 2.0);
        ((i % self.w) as f64 - cx).hypot((i / self.w) as f64 - cy) / cx.hypot(cy).max(1.0)
    }

    /// Place of the window with the highest sum, over a summed area table.
    fn best(&self, w: usize, h: usize) -> (usize, usize) {
        let (w, h) = (w.clamp(1, self.w), h.clamp(1, self.h));
        let stride = self.w + 1;
        let mut sum = vec![0.0; stride * (self.h + 1)];
        for y in 0..self.h {
            let mut row = 0.0;
            for x in 0..self.w {
                row += self.v[y * self.w + x];
                sum[(y + 1) * stride + x + 1] = sum[y * stride + x + 1] + row;
            }
        }
        let score = |x: usize, y: usize| {
            sum[(y + h) * stride + x + w] + sum[y * stride + x] - sum[y * stride + x + w] - sum[(y + h) * stride + x]
        };
        let mut best = (f64::MIN, 0, 0);
        for y in 0..=self.h - h {
            for x in 0..=self.w - w {
                let s = score(x, y);
                if s > best.0 {
                    best = (s, x, y);
                }
            }
        }
        (best.1, best.2)
    }
}

fn gray(p: &Rgba<u8>) -> f64 {
    0.299 * f64::from(p[0]) + 0.587 * f64::from(p[1]) + 0.114 * f64::from(p[2])
}

fn edges(img: &RgbaImage) -> Map {
    let (w, h) = img.dimensions();
    Map::new(img, |x, y| {
        if x == 0 || y == 0 || x + 1 >= w || y + 1 >= h {
            return 0.0;
        }
        let g = |dx: i32, dy: i32| gray(img.get_pixel(x.wrapping_add_signed(dx), y.wrapping_add_signed(dy)));
        let gx = g(1, -1) + 2.0 * g(1, 0) + g(1, 1) - g(-1, -1) - 2.0 * g(-1, 0) - g(-1, 1);
        let gy = g(-1, 1) + 2.0 * g(0, 1) + g(1, 1) - g(-1, -1) - 2.0 * g(0, -1) - g(1, -1);
        gx.hypot(gy)
    })
}

/// Local variance, over windows of 11 by 11.
fn entropy(img: &RgbaImage) -> Map {
    const R: u32 = 5;
    let (w, h) = img.dimensions();
    Map::new(img, |x, y| {
        if x < R || y < R || x + R >= w || y + R >= h {
            return 0.0;
        }
        let (mut sum, mut squares) = (0.0, 0.0);
        for yy in y - R..=y + R {
            for xx in x - R..=x + R {
                let g = gray(img.get_pixel(xx, yy));
                sum += g;
                squares += g * g;
            }
        }
        let n = f64::from((2 * R + 1) * (2 * R + 1));
        squares / n - (sum / n).powi(2)
    })
}

fn attention(img: &RgbaImage) -> Map {
    let edge = edges(img);
    let mut map = Map::new(img, |x, y| {
        let Rgba([r, g, b, a]) = *img.get_pixel(x, y);
        if a < 16 {
            return 0.0;
        }
        let (max, min) = (r.max(g).max(b), r.min(g).min(b));
        let color = if max == 0 { 0.0 } else { f64::from(max - min) / f64::from(max) };
        let skin = r > 80 && g > 30 && b > 15 && max - min > 15 && r > g && r > b && r.abs_diff(g) > 10;
        let e = (edge.v[(y * img.width() + x) as usize] / 255.0).min(1.0);
        e * 0.55 + color * 0.25 + f64::from(u8::from(skin)) * 0.20
    });
    for i in 0..map.v.len() {
        map.v[i] *= 1.0 - map.off_center(i) * 0.30;
    }
    map
}

fn center_prior(mut map: Map, strength: f64) -> Map {
    for i in 0..map.v.len() {
        map.v[i] *= 1.0 - strength * map.off_center(i);
    }
    map
}

// ---- Files of a mod ----

/// `preview` is 0, `preview-03` and `preview003` are 3.
pub fn preview_order(path: &Path) -> u32 {
    let stem = fsx::stem_lower(path);
    let stem = stem.strip_suffix("_original").unwrap_or(&stem);
    let rest = stem.strip_prefix("preview").unwrap_or(stem);
    if rest.is_empty() {
        return 0;
    }
    let digits: String = rest.trim_start_matches('-').chars().take_while(char::is_ascii_digit).collect();
    digits.parse().unwrap_or(u32::MAX)
}

fn preview_name(index: usize, format: ImageFormat) -> String {
    if index == 0 { format!("preview.{}", format.ext()) } else { format!("preview-{index:02}.{}", format.ext()) }
}

/// Already in the final form: `preview` or `preview-NN`, in a format that
/// can be converted.
fn is_finished(path: &Path) -> bool {
    let stem = fsx::stem_lower(path);
    matches!(fsx::ext_lower(path).as_str(), "jpg" | "webp")
        && (stem == "preview"
            || stem.strip_prefix("preview-").is_some_and(|n| n.len() >= 2 && n.bytes().all(|b| b.is_ascii_digit())))
}

fn is_original(path: &Path) -> bool {
    fsx::stem_lower(path).ends_with("_original")
}

fn original_path(path: &Path) -> PathBuf {
    let stem = path.file_stem().unwrap_or_default().to_string_lossy();
    path.with_file_name(format!("{stem}_original.{}", fsx::ext_lower(path)))
}

/// Removes a source that was converted, or keeps it as `_original`.
fn retire(path: &Path, keep: bool) -> Result<()> {
    if keep && !is_original(path) {
        let target = original_path(path);
        let _ = fs::remove_file(&target);
        fs::rename(path, &target).at(path)
    } else if is_original(path) {
        Ok(())
    } else {
        fs::remove_file(path).at(path)
    }
}

/// Brings finished pictures of the other format into the current one. One
/// that cannot be read stays as it is.
pub fn convert_all(dir: &Path, o: &Options) -> usize {
    let is_tile = |stem: &str| {
        let tiles = MOD_TILES.iter().chain(&CATEGORY_TILES).chain(&["catprev", "catprev-wide"]);
        tiles.into_iter().any(|t| *t == stem)
    };
    let mut old = fsx::files(dir);
    old.retain(|p| fsx::ext_lower(p) == o.format.other().ext() && (is_finished(p) || is_tile(&fsx::stem_lower(p))));
    let converted = parallel(&old, o.threads, |old| {
        let new = old.with_extension(o.format.ext());
        if new.exists() {
            return false;
        }
        let done = open(old).and_then(|img| save(&img, &new, o.format, o.quality)).and_then(|()| retire(old, o.keep_originals));
        done.inspect_err(|e| log::warn!("{}: {e}", old.display())).is_ok()
    });
    converted.into_iter().filter(|done| *done).count()
}

fn pictures(dir: &Path, prefixes: &[&str]) -> Vec<PathBuf> {
    let mut list: Vec<PathBuf> = fsx::files(dir)
        .into_iter()
        .filter(|p| is_image(p) && prefixes.iter().any(|s| fsx::stem_lower(p).starts_with(s)))
        .collect();
    list.sort_by_key(|p| (preview_order(p), fsx::name_of(p).to_lowercase()));
    list
}

fn backup(dir: &Path, files: &[PathBuf]) -> Result<()> {
    if files.is_empty() {
        return Ok(());
    }
    let target = (1..).map(|n| dir.join(format!("image-backup-{n:03}.zip"))).find(|p| !p.exists()).expect("endless");
    let files: Vec<_> = files.iter().map(|p| (fsx::name_of(p), p.clone())).collect();
    archive::create_zip(&target, &files)
}

pub fn is_mod_done(dir: &Path, format: ImageFormat) -> bool {
    let e = format.ext();
    let previews: Vec<_> = pictures(dir, &["preview"]).into_iter().filter(|p| !is_original(p)).collect();
    dir.join(format!("minitile.{e}")).is_file()
        && dir.join(format!("minitile-wide.{e}")).is_file()
        && !previews.is_empty()
        && previews.iter().all(|p| is_finished(p) && fsx::ext_lower(p) == e)
}

fn is_unreadable(path: &Path) -> bool {
    dimensions(path).inspect_err(|e| log::warn!("{}: {e}", path.display())).is_err()
}

/// Brings the previews of a mod into one format and numbering and makes its
/// tiles. Pictures that are done already are left alone unless `redo` is on.
/// One that cannot be read is skipped.
pub fn process_mod(dir: &Path, o: &Options, ask: Option<Asker>) -> Result<()> {
    convert_all(dir, o);
    let all = pictures(dir, &["preview"]);
    if o.backup {
        backup(dir, &all)?;
    }
    let (originals, regular): (Vec<_>, Vec<_>) = all.into_iter().partition(|p| is_original(p));
    let (done, mut new): (Vec<_>, Vec<_>) = if o.redo {
        // Not if some have none: those would be lost.
        (Vec::new(), if originals.len() >= regular.len() { originals } else { regular })
    } else {
        regular.into_iter().partition(|p| is_finished(p))
    };
    new.retain(|p| !is_unreadable(p));
    for extra in new.split_off(new.len().min(MAX_PREVIEWS.saturating_sub(done.len()))) {
        platform::trash(&extra)?;
    }

    let sources = if new.is_empty() { &done } else { &new };
    let missing = |stem: &str| !dir.join(format!("{stem}.{}", o.format.ext())).is_file();
    let wanted = MOD_TILES.map(|stem| !new.is_empty() || missing(stem));
    let mut plan = Plan { tiles: suggest_tiles(sources, wanted, o), ..Default::default() };
    let edits = o.ask_previews && !new.is_empty();
    if let Some(ask) = ask
        && (edits || o.ask_tiles && plan.tiles.iter().any(Option::is_some))
    {
        plan = ask(&Ask { sources, plan: &plan, previews: edits })?;
    }
    let written = write_previews(&new, &plan, o)?;
    // Some files show only now that they are damaged. No tile comes from them.
    let is_broken = |p: &PathBuf| {
        !plan.previews.contains_key(p) && new.iter().position(|n| n == p).is_some_and(|i| written[i].is_none())
    };
    let broken = [0, 1].map(|i| plan.tiles[i].as_ref().is_some_and(|cut| is_broken(&cut.source)));
    if broken.contains(&true) {
        let whole: Vec<_> = new.iter().chain(&done).filter(|p| !is_broken(p)).cloned().collect();
        for (tile, other) in plan.tiles.iter_mut().zip(suggest_tiles(&whole, broken, o)).filter(|(_, o)| o.is_some()) {
            *tile = other;
        }
    }
    if let Err(e) = cut_tiles(dir, MOD_TILES, &plan, o) {
        written.iter().flatten().for_each(|temp| drop(fs::remove_file(temp)));
        return Err(e);
    }
    // After the highest number, not in a gap: the order stays as it is.
    let first = done.iter().map(|p| preview_order(p)).filter(|n| *n < u32::MAX).max().map_or(0, |n| n + 1);
    for (source, temp) in new.iter().zip(&written) {
        if temp.is_some() {
            retire(source, o.keep_originals)?;
        } else if is_removed(&plan, source) {
            platform::trash(source)?;
        }
    }
    for (temp, n) in written.into_iter().flatten().zip(first as usize..) {
        let target = dir.join(preview_name(n, o.format));
        fs::rename(&temp, &target).at(target)?;
    }
    Ok(())
}

/// The first picture is for the upright tile, the widest for the wide one.
fn suggest_tiles(sources: &[PathBuf], wanted: [bool; 2], o: &Options) -> [Option<Cut>; 2] {
    [0, 1].map(|i| {
        let source = if i == 0 { sources.first() } else { widest(sources) }.filter(|_| wanted[i])?;
        match suggest_for(source, TILES[i], o.strategy) {
            Ok(crop) => Some(Cut { source: source.clone(), crop }),
            Err(e) => {
                log::warn!("{}: {e}", source.display());
                None
            }
        }
    })
}

/// The picture whose shape is closest to 16:9.
fn widest(sources: &[PathBuf]) -> Option<&PathBuf> {
    let off = |p: &PathBuf| match dimensions(p) {
        Ok((w, h)) if h > 0 => (f64::from(w) / f64::from(h) - 16.0 / 9.0).abs(),
        _ => f64::MAX,
    };
    sources.iter().map(|p| (off(p), p)).min_by(|a, b| a.0.total_cmp(&b.0)).map(|(_, p)| p)
}

fn cut_tiles(dir: &Path, stems: [&str; 2], plan: &Plan, o: &Options) -> Result<()> {
    let todo: Vec<_> = stems.iter().zip(TILES).zip(&plan.tiles).filter_map(|(at, cut)| Some((at, cut.as_ref()?))).collect();
    parallel(&todo, o.threads, |((stem, (w, h)), cut)| {
        let img = open(&cut.source)?;
        let c = within(cut.crop, img.dimensions());
        let tile = img.crop_imm(c.x, c.y, c.w, c.h).resize_exact(*w, *h, FilterType::CatmullRom);
        save(&tile, &dir.join(format!("{stem}.{}", o.format.ext())), o.format, o.quality)
    })
    .into_iter()
    .collect()
}

/// A crop from outside may not fit the picture.
fn within(c: Crop, (iw, ih): (u32, u32)) -> Crop {
    let (w, h) = (c.w.clamp(1, iw.max(1)), c.h.clamp(1, ih.max(1)));
    Crop { x: c.x.min(iw.saturating_sub(w)), y: c.y.min(ih.saturating_sub(h)), w, h }
}

/// Writes one preview beside its source, cut as planned. `None`: it is not
/// wanted, or cannot be read.
fn write_preview(source: &Path, plan: &Plan, o: &Options) -> Result<Option<PathBuf>> {
    // Not `get().copied()`: rustc 1.97 makes a crop out of nothing from that.
    let cut = match plan.previews.get(source) {
        Some(None) => return Ok(None),
        Some(Some(crop)) => Some(*crop),
        None => None,
    };
    let mut img = match open(source) {
        Ok(img) => img,
        Err(e) => {
            log::warn!("{}: {e}", source.display());
            return Ok(None);
        }
    };
    if let Some(c) = cut {
        let c = within(c, img.dimensions());
        img = img.crop_imm(c.x, c.y, c.w, c.h);
    }
    let temp = source.with_file_name(format!("_temp_{}.{}", fsx::unique(), o.format.ext()));
    save(&img, &temp, o.format, o.quality).map(|()| Some(temp))
}

/// Everything is written beside the sources first: a target name can be the
/// name of a source that was not read yet.
fn write_previews(sources: &[PathBuf], plan: &Plan, o: &Options) -> Result<Vec<Option<PathBuf>>> {
    let written = parallel(sources, o.threads, |p| write_preview(p, plan, o));
    if written.iter().any(Result::is_err) {
        written.iter().flatten().flatten().for_each(|temp| drop(fs::remove_file(temp)));
    }
    written.into_iter().collect()
}

fn is_removed(plan: &Plan, source: &Path) -> bool {
    plan.previews.get(source) == Some(&None)
}

/// Lets the user cut the tiles of a mod again from its previews, and those
/// as well.
pub fn remake_tiles(dir: &Path, o: &Options, ask: Option<Asker>) -> Result<()> {
    let mut sources = pictures(dir, &["preview"]);
    sources.retain(|p| !is_original(p) && !is_unreadable(p));
    if sources.is_empty() {
        return Err(Error::msg("no preview pictures"));
    }
    let mut plan = Plan { tiles: suggest_tiles(&sources, [true; 2], o), ..Default::default() };
    if let Some(ask) = ask {
        plan = ask(&Ask { sources: &sources, plan: &plan, previews: true })?;
    }
    cut_tiles(dir, MOD_TILES, &plan, o)?;
    sources.retain(|p| plan.previews.contains_key(p));
    let written = write_previews(&sources, &plan, o)?;
    for (source, temp) in sources.iter().zip(written) {
        if temp.is_none() && !is_removed(&plan, source) {
            continue;
        }
        // The whole picture can be had back.
        platform::trash(source)?;
        if let Some(temp) = temp {
            let target = source.with_extension(o.format.ext());
            fs::rename(&temp, &target).at(target)?;
        }
    }
    Ok(())
}

/// Makes `catprev`, `catmini` and `catmini-wide` of a category: all of them
/// with a new picture or `remake`, otherwise only tiles that are missing.
pub fn process_category(dir: &Path, o: &Options, remake: bool, ask: Option<Asker>) -> Result<()> {
    convert_all(dir, o);
    let e = o.format.ext();
    let mut fresh = pictures(dir, &["preview"]);
    fresh.retain(|p| !is_original(p) && !is_unreadable(p));
    let mut sources = fresh.clone();
    if sources.is_empty() {
        sources = pictures(dir, &["catprev"]);
        sources.retain(|p| !fsx::stem_lower(p).starts_with("catprev-wide") && !is_unreadable(p));
        sources.sort_by_key(|p| !is_original(p));
        sources.truncate(1);
    } else if o.backup {
        backup(dir, &fresh)?;
    }
    let all = !fresh.is_empty() || remake || o.redo;
    let wanted = CATEGORY_TILES.map(|stem| all || !dir.join(format!("{stem}.{e}")).is_file());
    if sources.is_empty() || wanted == [false; 2] {
        return Ok(());
    }
    let mut plan = Plan { tiles: suggest_tiles(&sources, wanted, o), ..Default::default() };
    if let Some(ask) = ask {
        plan = ask(&Ask { sources: &sources, plan: &plan, previews: false })?;
    }
    cut_tiles(dir, CATEGORY_TILES, &plan, o)?;
    // The picture that was chosen stays, so the tiles can be cut again.
    let chosen = plan.tiles.iter().flatten().next().map_or(&sources[0], |cut| &cut.source);
    let preview = dir.join(format!("catprev.{e}"));
    if *chosen != preview {
        save(&open(chosen)?, &preview, o.format, o.quality)?;
    }
    sources.iter().filter(|p| **p != preview).try_for_each(|p| retire(p, o.keep_originals))
}

/// Puts `source` into a category as the picture its tiles are made of, in
/// place of one that waits there.
pub fn set_category_picture(dir: &Path, source: &Path) -> Result<()> {
    let target = dir.join(format!("preview.{}", fsx::ext_lower(source)));
    for old in pictures(dir, &["preview"]).iter().filter(|p| *p != source && !is_original(p)) {
        fs::remove_file(old).at(old)?;
    }
    // Copied onto itself a file ends up empty.
    if source == target { Ok(()) } else { fs::copy(source, &target).at(source).map(drop) }
}

/// The next free `previewNNN` in a mod, for pictures added from outside.
pub fn free_preview(dir: &Path, ext: &str) -> PathBuf {
    let taken: Vec<String> = fsx::files(dir).iter().map(|p| fsx::stem_lower(p)).collect();
    let stem = (1..).map(|n| format!("preview{n:03}")).find(|s| !taken.contains(s)).expect("endless");
    dir.join(format!("{stem}.{ext}"))
}

pub fn add_preview(dir: &Path, source: &Path) -> Result<PathBuf> {
    let target = free_preview(dir, &fsx::ext_lower(source));
    fs::copy(source, &target).at(source)?;
    Ok(target)
}

/// Decodes a picture to RGBA no larger than `max` on its longer side.
pub fn thumbnail(data: &[u8], max: u32) -> Result<(u32, u32, Vec<u8>)> {
    let img = image::load_from_memory(data)?;
    let img = match img.width().max(img.height()) {
        side if side <= max => img,
        // Large ones are looked at closely, small ones have to be quick.
        _ if max > 600 => img.resize(max, max, FilterType::CatmullRom),
        _ => img.thumbnail(max, max),
    };
    let rgba = img.into_rgba8();
    Ok((rgba.width(), rgba.height(), rgba.into_raw()))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn options(format: ImageFormat) -> Options {
        Options {
            format,
            quality: 80,
            strategy: Strategy::Smart,
            backup: false,
            keep_originals: false,
            redo: false,
            ask_tiles: true,
            ask_previews: false,
            threads: 2,
        }
    }

    fn picture(dir: &Path, name: &str, w: u32, h: u32) {
        let img = RgbaImage::from_fn(w, h, |x, y| Rgba([(x % 255) as u8, (y % 255) as u8, 90, 255]));
        image::DynamicImage::ImageRgba8(img).to_rgb8().save(dir.join(name)).unwrap();
    }

    fn names(dir: &Path) -> Vec<String> {
        fsx::files(dir).iter().map(|p| fsx::name_of(p)).collect()
    }

    #[test]
    fn finishes_new_pictures_then_converts() {
        let t = tempfile::tempdir().unwrap();
        let d = t.path();
        picture(d, "preview001.png", 640, 900);
        picture(d, "preview002.jpg", 960, 540);
        process_mod(d, &options(ImageFormat::Jpeg), None).unwrap();
        assert_eq!(names(d), ["minitile-wide.jpg", "minitile.jpg", "preview-01.jpg", "preview.jpg"]);
        assert_eq!(size(d, "minitile.jpg"), TILES[0]);
        assert!(is_mod_done(d, ImageFormat::Jpeg));
        picture(d, "preview001.png", 300, 300);
        process_mod(d, &options(ImageFormat::Webp), None).unwrap();
        assert_eq!(names(d), ["minitile-wide.webp", "minitile.webp", "preview-01.webp", "preview-02.webp", "preview.webp"]);
        assert!(is_mod_done(d, ImageFormat::Webp) && open(&d.join("preview.webp")).is_ok());
    }

    #[test]
    fn redo_keeps_count_and_originals() {
        let t = tempfile::tempdir().unwrap();
        let d = t.path();
        picture(d, "preview.jpg", 300, 300);
        picture(d, "preview-01.jpg", 301, 300);
        let o = Options { redo: true, keep_originals: true, ..options(ImageFormat::Jpeg) };
        for _ in 0..2 {
            process_mod(d, &o, None).unwrap();
            assert_eq!(image::image_dimensions(d.join("preview-01.jpg")).unwrap().0, 301);
            assert_eq!(names(d).len(), 6);
        }
    }

    #[test]
    fn crops_find_the_detail() {
        let mut img = RgbaImage::from_pixel(1200, 400, Rgba([20, 20, 20, 255]));
        for (x, y, p) in img.enumerate_pixels_mut() {
            if x > 900 && (x / 8 + y / 8) % 2 == 0 {
                *p = Rgba([230, 120, 90, 255]);
            }
        }
        let img = DynamicImage::ImageRgba8(img);
        for s in [Strategy::Smart, Strategy::Entropy, Strategy::Attention] {
            let c = suggest(&img, TILES[0], s);
            assert!(c.x > 600 && c.x + c.w <= 1200, "{s:?} {c:?}");
        }
    }

    fn size(dir: &Path, name: &str) -> (u32, u32) {
        dimensions(&dir.join(name)).unwrap()
    }

    #[test]
    fn a_new_picture_never_takes_the_place_of_another() {
        let t = tempfile::tempdir().unwrap();
        let d = t.path();
        // preview-01 was deleted.
        picture(d, "preview.jpg", 100, 100);
        picture(d, "preview-02.jpg", 102, 100);
        picture(d, "preview001.png", 103, 100);
        picture(d, "preview-02.png", 104, 100);
        process_mod(d, &options(ImageFormat::Jpeg), None).unwrap();
        let widths: Vec<_> = pictures(d, &["preview"]).iter().map(|p| (fsx::name_of(p), dimensions(p).unwrap().0)).collect();
        let want = [("preview.jpg", 100), ("preview-02.jpg", 102), ("preview-03.jpg", 103), ("preview-04.jpg", 104)];
        assert_eq!(widths, want.map(|(n, w)| (n.to_owned(), w)));
    }

    #[test]
    fn damaged_pictures_are_skipped() {
        let t = tempfile::tempdir().unwrap();
        let d = t.path();
        std::fs::write(d.join("preview001.jpg"), "<html>not found</html>").unwrap();
        // Its header is fine, the rest is missing.
        picture(d, "whole.png", 500, 600);
        let whole = std::fs::read(d.join("whole.png")).unwrap();
        std::fs::write(d.join("preview002.png"), &whole[..whole.len() / 3]).unwrap();
        std::fs::remove_file(d.join("whole.png")).unwrap();
        picture(d, "preview003.png", 640, 480);
        let o = Options { strategy: Strategy::Center, ..options(ImageFormat::Jpeg) };
        process_mod(d, &o, None).unwrap();
        let want = ["minitile-wide.jpg", "minitile.jpg", "preview.jpg", "preview001.jpg", "preview002.png"];
        assert_eq!(names(d), want);
        assert_eq!(size(d, "preview.jpg"), (640, 480));
    }

    #[test]
    fn the_user_cuts_tiles_and_previews_in_one_go() {
        let t = tempfile::tempdir().unwrap();
        let d = t.path();
        for i in 1..=3 {
            picture(d, &format!("preview00{i}.png"), 400 + i, 300);
        }
        let o = Options { ask_previews: true, ..options(ImageFormat::Jpeg) };
        let asked = std::sync::atomic::AtomicUsize::new(0);
        let count = || asked.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        let ask = |a: &Ask| {
            count();
            assert!(a.previews && a.sources.len() == 3 && a.plan.tiles.iter().all(Option::is_some));
            let mut plan = a.plan.clone();
            plan.tiles[1] = None;
            plan.previews.insert(a.sources[0].clone(), Some(Crop { x: 10, y: 10, w: 50, h: 9000 }));
            plan.previews.insert(a.sources[1].clone(), None);
            Ok(plan)
        };
        process_mod(d, &o, Some(&ask)).unwrap();
        assert_eq!(names(d), ["minitile.jpg", "preview-01.jpg", "preview.jpg"]);
        assert_eq!((size(d, "preview.jpg"), size(d, "preview-01.jpg").0), ((50, 300), 403));
        // The tile that was left out is asked for again, and nothing else.
        process_mod(d, &Options { ask_previews: false, ..o }, Some(&|a: &Ask| {
            assert!(!a.previews && a.plan.tiles[0].is_none() && a.plan.tiles[1].is_some());
            count();
            Err(Error::Cancelled)
        }))
        .unwrap_err();
        assert_eq!((asked.into_inner(), names(d).len()), (2, 3));
    }

    #[test]
    fn cutting_again_changes_only_what_was_chosen() {
        let t = tempfile::tempdir().unwrap();
        let d = t.path();
        for (name, w) in [("preview.jpg", 300), ("preview-01.jpg", 301), ("minitile.jpg", 9)] {
            picture(d, name, w, 200);
        }
        let ask = |a: &Ask| {
            let mut plan = a.plan.clone();
            plan.previews.insert(a.sources[1].clone(), Some(Crop { x: 0, y: 0, w: 40, h: 30 }));
            Ok(plan)
        };
        remake_tiles(d, &options(ImageFormat::Webp), Some(&ask)).unwrap();
        assert_eq!(size(d, "minitile.webp"), TILES[0]);
        assert_eq!((size(d, "preview.jpg").0, size(d, "preview-01.webp")), (300, (40, 30)));
        assert!(!d.join("preview-01.jpg").exists());
    }

    #[test]
    fn lossless_webp_keeps_every_pixel() {
        let t = tempfile::tempdir().unwrap();
        picture(t.path(), "a.png", 64, 64);
        let (img, out) = (open(&t.path().join("a.png")).unwrap(), t.path().join("a.webp"));
        save(&img, &out, ImageFormat::Webp, LOSSLESS).unwrap();
        assert!(open(&out).unwrap().to_rgb8() == img.to_rgb8());
        let s = Settings { image_format: "WebP".into(), image_optimizer_webp_quality: 101, ..Default::default() };
        assert_eq!(Options::from_settings(&s).quality, LOSSLESS);
    }

    #[test]
    fn category_tiles_made_by_hand_stay() {
        let t = tempfile::tempdir().unwrap();
        let (d, o) = (t.path(), options(ImageFormat::Jpeg));
        picture(d, "catprev.jpg", 800, 800);
        picture(d, "catmini.jpg", 60, 72);
        process_category(d, &o, false, None).unwrap();
        assert_eq!((size(d, "catmini.jpg"), size(d, "catmini-wide.jpg")), ((60, 72), TILES[1]));
        // Asked for, all of them are made again.
        process_category(d, &o, true, None).unwrap();
        assert_eq!(size(d, "catmini.jpg"), TILES[0]);
    }

    #[test]
    fn category() {
        let t = tempfile::tempdir().unwrap();
        picture(t.path(), "preview.png", 800, 800);
        process_category(t.path(), &options(ImageFormat::Webp), false, None).unwrap();
        assert_eq!(names(t.path()), ["catmini-wide.webp", "catmini.webp", "catprev.webp"]);
        // A dropped picture counts, not one that was left there before.
        picture(t.path(), "preview.jpg", 800, 800);
        let dropped = tempfile::tempdir().unwrap();
        picture(dropped.path(), "new.png", 500, 500);
        set_category_picture(t.path(), &dropped.path().join("new.png")).unwrap();
        set_category_picture(t.path(), &t.path().join("preview.png")).unwrap();
        process_category(t.path(), &options(ImageFormat::Webp), true, None).unwrap();
        assert_eq!(image::image_dimensions(t.path().join("catprev.webp")).unwrap(), (500, 500));
    }
}
