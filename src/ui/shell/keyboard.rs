//! Xbox-layout keyboard. The taskbar's opens below it and is attached to
//! it; another, from the radial menu, stands on its own. Keys type into the
//! focused window through the compositor's keyboard.
use super::*;
use crate::layout::Facing;
const ROWS: [&str; 4] = ["1234567890", "qwertyuiop", "asdfghjkl'", "zxcvbnm,.?"];
const SYMBOLS: [&str; 4] = ["!@#$%^&*()", "[]{}<>+=-_", ";:\"'|`~\\/?", "1234567890"];
// Linux evdev key numbers.
pub const BACKSPACE: u16 = 14;
pub const SPACE: u16 = 57;
pub const ENTER: u16 = 28;
pub const SHIFT: u16 = 42;
pub const CTRL: u16 = 29;
pub const LEFT: u16 = 105;
pub const RIGHT: u16 = 106;
const WIDTH: f32 = 660.;
const HEIGHT: f32 = 272.;
const KEY: [f32; 2] = [45.9, 42.];
const KEY_RADIUS: f32 = 10.;
const PITCH: [f32; 2] = [50.9, 47.];
/// Suggestion row above the keys.
const TOP: f32 = 42.;
const SIDE: f32 = 73.;
/// How long a typed key stays lit.
const FLASH: f32 = 0.13;
const TILT_TIME: f32 = 0.55;
/// Docked: flat and forward of the taskbar. Upright: nearer its plane.
const DOCKED: Stance = Stance {
    y: taskbar::Y - 0.23,
    forward: 0.15,
    tilt: 48.,
};
const UPRIGHT: Stance = Stance {
    y: taskbar::Y - 0.285,
    forward: 0.03,
    tilt: 14.,
};
/// How low and how far out the separate keyboard opens.
const HOME: [f32; 2] = [-0.74, 0.45];
/// It rises this far as it opens.
const RISE: f32 = 0.04;
struct Stance {
    y: f32,
    forward: f32,
    tilt: f32,
}
#[derive(Default)]
pub struct State {
    pub shift: bool,
    pub symbols: bool,
    pub upright: bool,
    tilt: Tween,
    /// How far it has made way for the now bar.
    room: Tween,
    pub apart: Apart,
}
/// The surface of the keyboard that stands on its own.
pub const APART: &str = "keyboard.apart";
/// The keyboard that stands on its own, wherever it was put.
#[derive(Default)]
pub struct Apart {
    show: Tween,
    /// Its middle, upright, in the world's frame. The keyboard leans back
    /// from there.
    pub at: Glide,
}
impl Apart {
    pub fn open(&self) -> bool {
        self.show.target() > 0.
    }
}
/// Where the separate keyboard opens in the world's frame, for a user the
/// world faces: low and near, whatever is farther out.
pub fn home() -> Matrix {
    let [y, depth] = HOME;
    stance(0., y, depth, 0.)
}
/// How the separate keyboard lies, docked, from where it stands upright.
pub fn docked() -> Matrix {
    stance(0., 0., 0., DOCKED.tilt)
}
/// Open the separate keyboard in front of the user, whichever way they
/// look, or put it away.
pub fn toggle_apart(d: &mut Desktop) {
    if d.shell.keyboard.apart.open() {
        return put_away(d);
    }
    // As if the world had been brought round to face them.
    let l = &d.layout;
    let to = d.shell.head.and_then(Facing::toward);
    let front = to.map_or_else(|| l.frame(), |to| to.frame());
    let at = Pose(Pose(front).then(home())).within(l.frame());
    let apart = &mut d.shell.keyboard.apart;
    apart.at.snap(at);
    apart.show.toggle(d.now, true, PANEL, Ease::Out)
}
pub fn put_away(d: &mut Desktop) {
    let show = &mut d.shell.keyboard.apart.show;
    show.toggle(d.now, false, PANEL, Ease::Out)
}
impl State {
    /// `below` the now bar, while that shows something.
    pub fn update(&mut self, now: f32, below: bool) {
        self.tilt.toggle(now, self.upright, TILT_TIME, Ease::Out);
        self.room.toggle(now, below, PANEL, Ease::Out)
    }
}
/// The taskbar's keyboard. Below the now bar its top edge is where the bar's
/// first row ends.
pub fn draw(d: &Desktop, a: f32) -> Spec {
    let c = keys(d, None);
    let up = d.shell.keyboard.tilt.value(d.now);
    let mix = |a: f32, b: f32| a + (b - a) * up;
    let tilt = mix(DOCKED.tilt, UPRIGHT.tilt);
    let at = [
        mix(DOCKED.y, UPRIGHT.y),
        taskbar::DEPTH - mix(DOCKED.forward, UPRIGHT.forward),
    ];
    let edge = taskbar::slope(now::END_OF_ROW);
    let (sin, cos) = tilt.to_radians().sin_cos();
    let half = HEIGHT * UNIT / 2.;
    let below = [edge[0] - half * cos, edge[1] - half * sin];
    let room = d.shell.keyboard.room.value(d.now);
    let [y, depth] = std::array::from_fn(|i| at[i] + (below[i] - at[i]) * room);
    let pose = d.shell.anchor(d, y + RISE * (1. - a), depth, tilt);
    c.finish(Panel::Keyboard.key(), pose, a)
}
/// The keyboard on its own, while it is out.
pub fn apart(d: &Desktop) -> Option<Spec> {
    let state = &d.shell.keyboard;
    let a = state.apart.show.value(d.now);
    if a <= 0. {
        return None;
    }
    let tilt = DOCKED.tilt + (UPRIGHT.tilt - DOCKED.tilt) * state.tilt.value(d.now);
    let leaning = stance(0., -RISE * (1. - a), 0., tilt);
    let pose = d.layout.room(Pose(state.apart.at.at(d.now)).then(leaning));
    let mut spec = keys(d, Some(Btn::PutAway)).finish(APART, pose, a);
    // On its way out it is no longer in the way.
    if !state.apart.open() {
        spec.regions.clear();
        spec.solid = false
    }
    Some(spec)
}
/// The keys, with a button that closes them if they have one.
fn keys(d: &Desktop, close: Option<Btn>) -> Canvas {
    let state = &d.shell.keyboard;
    let mut c = Canvas::new(WIDTH, HEIGHT);
    let mut right = 622.;
    if let Some(b) = close {
        // On its own, whatever is not a key is a handle.
        c.hit([0., 0., WIDTH, HEIGHT], 0., Btn::Apart);
        c.button([right, 3., 34., 30.], Glyph::Close, b);
        right -= 40.
    }
    c.button([right, 3., 34., 30.], Glyph::Tilt, Btn::Tilt);
    // The suggestion row is laid out but stays empty until suggestions exist.
    c.glyph(Glyph::Left, [2., 0., 20., 36.], 20., Ink::Dim);
    c.glyph(Glyph::Right, [right - 28., 0., 20., 36.], 20., Ink::Dim);
    for (i, row) in (if state.symbols { SYMBOLS } else { ROWS })
        .iter()
        .enumerate()
    {
        for (j, ch) in row.chars().enumerate() {
            let k = if state.shift {
                ch.to_ascii_uppercase()
            } else {
                ch
            };
            let at = [
                SIDE + 5. + j as f32 * PITCH[0],
                TOP + i as f32 * PITCH[1],
                KEY[0],
                KEY[1],
            ];
            key(&mut c, d, at, Mark::Text(&k.to_string()), Btn::Key(k));
        }
    }
    let right = WIDTH - SIDE;
    let tall = PITCH[1] + KEY[1];
    let row = |i: f32| TOP + i * PITCH[1];
    for (rect, mark, b) in [
        (
            [0., row(0.), SIDE, KEY[1]],
            Mark::Text(if state.symbols { "ABC" } else { "#+=" }),
            Btn::Symbols,
        ),
        (
            [right, row(0.), SIDE, KEY[1]],
            Glyph::Backspace.into(),
            Btn::Code(BACKSPACE),
        ),
        (
            [0., row(1.), SIDE, tall],
            Glyph::Left.into(),
            Btn::Code(LEFT),
        ),
        (
            [right, row(1.), SIDE, tall],
            Glyph::Right.into(),
            Btn::Code(RIGHT),
        ),
        ([0., row(3.), SIDE, tall], Glyph::Shift.into(), Btn::Shift),
        (
            [right, row(3.), SIDE, tall],
            Glyph::Enter.into(),
            Btn::Code(ENTER),
        ),
        (
            [SIDE + 5., row(4.), right - SIDE - 10., KEY[1]],
            Glyph::Space.into(),
            Btn::Code(SPACE),
        ),
    ] {
        key(&mut c, d, rect, mark, b)
    }
    c
}
fn key(c: &mut Canvas, d: &Desktop, r: Rect, mark: Mark, b: Btn) {
    let pressed = d.highlights.pressed_at(Lit::Shell(b));
    let lit =
        pressed.is_some_and(|t| d.now - t < FLASH) || b == Btn::Shift && d.shell.keyboard.shift;
    if b == Btn::Code(ENTER) {
        c.primary(r, mark, b);
        return;
    }
    c.fill(r, KEY_RADIUS, if lit { [1., 1., 1., 0.3] } else { GLASS });
    c.mark(r, mark, 17., Ink::Bright);
    c.hit(r, KEY_RADIUS, b)
}
/// The launcher's search keys: letters only, drawn under its grid.
pub const SEARCH_HEIGHT: f32 = 185.;
pub fn search(c: &mut Canvas, [left, top]: [f32; 2]) {
    for (i, row) in ROWS.iter().enumerate() {
        for (j, k) in row.chars().enumerate() {
            c.button(
                [left + j as f32 * 50., top + i as f32 * 45., 46., 40.],
                &*k.to_string(),
                Btn::Key(k),
            )
        }
    }
    c.button(
        [left + 502., top, 48., 85.],
        Glyph::Backspace,
        Btn::Code(BACKSPACE),
    );
    c.button(
        [left + 502., top + 90., 48., 85.],
        Glyph::Space,
        Btn::Code(SPACE),
    );
}
/// The key that types `ch` on a US layout, and whether it needs shift.
fn code(ch: char) -> Option<(u16, bool)> {
    for (shift, table) in [
        (false, "1234567890-=qwertyuiop[]asdfghjkl;'`\\zxcvbnm,./"),
        (true, "!@#$%^&*()_+QWERTYUIOP{}ASDFGHJKL:\"~|ZXCVBNM<>?"),
    ] {
        if let Some(i) = table.find(ch) {
            let codes = (2..=13).chain(16..=27).chain(30..=41).chain(43..=53);
            return Some((codes.into_iter().nth(i)?, shift));
        }
    }
    None
}
pub fn type_key(r: &mut Registry, b: Btn) {
    let Some((key, shift)) = (match b {
        Btn::Key(c) => code(c),
        Btn::Code(k) => Some((k, false)),
        _ => None,
    }) else {
        return;
    };
    r.desktop.shell.keyboard.shift = false;
    tap(r, key, shift.then_some(SHIFT))
}
/// Type a character of text, if the layout has a key for it, or into the
/// lobby's menu while that asks for something.
pub fn type_char(r: &mut Registry, ch: char) {
    let lobby = &mut r.desktop.shell.multiplayer;
    if lobby.field.is_some() {
        return match ch {
            ' ' => lobby.key(Btn::Code(SPACE)),
            _ => lobby.key(Btn::Key(ch)),
        };
    }
    let key = if ch == ' ' {
        Some((SPACE, false))
    } else {
        code(ch)
    };
    if let Some((key, shift)) = key {
        tap(r, key, shift.then_some(SHIFT))
    }
}
/// Press and let go of `key`, with the key `held` down around it.
pub fn tap(r: &mut Registry, key: u16, held: Option<u16>) {
    let time = (r.desktop.now * 1000.) as u32;
    let down = held.into_iter().chain([key]).map(|k| (k, true));
    let up = [key].into_iter().chain(held).map(|k| (k, false));
    for (k, down) in down.chain(up) {
        r.command(Command::Key(k, down, time))
    }
}
#[test]
fn keymap() {
    assert_eq!(code('A'), Some((30, true)));
    assert_eq!(code('?'), Some((53, true)));
    assert_eq!(code('\''), Some((40, false)))
}
