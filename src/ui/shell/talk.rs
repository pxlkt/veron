//! What a thread in T3 Code says, laid out the way T3 does: the
//! user's messages in bubbles on the right, the agent's as Markdown down the
//! lane. The measures are those of T3's index.css and chat rows, in the
//! same pixels. The colors are the shell's own.
//!
//! Setting takes a while for a long thread, so `Setter` does it away from the
//! frame. A frame draws only the pieces that are in sight.
use super::canvas::{BRIGHT, BUTTON_RADIUS, DIM, HI, Rect};
use anyhow::Result;
use pangocairo::{
    cairo::{Context, Format, ImageSurface},
    pango,
};
use pulldown_cmark::{Alignment, CodeBlockKind, Event, Options, Parser, Tag, TagEnd};
use serde::Deserialize;
use std::{
    ops::Range,
    sync::{
        Arc,
        atomic::{AtomicU64, Ordering},
        mpsc::{Receiver, channel},
    },
};
type Color = [f64; 4];
const SIZE: f32 = 14.;
const LEADING: f32 = 1.625;
/// Between paragraphs, lists, quotes and code.
const SPACE: f32 = 10.4;
const GUTTER: f32 = 20.;
const BUBBLE_PAD: f32 = 12.;
const BUBBLE_RADIUS: f32 = 16.;
/// A bubble is at most this much of the lane.
const BUBBLE_MOST: f32 = 0.8;
/// Room below a message: one of the user's, or one of the agent's.
const AFTER: [f32; 2] = [16., 8.];
/// The first is what the bundled file calls itself, the second has more letters
/// where it is installed.
const CODE_FONT: &str = "Google Sans Code Monospace, Google Sans Code, monospace";
/// Room a chip has beside its text.
const CHIP_PAD: f32 = 5.;
const PICTURE_MOST: f32 = 320.;

