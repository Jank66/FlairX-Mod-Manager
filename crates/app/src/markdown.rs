//! Release notes, set as GitLab and GitHub show them.

use std::cell::RefCell;
use std::rc::Rc;

use pulldown_cmark::{Event, Options as Flags, Parser, Tag, TagEnd, TextMergeStream};
use rust_glass::accessibility::Role;
use rust_glass::context::Cursor;
use rust_glass::prelude::*;
use rust_glass::text::TextLayout;

const SIZE: f32 = 13.0;
/// How far a list goes in with each level.
const INDENT: f32 = 18.0;
/// Longer words may be split, as addresses and paths are.
const WORD: usize = 40;

/// Text in one style.
#[derive(Clone, Debug, Default, PartialEq)]
struct Span {
    text: String,
    bold: bool,
    code: bool,
    struck: bool,
    link: Option<String>,
}

type Cell = Vec<Span>;

#[derive(Clone, Copy, Debug, PartialEq)]
enum Mark {
    Dot,
    Number(u64),
    Task(bool),
}

#[derive(Debug, PartialEq)]
enum Kind {
    Heading(u8),
    Text(Option<Mark>),
    Code,
    Rule,
    /// The first row has the titles.
    Table(Vec<Vec<Cell>>),
}

#[derive(Debug, PartialEq)]
struct Block {
    kind: Kind,
    spans: Vec<Span>,
    level: usize,
    quoted: bool,
}

/// A text that was read once, and how tall its parts were drawn: what is out
/// of sight takes its room without being laid out.
pub struct Document {
    blocks: Vec<Block>,
    heights: RefCell<Vec<(f32, f32)>>,
}

impl Document {
    pub fn new(text: &str) -> Self {
        let blocks = read(text);
        let heights = RefCell::new(vec![(0.0, 0.0); blocks.len()]);
        Self { blocks, heights }
    }

    /// Returns the address of a link that was clicked. `key` tells several
    /// documents on a page apart.
    pub fn show(&self, ui: &mut Ui, key: &str) -> Option<String> {
        let mut clicked = None;
        ui.spacing = 7.0;
        for (n, b) in self.blocks.iter().enumerate() {
            if n > 0 && matches!(b.kind, Kind::Heading(_)) {
                ui.space(5.0);
            }
            let width = ui.available_width();
            let (known, height) = self.heights.borrow()[n];
            let at = ui.next_pos();
            if known == width && !rect(at.x, at.y, width, height).intersects(&ui.clip) {
                ui.allocate(vec2(width, height));
                continue;
            }
            let id = ui.make_id(("markdown", key, n));
            let (height, link) = block(ui, id, b, width);
            self.heights.borrow_mut()[n] = (width, height);
            clicked = link.or(clicked);
        }
        clicked
    }
}

/// What is being read.
#[derive(Default)]
struct Reader {
    blocks: Vec<Block>,
    spans: Vec<Span>,
    /// The number of the next item, or none in a list with dots.
    lists: Vec<Option<u64>>,
    mark: Option<Mark>,
    quotes: usize,
    bold: usize,
    struck: usize,
    links: Vec<Option<String>>,
    table: Option<Vec<Vec<Cell>>>,
    code: bool,
}

impl Reader {
    fn push(&mut self, text: &str, code: bool) {
        let span = Span {
            text: text.to_owned(),
            bold: self.bold > 0,
            code,
            struck: self.struck > 0,
            link: self.links.iter().flatten().next().cloned(),
        };
        self.spans.push(span);
    }

    /// Addresses in a text are links on both sites.
    fn text(&mut self, text: &str) {
        if !self.links.is_empty() {
            return self.push(text, false);
        }
        let mut plain = String::new();
        for word in text.split_inclusive(' ') {
            let address = word.trim_end().trim_end_matches(['.', ',', ')', ';', ':']);
            if is_web(address) {
                if !plain.is_empty() {
                    self.push(&plain, false);
                    plain.clear();
                }
                self.links.push(Some(address.to_owned()));
                self.push(&short(address), false);
                self.links.pop();
                plain.push_str(&word[address.len()..]);
            } else {
                plain.push_str(word);
            }
        }
        if !plain.is_empty() {
            self.push(&plain, false);
        }
    }

