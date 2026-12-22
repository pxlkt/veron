//! The taskbar: a bar that leans back, a little below everything until it
//! is moved. Its panels are attached to it and go where it goes.
use super::*;
pub const KEY: &str = "taskbar";
pub const DEPTH: f32 = TASKBAR_DEPTH;
const TILT: f32 = 34.;
/// Center of the bar relative to the center point.
pub const Y: f32 = -0.83;
pub const HEIGHT: f32 = 64.;
/// Top edge, for panels that stand above it.
pub const TOP: f32 = Y + HEIGHT * UNIT / 2.;
/// It slides down this far while hidden in theater.
const SLIDE: f32 = 0.075;
const SLOT: Rect = [0., 6., 52., 52.];
/// The launcher's square and the bar both round their corners this much.
const RADIUS: f32 = 22.;
/// Lit slots, the clock and their hover share this corner.
const SLOT_RADIUS: f32 = 16.;
/// App icons start here, one every `PITCH`, and the tools follow them.
const ICONS: f32 = 82.;
pub const PITCH: f32 = 56.;
pub const ICON: f32 = 38.;
/// Without any, this is said there instead.
const HINT: &str = "Open apps or drag them here to pin them";
const HINT_WIDE: f32 = 262.;
const TOOLS_GAP: f32 = 50.;
const TOOLS: f32 = 296.;
/// A carried icon counts as over the bar within this many bar heights.
const DROP_REACH: f32 = 0.75;
#[derive(Default)]
pub struct State {
    pub show: Tween,
    /// Room made for the theater button while in theater.
    pub theater: Tween,
}
/// What a click on an app's icon does.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Press {
    /// Not open: launch it.
    Launch,
    /// Open but not focused, or minimized: bring its windows back and
    /// focus the first of these.
    Show(Vec<Id>),
    /// One of its windows has focus: minimize them all.
    Minimize(Vec<Id>),
}
impl Press {
    pub fn of(
        entry: &pins::Entry,
        focused: Option<Id>,
        minimized: impl Fn(Id) -> bool,
    ) -> Option<Self> {
        let windows = &entry.windows;
        if windows.is_empty() {
            return entry.app.then_some(Self::Launch);
        }
        if focused.is_some_and(|id| windows.contains(&id) && !minimized(id)) {
            return Some(Self::Minimize(windows.clone()));
        }
        // The window to focus: the one with focus, else one coming back,
        // else the first.
        let first = (focused.filter(|id| windows.contains(id)))
            .or_else(|| windows.iter().copied().find(|id| minimized(*id)))
            .unwrap_or(windows[0]);
        let mut order = vec![first];
        order.extend(windows.iter().filter(|id| **id != first));
        Some(Self::Show(order))
    }
}
/// Where the icon of a window's app rests on the bar, and how wide it is.
pub fn icon_of(d: &Desktop, id: Id) -> Option<(Matrix, f32)> {
    let e = (d.shell.pins.entries.iter()).find(|e| e.windows.contains(&id))?;
    Some((slot(d, &e.key)?, ICON * UNIT))
}
/// Where it stands in the world's frame until it is moved.
pub fn home() -> Matrix {
    stance(0., Y, DEPTH, TILT)
}
/// How low and how far from the middle a point on its slope is, `down` pixels
/// below its middle.
pub fn slope(down: f32) -> [f32; 2] {
    let (s, c) = TILT.to_radians().sin_cos();
    [Y - down * UNIT * c, DEPTH - down * UNIT * s]
}
pub fn pose(d: &Desktop) -> Matrix {
    let a = d.shell.bar.show.value(d.now);
    d.shell.anchor(d, Y - SLIDE * (1. - a), DEPTH, TILT)
}
fn slot_rect(x: f32) -> Rect {
    [x, SLOT[1], SLOT[2], SLOT[3]]
}
/// How wide the strip is with this many icons. It has room for what is said on
/// an empty one until something has been put there.
pub fn strip(count: usize, empty: bool) -> f32 {
    if empty {
        HINT_WIDE
    } else {
        count as f32 * PITCH
    }
}
/// The bar's size around an icon strip of `span` pixels.
fn size(s: &Shell, now: f32, span: f32) -> [f32; 2] {
    let theater = PITCH * s.bar.theater.value(now);
    [ICONS + span + TOOLS_GAP + theater + TOOLS, HEIGHT]
}
/// Where the icon for `key` rests.
pub fn slot(d: &Desktop, key: &str) -> Option<Matrix> {
    let pins = &d.shell.pins;
    let slot = pins.slots.iter().find(|s| s.key == key)?;
    let center = [ICONS + slot.x.value(d.now) + SLOT[2] / 2., HEIGHT / 2.];
    let size = size(&d.shell, d.now, pins.span.value(d.now));
    Some(place(pose(d), size, center))
}
/// The slot a ray points into once the strip holds `count` icons, and the
/// point it hits. Measured on the bar as it will be, so the answer does not
/// shift while the bar grows to make room.
pub fn over(d: &Desktop, ray: Matrix, count: usize) -> Option<(usize, Matrix)> {
    let (s, pose) = (&d.shell, pose(d));
    let size = size(s, d.now, strip(count, count <= 1));
    let [x, y] = point(pose, size, ray)?;
    let reach = HEIGHT * DROP_REACH;
    let inside =
        s.bar.show.target() > 0. && x > 0. && x < size[0] && y > -reach && y < HEIGHT + reach;
    let slot = ((x - ICONS) / PITCH).max(0.) as usize;
    inside.then(|| (slot, place(pose, size, [x, HEIGHT / 2.])))
}
/// A ray at the `slot`th of `count` icons, for tests.
#[cfg(test)]
pub fn aim(d: &Desktop, count: usize, slot: f32) -> Matrix {
    let size = size(&d.shell, d.now, strip(count, count <= 1));
    let at = [ICONS + (slot + 0.5) * PITCH, HEIGHT / 2.];
    Pose(place(pose(d), size, at)).translate_local(0., 0., 0.3)
}
pub fn draw(r: &Registry) -> Spec {
    let d = &r.desktop;
    let s = &d.shell;
    let pins = &s.pins;
    let extra = PITCH * s.bar.theater.value(d.now);
    let span = pins.span.value(d.now);
    let [w, _] = size(s, d.now, span);
    let mut c = Canvas::new(w, HEIGHT);
    let launcher = [0., 0., HEIGHT, HEIGHT];
    // Whatever is not a button is a handle, the gap between the launcher
    // and the bar too. A handle is never lit.
    c.hit([0., 0., w, HEIGHT], 0., Btn::Grip);
    c.fill(launcher, RADIUS, GLASS);
    c.hit(launcher, RADIUS, Btn::Open(Panel::Launcher));
    c.glyph(Glyph::Apps, launcher, 38., Ink::Bright);
    c.fill([74., 0., w - 74., HEIGHT], RADIUS, GLASS);
    for slot in &pins.slots {
        let (x, a) = (ICONS + slot.x.value(d.now), slot.show.value(d.now));
        // Icons arrive and leave by growing and shrinking in place.
        let icon = ICON * (0.5 + 0.5 * a);
        let inset = (SLOT[2] - icon) / 2.;
        c.icon(
            [x + inset, SLOT[1] + inset, icon, icon],
            &slot.icon,
            a as f64,
        );
        let entry = pins.entries.iter().position(|e| e.key == slot.key);
        if let Some(i) = entry.filter(|_| slot.show.target() > 0.) {
            c.hit(slot_rect(x), SLOT_RADIUS, Btn::Entry(i));
            if !pins.entries[i].windows.is_empty() {
                c.fill([x + 19., 56., 14., 3.], 1.5, [1., 1., 1., a as f64])
            }
        }
    }
    let bare = pins.bare.value(d.now);
    if bare > 0. {
        let r = [ICONS + 6., 0., HINT_WIDE, HEIGHT];
        c.line(r, HINT, 13., Ink::Alpha(f64::from(bare) * 0.58))
    }
    let mut x = ICONS + span + TOOLS_GAP;
    // The button appears once there is room for it.
    if extra > SLOT[2] {
        tool(&mut c, s, x, Panel::Theater);
        c.glyph(Glyph::Theater, slot_rect(x), 28., Ink::Bright)
    }
    x += extra;
    voice::bars(&mut c, s, x, d.now);
    x += 40.;
    tool(&mut c, s, x, Panel::Keyboard);
    c.glyph(Glyph::Keyboard, slot_rect(x), 30., Ink::Bright);
    x += 60.;
    tool(&mut c, s, x, Panel::Notifications);
    c.glyph(Glyph::Bell, slot_rect(x), 29., Ink::Bright);
    if s.notifications.unread {
        c.fill([x + 31., 14., 8., 8.], 4., WHITE)
    }
    let clock = [w - 134., 6., 104., 52.];
    if s.open == Some(Panel::Control) {
        c.fill(clock, SLOT_RADIUS, HI)
    }
    c.text([w - 128., 11., 98., 23.], clock_time(), 19.);
    c.line(
        [w - 110., 36., 80., 16.],
        local_time("%a %e %b"),
        12.,
        Ink::Dim,
    );
    c.hit(clock, SLOT_RADIUS, Btn::Open(Panel::Control));
    c.glyph(
        Glyph::Drag,
        [w - 30., 0., 26., HEIGHT],
        24.,
        Ink::Alpha(0.4),
    );
    c.finish(KEY, pose(d), s.bar.show.value(d.now))
}
/// A panel button, lit while its panel is open.
fn tool(c: &mut Canvas, s: &Shell, x: f32, p: Panel) {
    if s.open == Some(p) {
        c.fill(slot_rect(x), SLOT_RADIUS, HI)
    }
    c.hit(slot_rect(x), SLOT_RADIUS, Btn::Open(p))
}
