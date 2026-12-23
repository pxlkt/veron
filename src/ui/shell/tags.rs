//! Who is who in a lobby. Everyone has their name over their head, which
//! fills with the color of voices while they speak, and what they say over
//! that, if the lobby writes it down. Their camera is a circle with whose it is
//! over it.
use super::*;
use crate::{
    avatar::{
        Fetch, Look,
        dressed::{Dressing, Which},
        figure::{Now, Stance},
    },
    lobby::wire::Body,
    vulkan::Gpu,
};
use std::sync::Arc;

/// The name's pill and the picture in it, in mockup pixels, and room round it
/// for a voice to swell into.
const HEIGHT: f32 = 36.;
const PICTURE: f32 = 28.;
const SWELL: f32 = 8.;
const NAME: f32 = 15.;
/// Bars that move with a voice, and the room they take with it. A microphone
/// that is off has a mark there.
const BARS: usize = 4;
const VOICE: f32 = 30.;
const MUTED: f32 = 20.;
/// Captions: so wide, this large and this many lines, of the last words of so
/// many letters.
const WIDEST: f32 = 300.;
const TEXT: f32 = 15.;
const LINES: f32 = 3.;
const LETTERS: usize = 160;
const BESIDE: [f32; 2] = [15., 9.];
/// They stay this long once they are complete, and longer for each letter.
const STAY: f32 = 3.;
const READ: f32 = 0.05;
/// A tag is this far over the top of the head, in meters, and the top this far
/// over the eyes of whoever is not there to be measured. From `NEAR` it is as large as
/// it is made. Further away it is larger, though it does not look it.
const OVER: f32 = 0.06;
const TOP: f32 = 0.16;
const NEAR: f32 = 1.3;
const SIZES: std::ops::RangeInclusive<f32> = 0.7..=7.;
/// A camera's circle, and how far under whose it is.
const CIRCLE: f32 = 40.;
const UNDER: f32 = 8.;
const COMES: f32 = 0.4;
const GOES: f32 = 0.3;
/// Nobody gets this far between two of their messages.
const GONE: f32 = 1.5;
/// Where others are comes many times a second, but less often than a frame:
/// they get there this much of the way each second. Bars follow a voice faster.
const EASE: f32 = 16.;
const FOLLOW: f32 = 20.;