    fn block(&mut self, kind: Kind, spans: Vec<Span>) {
        let level = self.lists.len();
        self.blocks.push(Block { kind, spans, level, quoted: self.quotes > 0 });
    }

    /// Ends the paragraph that is being read.
    fn end(&mut self) {
        let spans = std::mem::take(&mut self.spans);
        if spans.iter().any(|s| !s.text.trim().is_empty()) {
            let mark = self.mark.take();
            self.block(Kind::Text(mark), spans);
        }
    }

    fn start(&mut self, tag: Tag) {
        match tag {
            Tag::Paragraph | Tag::Heading { .. } | Tag::HtmlBlock => self.end(),
            Tag::BlockQuote(_) => {
                self.end();
                self.quotes += 1;
            }
            Tag::CodeBlock(_) => {
                self.end();
                self.code = true;
            }
            Tag::List(first) => {
                self.end();
                self.lists.push(first);
            }
            Tag::Item => {
                self.end();
                self.mark = Some(match self.lists.last_mut() {
                    Some(Some(n)) => {
                        *n += 1;
                        Mark::Number(*n - 1)
                    }
                    _ => Mark::Dot,
                });
            }
            Tag::Table(_) => {
                self.end();
                self.table = Some(Vec::new());
            }
            Tag::TableHead | Tag::TableRow => {
                if let Some(rows) = &mut self.table {
                    rows.push(Vec::new());
                }
            }
            Tag::Strong => self.bold += 1,
            Tag::Strikethrough => self.struck += 1,
            // A picture is named, and opens in the browser.
            Tag::Link { dest_url, .. } | Tag::Image { dest_url, .. } => {
                self.links.push(is_web(&dest_url).then(|| dest_url.to_string()));
            }
            _ => {}
        }
    }

    fn finish(&mut self, tag: TagEnd) {
        match tag {
            TagEnd::Paragraph | TagEnd::HtmlBlock => self.end(),
            TagEnd::Heading(level) => {
                let spans = std::mem::take(&mut self.spans);
                self.block(Kind::Heading(level as u8), spans);
            }
            TagEnd::BlockQuote(_) => {
                self.end();
                self.quotes -= 1;
            }
            TagEnd::CodeBlock => {
                self.code = false;
                let spans = std::mem::take(&mut self.spans);
                self.block(Kind::Code, spans);
            }
            TagEnd::List(_) => {
                self.end();
                self.lists.pop();
            }
            TagEnd::Item => {
                self.end();
                self.mark = None;
            }
            TagEnd::TableCell => {
                let cell = std::mem::take(&mut self.spans);
                if let Some(row) = self.table.as_mut().and_then(|t| t.last_mut()) {
                    row.push(cell);
                }
            }
            TagEnd::Table => {
                if let Some(rows) = self.table.take() {
                    self.block(Kind::Table(rows), Vec::new());
                }
            }
            TagEnd::Strong => self.bold -= 1,
            TagEnd::Strikethrough => self.struck -= 1,
            TagEnd::Link | TagEnd::Image => drop(self.links.pop()),
            _ => {}
        }
    }
}

