//! Control panel, opened from the clock: desktop environment and a grid of
//! tiles: Recenter, Do not disturb, Passthrough, Brightness, and the apps that
//! show what goes on in them below the taskbar. A turns
//! dictation on and off; here is how it writes. Quitting veron takes two presses, since
//! every app in it goes along. Theater reuses the tiles.
use super::{services::Access, *};
const WIDTH: f32 = 330.;
const HEIGHT: f32 = 554.;
const TILT: f32 = 12.;
/// It stands above the clock, right of the taskbar's middle.
const RIGHT: f32 = 0.24;
pub const TILE: [f32; 2] = [145., 82.];
const TILE_RADIUS: f32 = 16.;
const DARKEST: i32 = 9;
const STEP: f32 = 0.1;
#[derive(Default)]
pub struct State {
    pub dnd: bool,
    /// Steps below full environment brightness.
    darker: i32,
    dimming: Tween,
    /// Quit was pressed once, and means it if pressed again before this.
    sure: Option<f32>,
}
/// How long the first press of Quit stands.
const SURE: f32 = 4.;
impl State {
    pub fn step(&mut self, now: f32, brighter: i32) {
        self.darker = (self.darker - brighter).clamp(0, DARKEST);
        self.dimming
            .set(now, self.darker as f32 * STEP, QUICK, Ease::Out)
    }
    /// Quit was pressed. Whether it was the second time.
    pub fn quit(&mut self, now: f32) -> bool {
        self.asking(now) || {
            self.sure = Some(now + SURE);
            false
        }
    }
    fn asking(&self, now: f32) -> bool {
        self.sure.is_some_and(|until| now < until)
    }
    pub fn brightness(&self, now: f32) -> f32 {
        1. - self.dimming.value(now)
    }
}
pub fn draw(d: &Desktop, a: f32) -> Spec {
    let s = &d.shell;
    let state = &s.control;
    let mut c = Canvas::new(WIDTH, HEIGHT);
    c.fill([0., 0., WIDTH, HEIGHT], 22., GLASS);
    c.line([16., 10., 298., 22.], "Environment", 12., Ink::Dim);
    for (i, e) in Environment::ALL.into_iter().enumerate() {
        let swatch = [16. + i as f32 * 61., 40., 54., 54.];
        c.preview(swatch, e);
        if d.environment == e {
            c.ring(swatch)
        }
        c.hit(swatch, BUTTON_RADIUS, Btn::Desktop(e))
    }
    let (left, right, top, middle, bottom) = (16., 169., 108., 198., 288.);
    tile(
        &mut c,
        [left, top],
        "Recenter",
        "Move everything here",
        None,
        Btn::Recenter,
    );
    let dnd = if state.dnd { "On" } else { "Off" };
    let on = if state.dnd { 1. } else { 0. };
    tile(
        &mut c,
        [right, top],
        "Do not disturb",
        dnd,
        Some(on),
        Btn::Dnd,
    );
    let (real, on) = if s.porthole.open() {
        ("On", 1.)
    } else {
        ("Off", 0.)
    };
    tile(
        &mut c,
        [left, middle],
        "Passthrough",
        real,
        Some(on),
        Btn::Passthrough,
    );
    step(
        &mut c,
        [right, middle],
        TILE[0],
        "Brightness",
        &format!("{}%", 100 - state.darker * (STEP * 100.) as i32),
        Btn::Brightness,
    );
    for (x, label, source) in [
        (left, "Discord calls", now::Source::Calls),
        (right, "T3 Code threads", now::Source::Threads),
    ] {
        let (value, on) = match s.now.source(source) {
            (Access::Closed, _) => ("Not running".into(), None),
            (Access::Locked, _) => ("Connect".into(), None),
            (Access::Asking, _) => (format!("Allow it in {}", source.app()), None),
            (_, true) => ("On".into(), Some(1.)),
            (_, false) => ("Off".into(), Some(0.)),
        };
        tile(&mut c, [x, bottom], label, &value, on, Btn::Source(source))
    }
    let heading = bottom + TILE[1] + 8.;
    c.line([16., heading, 298., 22.], "Dictation", 12., Ink::Dim);
    let writing = heading + 28.;
    let style = s.dictation.style();
    for (x, label, value, on, b) in [
        (
            left,
            "Smileys",
            "“colon three” is :3",
            style.smileys,
            Btn::Smileys,
        ),
        (
            right,
            "Capitals",
            "Start sentences",
            style.capitals,
            Btn::Capitals,
        ),
    ] {
        let on = if on { 1. } else { 0. };
        tile(&mut c, [x, writing], label, value, Some(on), b)
    }
    let quit = [left, writing + TILE[1] + 10., right + TILE[0] - left, 36.];
    if state.asking(d.now) {
        c.primary(quit, "Quit and close every app?", Btn::Quit)
    } else {
        c.button(quit, "Quit veron", Btn::Quit)
    }
    let pose = Pose(s.above(d, Panel::Control, HEIGHT, TILT)).translate_local(RIGHT, 0., 0.);
    c.finish(Panel::Control.key(), pose, a)
}
/// A tile with a title, a value line and, for toggles, a switch at `on`.
pub fn tile(c: &mut Canvas, [x, y]: [f32; 2], label: &str, value: &str, on: Option<f32>, b: Btn) {
    let r = [x, y, TILE[0], TILE[1]];
    c.fill(r, TILE_RADIUS, HI);
    if let Some(on) = on {
        c.fill(r, TILE_RADIUS, MINT_GLASS.map(|v| v * on as f64));
        c.switch(x + TILE[0] - 41., y + 11., on)
    }
    c.line([x + 12., y + 34., 129., 21.], label, 13., Ink::Bright);
    c.line([x + 12., y + 54., 129., 18.], value, 11., Ink::Dim);
    c.hit(r, TILE_RADIUS, b)
}
/// A tile `width` wide that steps a value with chevrons at its ends.
pub fn step(
    c: &mut Canvas,
    [x, y]: [f32; 2],
    width: f32,
    label: &str,
    value: &str,
    b: fn(i32) -> Btn,
) {
    c.fill([x, y, width, TILE[1]], TILE_RADIUS, HI);
    c.line([x + 12., y + 9., width - 24., 24.], label, 13., Ink::Bright);
    c.button([x + 7., y + 40., 34., 34.], Glyph::Left, b(-1));
    c.text([x + 42., y + 40., width - 84., 34.], value, 13.);
    c.button([x + width - 41., y + 40., 34., 34.], Glyph::Right, b(1))
}
