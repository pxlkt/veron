//! Who we are in a lobby: a card in theater's panel with our avatar as it is
//! now, and the Dressing Room behind its button, where all there is to choose
//! stands in one list as the games do. What is pressed is worn at once. An
//! outfit has a list of its own, with all that belongs to it.
use super::*;
use crate::{
    avatar::{
        closet::Closet,
        dressed::{Dressing, Which},
        folder::Sort,
        photo::{self, Album, Shot},
    },
    geom::Placement,
    scene::{Person, View},
};
use std::sync::Arc;

/// The picture of us has this shape, and this many pixels.
const PORTRAIT: [f32; 2] = [3., 4.];
pub const MIRROR: [u32; 2] = [720, 960];
/// It stands this far before its panel, in meters.
const FRONT: f32 = 0.004;
/// The card, which is as tall as theater's panel, and what is on it.
pub const CARD: [f32; 2] = [168., lobby::HEIGHT];
const ON_CARD: Rect = [8., 32., 152., 152. * PORTRAIT[1] / PORTRAIT[0]];
const BUTTON: Rect = [14., CARD[1] - 50., 140., 36.];
/// The Dressing Room: us on the left, and the list on the right, which
/// scrolls through `VIEW`.
const SIZE: [f32; 2] = [774., 436.];
const HERE: Rect = [14., 52., 276., 276. * PORTRAIT[1] / PORTRAIT[0]];
const VIEW: Rect = [306., 14., 442., SIZE[1] - 28.];
const TITLE: f32 = 28.;
const ACROSS: usize = 4;
const GAP: f32 = 10.;
const TILE: f32 = (VIEW[2] - (ACROSS - 1) as f32 * GAP) / ACROSS as f32;
const NAME: f32 = 22.;
/// Colors are smaller, and have no names.
const SWATCHES: usize = 8;
const SWATCH: f32 = (VIEW[2] - (SWATCHES - 1) as f32 * GAP) / SWATCHES as f32;
const BETWEEN: f32 = 10.;
const TROUBLE: f32 = 18.;
const RADIUS: f32 = 14.;
/// How many clothes of an outfit are on, in its corner.
const COUNT: f32 = 24.;
/// What there is to do with a whole outfit, beside its first title.
const WHOLE: [f32; 2] = [78., 24.];
/// The folders are looked through this often while they are shown.
const LOOKS: f32 = 2.;
/// How far along it is scrolled, on the right.
const THUMB: [f32; 2] = [4., 48.];
/// The stick turns us this fast, in radians a second.
const TURNS: f32 = 2.6;
const REST: f32 = 0.2;
const TILT: f32 = 10.;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[cfg_attr(test, derive(serde::Serialize))]
pub enum Act {
    /// Each by its place among all of its kind.
    Avatar(usize),
    Item(usize),
    Expression(usize),
    /// Bring another avatar.
    Add,
    /// Go into this outfit, and out of it.
    Outfit(usize),
    Back,
    /// All clothes of the outfit that is open.
    Wear,
    Strip,
}
#[derive(Default)]
pub struct State {
    pub closet: Closet,
    pub album: Album,
    /// We ourselves, as we are shown.
    own: Dressing,
    turned: f32,
    /// The outfit that is open, by its name, and how far down the list it was.
    outfit: Option<String>,
    left: f32,
    looked: f32,
    scroll: Tween,
    glide: crate::input::Glide,
    last: f32,
}
/// A category of the list.
struct Shelf {
    name: &'static str,
    tiles: Vec<Tile>,
}
struct Tile {
    act: Act,
    name: String,
    on: bool,
    /// How many clothes of an outfit are on.
    count: usize,
    picture: Option<String>,
    swatch: Option<[f64; 4]>,
}
impl Shelf {
    /// How many go side by side, how large they are, and how far apart their
    /// rows are.
    fn grid(&self) -> (usize, f32, f32) {
        if self.tiles.iter().any(|t| t.swatch.is_some()) {
            (SWATCHES, SWATCH, SWATCH + GAP)
        } else {
            (ACROSS, TILE, TILE + NAME)
        }
    }
    fn height(&self) -> f32 {
        let (across, _, row) = self.grid();
        TITLE + self.tiles.len().div_ceil(across) as f32 * row + BETWEEN
    }
}
impl State {
    /// The outfit that is open, by its place among them.
    fn inside(&self) -> Option<usize> {
        let name = self.outfit.as_deref()?;
        let outfits = self.closet.avatar().folder.outfits();
        outfits.iter().position(|o| *o == name)
    }
    fn shelves(&self) -> Vec<Shelf> {
        let closet = &self.closet;
        let (chosen, worn) = (closet.avatar(), closet.worn());
        let folder = &chosen.folder;
        let outfits = folder.outfits();
        let inside = self.inside().map(|i| outfits[i]);
        let mut all = vec![];
        if inside.is_none() {
            let avatars = closet.avatars.iter().enumerate().map(|(i, a)| Tile {
                act: Act::Avatar(i),
                name: a.folder.name.clone(),
                on: Arc::ptr_eq(a, chosen),
                count: 0,
                picture: self.album.of(a, &Shot::Avatar),
                swatch: None,
            });
            let add = Tile {
                act: Act::Add,
                name: "Add".into(),
                on: false,
                count: 0,
                picture: None,
                swatch: None,
            };
            all.push(Shelf {
                name: "Avatars",
                tiles: avatars.chain([add]).collect(),
            })
        }
        for (name, kind) in [
            ("Colors", Sort::Color),
            ("Hair", Sort::Hair),
            ("Clothes", Sort::Clothes),
            ("Accessories", Sort::Accessory),
            ("Toggles", Sort::Toggle),
        ] {
            if inside.is_none() && kind == Sort::Clothes {
                let tiles = outfits.iter().enumerate().map(|(i, name)| {
                    let count = folder.count(&worn, name);
                    Tile {
                        act: Act::Outfit(i),
                        name: name.to_string(),
                        on: count > 0,
                        count,
                        picture: self.album.of(chosen, &Shot::Outfit(i)),
                        swatch: None,
                    }
                });
                all.push(Shelf {
                    name: "Outfits",
                    tiles: tiles.collect(),
                })
            }
            // What belongs to an outfit is only found in it.
            let items = folder.wardrobe.iter().enumerate();
            let items = items.filter(|(_, i)| i.kind == kind && i.outfit.as_deref() == inside);
            let tiles = items.map(|(i, item)| Tile {
                act: Act::Item(i),
                name: item.name.clone(),
                on: worn.contains(&item.id),
                count: 0,
                picture: self.album.of(chosen, &Shot::Item(i)),
                swatch: (item.swatch).map(|[r, g, b]| [r, g, b, 1.].map(f64::from)),
            });
            all.push(Shelf {
                name,
                tiles: tiles.collect(),
            })
        }
        if inside.is_none() {
            let faces = folder.face.expressions.iter().enumerate();
            let tiles = faces.map(|(i, e)| Tile {
                act: Act::Expression(i),
                name: e.name.clone(),
                on: closet.expression.as_ref() == Some(&e.id),
                count: 0,
                picture: self.album.of(chosen, &Shot::Expression(i)),
                swatch: None,
            });
            all.push(Shelf {
                name: "Expressions",
                tiles: tiles.collect(),
            })
        }
        all.retain(|shelf| !shelf.tiles.is_empty());
        all
    }
    /// What there is to do with the whole outfit that is open.
    fn whole(&self) -> Vec<(&'static str, Act)> {
        let Some(i) = self.inside() else {
            return vec![];
        };
        let (folder, worn) = (&self.closet.avatar().folder, self.closet.worn());
        let outfit = folder.outfits()[i];
        let mut out = vec![];
        if folder.change(&worn, Some(outfit)) != worn {
            out.push(("Wear all", Act::Wear))
        }
        if folder.count(&worn, outfit) > 0 {
            out.push(("Take off", Act::Strip))
        }
        out
    }
    /// What the list says under the avatars: which folders are none.
    fn troubles(&self) -> f32 {
        self.closet.troubles.len() as f32 * TROUBLE
    }
    fn most(&self) -> f32 {
        let all: f32 = self.shelves().iter().map(Shelf::height).sum();
        let troubles = if self.inside().is_none() {
            self.troubles()
        } else {
            0.
        };
        (all + troubles - BETWEEN - VIEW[3]).max(0.)
    }
    /// The Dressing Room opens, and finds what has been put there since.
    pub fn enter(&mut self) {
        self.closet.look();
        self.closet.news = None;
        self.outfit = None;
        self.scroll.snap(0.)
    }
    /// The stick: up and down scrolls, left and right turns us round.
    pub fn stick(&mut self, now: f32, [x, y]: [f32; 2]) {
        let dt = (now - std::mem::replace(&mut self.last, now)).clamp(0., 0.1);
        let y = if y.abs() > x.abs() { y } else { 0. };
        if let Some(by) = self.glide.step(Some(0), y, dt) {
            let to = self.scroll.value(now) + by;
            self.scroll.snap(to.clamp(0., self.most()))
        }
        if y == 0. && x.abs() > REST {
            self.turned = wrap(self.turned + x * TURNS * dt)
        }
    }
}
pub fn click(d: &mut Desktop, act: Act) {
    let s = &mut d.shell.dressing;
    match act {
        Act::Avatar(i) => {
            s.closet.choose(i);
            s.turned = 0.
        }
        Act::Add => {
            if let Some(dir) = s.closet.dir() {
                let folder = dir.to_string_lossy().into_owned();
                d.shell.send(Request::Folder(folder));
                d.shell.show(d.now, None)
            }
            return;
        }
        Act::Outfit(i) => {
            let name = s
                .closet
                .avatar()
                .folder
                .outfits()
                .get(i)
                .map(|o| o.to_string());
            (s.outfit, s.left) = (name, s.scroll.value(d.now));
            s.scroll.snap(0.)
        }
        Act::Back => {
            s.outfit = None;
            s.scroll.snap(s.left)
        }
        Act::Wear | Act::Strip => {
            if let Some(i) = s.inside() {
                s.closet.change(i, act == Act::Wear)
            }
        }
        Act::Item(i) => s.closet.toggle(i),
        Act::Expression(i) => s.closet.express(i),
    }
    // There may be less to scroll through now.
    let to = s.scroll.value(d.now).min(s.most());
    s.scroll.snap(to)
}
pub fn update(d: &mut Desktop, since: f32) {
    let shown = |p| d.shell.progress(d.now, p) > 0.;
    let (room, card) = (shown(Panel::Dressing), shown(Panel::Theater));
    let gpu = d.shell.gpu.clone();
    let looks = room || d.shell.lobby.sends();
    let s = &mut d.shell.dressing;
    s.closet.update();
    if looks && (d.now - s.looked).abs() > LOOKS {
        s.looked = d.now;
        s.closet.look()
    }
    if !room && !card {
        s.turned = 0.;
        return;
    }
    let avatar = s.closet.avatar().clone();
    if room {
        s.album.stock(gpu.as_ref(), &s.closet.avatars, &avatar)
    }
    s.own
        .wear(gpu.as_ref(), &Which::Known(avatar), &s.closet.worn(), 0);
    let expression = s.closet.expression.clone();
    s.own.step(&photo::shown(expression.as_deref()), since)
}
/// Where on `panel`, which is this large, that part of it is.
fn mirror(pose: Matrix, size: [f32; 2], [x, y, w, h]: Rect) -> Placement {
    let middle = [x + w / 2., y + h / 2.];
    let at = Pose(place(pose, size, middle)).translate_local(0., 0., FRONT);
    Placement::flat(at, [w * UNIT, h * UNIT])
}
/// Where we are to be seen now, and how much.
pub fn mirrors(d: &Desktop) -> Vec<(Placement, f32)> {
    let s = &d.shell;
    let mut out = vec![];
    let a = s.progress(d.now, Panel::Dressing).clamp(0., 1.);
    if a > 0. {
        let pose = s.above(d, Panel::Dressing, SIZE[1], TILT);
        out.push((mirror(pose, SIZE, HERE), a))
    }
    let a = s.progress(d.now, Panel::Theater).clamp(0., 1.);
    if let Some((pose, size, left)) = theater::own(d).filter(|_| a > 0.) {
        let [x, y, w, h] = ON_CARD;
        out.push((mirror(pose, size, [left + x, y, w, h]), a))
    }
    out
}
/// We ourselves, and from where we are seen.
pub fn subject(d: &Desktop) -> Option<(View, Person)> {
    let s = &d.shell.dressing;
    let [w, h] = PORTRAIT;
    let view = s.own.whole.as_ref()?.view(w / h, s.turned);
    let person = Person {
        worn: s.own.seen.clone(),
        pose: photo::HERE,
    };
    Some((view, person))
}
/// The card in theater's panel, `x` from the left.
pub fn card(c: &mut Canvas, s: &State, x: f32) {
    let [w, h] = CARD;
    c.fill([x, 0., w, h], 22., GLASS);
    let (line, ink) = match &s.closet.news {
        Some(news) => (news, Ink::Bright),
        None => (&s.closet.avatar().folder.name, Ink::Dim),
    };
    c.line([x + 14., 11., w - 28., 16.], &**line, 11.5, ink);
    let [left, y, w, h] = BUTTON;
    c.button(
        [x + left, y, w, h],
        "Dressing Room",
        Btn::Open(Panel::Dressing),
    )
}
/// A little larger on all sides.
fn grown([x, y, w, h]: Rect, by: f32) -> Rect {
    [x - by, y - by, w + 2. * by, h + 2. * by]
}
/// What of `r` is in view, if any is.
fn seen([x, y, w, h]: Rect) -> Option<Rect> {
    let (top, bottom) = (y.max(VIEW[1]), (y + h).min(VIEW[1] + VIEW[3]));
    (bottom > top).then_some([x, top, w, bottom - top])
}
pub fn draw(d: &Desktop, a: f32) -> Spec {
    let s = &d.shell.dressing;
    let [w, h] = SIZE;
    let mut c = Canvas::new(w, h);
    c.fill([0., 0., w, h], 22., GLASS);
    let back = [12., 12., 30., 30.];
    c.glyph(Glyph::Left, back, 24., Ink::Bright);
    let inside = s.outfit.as_deref().filter(|_| s.inside().is_some());
    let (title, to) = match inside {
        Some(name) => (name, Btn::Dress(Act::Back)),
        None => ("Dressing Room", Btn::Open(Panel::Theater)),
    };
    c.hit(back, 10., to);
    c.line([48., 12., 200., 30.], title, 16., Ink::Bright);
    let scrolled = s.scroll.value(d.now);
    // The ring round what is on is a little wider than its tile.
    let [x, y, wide, high] = VIEW;
    c.clip(Some([x - 4., y, wide + 8., high]));
    let mut top = y - scrolled;
    for (k, shelf) in s.shelves().iter().enumerate() {
        c.line([x, top, wide, TITLE - 6.], shelf.name, 13., Ink::Bright);
        if k == 0 {
            let [w, h] = WHOLE;
            for (i, (label, act)) in s.whole().into_iter().rev().enumerate() {
                let r = [x + wide - w - i as f32 * (w + 8.), top - 1., w, h];
                if let Some(shown) = seen(r) {
                    c.fill(r, 8., HI);
                    c.text(r, label, 11.5);
                    c.hit(shown, 8., Btn::Dress(act))
                }
            }
        }
        let (across, size, row) = shelf.grid();
        for (i, tile) in shelf.tiles.iter().enumerate() {
            let on = tile.on;
            let r = [
                x + (i % across) as f32 * (size + GAP),
                top + TITLE + (i / across) as f32 * row,
                size,
                size,
            ];
            let named = if tile.swatch.is_some() { 0. } else { NAME };
            let Some(shown) = seen([r[0], r[1], size, size + named]) else {
                continue;
            };
            if let Some(color) = tile.swatch {
                c.fill(r, RADIUS, color);
                if on {
                    c.outline(grown(r, 3.), RADIUS + 3., 2., WHITE)
                }
                c.hit(shown, RADIUS, Btn::Dress(tile.act));
                continue;
            }
            c.fill(r, RADIUS, if on { ON } else { HI });
            if let Some(picture) = &tile.picture {
                c.art(r, RADIUS, picture, 1.);
            }
            if tile.act == Act::Add {
                c.glyph(Glyph::Plus, r, 32., Ink::Bright)
            }
            if on {
                c.outline(r, RADIUS, 2., WHITE)
            }
            if tile.count > 0 {
                let [x, y] = [r[0], r[1]].map(|v| v + TILE - COUNT - 6.);
                let r = [x, y, COUNT, COUNT];
                c.fill(r, COUNT / 2., WHITE);
                c.label(r, tile.count.to_string(), 13., Ink::Dark)
            }
            let ink = if on { Ink::Bright } else { Ink::Dim };
            c.label([r[0], r[1] + TILE, TILE, NAME - 4.], &*tile.name, 11., ink);
            c.hit(shown, RADIUS, Btn::Dress(tile.act))
        }
        top += shelf.height();
        if k == 0 && inside.is_none() {
            for why in &s.closet.troubles {
                c.line([x, top - BETWEEN, wide, TROUBLE], &**why, 11., Ink::Dim);
                top += TROUBLE
            }
        }
    }
    c.clip(None);
    let most = s.most();
    if most > 0. {
        let [tw, th] = THUMB;
        let y = VIEW[1] + (VIEW[3] - th) * (scrolled / most).clamp(0., 1.);
        c.fill([w - 14. - tw / 2., y, tw, th], tw / 2., DIM)
    }
    let pose = d.shell.above(d, Panel::Dressing, h, TILT);
    c.finish(Panel::Dressing.key(), pose, a)
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn the_stick_scrolls_what_there_is_and_turns_who_wears_it() {
        let mut d = Desktop::default();
        let s = &mut d.shell.dressing;
        // One avatar has nothing to scroll through.
        for i in 0..200 {
            s.stick(i as f32 / 90., [0., 1.])
        }
        assert_eq!(s.scroll.value(3.), s.most());
        s.stick(3., [0., 0.]);
        s.stick(3.1, [1., 0.2]);
        assert!((s.turned - 0.26).abs() < 0.01, "{}", s.turned);
        click(&mut d, Act::Avatar(0));
        assert_eq!(d.shell.dressing.turned, 0.)
    }
}