/// One message of a thread.
#[derive(Debug, Clone, Deserialize, PartialEq)]
pub struct Message {
    pub mine: bool,
    pub text: String,
}
#[derive(Debug, Clone, Copy, PartialEq, Default)]
struct Style {
    bold: bool,
    italic: bool,
    strike: bool,
    code: bool,
    link: bool,
    /// The name of a file, on a chip like code.
    file: bool,
}
impl Style {
    fn chip(&self) -> bool {
        self.code || self.file
    }
}
#[derive(Debug, Clone, Default)]
struct Rich {
    text: String,
    spans: Vec<(Range<usize>, Style)>,
    pictures: Vec<String>,
}
impl Rich {
    fn plain(text: impl Into<String>) -> Self {
        Self {
            text: text.into(),
            ..Default::default()
        }
    }
    fn push(&mut self, text: &str, style: Style) {
        // A name may come in pieces. It is one chip all the same.
        if style.chip()
            && let Some((range, last)) = self.spans.last_mut()
            && range.end == self.text.len()
            && *last == style
        {
            self.text.insert_str(range.end - PAD.len(), text);
            range.end += text.len();
            return;
        }
        let from = self.text.len();
        // A chip's ends are blanks that hold on to what is in it.
        let end = if style.chip() { PAD } else { "" };
        self.text.extend([end, text, end]);
        if style != Style::default() {
            self.spans.push((from..self.text.len(), style))
        }
    }
}
/// Stands where a chip has its padding, as wide as that.
const PAD: &str = "\u{a0}";
/// A run of text as wide as it may get.
struct Words {
    rich: Rich,
    at: [f32; 2],
    width: f32,
    size: f32,
    leading: f32,
    weight: pango::Weight,
    color: Color,
    /// Set in the code font, all of it.
    mono: bool,
    /// Which side of its width it keeps to.
    align: Alignment,
}
enum What {
    Words(Words),
    Box(Rect, f32, Color),
}
struct Piece {
    top: f32,
    bottom: f32,
    what: What,
}
pub struct Page {
    pieces: Vec<Piece>,
    /// Picture files in it, and where.
    pub pictures: Vec<(Rect, String)>,
    pub height: f32,
    stamp: u64,
}
/// A page never changes, so its number is all a drawing's revision needs.
impl std::fmt::Debug for Page {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        write!(f, "page {}", self.stamp)
    }
}
/// The text laid out, for measuring and drawing alike.
fn lay(c: &Context, words: &Words) -> pango::Layout {
    let layout = pangocairo::functions::create_layout(c);
    // Nothing is moved to whole pixels.
    let context = layout.context();
    context.set_round_glyph_positions(false);
    let mut options = pangocairo::cairo::FontOptions::new().unwrap();
    options.set_hint_metrics(pangocairo::cairo::HintMetrics::Off);
    options.set_hint_style(pangocairo::cairo::HintStyle::None);
    pangocairo::functions::context_set_font_options(&context, Some(&options));
    let units = |v: f32| (v * pango::SCALE as f32) as i32;
    let mut font = pango::FontDescription::new();
    font.set_family(if words.mono {
        CODE_FONT
    } else {
        super::canvas::FONT
    });
    font.set_weight(words.weight);
    // Left alone, the letters take the shape for their size on the surface, and
    // with it another width at every scale.
    font.set_variations(Some(&format!("opsz={}", words.size)));
    font.set_absolute_size(units(words.size) as f64);
    layout.set_font_description(Some(&font));
    let attributes = pango::AttrList::new();
    attributes.insert(pango::AttrInt::new_line_height_absolute(units(
        words.size * words.leading,
    )));
    for (range, style) in &words.rich.spans {
        let add = |mut attribute: pango::Attribute| {
            attribute.set_start_index(range.start as u32);
            attribute.set_end_index(range.end as u32);
            attributes.insert(attribute)
        };
        if style.chip() {
            // As high as capitals, so that its line grows evenly about the text.
            let high = units(words.size * 0.7);
            let blank = pango::Rectangle::new(0, -high, units(CHIP_PAD), high);
            for at in [range.start, range.end - PAD.len()] {
                let mut pad = pango::AttrShape::new(&blank, &blank);
                pad.set_start_index(at as u32);
                pad.set_end_index((at + PAD.len()) as u32);
                attributes.insert(pad)
            }
        }
        if style.bold {
            add(pango::AttrInt::new_weight(pango::Weight::Bold).into())
        }
        if style.italic {
            add(pango::AttrInt::new_style(pango::Style::Italic).into())
        }
        if style.strike {
            add(pango::AttrInt::new_strikethrough(true).into())
        }
        if style.code {
            add(pango::AttrString::new_family(CODE_FONT).into());
            add(pango::AttrSize::new_size_absolute(units(words.size * 0.85)).into())
        }
        if style.link && !style.code {
            add(pango::AttrInt::new_underline(pango::Underline::Single).into())
        }
    }
    layout.set_attributes(Some(&attributes));
    layout.set_text(&words.rich.text);
    layout.set_width(units(words.width));
    layout.set_wrap(pango::WrapMode::WordChar);
    layout.set_alignment(match words.align {
        Alignment::Center => pango::Alignment::Center,
        Alignment::Right => pango::Alignment::Right,
        _ => pango::Alignment::Left,
    });
    layout
}
impl Page {
    /// Draw what is in sight in `view`, whose top is `from` down the page.
    pub fn draw(&self, c: &Context, [x, y, _, h]: Rect, from: f32) -> Result<()> {
        c.translate(x as f64, (y - from) as f64);
        let ruler = ruler().ok();
        for piece in &self.pieces {
            if piece.bottom < from || piece.top > from + h {
                continue;
            }
            let set = |[r, g, b, a]: Color| c.set_source_rgba(r, g, b, a);
            match &piece.what {
                What::Box(r, radius, color) => {
                    let [x, y, w, h] = r.map(f64::from);
                    crate::chrome::round(c, x, y, w, h, *radius as f64);
                    set(*color);
                    c.fill()?
                }
                What::Words(words) => {
                    let layout = lay(ruler.as_ref().unwrap_or(c), words);
                    let [x, y] = words.at.map(f64::from);
                    set(HI);
                    let code = words.rich.spans.iter().filter(|s| s.1.chip());
                    for [cx, cy, w, h] in code.flat_map(|s| chips(&layout, &s.0)) {
                        // As tall as the text in it, not as its line.
                        let tall = (words.size * 1.36) as f64;
                        let top = y + cy + (h - tall) / 2.;
                        crate::chrome::round(c, x + cx, top, w, tall, 4.);
                        c.fill()?
                    }
                    c.move_to(x, y);
                    set(words.color);
                    pangocairo::functions::show_layout(c, &layout)
                }
            }
        }
        Ok(())
    }
}
/// How much room the text takes.
fn measure(c: &Context, words: &Words) -> [f32; 2] {
    let (_, r) = lay(c, words).pixel_extents();
    let size = [r.width() as f32, r.height() as f32];
    #[cfg(test)]
    MEASURED.lock().unwrap().push((words.told(), size));
    size
}
/// Where a stretch of the text is, one rectangle to a line.
fn chips(layout: &pango::Layout, range: &Range<usize>) -> Vec<[f64; 4]> {
    let unit = |v: i32| v as f64 / pango::SCALE as f64;
    let (mut out, mut iter) = (vec![], layout.iter());
    loop {
        if let Some(line) = iter.line_readonly() {
            let from = line.start_index().max(range.start as i32);
            let to = (line.start_index() + line.length()).min(range.end as i32);
            if from < to {
                let (_, r) = iter.line_extents();
                let at = |i: i32| r.x() + line.index_to_x(i, false);
                let (a, b) = (at(from), at(to));
                out.push([
                    unit(a.min(b)),
                    unit(r.y()),
                    unit((b - a).abs()),
                    unit(r.height()),
                ])
            }
        }
        if !iter.next_line() {
            return out;
        }
    }
}
/// Blocks one below the other, their margins falling together as in CSS.
struct Flow<'a> {
    c: &'a Context,
    pieces: Vec<Piece>,
    pictures: Vec<(Rect, String)>,
    y: f32,
    margin: f32,
    /// Nothing stands here yet, so the first margin is nothing.
    fresh: bool,
    /// How far right anything reaches.
    right: f32,
    /// The user's own text, whose line breaks count.
    mine: bool,
}
type Events<'e> = std::iter::Peekable<std::vec::IntoIter<Event<'e>>>;
impl Flow<'_> {
    fn space(&mut self, margin: f32) {
        if !self.fresh {
            self.margin = self.margin.max(margin)
        }
    }
    /// The top of the next thing.
    fn top(&mut self) -> f32 {
        self.fresh = false;
        self.y += std::mem::take(&mut self.margin);
        self.y
    }
    fn fill(&mut self, r: Rect, radius: f32, color: Color) {
        self.right = self.right.max(r[0] + r[2]);
        self.pieces.push(Piece {
            top: r[1],
            bottom: r[1] + r[3],
            what: What::Box(r, radius, color),
        })
    }
    /// Text at its place. Returns how much room it takes.
    fn set(&mut self, words: Words) -> [f32; 2] {
        let [w, h] = measure(self.c, &words);
        self.right = self.right.max(words.at[0] + w + 1.);
        self.pieces.push(Piece {
            top: words.at[1],
            bottom: words.at[1] + h,
            what: What::Words(words),
        });
        [w, h]
    }
    fn body(rich: Rich, at: [f32; 2], width: f32) -> Words {
        Words {
            rich,
            at,
            width,
            size: SIZE,
            leading: LEADING,
            weight: pango::Weight::Normal,
            color: BRIGHT,
            mono: false,
            align: Alignment::None,
        }
    }
    /// The text up to the end of its block, or to a block within it.
    fn inline(&self, events: &mut Events) -> Rich {
        let mut rich = Rich::default();
        let (mut style, mut deep) = (vec![Style::default()], 0);
        // Where what a picture is called begins.
        let mut names = vec![];
        loop {
            let now = *style.last().unwrap();
            match events.peek() {
                None => return rich,
                Some(Event::End(_)) if deep == 0 => return rich,
                Some(Event::Start(tag)) => {
                    let mut to = now;
                    match tag {
                        Tag::Emphasis => to.italic = true,
                        Tag::Strong => to.bold = true,
                        Tag::Strikethrough => to.strike = true,
                        Tag::Link { dest_url, .. } => {
                            let web = dest_url.contains("://");
                            (to.link, to.file) = (web, !web)
                        }
                        Tag::Image { dest_url, .. } => {
                            rich.pictures.push(dest_url.to_string());
                            names.push(rich.text.len())
                        }
                        Tag::Superscript | Tag::Subscript => {}
                        _ => return rich,
                    }
                    style.push(to);
                    deep += 1
                }
                _ => {}
            }
            match events.next().unwrap() {
                Event::End(end) => {
                    style.pop();
                    deep -= 1;
                    // The picture stands for what it is called.
                    if end == TagEnd::Image
                        && let Some(from) = names.pop()
                    {
                        rich.text.truncate(from);
                        rich.spans.retain(|s| s.0.end <= from)
                    }
                }
                Event::Text(t) => rich.push(&t, now),
                Event::Code(t) => rich.push(&t, Style { code: true, ..now }),
                Event::SoftBreak if !self.mine => rich.push(" ", now),
                Event::SoftBreak | Event::HardBreak => rich.push("\n", now),
                // The user may well have typed it.
                Event::InlineHtml(t) if self.mine => rich.push(&t, now),
                _ => {}
            }
        }
    }
    fn paragraph(&mut self, rich: Rich, x: f32, width: f32) {
        let pictures = rich.pictures.clone();
        if !rich.text.trim().is_empty() {
            let at = [x, self.top()];
            self.y += self.set(Self::body(rich, at, width))[1]
        }
        for path in pictures {
            self.picture(path, x, width)
        }
    }
    /// A picture file on this machine, whole.
    fn picture(&mut self, path: String, x: f32, width: f32) {
        let info = path
            .starts_with('/')
            .then(|| gdk_pixbuf::Pixbuf::file_info(&path));
        let Some((_, w, h)) = info.flatten() else {
            return;
        };
        let (w, h) = (w.max(1) as f32, h.max(1) as f32);
        let scale = (width / w).min(PICTURE_MOST / h).min(1.);
        self.space(SPACE);
        let r = [x, self.top(), w * scale, h * scale];
        self.y += r[3];
        self.right = self.right.max(x + r[2]);
        self.space(SPACE);
        self.pictures.push((r, path))
    }
    /// Everything up to the end of what holds it, which is taken too.
    fn blocks(&mut self, events: &mut Events, x: f32, width: f32, lists: [usize; 2]) {
        while let Some(event) = events.peek() {
            let tag = match event {
                Event::End(_) => {
                    events.next();
                    return;
                }
                Event::Rule => {
                    events.next();
                    self.space(SPACE);
                    let y = self.top();
                    self.fill([x, y, width, 1.], 0., HI);
                    self.y += 1.;
                    self.space(SPACE);
                    continue;
                }
                Event::Start(tag) => tag.clone(),
                Event::Html(_) => {
                    events.next();
                    continue;
                }
                _ => {
                    // An item's own text, without a paragraph.
                    let rich = self.inline(events);
                    self.paragraph(rich, x, width);
                    continue;
                }
            };
            match tag {
                Tag::Paragraph => {
                    events.next();
                    self.space(SPACE);
                    let rich = self.inline(events);
                    self.paragraph(rich, x, width);
                    events.next();
                    self.space(SPACE)
                }
                Tag::Heading { level, .. } => {
                    events.next();
                    self.space(20.);
                    let rich = self.inline(events);
                    events.next();
                    let at = [x, self.top()];
                    let words = Words {
                        size: [20., 18., 16., 14., 14., 14.][level as usize - 1],
                        leading: 1.3,
                        weight: pango::Weight::Semibold,
                        ..Self::body(rich, at, width)
                    };
                    self.y += self.set(words)[1];
                    self.space(8.)
                }
                Tag::BlockQuote(_) => {
                    events.next();
                    self.space(SPACE);
                    let y = self.top();
                    self.fresh = true;
                    self.blocks(events, x + 14.8, width - 14.8, lists);
                    self.margin = 0.;
                    self.fill([x, y, 2., self.y - y], 0., DIM);
                    self.space(SPACE)
                }
                Tag::CodeBlock(kind) => {
                    events.next();
                    self.space(SPACE);
                    self.code(events, kind, x, width);
                    self.space(SPACE)
                }
                Tag::List(first) => {
                    events.next();
                    self.space(SPACE);
                    self.list(events, first, x, width, lists);
                    self.space(SPACE)
                }
                Tag::Table(aligns) => {
                    events.next();
                    self.space(SPACE);
                    self.table(events, &aligns, x, width);
                    self.space(SPACE)
                }
                Tag::Emphasis
                | Tag::Strong
                | Tag::Strikethrough
                | Tag::Link { .. }
                | Tag::Image { .. } => {
                    let rich = self.inline(events);
                    self.paragraph(rich, x, width)
                }
                _ => {
                    events.next();
                    self.blocks(events, x, width, lists)
                }
            }
        }
    }
    fn code(&mut self, events: &mut Events, kind: CodeBlockKind, x: f32, width: f32) {
        let mut text = String::new();
        for event in events.by_ref() {
            match event {
                Event::End(_) => break,
                Event::Text(t) => text.push_str(&t),
                _ => {}
            }
        }
        let y = self.top();
        let language = match &kind {
            CodeBlockKind::Fenced(info) => info.split_whitespace().next().unwrap_or(""),
            CodeBlockKind::Indented => "",
        };
        // The box goes under what is in it.
        let under = self.pieces.len();
        let mut inside = y + 12.8;
        if !language.is_empty() {
            self.set(Words {
                size: 11.,
                mono: true,
                color: DIM,
                ..Self::body(Rich::plain(language), [x + 14.4, y + 7.], width - 28.8)
            });
            inside = y + 34.
        }
        let rich = Rich::plain(text.trim_end_matches('\n'));
        let [_, h] = self.set(Words {
            size: 13.,
            leading: 1.375,
            mono: true,
            ..Self::body(rich, [x + 14.4, inside], width - 28.8)
        });
        self.y = inside + h + 12.8;
        self.fill([x, y, width, self.y - y], BUTTON_RADIUS, HI);
        let ground = self.pieces.pop().unwrap();
        self.pieces.insert(under, ground)
    }
    /// `lists` says how many bulleted and numbered ones this is in.
    fn list(
        &mut self,
        events: &mut Events,
        first: Option<u64>,
        x: f32,
        width: f32,
        lists: [usize; 2],
    ) {
        let [bulleted, numbered] = lists;
        let mut number = first;
        let mut begun = false;
        while let Some(event) = events.next() {
            if !matches!(event, Event::Start(Tag::Item)) {
                return;
            }
            if std::mem::replace(&mut begun, true) {
                self.space(4.)
            }
            let checked = match events.peek() {
                Some(Event::TaskListMarker(on)) => Some(*on),
                _ => None,
            };
            let marker = match (checked, number) {
                (Some(on), _) => {
                    events.next();
                    if on { "☑" } else { "☐" }.to_string()
                }
                (None, None) => ["•", "◦", "▪"][bulleted.min(2)].to_string(),
                (None, Some(n)) if self.mine || numbered == 0 || n > 26 => format!("{n}."),
                (None, Some(n)) if numbered == 1 => {
                    format!("{}.", (b'a' + n.max(1) as u8 - 1) as char)
                }
                (None, Some(n)) => format!("{}.", roman(n)),
            };
            let (at, of) = (self.pieces.len(), self.pictures.len());
            let lists = match number {
                Some(_) => [bulleted, numbered + 1],
                None => [bulleted + 1, numbered],
            };
            // Wide numbers widen the gutter for their item.
            let gutter = GUTTER.max(marker.len() as f32 * 7.5 + 5.);
            self.blocks(events, x + gutter, width - gutter, lists);
            // It stands beside the item's first line.
            let line = self.pieces.get(at).map(|p| p.top);
            let line = line.or(self.pictures.get(of).map(|p| p.0[1]));
            if let Some(y) = line {
                self.set(Words {
                    align: Alignment::Right,
                    ..Self::body(Rich::plain(marker), [x - 10., y], gutter + 4.)
                });
            }
            number = number.map(|n| n + 1)
        }
    }
    fn table(&mut self, events: &mut Events, aligns: &[Alignment], x: f32, width: f32) {
        const PAD: f32 = 24.;
        let mut rows: Vec<Vec<Rich>> = vec![];
        while let Some(event) = events.next() {
            match event {
                Event::Start(Tag::TableHead | Tag::TableRow) => rows.push(vec![]),
                Event::Start(Tag::TableCell) => {
                    let cell = self.inline(events);
                    events.next();
                    if let Some(row) = rows.last_mut() {
                        row.push(cell)
                    }
                }
                Event::End(TagEnd::Table) => break,
                _ => {}
            }
        }
        let columns = aligns.len().max(1);
        let words = |rich: Rich, at, width, head: bool, align| Words {
            weight: if head {
                pango::Weight::Semibold
            } else {
                pango::Weight::Normal
            },
            align,
            ..Self::body(rich, at, width)
        };
        // As wide as its longest cell would have a column, all of them
        // stretched or squeezed to the lane alike.
        let mut wide = vec![0f32; columns];
        for (i, row) in rows.iter().enumerate() {
            for (k, cell) in row.iter().take(columns).enumerate() {
                let one = words(cell.clone(), [0.; 2], 384., i == 0, Alignment::None);
                wide[k] = wide[k].max(measure(self.c, &one)[0] + 2.)
            }
        }
        let room = width - PAD * (columns - 1) as f32;
        let share = room / wide.iter().sum::<f32>().max(1.);
        for w in &mut wide {
            *w = (*w * share).max(24.)
        }
        let top = self.top();
        self.y = top;
        for (i, row) in rows.into_iter().enumerate() {
            let pad = if i == 0 { 8.8 } else { 7.2 };
            let (mut at, mut tall) = (x, 0f32);
            for (k, cell) in row.into_iter().take(columns).enumerate() {
                let cell = words(cell, [at, self.y + pad], wide[k], i == 0, aligns[k]);
                tall = tall.max(self.set(cell)[1]);
                at += wide[k] + PAD
            }
            self.y += tall + 2. * pad;
            self.fill([x, self.y, width, 1.], 0., HI);
            self.y += 1.
        }
    }
    fn markdown(&mut self, text: &str, x: f32, width: f32) {
        let options = Options::ENABLE_TABLES
            | Options::ENABLE_STRIKETHROUGH
            | Options::ENABLE_TASKLISTS
            | Options::ENABLE_GFM;
        let events: Vec<_> = Parser::new_ext(text, options).collect();
        self.fresh = true;
        self.blocks(&mut events.into_iter().peekable(), x, width, [0; 2]);
        (self.margin, self.fresh) = (0., false)
    }
    fn message(&mut self, message: &Message, width: f32) {
        self.mine = message.mine;
        if !message.mine {
            self.markdown(&message.text, 0., width);
            self.y += AFTER[1];
            return;
        }
        let (from, of, top) = (self.pieces.len(), self.pictures.len(), self.y);
        self.y += BUBBLE_PAD;
        self.right = 0.;
        self.markdown(&message.text, 0., width * BUBBLE_MOST - 2. * BUBBLE_PAD);
        self.y += BUBBLE_PAD;
        // The bubble is as wide as that came to, on the right.
        let by = width - BUBBLE_PAD - self.right;
        for piece in &mut self.pieces[from..] {
            match &mut piece.what {
                What::Words(words) => words.at[0] += by,
                What::Box(r, ..) => r[0] += by,
            }
        }
        for (r, _) in &mut self.pictures[of..] {
            r[0] += by
        }
        let left = by - BUBBLE_PAD;
        self.fill([left, top, width - left, self.y - top], BUBBLE_RADIUS, HI);
        let ground = self.pieces.pop().unwrap();
        self.pieces.insert(from, ground);
        self.y += AFTER[0]
    }
}
fn roman(mut n: u64) -> String {
    let mut out = String::new();
    for (value, sign) in [(10, "x"), (9, "ix"), (5, "v"), (4, "iv"), (1, "i")] {
        while n >= value {
            out.push_str(sign);
            n -= value
        }
    }
    out
}
/// To set text with, for measuring and drawing alike, at about the scale of a
/// surface. At any other, glyphs are not quite as wide, and a full line breaks
/// elsewhere.
fn ruler() -> Result<Context> {
    let c = Context::new(&ImageSurface::create(Format::ARgb32, 1, 1)?)?;
    let scale = f64::from(super::UNIT * crate::geom::PIXELS_PER_METER);
    c.scale(scale, scale);
    Ok(c)
}
/// Numbers the pages.
static COUNT: AtomicU64 = AtomicU64::new(0);
/// Set these messages in a lane `width` wide.
pub fn set(messages: &[Message], width: f32) -> Result<Page> {
    let c = ruler()?;
    let mut flow = Flow {
        c: &c,
        pieces: vec![],
        pictures: vec![],
        y: 0.,
        margin: 0.,
        fresh: true,
        right: 0.,
        mine: false,
    };
    for message in messages {
        flow.message(message, width)
    }
    Ok(Page {
        height: flow.y,
        pieces: flow.pieces,
        pictures: flow.pictures,
        stamp: COUNT.fetch_add(1, Ordering::Relaxed),
    })
}
/// How far apart plain text's lines are, for each pixel of its size.
pub const PLAIN: f32 = 1.35;
/// Bright text of one kind, broken into lines no wider than `width`, and how
/// much room it takes.
pub fn plain(text: &str, size: f32, width: f32) -> (Arc<Page>, [f32; 2]) {
    let words = Words {
        rich: Rich::plain(text),
        at: [0.; 2],
        width,
        size,
        leading: PLAIN,
        weight: pango::Weight::Medium,
        color: [1., 1., 1., 0.94],
        mono: false,
        align: Alignment::None,
    };
    let room = ruler().map_or([width, size * PLAIN], |c| measure(&c, &words));
    let page = Page {
        height: room[1],
        pieces: vec![Piece {
            top: 0.,
            bottom: room[1],
            what: What::Words(words),
        }],
        pictures: vec![],
        stamp: COUNT.fetch_add(1, Ordering::Relaxed),
    };
    (Arc::new(page), room)
}
/// Sets one page after another, each in its own time.
#[derive(Default)]
pub struct Setter(Option<Receiver<Arc<Page>>>);
impl Setter {
    /// Have these set. What was being set is no longer wanted.
    pub fn begin(&mut self, messages: Vec<Message>, width: f32) {
        let (done, page) = channel();
        self.0 = Some(page);
        std::thread::spawn(move || match set(&messages, width) {
            Ok(page) => drop(done.send(Arc::new(page))),
            Err(error) => eprintln!("T3 Code thread: {error:#}"),
        });
    }
    #[cfg(test)]
    pub fn busy(&self) -> bool {
        self.0.is_some()
    }
    /// The page, once, as soon as it is set.
    pub fn done(&mut self) -> Option<Arc<Page>> {
        let page = self.0.as_ref()?.try_recv().ok()?;
        self.0 = None;
        Some(page)
    }
}
/// What has been measured, for the browser client to go by.
#[cfg(test)]
pub static MEASURED: std::sync::Mutex<Vec<(serde_json::Value, [f32; 2])>> =
    std::sync::Mutex::new(vec![]);
