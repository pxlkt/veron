//! A window into the real world. It is moved, resized and closed like any
//! other, and stands in front of and behind the others by its depth, but it
//! belongs to the room and not to the desktop: Face me, a snap turn and
//! theater leave it where it is, over whatever it was put around, and
//! nothing dims it. From there it always faces the user, wherever they go,
//! so it never looks skewed. What is seen in it comes from the headset's own cameras
//! (`vr::passthrough`).
use super::*;
use crate::{layout, scene};

pub const KEY: &str = "porthole";
pub const PILL: &str = "porthole.pill";
const HANDLE: &str = "porthole.handle";
const TITLE: &str = "Passthrough";
/// It opens this far to the side of the middle and this far away, nearer
/// than windows do.
const SIDE: f32 = 0.5;
const DEPTH: f32 = 1.1;
const SIZE: [f32; 2] = [0.8, 0.5];
/// The least and the most it measures, in meters.
const LIMITS: [f32; 2] = [0.12, 4.];
/// It grows from this much of its size as it opens.
const SMALL: f32 = 0.92;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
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
    /// Where it stands in the room.
    at: Matrix,
    size: [f32; 2],
    show: Tween,
    /// Whether the headset shows the real world in it.
    pub live: bool,
    /// Raw tracking space in the room, which SteamVR moves when it is
    /// recentered.
    floor: Option<Matrix>,
    sizing: Option<Sizing>,
}
impl Default for Porthole {
    fn default() -> Self {
        Self {
            at: layout::around(0., 0., DEPTH),
            size: SIZE,
            show: Tween::default(),
            live: false,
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
            self.at = Pose(floor).then(Pose(self.at).within(was))
        }
    }
    fn scale(&self, now: f32) -> f32 {
        SMALL + (1. - SMALL) * self.show.value(now)
    }
    /// The real world as it stands in the scene.
    pub fn seen(&self, now: f32) -> Option<scene::Porthole> {
        let scale = self.scale(now);
        (self.live && self.showing(now)).then(|| scene::Porthole {
            place: Placement::flat(self.at, self.size.map(|v| v * scale)),
            alpha: self.show.value(now),
        })
    }
    pub fn stand(&mut self, at: Matrix) {
        self.at = at
    }
    pub fn stood(&self) -> Matrix {
        self.at
    }
}
/// Turn it to the user's head where it stands, upright as the desktop is.
pub fn face_user(d: &mut Desktop) {
    let Some(head) = d.shell.head else { return };
    let up = Pose(d.layout.frame()).axis(1);
    let p = &mut d.shell.porthole;
    let (at, eyes) = (Pose(p.at).origin(), Pose(head).origin());
    p.at = facing(p.at, std::array::from_fn(|i| eyes[i] - at[i]), up)
}
/// `at` turned about its origin to look along `toward`, with its top to `up`.
/// Where that leaves no way up it keeps its own.
fn facing(at: Matrix, toward: [f32; 3], up: [f32; 3]) -> Matrix {
    let unit = |v: [f32; 3]| {
        let length = dot(v, v).sqrt();
        (length > 0.05).then(|| v.map(|v| v / length))
    };
    let Some(z) = unit(toward) else { return at };
    let Some(x) = unit(cross(up, z)).or_else(|| unit(cross(Pose(at).axis(1), z))) else {
        return at;
    };
    let (y, o) = (cross(z, x), Pose(at).origin());
    std::array::from_fn(|i| [x[i], y[i], z[i], o[i]])
}
/// Open it beside what is in front of the user, or close it. It keeps its
/// size but not its place, which may be anywhere around them by now.
pub fn toggle(d: &mut Desktop) {
    let at = (d.layout).room(layout::around(SIDE, layout::HOME_RISE, DEPTH));
    let p = &mut d.shell.porthole;
    if p.open() {
        close(d);
        return;
    }
    p.at = at;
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
    let p = &mut d.shell.porthole;
    if let Some((_, start)) = Pose(ray).ray_plane(p.at) {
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
    let p = &mut d.shell.porthole;
    let Some(s) = &p.sizing else { return false };
    if let Some((_, at)) = sample.poses[s.hand].and_then(|ray| Pose(ray).ray_plane(p.at)) {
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
    if !p.open() {
        return;
    }
    let handle = chrome::handle_pose(p.at, p.size);
    let nears = (0..2).any(|hand| {
        (sample.poses[hand].and_then(|ray| chrome::near(handle, ray)))
            .is_some_and(|distance| distance <= reach(clients, hand))
    });
    if nears {
        let corner = Lit::Shell(Btn::Porthole(Part::Corner));
        d.highlights.near.push(corner)
    }
}
/// The window's face, then its pill and its resize handle.
pub fn draw(d: &Desktop) -> Vec<Spec> {
    let (p, now) = (&d.shell.porthole, d.now);
    if !p.showing(now) {
        return vec![];
    }
    let mut out = vec![face(p, now)];
    // Its controls step away in theater and dim like any window's.
    let theater = (1. - d.shell.theater.amount(now) * 2.).max(0.);
    let alpha = p.show.value(now) * theater * d.shell.veil();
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
    let pose = chrome::pill_pose(p.at, p.size);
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
    let pose = chrome::handle_pose(p.at, p.size);
    let size = [chrome::HANDLE; 2];
    control(HANDLE, pose, size, shown, format!("{lights:?}"), draw);
    if p.open() {
        let region = |rect, radius, part| Region {
            rect,
            radius,
            action: Action::Shell(Btn::Porthole(part)),
        };
        out[0].regions = vec![region([0., 0., 1., 1.], 0., Part::Body)];
        if theater == 1. {
            let (rect, radius) = chrome::close_button();
            out[1].regions = vec![
                region([0., 0., 1., 1.], 0.5, Part::Body),
                region(rect, radius, Part::Close),
            ];
            out[2].regions = (chrome::handle_rects())
                .map(|rect| region(rect, 0., Part::Corner))
                .into()
        }
    }
    out
}
/// What can be pointed at where the window is. The scene draws the real
/// world there (`Porthole::seen`); without one, this says why.
fn face(p: &Porthole, now: f32) -> Spec {
    let [w, h] = p.size.map(|v| v / UNIT);
    let mut c = Canvas::new(w, h);
    c.fill([0., 0., w, h], 12., [0.055, 0.047, 0.075, 1.]);
    let y = h / 2. - 24.;
    c.text([0., y, w, 24.], "Steam Link isn’t showing passthrough", 14.);
    c.label(
        [0., y + 26., w, 20.],
        "It needs the Steam Link beta on the headset",
        11.,
        Ink::Dim,
    );
    let mut spec = c.finish(KEY, p.at, p.show.value(now));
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
    fn near(a: Matrix, b: Matrix) -> bool {
        (a.as_flattened().iter().zip(b.as_flattened())).all(|(a, b)| (a - b).abs() < 1e-4)
    }
    /// A hand half a meter in front of the window, pointing at a spot of it.
    fn aim(p: &Porthole, x: f32, y: f32) -> Matrix {
        Pose(p.at).translate_local(x, y, 0.5)
    }
    /// Straight along the window's own normal, from the head at `head`.
    fn looking_from(at: Matrix, head: Matrix) -> Matrix {
        let (mut ray, o) = (at, Pose(head).origin());
        (0..3).for_each(|i| ray[i][3] = o[i]);
        ray
    }
    #[test]
    fn it_faces_the_user_from_anywhere() {
        let at = Pose::aimed([0.5, 1.2, -1.], 0.3, 0.1);
        for eyes in [
            [2., 1.6, -0.5],
            [0.5, 0.2, 0.6],
            [-1., 1.2, -3.],
            [0.5, 0.1, -1.],
        ] {
            let o = Pose(at).origin();
            let toward: [f32; 3] = std::array::from_fn(|i| eyes[i] - o[i]);
            let to = facing(at, toward, [0., 1., 0.]);
            assert_eq!(Pose(to).origin(), o);
            let length = dot(toward, toward).sqrt();
            assert!((dot(Pose(to).axis(2), toward) / length - 1.).abs() < 1e-5);
            // Neither mirrored nor stretched.
            let [x, y, z] = [0, 1, 2].map(|i| Pose(to).axis(i));
            assert!((dot(cross(x, y), z) - 1.).abs() < 1e-5);
        }
        // Face to face with it there is no telling, so it stays.
        assert_eq!(facing(at, [0.; 3], [0., 1., 0.]), at)
    }
    fn frames(r: &mut Registry, router: &mut Router, time: &mut u32, s: &Sample, count: u32) {
        for _ in 0..count {
            *time += 16;
            router.deliver(r, s, *time, [None; 2]);
            update(r, *time);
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
    fn the_desktop_moves_and_it_stays() {
        let (mut r, mut router, mut time) = opened();
        let at = r.desktop.shell.porthole.at;
        // Face me from somewhere else, lying back, and a turn on top.
        let head = Pose::aimed([0.4, 0.9, 0.3], 1.2, -0.7);
        r.desktop.shell.head = Some(head);
        let world = r.desktop.layout.frame();
        click(&mut r, Btn::Recenter);
        frames(&mut r, &mut router, &mut time, &Sample::default(), 60);
        let mut turn = Sample::default();
        turn.scroll[0] = 1.;
        frames(&mut r, &mut router, &mut time, &turn, 60);
        assert!(!near(r.desktop.layout.frame(), world));
        let now = r.desktop.shell.porthole.at;
        assert_eq!(Pose(now).origin(), Pose(at).origin());
        // It has turned to them, from the front and with its top up.
        let (_, [x, y]) = Pose(looking_from(now, head)).ray_plane(now).unwrap();
        assert!(x.abs() < 1e-3 && y.abs() < 1e-3);
        assert!(dot(Pose(now).axis(1), Pose(r.desktop.layout.frame()).axis(1)) > 0.5);
        let at = now;
        // SteamVR measuring the room from elsewhere is not a move either:
        // it is as far from the same real place as before.
        let p = &mut r.desktop.shell.porthole;
        let before = Pose::aimed([0., 1., 0.], 0., 0.);
        let after = Pose::aimed([0.5, 1.1, -0.2], 0.8, 0.);
        p.anchor(Some(before));
        assert_eq!(p.at, at);
        p.anchor(None);
        p.anchor(Some(after));
        assert!(!near(p.at, at));
        assert!(near(Pose(p.at).within(after), Pose(at).within(before)));
    }
    #[test]
    fn it_is_moved_resized_and_closed_like_a_window() {
        let (mut r, mut router, mut time) = opened();
        let p = &r.desktop.shell.porthole;
        let (at, size) = (p.at, p.size);
        // A grip anywhere on it takes it along, unturned.
        let mut s = hand(aim(p, 0.1, 0.1));
        frames(&mut r, &mut router, &mut time, &s, 2);
        s.grips[1] = true;
        frames(&mut r, &mut router, &mut time, &s, 2);
        s.poses[1] = Some(Pose(s.poses[1].unwrap()).translate_local(0.3, 0.1, 0.));
        frames(&mut r, &mut router, &mut time, &s, 2);
        s.grips[1] = false;
        frames(&mut r, &mut router, &mut time, &s, 2);
        let p = &r.desktop.shell.porthole;
        assert!(near(p.at, Pose(at).translate_local(0.3, 0.1, 0.)));
        assert_eq!(p.size, size);
        // Its corner, with the trigger. It grows about its middle.
        let (at, corner) = (p.at, [size[0] / 2. + 0.015, -size[1] / 2. - 0.015]);
        let mut s = hand(aim(p, corner[0], corner[1]));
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
        assert_eq!(p.at, at);
        assert!((p.size[0] - size[0] - 0.2).abs() < 1e-3, "{:?}", p.size);
        assert!((p.size[1] - size[1] - 0.1).abs() < 1e-3, "{:?}", p.size);
        // Let go, it follows no more.
        let grown = p.size;
        s.poses[1] = Some(aim(p, 0., 0.));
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
        let p = &r.desktop.shell.porthole;
        assert!(!near(p.at, at) && p.size == grown);
    }
    #[test]
    fn nothing_dims_it() {
        let (mut r, mut router, mut time) = opened();
        r.desktop.shell.porthole.live = true;
        let before = r.desktop.shell.porthole.seen(r.desktop.now).unwrap();
        assert_eq!(before.alpha, 1.);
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