/// Someone else, as they are seen.
pub struct Person {
    pub id: u16,
    /// On its way to where they are.
    pub body: Body,
    /// Their avatar, and the expression they have.
    pub dressing: Dressing,
    expression: Option<String>,
    name: String,
    /// How wide that is.
    wide: f32,
    /// What their camera is called, and how wide that is.
    camera: (f32, String),
    muted: bool,
    speaks: Tween,
    level: f32,
    said: String,
    words: Option<(Arc<talk::Page>, [f32; 2])>,
    shown: Tween,
    until: f32,
}
impl Person {
    pub fn new(id: u16, body: Body) -> Self {
        Self {
            id,
            body,
            dressing: Dressing::default(),
            expression: None,
            name: String::new(),
            wide: 0.,
            camera: Default::default(),
            muted: false,
            speaks: Tween::default(),
            level: 0.,
            said: String::new(),
            words: None,
            shown: Tween::default(),
            until: 0.,
        }
    }
    /// They are here now, sitting or standing like this, and speak this loud
    /// if they do.
    pub fn update(
        &mut self,
        now: f32,
        since: f32,
        body: Body,
        (stance, ring): (Stance, bool),
        level: Option<f32>,
    ) {
        let far = |(from, to): (Matrix, Matrix)| {
            let by: [f32; 3] = std::array::from_fn(|i| to[i][3] - from[i][3]);
            crate::geom::dot(by, by) > GONE * GONE
        };
        // Who is somewhere else all of a sudden did not go there.
        let gone = self.body.head.zip(body.head).is_some_and(far);
        let k = if gone { 1. } else { 1. - (-since * EASE).exp() };
        let toward = |from: Option<Matrix>, to: Option<Matrix>| match (from, to) {
            (Some(from), Some(to)) => Some(Pose(Pose(from).blend(to, k)).squared()),
            (_, to) => to,
        };
        self.body = Body {
            head: toward(self.body.head, body.head),
            hands: [0, 1].map(|i| toward(self.body.hands[i], body.hands[i])),
            curls: [0, 1].map(|i| {
                std::array::from_fn(|f| {
                    let (from, to) = (self.body.curls[i][f], body.curls[i][f]);
                    from + (to - from) * k
                })
            }),
            camera: toward(self.body.camera, body.camera),
            ..body
        };
        let (time, ease) = match level {
            Some(_) => (COMES, Ease::Spring),
            None => (GOES, Ease::Out),
        };
        self.speaks.toggle(now, level.is_some(), time, ease);
        self.level += (level.unwrap_or(0.) - self.level) * (since * FOLLOW).min(1.);
        if let Some(head) = self.body.head {
            // A mouth is never one shape for long.
            let open = self.level.clamp(0., 1.);
            let [wide, round] = [7.3, 5.1].map(|v: f32| (now * v + v).sin().max(0.) * open * 0.5);
            let now = Now {
                head,
                hands: self.body.hands,
                curls: self.body.curls,
                holds: self.body.holds,
                stance,
                ring,
                mouth: [open, wide, round],
                expression: self.expression.as_deref(),
            };
            self.dressing.step(&now, since)
        }
        self.shown.toggle(now, now < self.until, QUICK, Ease::Out);
        if self.shown.target() == 0. && self.shown.settled(now) {
            self.words = None;
            self.said.clear()
        }
    }
    pub fn call(&mut self, name: &str, muted: bool) {
        self.muted = muted;
        if self.name != name {
            let wide = |v: &str| talk::plain(v, NAME, 1000.).1[0] + 3.;
            let camera = format!("{name}’s camera");
            self.name = name.into();
            self.wide = wide(name);
            self.camera = (wide(&camera), camera)
        }
    }
    /// They look like this.
    pub fn wear(&mut self, gpu: Option<&Arc<Gpu>>, look: &Look, fetch: impl FnOnce() -> Fetch) {
        if self.expression != look.expression {
            self.expression = look.expression.clone()
        }
        if !self.dressing.has(look) {
            self.dressing
                .wear(gpu, &Which::of(look, fetch), &look.worn, self.id.into())
        }
    }
    /// Where their eyes are, from their seat's. In a small avatar they are
    /// lower than those of who wears it.
    pub fn eyes(&self) -> Option<Matrix> {
        let head = self.body.head?;
        Some(self.dressing.figure().map_or(head, |f| f.eyes()))
    }
    /// The top of their head, over their eyes.
    fn top(&self) -> f32 {
        self.dressing.figure().map_or(TOP, |f| f.rig.top)
    }
    #[cfg(test)]
    pub fn said(&self) -> &str {
        &self.said
    }
    /// This is what they have said since they last paused.
    pub fn say(&mut self, now: f32, text: &str) {
        let text = text.trim();
        if text.is_empty() || text == self.said {
            return;
        }
        self.said = text.into();
        self.until = now + STAY + READ * text.chars().count().min(LETTERS) as f32;
        // Its end, from the beginning of a word.
        let start = text.char_indices().rev().nth(LETTERS).map_or(0, |v| v.0);
        let mut rest = &text[start..];
        let next = |v: &str| v.find(' ').map(|i| i + 1);
        if start > 0 {
            rest = &rest[next(rest).unwrap_or(0)..]
        }
        loop {
            let (page, size) = talk::plain(rest, TEXT, WIDEST);
            if size[1] < TEXT * talk::PLAIN * (LINES + 0.5) {
                self.words = Some((page, size));
                return;
            }
            let Some(i) = next(rest) else { return };
            rest = &rest[i..]
        }
    }
}
/// Someone's picture in a circle. The placeholder is a grey Tworpian from the
/// shoulders up.
pub fn face(c: &mut Canvas, [x, y]: [f32; 2], size: f32, picture: Option<&str>) {
    let at = |a: f32, b: f32| [x + a * size, y + b * size];
    let grey = |v: f64| [v, v, v, 1.];
    let r = [x, y, size, size];
    c.fill(r, size / 2., grey(0.24));
    if picture.is_some_and(|path| c.art(r, size / 2., path, 1.)) {
        return;
    }
    // The body ends with the circle.
    c.solid(
        vec![
            Seg::Move(at(0.5, 0.6)),
            Seg::Line(at(0.74, 0.939)),
            Seg::Curve(at(0.6, 1.02), at(0.4, 1.02), at(0.26, 0.939)),
            Seg::Close,
        ],
        grey(0.52),
    );
    let [a, b] = at(0.23, 0.16);
    c.fill([a, b, 0.54 * size, 0.54 * size], 0.27 * size, grey(0.76));
    for eye in [0.355, 0.565] {
        let [a, b] = at(eye, 0.38);
        c.fill([a, b, 0.08 * size, 0.11 * size], 0.04 * size, grey(0.05))
    }
}
/// A ring round a picture, for whoever speaks.
pub fn ring(c: &mut Canvas, [x, y]: [f32; 2], size: f32) {
    let r = [x - 2.5, y - 2.5, size + 5., size + 5.];
    c.outline(r, size / 2. + 2.5, 2., voice::HEARD)
}
/// How large something is made that is read from this far away.
pub fn size(away: f32) -> f32 {
    (away / NEAR).powf(0.85).clamp(*SIZES.start(), *SIZES.end())
}
fn tag(p: &Person, picture: Option<&str>, now: f32) -> Canvas {
    let k = p.speaks.value(now);
    let full = k.clamp(0., 1.);
    let mark = if p.muted { MUTED } else { 0. };
    let left = PICTURE + 12.;
    let most = left + p.wide + 14. + mark.max(VOICE * 1.1);
    let mut c = Canvas::new(most + 2. * SWELL, HEIGHT + 2. * SWELL);
    let wide = left + p.wide + 14. + mark + (VOICE - mark) * k.max(0.);
    let (x, y) = (SWELL + (most - wide) / 2., SWELL);
    let [r, g, b, _] = voice::HEARD;
    if full > 0. {
        let by = SWELL * (0.2 + 0.8 * p.level) * full;
        let r2 = [x - by, y - by, wide + 2. * by, HEIGHT + 2. * by];
        let faint = 0.3 * f64::from(full);
        c.fill(r2, HEIGHT / 2. + by, [r, g, b, faint])
    }
    c.fill([x, y, wide, HEIGHT], HEIGHT / 2., GLASS);
    if full > 0. {
        // It runs out from their picture and over their name.
        let run = HEIGHT + (wide - HEIGHT) * full;
        let seen = f64::from((full * 4.).min(1.));
        c.fill([x, y, run, HEIGHT], HEIGHT / 2., [r, g, b, seen])
    }
    face(&mut c, [x + 4., y + 4.], PICTURE, picture);
    let over = f64::from(full * full);
    let ink = std::array::from_fn(|i| {
        let [bright, dark] = [[1., 1., 1., 0.94][i], [DARK[0], DARK[1], DARK[2], 1.][i]];
        bright + (dark - bright) * over
    });
    let name = [x + left, y, p.wide + 2., HEIGHT];
    c.line(name, &*p.name, NAME, Ink::Color(ink));
    let end = x + wide - 14.;
    if full > 0. {
        for i in 0..BARS {
            let wave = 0.6 + 0.4 * (now * 10. + i as f32 * 1.9).sin();
            let high = 5. + 17. * p.level * wave;
            let at = end - (BARS - i) as f32 * 6. + 3.;
            let bar = [at, y + (HEIGHT - high) / 2., 3., high];
            c.fill(bar, 1.5, [DARK[0], DARK[1], DARK[2], over])
        }
    } else if p.muted {
        let at = [end - MUTED + 6., y, MUTED, HEIGHT];
        c.glyph(Glyph::MicOff, at, 18., Ink::Dim)
    }
    c
}
/// A camera is a circle, under whose it is unless it is our own.
fn camera(whose: Option<&(f32, String)>) -> Canvas {
    let wide = whose.map_or(CIRCLE, |(wide, _)| wide + 28.);
    let high = whose.map_or(0., |_| HEIGHT + UNDER);
    let mut c = Canvas::new(wide, high + CIRCLE);
    if let Some((_, name)) = whose {
        let r = [0., 0., wide, HEIGHT];
        c.fill(r, HEIGHT / 2., GLASS);
        c.text(r, &**name, NAME)
    }
    let circle = [(wide - CIRCLE) / 2., high, CIRCLE, CIRCLE];
    c.fill(circle, CIRCLE / 2., WHITE);
    c
}
/// Over everyone's head and where cameras are, for whoever looks from `d`'s.
pub fn draw(d: &Desktop, out: &mut Vec<Spec>) {
    let m = &d.shell.lobby;
    let own = Pose(lobby::own(d));
    let (up, scale) = (Pose(own.squared()).axis(1), own.scale());
    let viewer = Pose(d.shell.head.unwrap_or_else(|| lobby::own(d))).origin();
    let there = d.shell.theater.amount(d.now);
    for (id, head) in lobby::heads(d) {
        let Some(p) = m.people.iter().find(|p| p.id == id) else {
            continue;
        };
        let middle = Pose(head).origin();
        let away: [f32; 3] = std::array::from_fn(|i| middle[i] - viewer[i]);
        let away = crate::geom::dot(away, away).sqrt();
        let size = size(away);
        let mut hang = |c: Canvas, key: String, high: f32, alpha: f32| {
            let by = p.top() * scale + OVER + high * UNIT * size;
            let at: [f32; 3] = std::array::from_fn(|i| middle[i] + up[i] * by);
            let pose = Pose(Pose::aimed(at, 0., 0.)).facing(viewer, up);
            let mut spec = c.finish(&key, pose, alpha * there);
            spec.scale = size;
            spec.solid = false;
            spec.order = ZOrder::Raised;
            out.push(spec)
        };
        let c = tag(p, m.portrait(id), d.now);
        let high = c.size[1];
        hang(c, format!("tag.{id}"), high / 2., 1.);
        let shown = p.shown.value(d.now).clamp(0., 1.);
        if let Some((page, [w, h])) = p.words.as_ref().filter(|_| shown > 0.) {
            let [side, over] = BESIDE;
            let size = [w + 2. * side, h + 2. * over];
            let mut c = Canvas::new(size[0], size[1]);
            c.fill([0., 0., size[0], size[1]], 18., GLASS);
            // It is read in front of anything.
            c.fill([0., 0., size[0], size[1]], 18., [0., 0., 0., 0.4]);
            c.page([side, over, *w, *h], page, 0.);
            let over = high + size[1] / 2. - 10. * (1. - shown);
            hang(c, format!("said.{id}"), over, shown)
        }
    }
    let theirs = lobby::cameras(d).into_iter().filter_map(|(id, at)| {
        let p = m.people.iter().find(|p| p.id == id)?;
        Some((format!("camera.{id}"), Some(&p.camera), at))
    });
    let own = super::camera::flown(d).map(|at| ("camera.own".into(), None, at));
    for (key, whose, at) in theirs.chain(own) {
        let middle = Pose(at).origin();
        let away: [f32; 3] = std::array::from_fn(|i| middle[i] - viewer[i]);
        let size = size(crate::geom::dot(away, away).sqrt());
        let c = camera(whose);
        // The circle is where the camera is.
        let by = (c.size[1] - CIRCLE) / 2. * UNIT * size;
        let at: [f32; 3] = std::array::from_fn(|i| middle[i] + up[i] * by);
        let pose = Pose(Pose::aimed(at, 0., 0.)).facing(viewer, up);
        let mut spec = c.finish(&key, pose, there);
        spec.scale = size;
        spec.solid = false;
        spec.order = ZOrder::Raised;
        out.push(spec)
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn a_caption_keeps_its_end() {
        let mut p = Person::new(1, Body::default());
        p.say(0., "Hello there");
        let short = p.words.as_ref().unwrap().1;
        assert!(short[0] < 120. && short[1] < TEXT * 2.);
        let long = "and then we went on and on about it ".repeat(20);
        p.say(1., &long);
        let (_, [w, h]) = p.words.as_ref().unwrap();
        assert!(*w <= WIDEST + 1. && *h < TEXT * talk::PLAIN * (LINES + 0.5));
        assert!(*h > TEXT * talk::PLAIN * 1.5);
        // It goes once there was time to read it.
        p.update(
            p.until - 0.1,
            0.01,
            Body::default(),
            (Stance::Shown, false),
            None,
        );
        assert_eq!(p.shown.target(), 1.);
        p.update(
            p.until + 0.1,
            0.01,
            Body::default(),
            (Stance::Shown, false),
            None,
        );
        p.update(
            p.until + 1.,
            0.01,
            Body::default(),
            (Stance::Shown, false),
            None,
        );
        assert!(p.words.is_none());
        // One word that is too long is cut nowhere, and shows nothing wrong.
        p.say(9., &"é".repeat(900));
    }
}