#[cfg(test)]
impl Words {
    fn told(&self) -> serde_json::Value {
        // Where a script counts from: UTF-16, not bytes.
        let at = |i: usize| self.rich.text[..i].encode_utf16().count();
        let spans: Vec<_> = (self.rich.spans.iter())
            .map(|(range, s)| {
                serde_json::json!({
                    "range": [at(range.start), at(range.end)],
                    "bold": s.bold, "italic": s.italic, "strike": s.strike,
                    "code": s.code, "link": s.link, "file": s.file,
                })
            })
            .collect();
        serde_json::json!({
            "text": self.rich.text, "spans": spans, "at": self.at, "width": self.width,
            "size": self.size, "leading": self.leading, "color": self.color,
            "mono": self.mono, "align": format!("{:?}", self.align),
            "weight": match self.weight {
                pango::Weight::Semibold => 600,
                pango::Weight::Medium => 500,
                _ => 400,
            },
        })
    }
}
#[cfg(test)]
impl Page {
    /// All of it but its stamp, for the browser client.
    pub fn told(&self) -> serde_json::Value {
        let pieces: Vec<_> = (self.pieces.iter())
            .map(|p| {
                let what = match &p.what {
                    What::Words(words) => serde_json::json!({ "Words": words.told() }),
                    What::Box(r, radius, color) => serde_json::json!({ "Box": [r, radius, color] }),
                };
                serde_json::json!({ "top": p.top, "bottom": p.bottom, "what": what })
            })
            .collect();
        serde_json::json!({
            "pieces": pieces, "pictures": self.pictures, "height": self.height,
        })
    }
}
#[cfg(test)]
pub mod tests {
    use super::*;
    pub fn sample() -> Vec<Message> {
        let say = |mine, text: &str| Message {
            mine,
            text: text.into(),
        };
        vec![
            say(
                true,
                "can the bar be a *bit* smaller\nand `closer` to the edge",
            ),
            say(
                false,
                "## Done\n\nThe bar is **640 px** wide now, at `MINI_BOTTOM`. See \
                 [shell_menu.rs](/src/shell.rs) and [the docs](https://example.com).\n\n\
                 - Windows sit right on it\n- Titles stay in view\n  - on both sides\n\n\
                 1. First this\n2. Then that\n\n\
                 ```rust\nfn main() {\n    println!(\"hi\")\n}\n```\n\n\
                 > It was too large before.\n\n\
                 | Size | Gap |\n|---|--:|\n| 640 × 400 | 2 cm |\n| 800 × 500 | 4 cm |",
            ),
            say(true, "yes"),
        ]
    }
    #[test]
    fn messages_stand_one_below_the_other_the_users_on_the_right() {
        crate::icons::register_font();
        let page = set(&sample(), 600.).unwrap();
        for piece in &page.pieces {
            assert!(piece.bottom > piece.top && piece.top >= 0. && piece.bottom <= page.height);
            if let What::Box([x, _, w, _], ..) = piece.what {
                assert!(x >= -0.01 && x + w <= 600.01, "{x} {w}")
            }
        }
        let bubbles: Vec<_> = (page.pieces.iter())
            .filter_map(|p| match p.what {
                What::Box(r, radius, _) if radius == BUBBLE_RADIUS => Some(r),
                _ => None,
            })
            .collect();
        assert_eq!(bubbles.len(), 2);
        for [x, _, w, _] in &bubbles {
            assert!((x + w - 600.).abs() < 0.01 && *w <= 480.)
        }
        // A short one is a small one.
        assert!(bubbles[1][2] < 60. && bubbles[1][3] < 50.);
        assert!(set(&[], 600.).unwrap().height == 0.)
    }
    #[test]
    fn text_is_as_wide_at_any_scale() {
        crate::icons::register_font();
        let surface = ImageSurface::create(Format::ARgb32, 1, 1).unwrap();
        let wide = |scale: f64, size: f32| {
            let c = Context::new(&surface).unwrap();
            c.scale(scale, scale);
            let rich = Rich::plain("can the bar be a bit smaller");
            let words = Words {
                size,
                ..Flow::body(rich, [0., 0.], 480.)
            };
            lay(&c, &words).extents().1.width() as f32 / pango::SCALE as f32
        };
        for size in [SIZE, 24.] {
            assert!((wide(1., size) - wide(1.68, size)).abs() < 0.5)
        }
    }
    #[test]
    fn a_name_in_pieces_is_one_chip() {
        let file = Style {
            file: true,
            ..Default::default()
        };
        let mut rich = Rich::plain("see ");
        for part in ["a", "_", "b.rs"] {
            rich.push(part, file)
        }
        rich.push(" there", Style::default());
        assert_eq!(rich.text, "see \u{a0}a_b.rs\u{a0} there");
        assert_eq!(rich.spans, [(4..14, file)])
    }
    #[test]
    fn anything_at_all_can_be_set() {
        let odd = [
            "",
            "\n\n",
            "- ",
            "1. a\n   1. b\n      1. c\n\n   text",
            "| a |\n|---|",
            "```",
            "> - x\n>   > y",
            "<b>x</b> <!-- y -->",
            "<div>\nx\n</div>",
            "![](/nowhere.png) ![alt](https://example.com/x.png)",
            "- [ ] a\n- [x] b",
            "[a [b](c) `d`](e) ~~f~~ ***g***",
            "\u{202e}abc שלום 🏳️‍🌈",
            "[^1]\n\n[^1]: note",
        ];
        for text in odd {
            for mine in [false, true] {
                let text = text.to_string();
                let page = set(&[Message { mine, text }], 300.).unwrap();
                let surface = ImageSurface::create(Format::ARgb32, 300, 100).unwrap();
                let c = Context::new(&surface).unwrap();
                page.draw(&c, [0., 0., 300., 100.], 0.).unwrap()
            }
        }
    }
}
