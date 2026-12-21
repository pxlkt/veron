//! A window into the real world. What is seen in it comes from the headset's
//! own cameras (`vr::passthrough`), which show the room where it really is
//! whatever the window does: the window is only the hole. So the hole is a
//! thing of the room too. It stands still there, rigid, and nothing but a
//! hand moves it: not the head, a snap turn, theater or the desktop coming
//! round, and nothing dims it. A hole that moved by itself would slide over
//! a picture that does not.
//!
//! It is carried, resized and closed like any other window, and turns to
//! face the user on the way round them as those do (`hold`), at the distance
//! it has until the stick pushes it behind the windows or pulls it in front.
//! Face me says where the user is now, and turns it to them where it stands.
//!
//! It is all there or not there. Steam Link sees through pure green alone,
//! so it opens and closes as an iris and never fades.
use super::*;
use crate::{layout, scene};

pub const KEY: &str = "porthole";
pub const PILL: &str = "porthole.pill";
const HANDLE: &str = "porthole.handle";
const TITLE: &str = "Passthrough";
const MISSING: &str = "Steam Link isn’t showing passthrough";
const NEEDS: &str = "It needs the Steam Link beta on the headset";
/// The headset gets this long to say that it shows the real world.
const PATIENCE: f32 = 3.;
const MISSING_ID: u64 = 1 << 42;
/// It opens this far to the side of the middle and this far away, nearer
/// than windows do.
const SIDE: f32 = 0.5;
const DEPTH: f32 = 1.1;
const SIZE: [f32; 2] = [0.8, 0.5];
/// The least and the most it measures, in meters.
const LIMITS: [f32; 2] = [0.12, 4.];
/// What is seen of it as it opens is never smaller than this share of it.
const SMALL: f32 = 0.01;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[cfg_attr(test, derive(serde::Serialize))]
pub enum Part {
    /// Anywhere on the window or its pill, to hold it by.
    Body,
    Close,
    Corner,
}
/// The corner in the hand: where the laser met the window's plane, and the
/// window's size then.
struct Sizing {
    hand: usize,
    start: [f64; 2],
    size: [f32; 2],
}
pub struct Porthole {
    /// Where it stands in the room. It glides only to turn to the user,
    /// let go of or for Face me.
    at: Glide,
    size: [f32; 2],
    show: Tween,
    /// Whether the headset shows the real world, in it and as the
    /// environment.
    pub live: bool,
    /// Since when the environment is the real world without the headset
    /// showing it, until the user has been told.
    blind: Option<f32>,
    /// Raw tracking space in the room, which SteamVR moves when it is
    /// recentered.
    floor: Option<Matrix>,
    sizing: Option<Sizing>,
}
impl Default for Porthole {
    fn default() -> Self {
        Self {
            at: Glide::at_rest(layout::around(0., 0., DEPTH)),
            size: SIZE,
            show: Tween::default(),
            live: false,
            blind: None,
            floor: None,
            sizing: None,
        }
    }
}
impl Porthole {
    pub fn open(&self) -> bool {
        self.show.target() > 0.
    }
    /// Whether any of it is to be seen.
    pub fn showing(&self, now: f32) -> bool {
        self.show.value(now) > 0.
    }
    /// The room is measured from elsewhere now: stay in the same real place.
    pub fn anchor(&mut self, floor: Option<Matrix>) {
        let Some(floor) = floor else { return };
        if let Some(was) = self.floor.replace(floor)
            && was != floor
        {
            self.at.map(|at| Pose(floor).then(Pose(at).within(was)))
        }
    }
    /// How much of its size is open: an iris, about its middle.
    fn scale(&self, now: f32) -> f32 {
        self.show.value(now).max(SMALL)
    }
    /// The real world as it stands in the scene.
    pub fn seen(&self, now: f32) -> Option<scene::Porthole> {
        let scale = self.scale(now);
        (self.live && self.showing(now)).then(|| scene::Porthole {
            place: Placement::flat(self.at.at(now), self.size.map(|v| v * scale)),
        })
    }
    /// A hand puts it there, or lets it go there in `time`.
    pub fn stand(&mut self, now: f32, at: Matrix, time: f32) {
        self.at.set(now, at, time, Ease::Out)
    }
    pub fn stood(&self, now: f32) -> Matrix {
        self.at.at(now)
    }
}
/// Face me: the user says where they are now, and the world is coming
/// round to stand as `to`. It turns to them where it stands, upright as
/// that world.
pub fn face(d: &mut Desktop, to: layout::Facing) {
    let (now, p) = (d.now, &mut d.shell.porthole);
    let Some(head) = d.shell.head.filter(|_| p.open()) else {
        return;
    };
    let up = Pose(to.frame()).axis(1);
    let at = Pose(p.at.target()).facing(Pose(head).origin(), up);
    p.at.set(now, at, PANEL, Ease::InOut)
}
/// Open it beside what is in front of the user, facing them, or close it.
/// It keeps its size but not its place, which may be anywhere around them
/// by now.
pub fn toggle(d: &mut Desktop) {
    let at = (d.layout).room(layout::around(SIDE, layout::HOME_RISE, DEPTH));
    let user = d.layout.user();
    let at = Pose(at).facing(user.eyes, user.up);
    let p = &mut d.shell.porthole;
    if p.open() {
        close(d);
        return;
    }
    p.at.snap(at);
    p.show.toggle(d.now, true, QUICK, Ease::Out);
    d.cues.push((Cue::Open, 1, at))
}
pub fn close(d: &mut Desktop) {
    let p = &mut d.shell.porthole;
    p.sizing = None;
    p.show.toggle(d.now, false, QUICK, Ease::Out)
}
/// Take the corner where `ray` meets the window's plane.
pub fn resize(d: &mut Desktop, hand: usize, ray: Matrix) {
    let (now, p) = (d.now, &mut d.shell.porthole);
    if let Some((_, start)) = Pose(ray).ray_plane(p.at.at(now)) {
        p.sizing = Some(Sizing {
            hand,
            start,
            size: p.size,
        })
    }
}
/// The held corner follows its laser until the trigger lets go: the window
/// grows about its middle. Returns whether it is held.
pub fn sizing(d: &mut Desktop, sample: &Sample) -> bool {
    let (plane, p) = (d.shell.porthole.at.at(d.now), &mut d.shell.porthole);
    let Some(s) = &p.sizing else { return false };
    if let Some((_, at)) = sample.poses[s.hand].and_then(|ray| Pose(ray).ray_plane(plane)) {
        // The corner is right of the middle and below it.
        let by = [at[0] - s.start[0], at[1] - s.start[1]];
        p.size =
            std::array::from_fn(|i| (s.size[i] + 2. * by[i] as f32).clamp(LIMITS[0], LIMITS[1]))
    }
    if sample.buttons[0] {
        d.highlights.held = Some(Lit::Shell(Btn::Porthole(Part::Corner)))
    } else {
        p.sizing = None
    }
    true
}
/// The corner's handle comes in as either laser nears it.
pub fn near(d: &mut Desktop, sample: &Sample, clients: [Option<Client>; 2]) {
    let p = &d.shell.porthole;
    if !p.open() || d.shell.theater.watching() {
        return;
    }
    let handle = chrome::handle_pose(p.at.at(d.now), p.size);
    let nears = (0..2).any(|hand| {
        (sample.poses[hand].and_then(|ray| chrome::near(handle, ray)))
            .is_some_and(|distance| distance <= reach(clients, hand))
    });
    if nears {
        let corner = Lit::Shell(Btn::Porthole(Part::Corner));
        d.highlights.near.push(corner)
    }
}
/// Tell the user when the environment they picked is one the headset does not
/// show, once it has had the time to say otherwise.
pub fn update(d: &mut Desktop) {
    let (now, s) = (d.now, &mut d.shell);
    let p = &mut s.porthole;
    if s.environment != Environment::Passthrough || p.live {
        p.blind = None;
        return;
    }
    let since = *p.blind.get_or_insert(now);
    if now - since < PATIENCE {
        return;
    }
    // Told once for each time it is picked.
    p.blind = Some(f32::INFINITY);
    let notice = services::Notice {
        id: MISSING_ID,
        icon: "camera-video".into(),
        message: MISSING.into(),
        note: NEEDS.into(),
        ..Default::default()
    };
    s.notifications.push(notice, now, s.control.dnd)
}
/// The window's face, then its pill and its resize handle.
pub fn draw(d: &Desktop) -> Vec<Spec> {
    let (p, now) = (&d.shell.porthole, d.now);
    if !p.showing(now) {
        return vec![];
    }
    let at = p.at.at(now);
    let mut out = vec![pane(p, now)];
    // The hole stays in theater. Its controls dim like any window's, and
    // there come and go with the taskbar.
    let bar = d.shell.bar.show.value(now).clamp(0., 1.);
    let alpha = p.show.value(now) * d.shell.veil() * bar;
    let lit = |part| {
        let amount = d.highlights.amount(Lit::Shell(Btn::Porthole(part)), now);
        chrome::step(amount)
    };
    let mut control = |key: &str, pose, size, alpha, revision, draw| {
        out.push(Spec {
            material: Material::Plain,
            key: key.into(),
            owner: None,
            pose,
            size,
            scale: 1.,
            order: ZOrder::Chrome,
            alpha,
            regions: vec![],
            solid: false,
            revision: Some(revision),
            draw,
        })
    };
    let close = lit(Part::Close);
    let size = chrome::pill_size(p.size[0]);
    let pose = chrome::pill_pose(at, p.size);
    let draw: Draw = Box::new(move |t, _| t.upload(&chrome::lone_pill(t.size, TITLE, close)?));
    control(PILL, pose, size, alpha, format!("{close}"), draw);
    let corner = Lit::Shell(Btn::Porthole(Part::Corner));
    let lights = chrome::Lights::Handle {
        lit: lit(Part::Corner),
        held: chrome::step(d.highlights.held(corner, now)),
    };
    let draw: Draw = Box::new(move |t, _| {
        let label = Default::default();
        t.upload(&chrome::raster(
            chrome::Kind::Handle,
            false,
            t.size,
            &label,
            lights,
        )?)
    });
    let shown = alpha * d.highlights.shown(corner, now);
    let pose = chrome::handle_pose(at, p.size);
    let size = [chrome::HANDLE; 2];
    control(HANDLE, pose, size, shown, format!("{lights:?}"), draw);
    if d.shell.theater.watching() {
        out[0].solid = false
    } else if p.open() {
        let region = |rect, radius, part| Region {
            rect,
            radius,
            action: Action::Shell(Btn::Porthole(part)),
        };
        out[0].regions = vec![region([0., 0., 1., 1.], 0., Part::Body)];
        let (rect, radius) = chrome::close_button();
        out[1].regions = vec![
            region([0., 0., 1., 1.], 0.5, Part::Body),
            region(rect, radius, Part::Close),
        ];
        out[2].regions = (chrome::handle_rects())
            .map(|rect| region(rect, 0., Part::Corner))
            .into()
    }
    out
}
/// What can be pointed at where the window is. The scene draws the real
/// world there (`Porthole::seen`); without one, this says why.
fn pane(p: &Porthole, now: f32) -> Spec {
    let [w, h] = p.size.map(|v| v / UNIT);
    let mut c = Canvas::new(w, h);
    c.fill([0., 0., w, h], 12., [0.055, 0.047, 0.075, 1.]);
    let y = h / 2. - 24.;
    c.text([0., y, w, 24.], MISSING, 14.);
    c.label([0., y + 26., w, 20.], NEEDS, 11., Ink::Dim);
    let mut spec = c.finish(KEY, p.at.at(now), p.show.value(now));
    (spec.material, spec.order) = (Material::Plain, ZOrder::Window);
    spec.scale = p.scale(now);
    if p.live {
        spec.alpha = 0.;
        spec.revision = Some("the real world".into());
        spec.draw = Box::new(|_, _| Ok(()))
    }
    spec
}
#[cfg(test)]
mod tests {
    use super::*;
    use crate::geom::CENTER;
    fn near(a: Matrix, b: Matrix) -> bool {
        (a.as_flattened().iter().zip(b.as_flattened())).all(|(a, b)| (a - b).abs() < 1e-4)
    }
    fn stood(r: &Registry) -> Matrix {
        r.desktop.shell.porthole.stood(r.desktop.now)
    }
    /// A hand half a meter in front of the window, pointing at a spot of it.
    fn aim(r: &Registry, x: f32, y: f32) -> Matrix {
        Pose(stood(r)).translate_local(x, y, 0.5)
    }
    /// A laser or a line of sight from `from` through `to`.
    fn toward(from: [f32; 3], to: [f32; 3]) -> Matrix {
        let d: [f32; 3] = std::array::from_fn(|i| to[i] - from[i]);
        let rise = (d[1] / dot(d, d).sqrt()).asin();
        Pose::aimed(from, d[0].atan2(-d[2]), rise)
    }
    fn apart(a: [f32; 3], b: [f32; 3]) -> f32 {
        let d: [f32; 3] = std::array::from_fn(|i| a[i] - b[i]);
        dot(d, d).sqrt()
    }
    /// How far it is from facing `eyes`, as an angle.
    fn askew(at: Matrix, eyes: [f32; 3]) -> f32 {
        let o = Pose(at).origin();
        let to: [f32; 3] = std::array::from_fn(|i| eyes[i] - o[i]);
        (dot(Pose(at).axis(2), to) / dot(to, to).sqrt())
            .clamp(-1., 1.)
            .acos()
    }
    fn frames(r: &mut Registry, router: &mut Router, time: &mut u32, s: &Sample, count: u32) {
        for _ in 0..count {
            *time += 16;
            router.deliver(r, s, *time, [None; 2]);
            super::super::update(r, *time);
            crate::ui::prepare(r)
        }
    }
    fn hand(ray: Matrix) -> Sample {
        let mut s = Sample::default();
        s.poses[1] = Some(ray);
        s
    }
    fn opened() -> (Registry, Router, u32) {
        let (mut r, mut router, mut time) = (Registry::default(), Router::default(), 0);
        frames(&mut r, &mut router, &mut time, &Sample::default(), 1);
        click(&mut r, Btn::Passthrough);
        frames(&mut r, &mut router, &mut time, &Sample::default(), 30);
        assert!(r.desktop.shell.porthole.open());
        (r, router, time)
    }
    #[test]
    fn an_environment_the_headset_does_not_show_is_told_once() {
        let (mut r, mut router, mut time) = (Registry::default(), Router::default(), 0);
        let said = |r: &Registry| r.desktop.shell.notifications.items().len();
        let mut go = |r: &mut Registry, count| {
            frames(r, &mut router, &mut time, &Sample::default(), count);
        };
        click(&mut r, Btn::Desktop(Environment::Passthrough));
        go(&mut r, 100);
        assert_eq!(said(&r), 0, "it may still say so");
        go(&mut r, 400);
        assert_eq!(said(&r), 1);
        r.desktop.shell.porthole.live = true;
        go(&mut r, 400);
        assert_eq!(said(&r), 1)
    }
    #[test]
    fn nothing_but_a_hand_moves_it() {
        let (mut r, mut router, mut time) = opened();
        r.desktop.shell.porthole.live = true;
        let at = stood(&r);
        let seen = r.desktop.shell.porthole.seen(r.desktop.now);
        // The head goes anywhere: up close, past it, down on a pillow.
        for head in [
            Pose::aimed([0.4, 0.9, 0.3], 1.2, -0.7),
            Pose(at).translate_local(0.3, 0.1, 0.25),
            Pose(at).translate_local(-0.2, 0., -0.4),
            Pose::aimed([-0.5, 0.3, 0.8], -0.4, 1.3),
        ] {
            r.desktop.shell.head = Some(head);
            frames(&mut r, &mut router, &mut time, &Sample::default(), 5);
            assert_eq!(stood(&r), at);
        }
        // A snap turn, and theater.
        let world = r.desktop.layout.frame();
        let mut turn = Sample::default();
        turn.scroll[0] = 1.;
        frames(&mut r, &mut router, &mut time, &turn, 60);
        assert!(!near(r.desktop.layout.frame(), world));
        r.desktop.shell.theater.begin(r.desktop.now, 1);
        frames(&mut r, &mut router, &mut time, &Sample::default(), 200);
        assert_eq!(stood(&r), at);
        assert_eq!(r.desktop.shell.porthole.seen(r.desktop.now), seen);
        // SteamVR measuring the room from elsewhere is not a move either:
        // it is as far from the same real place as before.
        let p = &mut r.desktop.shell.porthole;
        let before = Pose::aimed([0., 1., 0.], 0., 0.);
        let after = Pose::aimed([0.5, 1.1, -0.2], 0.8, 0.);
        p.anchor(Some(before));
        assert_eq!(stood(&r), at);
        let p = &mut r.desktop.shell.porthole;
        p.anchor(None);
        p.anchor(Some(after));
        assert!(!near(stood(&r), at));
        assert!(near(Pose(stood(&r)).within(after), Pose(at).within(before)));
    }
    #[test]
    fn it_opens_facing_the_user_and_face_me_turns_it_where_it_stands() {
        let (mut r, mut router, mut time) = (Registry::default(), Router::default(), 0);
        // They sit a little off where the desktop takes them to be.
        let eyes = [CENTER[0] + 0.3, CENTER[1] - 0.1, CENTER[2] + 0.2];
        r.desktop.shell.head = Some(Pose::aimed(eyes, 0., 0.));
        frames(&mut r, &mut router, &mut time, &Sample::default(), 1);
        click(&mut r, Btn::Passthrough);
        frames(&mut r, &mut router, &mut time, &Sample::default(), 30);
        let at = stood(&r);
        assert!(askew(at, eyes) < 1e-3);
        // Then lie back somewhere else, and say so.
        let head = Pose::aimed([0.4, 0.9, 0.3], 0.3, 1.1);
        let eyes = Pose(head).origin();
        r.desktop.shell.head = Some(head);
        frames(&mut r, &mut router, &mut time, &Sample::default(), 5);
        assert!(askew(stood(&r), eyes) > 0.3);
        click(&mut r, Btn::Recenter);
        let mut last = stood(&r);
        for _ in 0..60 {
            frames(&mut r, &mut router, &mut time, &Sample::default(), 1);
            let now = stood(&r);
            assert!(apart(Pose(now).origin(), Pose(at).origin()) < 1e-5);
            assert!(Pose(last).turn_to(now).1 < 0.1, "it jumped");
            last = now
        }
        assert!(askew(last, eyes) < 1e-3);
        // Level across for the world as it leans now.
        let up = Pose(r.desktop.layout.frame()).axis(1);
        assert!(dot(Pose(last).axis(0), up).abs() < 1e-3 && dot(Pose(last).axis(1), up) > 0.);
        // And then it is still again.
        r.desktop.shell.head = Some(Pose::aimed([0., 1.4, 0.5], 0., 0.));
        frames(&mut r, &mut router, &mut time, &Sample::default(), 5);
        assert_eq!(stood(&r), last);
    }
    #[test]
    fn it_is_carried_above_beside_in_front_of_and_behind_windows() {
        let (mut r, mut router, mut time) = opened();
        let eyes = CENTER;
        r.desktop.shell.head = Some(Pose::aimed(eyes, 0., 0.));
        // A window where windows open, and a hand held low.
        let l = &r.desktop.layout;
        let window = l.room(layout::around(0., layout::HOME_RISE, layout::HOME));
        let size = [1.2, 0.75];
        let from = [eyes[0] + 0.2, eyes[1] - 0.35, eyes[2] - 0.15];
        // Where the user sees its middle on the window's plane, and how far
        // in front of the plane it is along that line of sight.
        let sight = |r: &Registry| {
            let middle = Pose(stood(r)).origin();
            let (far, on) = (Pose(toward(eyes, middle)).ray_plane(window)).unwrap();
            // Up the window, as it is to the right.
            ([on[0] as f32, -on[1] as f32], far - apart(eyes, middle))
        };
        // Grip its middle, and point the laser through `to`. The stick
        // pushes it away meanwhile, or pulls it nearer.
        let mut carry = |r: &mut Registry, to: [f32; 3], stick: f32| {
            let middle = Pose(stood(r)).origin();
            let mut s = hand(toward(from, middle));
            frames(r, &mut router, &mut time, &s, 2);
            s.grips[1] = true;
            frames(r, &mut router, &mut time, &s, 2);
            assert!(r.desktop.shell.grab.is_some());
            s.scroll[1] = stick;
            let mut last = stood(r);
            for i in 1..=60 {
                let t = i as f32 / 60.;
                let through = std::array::from_fn(|k| middle[k] + (to[k] - middle[k]) * t);
                s.poses[1] = Some(toward(from, through));
                frames(r, &mut router, &mut time, &s, 1);
                let now = stood(r);
                assert!(apart(Pose(now).origin(), Pose(last).origin()) < 0.08);
                assert!(Pose(last).turn_to(now).1 < 0.08, "a twist");
                last = now
            }
            s.grips[1] = false;
            s.scroll[1] = 0.;
            frames(r, &mut router, &mut time, &s, 30);
            assert!(r.desktop.shell.grab.is_none());
            // Let go, it is left where it was put, facing the user.
            let at = stood(r);
            assert!(apart(Pose(at).origin(), Pose(last).origin()) < 0.01);
            assert!(askew(at, eyes) < 2e-3, "{}", askew(at, eyes));
        };
        let spot = |x: f32, y: f32| Pose(Pose(window).translate_local(x, y, 0.4)).origin();
        // Above the window, clear of its top, and in front of it.
        carry(&mut r, spot(0., size[1] / 2. + 0.45), 0.);
        let (on, front) = sight(&r);
        assert!(
            on[1] > size[1] / 2. + SIZE[1] / 2. && on[0].abs() < 0.3,
            "{on:?}"
        );
        assert!(front > 0.1, "{front}");
        // Round to its left side.
        carry(&mut r, spot(-size[0] / 2. - 0.6, 0.), 0.);
        let (on, front) = sight(&r);
        assert!(
            on[0] < -size[0] / 2. - SIZE[0] / 2. && on[1].abs() < 0.3,
            "{on:?}"
        );
        assert!(front > 0.1, "{front}");
        // Over the window itself, in front of it.
        carry(&mut r, spot(0.1, 0.), 0.);
        let (on, front) = sight(&r);
        assert!(
            on[0].abs() < 0.3 && on[1].abs() < 0.3 && front > 0.1,
            "{on:?} {front}"
        );
        // The stick pushes it through the window to behind it, and pulls
        // it back in front.
        carry(&mut r, spot(0.1, 0.), -1.);
        let (on, front) = sight(&r);
        assert!(
            on[0].abs() < 0.3 && on[1].abs() < 0.3 && front < -0.2,
            "{on:?} {front}"
        );
        carry(&mut r, spot(0.1, 0.), 1.);
        assert!(sight(&r).1 > 0.2);
    }
    #[test]
    fn it_is_moved_resized_and_closed_like_a_window() {
        let (mut r, mut router, mut time) = opened();
        let (at, size) = (stood(&r), r.desktop.shell.porthole.size);
        // A grip anywhere on it takes it along.
        let mut s = hand(aim(&r, 0.1, 0.1));
        frames(&mut r, &mut router, &mut time, &s, 2);
        s.grips[1] = true;
        frames(&mut r, &mut router, &mut time, &s, 2);
        s.poses[1] = Some(Pose(s.poses[1].unwrap()).translate_local(0.3, 0.1, 0.));
        frames(&mut r, &mut router, &mut time, &s, 40);
        s.grips[1] = false;
        frames(&mut r, &mut router, &mut time, &s, 30);
        let to = Pose(Pose(at).translate_local(0.3, 0.1, 0.)).origin();
        assert!(apart(Pose(stood(&r)).origin(), to) < 0.06);
        assert_eq!(r.desktop.shell.porthole.size, size);
        // Its corner, with the trigger. It grows about its middle.
        let (at, corner) = (stood(&r), [size[0] / 2. + 0.015, -size[1] / 2. - 0.015]);
        let mut s = hand(aim(&r, corner[0], corner[1]));
        frames(&mut r, &mut router, &mut time, &s, 20);
        let shown = |r: &Registry| {
            let handle = r.desktop.frame.iter().find(|p| p.key == HANDLE);
            handle.unwrap().alpha
        };
        assert_eq!(shown(&r), 1.);
        s.buttons[0] = true;
        frames(&mut r, &mut router, &mut time, &s, 2);
        s.poses[1] = Some(Pose(s.poses[1].unwrap()).translate_local(0.1, -0.05, 0.));
        frames(&mut r, &mut router, &mut time, &s, 2);
        s.buttons[0] = false;
        frames(&mut r, &mut router, &mut time, &s, 2);
        let p = &r.desktop.shell.porthole;
        assert_eq!(stood(&r), at);
        assert!((p.size[0] - size[0] - 0.2).abs() < 1e-3, "{:?}", p.size);
        assert!((p.size[1] - size[1] - 0.1).abs() < 1e-3, "{:?}", p.size);
        // Let go, it follows no more.
        let grown = p.size;
        s.poses[1] = Some(aim(&r, 0., 0.));
        frames(&mut r, &mut router, &mut time, &s, 30);
        assert_eq!(r.desktop.shell.porthole.size, grown);
        assert_eq!(shown(&r), 0.);
        // The button on its pill closes it, and it comes back in front.
        let pill = r.desktop.frame.iter().find(|p| p.key == PILL).unwrap();
        let [x, y, w, h] = chrome::close_button().0;
        let on = [
            (x + w / 2. - 0.5) * pill.size[0],
            (0.5 - y - h / 2.) * pill.size[1],
        ];
        let mut s = hand(Pose(pill.pose).translate_local(on[0], on[1], 0.5));
        s.buttons[0] = true;
        frames(&mut r, &mut router, &mut time, &s, 30);
        assert!(!r.desktop.shell.porthole.showing(r.desktop.now));
        assert!(!r.desktop.frame.iter().any(|p| p.key.starts_with(KEY)));
        click(&mut r, Btn::Passthrough);
        assert!(!near(stood(&r), at) && r.desktop.shell.porthole.size == grown);
    }
    /// Steam Link sees through pure green and nothing less, so the hole is
    /// never half there: it grows from its middle and shrinks back to it.
    #[test]
    fn it_opens_and_closes_as_an_iris() {
        let (mut r, mut router, mut time) = (Registry::default(), Router::default(), 0);
        r.desktop.shell.porthole.live = true;
        frames(&mut r, &mut router, &mut time, &Sample::default(), 1);
        let widths = |r: &mut Registry, router: &mut Router, time: &mut u32| -> Vec<f32> {
            click(r, Btn::Passthrough);
            (0..30)
                .map(|_| {
                    frames(r, router, time, &Sample::default(), 1);
                    let (p, now) = (&r.desktop.shell.porthole, r.desktop.now);
                    let seen = p.seen(now).map(|s| s.place);
                    assert!(seen.is_none_or(|s| s.pose == p.stood(now) && s.curve == 0.));
                    // What is pointed at is what is seen.
                    let pane = r.desktop.frame.iter().find(|s| s.key == KEY);
                    let pointed = pane.map(|s| s.size[0] * s.scale);
                    let width = seen.map(|s| s.size[0]);
                    assert!(pointed.zip(width).is_none_or(|(a, b)| (a - b).abs() < 1e-3));
                    width.unwrap_or(0.)
                })
                .collect()
        };
        let opening = widths(&mut r, &mut router, &mut time);
        assert!(
            opening.is_sorted() && opening[0] < 0.3 * SIZE[0],
            "{opening:?}"
        );
        assert_eq!(opening[29], SIZE[0]);
        let closing = widths(&mut r, &mut router, &mut time);
        assert!(closing.iter().rev().is_sorted() && closing[0] > 0.5 * SIZE[0]);
        assert_eq!(closing[29], 0.);
    }
    #[test]
    fn in_theater_its_controls_come_and_go_with_the_taskbar() {
        let (mut r, mut router, mut time) = opened();
        r.desktop.shell.porthole.live = true;
        r.desktop.shell.theater.begin(r.desktop.now, 1);
        frames(&mut r, &mut router, &mut time, &Sample::default(), 200);
        // Only the hole is left, and a laser goes through it.
        let drawn = draw(&r.desktop);
        assert!(drawn[1..].iter().all(|s| s.alpha == 0.));
        assert!(crate::ui::touch(&drawn, aim(&r, 0.1, 0.1)).is_none());
        assert!(r.desktop.shell.porthole.seen(r.desktop.now).is_some());
        r.desktop.shell.theater.menu = true;
        frames(&mut r, &mut router, &mut time, &Sample::default(), 200);
        let drawn = draw(&r.desktop);
        assert!(drawn[1].alpha > 0.99);
        assert!(drawn[1..].iter().all(|s| !s.regions.is_empty()));
        // The button on its pill, pressed with the laser.
        let (rect, _) = chrome::close_button();
        let pill = &drawn[1];
        let at = Pose(pill.pose).translate_local(
            (rect[0] + rect[2] / 2. - 0.5) * pill.size[0],
            (0.5 - rect[1] - rect[3] / 2.) * pill.size[1],
            0.5,
        );
        for down in [false, true, false] {
            let mut s = hand(at);
            s.buttons[0] = down;
            frames(&mut r, &mut router, &mut time, &s, 2)
        }
        assert!(!r.desktop.shell.porthole.open())
    }
    #[test]
    fn nothing_dims_it() {
        let (mut r, mut router, mut time) = opened();
        r.desktop.shell.porthole.live = true;
        let before = r.desktop.shell.porthole.seen(r.desktop.now).unwrap();
        for _ in 0..5 {
            click(&mut r, Btn::Brightness(-1))
        }
        click(&mut r, Btn::Open(Panel::Launcher));
        r.desktop.shell.theater.begin(r.desktop.now, 1);
        frames(&mut r, &mut router, &mut time, &Sample::default(), 200);
        assert!(r.desktop.shell.shade < 0.5 && r.desktop.shell.veil() < 0.5);
        assert_eq!(r.desktop.shell.porthole.seen(r.desktop.now), Some(before));
    }
}