fn read(text: &str) -> Vec<Block> {
    let flags = Flags::ENABLE_TABLES | Flags::ENABLE_STRIKETHROUGH | Flags::ENABLE_TASKLISTS | Flags::ENABLE_GFM;
    let mut r = Reader::default();
    for event in TextMergeStream::new(Parser::new_ext(text, flags)) {
        match event {
            Event::Start(tag) => r.start(tag),
            Event::End(tag) => r.finish(tag),
            Event::Text(t) if r.code => r.push(&t, false),
            Event::Text(t) => r.text(&t),
            Event::Code(t) => r.push(&t, true),
            Event::Html(t) => {
                let plain = flairx_core::gamebanana::html_to_text(&t);
                r.push(&format!("{plain} "), false);
            }
            Event::InlineHtml(t) if t.starts_with("<br") => r.push("\n", false),
            Event::SoftBreak => r.push(" ", false),
            Event::HardBreak => r.push("\n", false),
            Event::Rule => {
                r.end();
                r.block(Kind::Rule, Vec::new());
            }
            Event::TaskListMarker(done) => r.mark = Some(Mark::Task(done)),
            _ => {}
        }
    }
    r.end();
    r.blocks
}

fn is_web(address: &str) -> bool {
    ["https://", "http://"].iter().any(|s| address.len() > s.len() && address.starts_with(s))
}

/// Both sites shorten addresses of their own: `#12` for an issue or a pull
/// request, `!12` for a merge request, `5.0...5.1` for a comparison.
fn short(address: &str) -> String {
    let parts: Vec<&str> = address.split('/').collect();
    let own = parts.get(2).is_some_and(|host| *host == "github.com" || *host == "gitlab.com");
    if let (true, [.., kind, last]) = (own, &parts[..]) {
        let number = !last.is_empty() && last.bytes().all(|b| b.is_ascii_digit());
        match *kind {
            "pull" | "issues" if number => return format!("#{last}"),
            "merge_requests" if number => return format!("!{last}"),
            "compare" => return (*last).to_owned(),
            _ => {}
        }
    }
    address.to_owned()
}

/// A word with its place in the block.
struct Piece {
    at: Vec2,
    layout: Rc<TextLayout>,
    span: usize,
}

enum Part<'a> {
    Line,
    Space,
    /// A line may end before it if `free`.
    Word { text: &'a str, free: bool },
}

/// Splits a text where its lines may end.
fn parts(text: &str, whole: bool) -> Vec<Part<'_>> {
    if whole {
        return vec![Part::Word { text, free: false }];
    }
    // Scripts that are written without spaces.
    let wide = |c: char| ('\u{2E80}'..'\u{A000}').contains(&c) || ('\u{F900}'..'\u{FFF0}').contains(&c);
    let mut out = Vec::new();
    let (mut start, mut count, mut free, mut after_wide) = (0, 0, false, false);
    for (i, c) in text.char_indices() {
        let blank = c.is_whitespace();
        if start < i && (blank || wide(c) || after_wide || count >= WORD) {
            out.push(Part::Word { text: &text[start..i], free });
            free = !blank;
            (start, count) = (i, 0);
        }
        if blank {
            out.push(if c == '\n' { Part::Line } else { Part::Space });
            (start, count, free) = (i + c.len_utf8(), 0, false);
        } else {
            free |= wide(c);
            count += 1;
        }
        after_wide = wide(c);
    }
    if start < text.len() {
        out.push(Part::Word { text: &text[start..], free });
    }
    out
}

fn style(s: &Span, base: &TextStyle) -> TextStyle {
    let mut style = *base;
    if s.bold {
        style.weight = Weight::Bold;
    }
    if s.code {
        style = TextStyle::new(base.size * 0.92).weight(style.weight).mono();
    }
    style
}

