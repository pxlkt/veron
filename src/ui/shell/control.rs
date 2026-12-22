//! Control panel, opened from the clock. Its first page has what is used in
//! passing: Recenter, Passthrough, Do not disturb, watching together and
//! quitting veron, which takes two presses, since every app in it goes along. The desktop's
//! environment, capture cards, the apps that show what goes on in them below the
//! taskbar and how dictation writes have a page each. Theater reuses the tiles.
use super::{services::Access, *};
const WIDTH: f32 = 330.;
const HEIGHT: f32 = 468.;
/// Room round what is on it.
const EDGE: f32 = 14.;
const TILT: f32 = 12.;
/// It stands above the clock, right of the taskbar's middle.
const RIGHT: f32 = 0.24;
/// How tall the tiles are.
const TILE: f32 = 82.;
const TILE_RADIUS: f32 = 16.;
const DARKEST: i32 = 9;
const STEP: f32 = 0.1;
#[derive(Default)]
pub struct State {
    pub page: Page,
    pub captures: Vec<services::Capture>,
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
/// The panel's pages: what is used in passing, and where the rest is set.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
#[cfg_attr(test, derive(serde::Serialize))]
pub enum Page {
    #[default]
    Home,
    Environment,
    Captures,
    Apps,
    Dictation,
}
impl Page {
    #[cfg(test)]
    pub const ALL: [Self; 5] = [
        Self::Home,
        Self::Environment,
        Self::Captures,
        Self::Apps,
        Self::Dictation,
    ];
    fn title(self) -> &'static str {
        match self {
            Self::Home => "",
            Self::Environment => "Environment",
            Self::Captures => "Captures",
            Self::Apps => "Calls and threads",
            Self::Dictation => "Dictation",
        }
    }
}
pub fn draw(d: &Desktop, a: f32) -> Spec {
    let s = &d.shell;
    let mut c = Canvas::new(WIDTH, HEIGHT);
    c.fill([0., 0., WIDTH, HEIGHT], 22., GLASS);
    if s.control.page != Page::Home {
        let back = Btn::Settings(Page::Home);
        c.button([EDGE, EDGE, 34., 34.], Glyph::Left, back);
        let title = [EDGE + 46., EDGE, 220., 34.];
        c.line(title, s.control.page.title(), 15., Ink::Bright)
    }
    match s.control.page {
        Page::Home => home(&mut c, d),
        Page::Environment => environment(&mut c, d),
        Page::Captures => captures(&mut c, s),
        Page::Apps => apps(&mut c, s),
        Page::Dictation => dictation(&mut c, s),
    }
    let pose = Pose(s.above(d, Panel::Control, HEIGHT, TILT)).translate_local(RIGHT, 0., 0.);
    c.finish(Panel::Control.key(), pose, a)
}
fn home(c: &mut Canvas, d: &Desktop) {
    let s = &d.shell;
    for (i, (glyph, label, on, b)) in [
        (Glyph::Recenter, "Recenter", false, Btn::Recenter),
        (
            Glyph::Eye,
            "Passthrough",
            s.porthole.open(),
            Btn::Passthrough,
        ),
        (Glyph::Dnd, "Do not disturb", s.control.dnd, Btn::Dnd),
    ]
    .into_iter()
    .enumerate()
    {
        let r = third(i, EDGE, 88.);
        let [x, y, w, _] = r;
        c.fill(r, TILE_RADIUS, if on { ON } else { HI });
        let ink = if on { Ink::Dark } else { Ink::Color(WHITE) };
        if on {
            c.fill([x + w / 2. - 20., y + 10., 40., 40.], 20., WHITE)
        }
        c.glyph(glyph, [x, y + 14., w, 32.], if on { 26. } else { 28. }, ink);
        c.text([x, y + 54., w, 20.], label, 12.);
        c.hit(r, TILE_RADIUS, b)
    }
    let cards = match &s.control.captures[..] {
        [] => "None connected".into(),
        [one] => one.name.clone(),
        all => format!("{} connected", all.len()),
    };
    let page = |page: Page| (page.title(), Btn::Settings(page));
    let together = ("Multiplayer", Btn::Open(Panel::Lobby));
    for (i, (glyph, note, (title, b))) in [
        (Glyph::Group, s.multiplayer.note(), together),
        (
            Glyph::Landscape,
            d.environment.name(),
            page(Page::Environment),
        ),
        (Glyph::Hdmi, &*cards, page(Page::Captures)),
        (Glyph::Widgets, "Discord and T3 Code", page(Page::Apps)),
        (Glyph::Mic, "Smileys and capitals", page(Page::Dictation)),
    ]
    .into_iter()
    .enumerate()
    {
        let r = [EDGE, 112. + i as f32 * 58., WIDTH - 2. * EDGE, 52.];
        let [x, y, w, h] = r;
        c.fill(r, TILE_RADIUS, HI);
        c.glyph(glyph, [x + 10., y, 32., h], 24., Ink::Bright);
        c.line([x + 54., y + 8., 190., 20.], title, 13.5, Ink::Bright);
        c.line([x + 54., y + 27., 190., 16.], note, 11., Ink::Dim);
        c.glyph(Glyph::Right, [x + w - 34., y, 24., h], 22., Ink::Dim);
        c.hit(r, TILE_RADIUS, b)
    }
    let quit = [EDGE, HEIGHT - EDGE - 40., WIDTH - 2. * EDGE, 40.];
    if s.control.asking(d.now) {
        c.primary(quit, "Close all apps and quit?", Btn::Quit)
    } else {
        c.button(quit, "Quit Veron", Btn::Quit)
    }
}
fn environment(c: &mut Canvas, d: &Desktop) {
    for (i, e) in Environment::ALL.into_iter().enumerate() {
        let r = third(i, 60. + (i / 3) as f32 * 90., 62.);
        c.preview(r, e);
        if d.environment == e {
            c.ring(r)
        }
        let ink = if d.environment == e {
            Ink::Bright
        } else {
            Ink::Dim
        };
        c.label([r[0], r[1] + 65., r[2], 18.], e.name(), 11.5, ink);
        c.hit(r, BUTTON_RADIUS, Btn::Desktop(e))
    }
    let [x, y, w, h] = [EDGE, HEIGHT - EDGE - 54., WIDTH - 2. * EDGE, 54.];
    c.fill([x, y, w, h], TILE_RADIUS, HI);
    c.line([x + 14., y, 120., h], "Brightness", 13.5, Ink::Bright);
    let bright = 100 - d.shell.control.darker * (STEP * 100.) as i32;
    let right = x + w - 10.;
    c.button(
        [right - 130., y + 10., 34., 34.],
        Glyph::Left,
        Btn::Brightness(-1),
    );
    c.text([right - 96., y + 10., 62., 34.], format!("{bright}%"), 13.);
    c.button(
        [right - 34., y + 10., 34., 34.],
        Glyph::Right,
        Btn::Brightness(1),
    )
}
/// As many cards as there is room for.
const CARDS: usize = 5;
fn captures(c: &mut Canvas, s: &Shell) {
    let cards = &s.control.captures;
    for (i, card) in cards.iter().take(CARDS).enumerate() {
        let what = if card.pid.is_some() { "Show" } else { "Open" };
        let control = Control::Press(what);
        setting(c, i, &card.name, &card.note, control, Btn::Capture(i))
    }
    if cards.is_empty() {
        let middle = [EDGE, HEIGHT / 2. - 12., WIDTH - 2. * EDGE, 24.];
        c.label(
            middle,
            "Plug in a capture card to see it here",
            13.,
            Ink::Dim,
        )
    }
}
/// Open a capture card in a window, or bring up the one it is in.
pub fn capture(r: &mut Registry, i: usize) {
    let now = r.desktop.now;
    let s = &mut r.desktop.shell;
    let Some(card) = s.control.captures.get(i).cloned() else {
        return;
    };
    s.show(now, None);
    let Some(pid) = card.pid else {
        return s.send(Request::Capture(card.id));
    };
    let shown = r.windows.iter().find(|(_, w)| w.pid == Some(pid));
    if let Some(id) = shown.map(|(id, _)| *id) {
        if r.desktop.shell.theater.active() {
            return theater::pull(r, &[id]);
        }
        r.minimize(id, false);
        r.command(Command::Focus(Some(id)))
    }
}
fn apps(c: &mut Canvas, s: &Shell) {
    for (i, (label, source)) in [
        ("Discord calls", now::Source::Calls),
        ("T3 Code threads", now::Source::Threads),
    ]
    .into_iter()
    .enumerate()
    {
        let app = source.app();
        let (access, on) = s.now.source(source);
        let (note, control) = match access {
            Access::Closed => (format!("Open {app} to connect it"), Control::None),
            Access::Locked => ("Not connected".into(), Control::Press("Connect")),
            Access::Asking => (format!("Allow Veron in {app}"), Control::None),
            _ => ("Shown under the taskbar".into(), Control::Switch(on)),
        };
        setting(c, i, label, &note, control, Btn::Source(source))
    }
}
fn dictation(c: &mut Canvas, s: &Shell) {
    let style = s.dictation.style();
    for (i, (label, note, on, b)) in [
        (
            "Smileys",
            "Say “colon three” for :3",
            style.smileys,
            Btn::Smileys,
        ),
        (
            "Capitals",
            "Start sentences with a capital",
            style.capitals,
            Btn::Capitals,
        ),
    ]
    .into_iter()
    .enumerate()
    {
        setting(c, i, label, note, Control::Switch(on), b)
    }
    let hint = [EDGE, HEIGHT - EDGE - 24., WIDTH - 2. * EDGE, 24.];
    c.label(hint, "Press A to start and stop", 11.5, Ink::Dim)
}
/// One of three side by side.
fn third(i: usize, y: f32, h: f32) -> Rect {
    let w = (WIDTH - 2. * EDGE - 16.) / 3.;
    [EDGE + (i % 3) as f32 * (w + 8.), y, w, h]
}
/// What stands at the right end of a setting.
enum Control {
    Switch(bool),
    Press(&'static str),
    None,
}
/// The `i`th setting of a page.
fn setting(c: &mut Canvas, i: usize, label: &str, note: &str, control: Control, b: Btn) {
    let r = [EDGE, 60. + i as f32 * 66., WIDTH - 2. * EDGE, 60.];
    let [x, y, w, h] = r;
    c.fill(r, TILE_RADIUS, HI);
    c.line([x + 14., y + 11., 190., 20.], label, 13.5, Ink::Bright);
    c.line([x + 14., y + 31., 200., 18.], note, 11.5, Ink::Dim);
    match control {
        Control::Switch(on) => {
            c.switch(x + w - 44., y + h / 2. - 9., if on { 1. } else { 0. });
            c.hit(r, TILE_RADIUS, b)
        }
        Control::Press(what) => c.primary([x + w - 88., y + 13., 76., 34.], what, b),
        Control::None => {}
    }
}
/// A tile `width` wide with a title, a value line and a switch at `on`.
pub fn tile(
    c: &mut Canvas,
    [x, y]: [f32; 2],
    width: f32,
    label: &str,
    value: &str,
    on: f32,
    b: Btn,
) {
    let r = [x, y, width, TILE];
    c.fill(r, TILE_RADIUS, HI);
    c.fill(r, TILE_RADIUS, [1., 1., 1., (ON[3] - HI[3]) * on as f64]);
    c.switch(x + width - 41., y + 11., on);
    c.line(
        [x + 12., y + 34., width - 16., 21.],
        label,
        13.,
        Ink::Bright,
    );
    c.line([x + 12., y + 54., width - 16., 18.], value, 11., Ink::Dim);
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
    c.fill([x, y, width, TILE], TILE_RADIUS, HI);
    c.line([x + 12., y + 9., width - 24., 24.], label, 13., Ink::Bright);
    c.button([x + 7., y + 40., 34., 34.], Glyph::Left, b(-1));
    c.text([x + 42., y + 40., width - 84., 34.], value, 13.);
    c.button([x + width - 41., y + 40., 34., 34.], Glyph::Right, b(1))
}
