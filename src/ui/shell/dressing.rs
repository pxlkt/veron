//! Who we are in a lobby: a card in theater's panel with our avatar as it is
//! now, and the Dressing Room behind its button, where all there is to choose
//! stands in one list as the games do. What is pressed is worn at once.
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
const BETWEEN: f32 = 10.;
const TROUBLE: f32 = 18.;
const RADIUS: f32 = 14.;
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
}
#[derive(Default)]
pub struct State {
    pub closet: Closet,
    pub album: Album,
    /// We ourselves, as we are shown.
    own: Dressing,
    turned: f32,
    scroll: Tween,
    glide: crate::input::Glide,
    last: f32,
}
/// A category of the list.
struct Shelf {
    name: &'static str,
    /// What is pressed, what it is called, whether it is on, and its picture.
    tiles: Vec<(Act, String, bool, Option<String>)>,
}
impl Shelf {
    fn height(&self) -> f32 {
        let rows = self.tiles.len().div_ceil(ACROSS) as f32;
        TITLE + rows * (TILE + NAME) + BETWEEN
    }
}
impl State {
    fn shelves(&self) -> Vec<Shelf> {
        let closet = &self.closet;
        let (chosen, worn) = (closet.avatar(), closet.worn());
        let avatars = closet.avatars.iter().enumerate().map(|(i, a)| {
            let picture = self.album.of(a, &Shot::Avatar);
            (
                Act::Avatar(i),
                a.folder.name.clone(),
                Arc::ptr_eq(a, chosen),
                picture,
            )
        });
        let mut all = vec![Shelf {
            name: "Avatars",
            tiles: avatars.collect(),
        }];
        for (name, kind) in [
            ("Hair", Sort::Hair),
            ("Clothes", Sort::Clothes),
            ("Accessories", Sort::Accessory),
            ("Toggles", Sort::Toggle),
        ] {
            let items = chosen.folder.wardrobe.iter().enumerate();
            let tiles = items
                .filter(|(_, item)| item.kind == kind)
                .map(|(i, item)| {
                    let picture = self.album.of(chosen, &Shot::Item(i));
                    (
                        Act::Item(i),
                        item.name.clone(),
                        worn.contains(&item.id),
                        picture,
                    )
                });
            all.push(Shelf {
                name,
                tiles: tiles.collect(),
            })
        }
        let faces = chosen.folder.face.expressions.iter().enumerate();
        let tiles = faces.map(|(i, e)| {
            let on = closet.expression.as_ref() == Some(&e.id);
            let picture = self.album.of(chosen, &Shot::Expression(i));
            (Act::Expression(i), e.name.clone(), on, picture)
        });
        all.push(Shelf {
            name: "Expressions",
            tiles: tiles.collect(),
        });
        all.retain(|shelf| !shelf.tiles.is_empty());
        all
    }
    /// What the list says under the avatars: which folders are none.
    fn troubles(&self) -> f32 {
        self.closet.troubles.len() as f32 * TROUBLE
    }
    fn most(&self) -> f32 {
        let all: f32 = self.shelves().iter().map(Shelf::height).sum();
        (all + self.troubles() - BETWEEN - VIEW[3]).max(0.)
    }
    /// The Dressing Room opens, and finds what has been put there since.
    pub fn enter(&mut self) {
        self.closet.look();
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
    let s = &mut d.shell.dressing;
    s.closet.update();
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
    let name = &*s.closet.avatar().folder.name;
    c.line([x + 14., 11., w - 28., 16.], name, 11.5, Ink::Dim);
    let [left, y, w, h] = BUTTON;
    c.button(
        [x + left, y, w, h],
        "Dressing Room",
        Btn::Open(Panel::Dressing),
    )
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
    c.hit(back, 10., Btn::Open(Panel::Theater));
    c.line([48., 12., 200., 30.], "Dressing Room", 16., Ink::Bright);
    let scrolled = s.scroll.value(d.now);
    // The ring round what is on is a little wider than its tile.
    let [x, y, wide, high] = VIEW;
    c.clip(Some([x - 4., y, wide + 8., high]));
    let mut top = y - scrolled;
    for (k, shelf) in s.shelves().iter().enumerate() {
        c.line([x, top, wide, TITLE - 6.], shelf.name, 13., Ink::Bright);
        for (i, (act, name, on, picture)) in shelf.tiles.iter().enumerate() {
            let r = [
                x + (i % ACROSS) as f32 * (TILE + GAP),
                top + TITLE + (i / ACROSS) as f32 * (TILE + NAME),
                TILE,
                TILE,
            ];
            let Some(shown) = seen([r[0], r[1], TILE, TILE + NAME]) else {
                continue;
            };
            c.fill(r, RADIUS, if *on { ON } else { HI });
            if let Some(picture) = picture {
                c.art(r, RADIUS, picture, 1.);
            }
            if *on {
                c.outline(r, RADIUS, 2., WHITE)
            }
            let ink = if *on { Ink::Bright } else { Ink::Dim };
            c.label([r[0], r[1] + TILE, TILE, NAME - 4.], &**name, 11., ink);
            c.hit(shown, RADIUS, Btn::Dress(*act))
        }
        top += shelf.height();
        if k == 0 {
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