/// Sets the spans in lines of `width`, and returns how tall they are.
fn flow(ui: &mut Ui, spans: &[Span], base: &TextStyle, width: f32) -> (Vec<Piece>, f32) {
    let line = (base.size * 1.45).round();
    let gap = base.size * 0.27;
    let mut out: Vec<Piece> = Vec::new();
    let (mut x, mut y) = (0.0_f32, 0.0_f32);
    // Where the word begins that goes to the next line as a whole.
    let (mut first, mut left) = (0, 0.0_f32);
    let mut space = false;
    for (span, s) in spans.iter().enumerate() {
        let style = style(s, base);
        let whole = s.code && s.text.chars().count() <= WORD;
        for part in parts(&s.text, whole) {
            let (text, free) = match part {
                Part::Line => {
                    (x, y) = (0.0, y + line);
                    (first, left, space) = (out.len(), 0.0, false);
                    continue;
                }
                Part::Space => {
                    space = true;
                    continue;
                }
                Part::Word { text, free } => (text, free),
            };
            if space && x > 0.0 {
                x += gap;
            }
            if space || free || x == 0.0 {
                (first, left) = (out.len(), x);
            }
            space = false;
            let layout = ui.layout_text(text, &style);
            if x + layout.size.x > width && left > 0.0 {
                for p in &mut out[first..] {
                    p.at.x -= left;
                    p.at.y += line;
                }
                (x, y, left) = (x - left, y + line, 0.0);
            }
            let at = vec2(x, y + line * 0.73 - layout.baseline);
            x += layout.size.x;
            out.push(Piece { at, layout, span });
        }
    }
    (out, y + line)
}

/// Draws what [`flow`] has set at `origin`. Returns the link that was clicked.
fn draw(ui: &mut Ui, id: Id, origin: Vec2, spans: &[Span], pieces: &[Piece], color: Color) -> Option<String> {
    let accent = ui.ctx.theme.accent;
    let fill = ui.surface.fill_color();
    let mut clicked = None;
    let mut over = None;
    for (n, p) in pieces.iter().enumerate() {
        let Some(link) = &spans[p.span].link else { continue };
        let at = origin + p.at;
        let r = rect(at.x, at.y, p.layout.size.x, p.layout.size.y);
        let hit = ui.interact(id.with(n), r.expand(1.0), Sense::Click);
        if hit.hovered {
            over = Some(p.span);
        }
        if hit.clicked {
            clicked = Some(link.clone());
        }
    }
    if over.is_some() {
        ui.ctx.cursor = Cursor::Pointer;
    }
    let mut painter = ui.painter();
    for p in pieces {
        let s = &spans[p.span];
        let (at, size) = (origin + p.at, p.layout.size);
        if s.code {
            painter.fill(rect(at.x - 3.0, at.y - 1.0, size.x + 6.0, size.y + 2.0), Corner::Circular(4.0), fill);
        }
        let color = if s.link.is_some() { accent } else { color };
        painter.text(at, &p.layout, color);
        if s.struck {
            let y = at.y + size.y * 0.55;
            painter.line(vec2(at.x, y), vec2(at.x + size.x, y), 1.0, color);
        }
        if over == Some(p.span) {
            let y = at.y + p.layout.baseline + 2.0;
            painter.line(vec2(at.x, y), vec2(at.x + size.x, y), 1.0, color);
        }
    }
    clicked
}

fn joined(spans: &[Span]) -> String {
    spans.iter().map(|s| s.text.as_str()).collect()
}

/// Draws a block, and returns its height and the link that was clicked.
fn block(ui: &mut Ui, id: Id, b: &Block, width: f32) -> (f32, Option<String>) {
    let (text, dim) = (ui.surface.text_color(), ui.surface.secondary_color());
    let (fill, thin) = (ui.surface.fill_color(), ui.surface.separator_color());
    let quote = if b.quoted { 14.0 } else { 0.0 };
    let left = b.level as f32 * INDENT + quote;
    let room = (width - left).max(40.0);
    let base = TextStyle::new(SIZE);
    let color = if b.quoted { dim } else { text };
    let (area, clicked) = match &b.kind {
        Kind::Heading(level) => {
            let size = match level {
                1 | 2 => 15.5,
                3 => 14.0,
                _ => 13.0,
            };
            let base = TextStyle::new(size).weight(Weight::Semibold);
            let (pieces, height) = flow(ui, &b.spans, &base, room);
            let r = ui.allocate(vec2(width, height));
            (r, draw(ui, id, r.min + vec2(left, 0.0), &b.spans, &pieces, color))
        }
        Kind::Text(mark) => {
            let (pieces, height) = flow(ui, &b.spans, &base, room);
            let r = ui.allocate(vec2(width, height));
            let middle = r.min.y + (SIZE * 1.45).round() * 0.5;
            // The mark is in the space the level leaves.
            let x = r.min.x + left;
            match mark {
                Some(Mark::Dot) => {
                    ui.painter().fill(rect(x - 12.0, middle - 2.0, 4.5, 4.5), Corner::Circular(2.25), dim);
                }
                Some(Mark::Number(n)) => {
                    let l = ui.layout_text(&format!("{n}."), &base);
                    let at = vec2(x - 4.0 - l.size.x, r.min.y + (SIZE * 1.45).round() * 0.73 - l.baseline);
                    ui.painter().text(at, &l, dim);
                }
                Some(Mark::Task(done)) => {
                    let accent = ui.ctx.theme.accent;
                    let at = rect(x - 15.0, middle - 5.5, 11.0, 11.0);
                    let mut p = ui.painter();
                    if *done {
                        p.fill(at, Corner::Circular(3.0), accent);
                        p.icon(at.center(), 8.0, Icon::Check, Color::WHITE);
                    } else {
                        p.stroke(at, Corner::Circular(3.0), 1.2, dim);
                    }
                }
                None => {}
            }
            (r, draw(ui, id, vec2(x, r.min.y), &b.spans, &pieces, color))
        }
        Kind::Code => {
            let code = joined(&b.spans);
            let style = TextStyle::new(12.0).mono().wrap(room - 20.0);
            let l = ui.layout_text(code.trim_end(), &style);
            let r = ui.allocate(vec2(width, l.size.y + 16.0));
            let mut p = ui.painter();
            p.fill(Rect { min: r.min + vec2(left, 0.0), max: r.max }, Corner::Circular(8.0), fill);
            p.text(r.min + vec2(left + 10.0, 8.0), &l, text);
            (r, None)
        }
        Kind::Rule => {
            let r = ui.allocate(vec2(width, 9.0));
            ui.painter().fill(rect(r.min.x, r.min.y + 4.0, width, 1.0), 0.0, thin);
            (r, None)
        }
        Kind::Table(rows) => table(ui, id, rows, left, width, thin),
    };
    if b.quoted {
        let bar = rect(area.min.x + left - quote, area.min.y, 3.0, area.height());
        ui.painter().fill(bar, Corner::Circular(1.5), thin);
    }
    let said = joined(&b.spans);
    if !said.is_empty()
        && let Some(n) = ui.access(id.with("text"), Role::Label, area)
    {
        n.label(said);
    }
    (area.height(), clicked)
}

/// The columns share the width by the longest text in each.
fn table(ui: &mut Ui, id: Id, rows: &[Vec<Cell>], left: f32, width: f32, thin: Color) -> (Rect, Option<String>) {
    const PAD: f32 = 8.0;
    let columns = rows.iter().map(Vec::len).max().unwrap_or(0).max(1);
    let mut share = vec![6.0_f32; columns];
    for row in rows {
        for (n, cell) in row.iter().enumerate() {
            let long: usize = cell.iter().map(|s| s.text.chars().count()).sum();
            share[n] = share[n].max(long.min(50) as f32);
        }
    }
    let all: f32 = share.iter().sum();
    let room = width - left;
    let color = ui.surface.text_color();
    let mut set = Vec::new();
    let mut lines = Vec::new();
    let mut y = 0.0_f32;
    for (n, row) in rows.iter().enumerate() {
        let weight = if n == 0 { Weight::Semibold } else { Weight::Regular };
        let base = TextStyle::new(12.5).weight(weight);
        let (mut x, mut tallest) = (left, 0.0_f32);
        for (i, cell) in row.iter().enumerate() {
            let w = room * share[i] / all;
            let (pieces, height) = flow(ui, cell, &base, (w - 2.0 * PAD).max(20.0));
            set.push((vec2(x + PAD, y + 5.0), cell, pieces));
            tallest = tallest.max(height);
            x += w;
        }
        y += tallest + 10.0;
        lines.push(y - 1.0);
    }
    let r = ui.allocate(vec2(width, y));
    let mut clicked = None;
    for (n, (at, cell, pieces)) in set.iter().enumerate() {
        clicked = draw(ui, id.with(("cell", n)), r.min + *at, cell, pieces, color).or(clicked);
    }
    for y in lines {
        ui.painter().fill(rect(r.min.x + left, r.min.y + y, room, 1.0), 0.0, thin);
    }
    (r, clicked)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn span(text: &str) -> Span {
        Span { text: text.into(), ..Default::default() }
    }

    #[test]
    fn lists_keep_their_levels_and_marks() {
        let b = read("## Fixes\n\n- one\n  - two\n- [x] three\n\n4. four\n5. five\n\ntext");
        let found: Vec<(usize, &Kind)> = b.iter().map(|b| (b.level, &b.kind)).collect();
        let mark = |m| Kind::Text(Some(m));
        assert_eq!(found, [
            (0, &Kind::Heading(2)),
            (1, &mark(Mark::Dot)),
            (2, &mark(Mark::Dot)),
            (1, &mark(Mark::Task(true))),
            (1, &mark(Mark::Number(4))),
            (1, &mark(Mark::Number(5))),
            (0, &Kind::Text(None)),
        ]);
    }

    #[test]
    fn styles_and_links() {
        let b = read("A **b** `c` ~~d~~ [e](https://e.test) [f](javascript:x)");
        let bold = Span { bold: true, ..span("b") };
        let code = Span { code: true, ..span("c") };
        let struck = Span { struck: true, ..span("d") };
        let link = Span { link: Some("https://e.test".into()), ..span("e") };
        let gap = || span(" ");
        assert_eq!(b[0].spans, [span("A "), bold, gap(), code, gap(), struck, gap(), link, gap(), span("f")]);
    }

    #[test]
    fn addresses_are_short() {
        let b = read("by @a in https://github.com/a/b/pull/12.");
        let link = Span { link: Some("https://github.com/a/b/pull/12".into()), ..span("#12") };
        assert_eq!(b[0].spans, [span("by @a in "), link, span(".")]);
        assert_eq!(short("https://gitlab.com/a/b/-/merge_requests/3"), "!3");
        assert_eq!(short("https://github.com/a/b/compare/5.0...5.1"), "5.0...5.1");
        assert_eq!(short("https://e.test/pull/12"), "https://e.test/pull/12");
    }

    #[test]
    fn tables_code_and_quotes() {
        let b = read("| a | b |\n|---|---|\n| 1 | 2 |\n\n```\nx  y\n```\n\n> said\n\n---\n");
        let Kind::Table(rows) = &b[0].kind else { panic!("{b:?}") };
        assert_eq!(rows[1], [[span("1")], [span("2")]]);
        assert_eq!((&b[1].kind, joined(&b[1].spans).trim_end()), (&Kind::Code, "x  y"));
        assert!(b[2].quoted && b[3].kind == Kind::Rule);
    }

    #[test]
    fn words_are_split_only_where_they_may_be() {
        let words = |t: &str| -> Vec<String> {
            let word = |p: Part| match p {
                Part::Word { text, .. } => text.to_owned(),
                Part::Space => " ".into(),
                Part::Line => "|".into(),
            };
            parts(t, false).into_iter().map(word).collect()
        };
        assert_eq!(words("ab cd\ne"), ["ab", " ", "cd", "|", "e"]);
        assert_eq!(words("修复x"), ["修", "复", "x"]);
        assert_eq!(words(&"a".repeat(90)).concat().len(), 90);
    }
}
