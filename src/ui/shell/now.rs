//! The now bar: pills just below the taskbar, one for each thing going on.
//! What is on the theater screen, windows shown to other apps, a call in Discord, threads in T3 Code, and
//! whatever else plays. With nothing going on there is no bar. Discord and
//! T3 Code are let in and turned off in the control panel.
use super::{
    activity::Part,
    services::{Access, Call, CallAction, MediaAction, Player, Status, Thread, Threads},
    *,
};
use serde::{Deserialize, Serialize};
use std::path::PathBuf;
/// Surfaces of the pills start with this.
pub const KEY: &str = "now.";
pub const CALL: &str = "now.call";
pub const THREADS: &str = "now.threads";
pub fn player_key(id: u32) -> String {
    format!("{KEY}player.{id}")
}
const HEIGHT: f32 = 44.;
const RADIUS: f32 = HEIGHT / 2.;
const GAP: f32 = 8.;
/// It continues the taskbar's slope this far below its edge.
const BELOW: f32 = 8.;
/// Room at either end of a pill, and the round pictures and buttons in it.
const END: f32 = 7.;
const PICTURE: f32 = 30.;
const BUTTON: f32 = 32.;
const STEP: f32 = BUTTON + 4.;
/// Faces overlap a little. More people than fit are a number.
const FACE_STEP: f32 = 34.;
const FACES: usize = 4;
/// The bar is at most this wide, and what does not fit in one row goes in the
/// next. Pills that fit in none are left out. The taskbar's keyboard lies
/// below the first, over the others.
const WIDEST: f32 = 960.;
const ROWS: usize = 2;
const ROW_STEP: f32 = HEIGHT + GAP;
/// A thread's line in T3 Code's list, its title, and where its status is.
const LINE: f32 = 26.;
const TITLE: f32 = 170.;
const STATUS: f32 = 16. + TITLE + 12.;
const RED: [f64; 4] = [0.93, 0.26, 0.27, 0.85];
const RED_GLASS: [f64; 4] = [0.93, 0.26, 0.27, 0.42];

#[derive(Clone, Debug)]
enum View {
    /// Theater, with nothing on its screen.
    Empty,
    /// What is on the theater screen, with its controls if it plays.
    Screen {
        app: String,
        title: String,
        player: Option<Player>,
        cinema: services::Cinema,
        /// It can be taken off the screen without ending theater.
        out: bool,
    },
    /// What an app is shown.
    Share {
        id: u32,
        icon: Option<String>,
        title: String,
        to: String,
    },
    Call(Call),
    Threads(Threads),
    Player(Player),
}
impl View {
    /// Tells the pills apart, from one frame to the next.
    fn key(&self) -> String {
        match self {
            Self::Empty | Self::Screen { .. } => format!("{KEY}screen"),
            Self::Share { id, .. } => format!("{KEY}share.{id}"),
            Self::Call(_) => CALL.into(),
            Self::Threads(..) => THREADS.into(),
            Self::Player(p) => player_key(p.id),
        }
    }
}
struct Pill {
    view: View,
    show: Tween,
    /// Its middle, along its row, and which row that is.
    x: Tween,
    row: Tween,
}
#[derive(Default)]
pub struct State {
    pub players: Vec<Player>,
    pub call: Call,
    pub threads: Threads,
    pub shown: Shown,
    /// Where `shown` is kept.
    path: Option<PathBuf>,
    pills: Vec<Pill>,
}
/// An app that shows what goes on in it once the user lets it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[cfg_attr(test, derive(serde::Serialize))]
pub enum Source {
    Calls,
    Threads,
}
impl Source {
    pub fn app(self) -> &'static str {
        match self {
            Self::Calls => "Discord",
            Self::Threads => "T3 Code",
        }
    }
}
/// Which of them the user wants below the taskbar.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Shown {
    pub calls: bool,
    pub threads: bool,
}
impl Default for Shown {
    fn default() -> Self {
        Self {
            calls: true,
            threads: true,
        }
    }
}
impl State {
    /// Take up what the user chose before. Without a file, all is shown.
    pub fn load(&mut self, path: PathBuf) {
        let read = std::fs::read(&path).ok();
        self.shown = read
            .and_then(|v| serde_json::from_slice(&v).ok())
            .unwrap_or_default();
        self.path = Some(path)
    }
    /// How far getting to see it is, and whether it is wanted.
    pub fn source(&self, source: Source) -> (Access, bool) {
        match source {
            Source::Calls => (self.call.state, self.shown.calls),
            Source::Threads => (self.threads.state, self.shown.threads),
        }
    }
}
/// Its tile in the control panel was pressed: let it be asked for leave, or
/// show it or not from then on.
pub fn press(s: &mut Shell, source: Source) {
    match s.now.source(source).0 {
        Access::Closed | Access::Asking => {}
        Access::Locked => s.send(match source {
            Source::Calls => Request::Call(CallAction::Connect),
            Source::Threads => Request::Threads {},
        }),
        Access::Nothing | Access::Live => {
            let shown = &mut s.now.shown;
            let on = match source {
                Source::Calls => &mut shown.calls,
                Source::Threads => &mut shown.threads,
            };
            *on = !*on;
            if let Some(path) = &s.now.path {
                crate::files::save(path, &s.now.shown)
            }
        }
    }
}
/// What is going on, in the order the pills stand.
fn going_on(r: &Registry) -> Vec<View> {
    let s = &r.desktop.shell;
    let mut out = vec![];
    let screen = s.theater.screen.filter(|_| s.theater.active());
    if let Some(w) = screen.and_then(|id| r.windows.get(&id)) {
        let (app, title) = chrome::label(w);
        out.push(View::Screen {
            app,
            title: title.to_string(),
            player: s.now.players.iter().find(|p| p.screen).cloned(),
            cinema: s.theater.cinema.clone(),
            out: s.multiplayer.together() && !s.multiplayer.guest(),
        })
    } else if s.theater.active() {
        out.push(View::Empty)
    }
    for share in s.share.shown() {
        let (icon, title) = share.what.label(r);
        out.push(View::Share {
            id: share.id,
            icon,
            title,
            to: share.to.clone(),
        })
    }
    let (call, threads) = (&s.now.call, &s.now.threads);
    if s.now.shown.calls && call.state == Access::Live {
        out.push(View::Call(call.clone()))
    }
    if s.now.shown.threads && threads.state == Access::Live && !threads.items.is_empty() {
        let mut threads = threads.clone();
        // The keyboard leaves room for the first alone.
        if s.open == Some(Panel::Keyboard) {
            threads.items.truncate(1)
        }
        out.push(View::Threads(threads))
    }
    let others = s
        .now
        .players
        .iter()
        .filter(|p| !p.screen || screen.is_none());
    out.extend(others.cloned().map(View::Player));
    out
}
/// Each pill's row and middle, or nothing where there is no more room. A
/// pill stands in the first row that has room for it, and T3 Code's, which is
/// as tall as its threads are many, to the right of the rows.
fn arrange(views: &[View], sizes: &[[f32; 2]]) -> Vec<Option<(usize, f32)>> {
    let list = |v: &View| matches!(v, View::Threads(..));
    let side: f32 = (views.iter().zip(sizes))
        .filter(|(v, _)| list(v))
        .map(|(_, [w, _])| w + GAP)
        .sum();
    let mut ends = [0.; ROWS];
    let places: Vec<_> = (views.iter().zip(sizes))
        .map(|(v, [w, _])| {
            if list(v) {
                return Some((0, 0.));
            }
            let row = (ends.iter()).position(|end| end + w + side <= WIDEST)?;
            let at = ends[row] + w / 2.;
            ends[row] += w + GAP;
            Some((row, at))
        })
        .collect();
    // The rows are centered on each other, and all of it on the taskbar.
    let span = ends.into_iter().fold(0., f32::max);
    let total = span + side - GAP;
    (places.into_iter().zip(views))
        .map(|(place, v)| {
            let (row, at) = place?;
            Some(if list(v) {
                (0, (total - side + GAP) / 2.)
            } else {
                (row, at + (span - ends[row] - total) / 2.)
            })
        })
        .collect()
}
/// Bring pills in for what has begun and send off those of what has ended.
pub fn update(r: &mut Registry) {
    let views = going_on(r);
    let sizes: Vec<_> = views.iter().map(|v| v.draw().1).collect();
    let places = arrange(&views, &sizes);
    let now = r.desktop.now;
    let pills = &mut r.desktop.shell.now.pills;
    let mut old = std::mem::take(pills);
    for (view, place) in views.into_iter().zip(places) {
        let Some((row, x)) = place else { continue };
        let row = row as f32;
        let known = old.iter().position(|p| p.view.key() == view.key());
        let mut pill = match known {
            Some(i) => Pill {
                view,
                ..old.remove(i)
            },
            None => Pill {
                view,
                show: Tween::default(),
                x: Tween::at(x),
                row: Tween::at(row),
            },
        };
        pill.show.toggle(now, true, PANEL, Ease::Spring);
        pill.x.set(now, x, QUICK, Ease::Out);
        pill.row.set(now, row, QUICK, Ease::Out);
        pills.push(pill)
    }
    for mut pill in old {
        pill.show.toggle(now, false, QUICK, Ease::Out);
        if pill.show.value(now) > 0. {
            pills.push(pill)
        }
    }
}
/// Where the first row ends, with the gap below it, in pixels below the
/// taskbar's middle.
pub const END_OF_ROW: f32 = taskbar::HEIGHT / 2. + BELOW + HEIGHT + GAP;
impl State {
    /// Whether anything is going on.
    pub fn any(&self) -> bool {
        self.pills.iter().any(|p| p.show.target() > 0.)
    }
    /// Where the middle of this pill is headed, in pixels right of and below
    /// the taskbar's middle, while it is there.
    pub fn place(&self, key: &str) -> Option<[f32; 2]> {
        let mut pills = self.pills.iter().filter(|p| p.show.target() > 0.);
        let pill = pills.find(|p| p.view.key() == key)?;
        let half = pill.view.draw().1[1] / 2.;
        let down = taskbar::HEIGHT / 2. + BELOW + half + ROW_STEP * pill.row.target();
        Some([pill.x.target(), down])
    }
}
pub fn draw(d: &Desktop) -> Vec<Spec> {
    let s = &d.shell;
    let bar = s.bar.show.value(d.now);
    let keyboard = s.progress(d.now, Panel::Keyboard);
    let mut out = vec![];
    for pill in &s.now.pills {
        let (a, row) = (pill.show.value(d.now), pill.row.value(d.now));
        let clear = 1. - row.min(1.) * keyboard;
        // What shows more of it stands in its place.
        let over = s.activity.over(&pill.view.key());
        let more = if over {
            s.progress(d.now, Panel::Activity)
        } else {
            0.
        };
        let alpha = bar * a * clear * (1. - more);
        if alpha <= 0. {
            continue;
        }
        let (canvas, [_, height]) = pill.view.draw();
        let down = taskbar::HEIGHT / 2. + BELOW * a + height / 2. + ROW_STEP * row;
        let pose =
            Pose(taskbar::pose(d)).translate_local(pill.x.value(d.now) * UNIT, -down * UNIT, 0.);
        let mut spec = canvas.finish(&pill.view.key(), pose, alpha);
        // On its way out it is no longer in the way.
        let covered =
            row > 0. && s.open == Some(Panel::Keyboard) || over && s.open == Some(Panel::Activity);
        if pill.show.target() == 0. || covered {
            spec.regions.clear();
            spec.solid = false
        }
        out.push(spec)
    }
    out
}
/// An empty one. Whatever is not a button is a handle, as on the taskbar.
fn pill([w, h]: [f32; 2]) -> Canvas {
    let mut c = Canvas::new(w, h);
    c.hit([0., 0., w, h], RADIUS, Btn::Grip);
    c.fill([0., 0., w, h], RADIUS, GLASS);
    c
}
type Item = Box<dyn Fn(&mut Canvas)>;
/// A pill being laid out from its left end.
struct Row {
    items: Vec<Item>,
    x: f32,
}
impl Row {
    fn new() -> Self {
        Self {
            items: vec![],
            x: END,
        }
    }
    fn put(&mut self, item: impl Fn(&mut Canvas) + 'static) {
        self.items.push(Box::new(item))
    }
    /// A round button, lit in `color`.
    fn button(&mut self, color: [f64; 4], b: Btn, glyph: Glyph, size: f32) {
        let r = [self.x, (HEIGHT - BUTTON) / 2., BUTTON, BUTTON];
        self.put(move |c| {
            c.fill(r, BUTTON / 2., color);
            c.glyph(glyph, r, size, Ink::Bright);
            c.hit(r, BUTTON / 2., b)
        });
        self.x += STEP
    }
    /// A button with words.
    fn words(
        &mut self,
        width: f32,
        color: [f64; 4],
        ink: Ink,
        label: &'static str,
        b: Option<Btn>,
    ) {
        let r = [self.x, (HEIGHT - BUTTON) / 2., width, BUTTON];
        self.put(move |c| {
            c.fill(r, BUTTON / 2., color);
            c.label(r, label, 12.5, ink);
            if let Some(b) = b {
                c.hit(r, BUTTON / 2., b)
            }
        });
        self.x += width + 4.
    }
    /// Two lines, and how far along it is under them.
    fn lines(&mut self, width: f32, title: String, note: String, played: Option<f32>) {
        let (x, up) = (self.x, if played.is_some() { 3. } else { 0. });
        self.put(move |c| {
            c.line([x, 6. - up, width, 17.], &*title, 13., Ink::Bright);
            c.line([x, 23. - up, width, 15.], &*note, 11., Ink::Dim);
            if let Some(played) = played {
                c.fill([x, 37., width, 3.], 1.5, HI);
                c.fill([x, 37., width * played, 3.], 1.5, WHITE)
            }
        });
        self.x += width + 10.
    }
    fn icon(&mut self, app: String) {
        let r = [self.x + 2., (HEIGHT - PICTURE) / 2., PICTURE, PICTURE];
        self.put(move |c| c.icon(r, &app, 1.));
        self.x += PICTURE + 12.
    }
    fn glyph(&mut self, glyph: Glyph) {
        let r = [self.x + 2., (HEIGHT - PICTURE) / 2., PICTURE, PICTURE];
        self.put(move |c| c.glyph(glyph, r, PICTURE * 0.9, Ink::Bright));
        self.x += PICTURE + 12.
    }
    /// All there is so far, but for the pill's end, shows more of itself.
    fn more(&mut self, part: Part) {
        let r = [END - 3., 4., self.x - END - 2., HEIGHT - 8.];
        self.items.insert(
            0,
            Box::new(move |c| c.hit(r, r[3] / 2., Btn::Activity(part))),
        )
    }
    fn finish(self) -> (Canvas, [f32; 2]) {
        let width = self.x - 4. + END;
        let mut c = pill([width, HEIGHT]);
        for item in self.items {
            item(&mut c)
        }
        (c, [width, HEIGHT])
    }
}
/// The buttons a player has: a track back and on, or ten seconds.
pub fn controls(p: &Player) -> Vec<(Glyph, MediaAction)> {
    let toggle = if p.playing { Glyph::Pause } else { Glyph::Play };
    let toggle = (toggle, MediaAction::Toggle);
    if p.skips {
        let (back, on) = (MediaAction::Previous, MediaAction::Next);
        vec![(Glyph::Previous, back), toggle, (Glyph::Next, on)]
    } else if p.seeks {
        let (back, on) = (MediaAction::Back, MediaAction::Forward);
        vec![(Glyph::Back10, back), toggle, (Glyph::Forward10, on)]
    } else {
        vec![toggle]
    }
}
fn transport(row: &mut Row, p: &Player) {
    for (glyph, action) in controls(p) {
        row.button(HI, Btn::Media(p.id, action), glyph, 24.)
    }
}
pub fn clock(v: u64) -> String {
    if v >= 3600 {
        format!("{}:{:02}:{:02}", v / 3600, v / 60 % 60, v % 60)
    } else {
        format!("{}:{:02}", v / 60, v % 60)
    }
}
pub fn played(p: &Player) -> Option<f32> {
    (p.length > 0).then(|| (p.position as f32 / p.length as f32).min(1.))
}
impl View {
    /// The pill and its size.
    fn draw(&self) -> (Canvas, [f32; 2]) {
        let mut row = Row::new();
        match self {
            Self::Empty => {
                row.glyph(Glyph::Theater);
                row.lines(
                    124.,
                    "The screen is empty".into(),
                    "Put a window on it".into(),
                    None,
                );
                row.words(50., HI, Ink::Bright, "Exit", Some(Btn::Exit))
            }
            Self::Screen {
                app,
                title,
                player,
                cinema,
                out,
            } => {
                row.icon(app.clone());
                let (note, along) = match player.as_ref().filter(|p| p.length > 0) {
                    Some(p) => {
                        let times = format!("{} / {}", clock(p.position), clock(p.length));
                        (times, played(p))
                    }
                    None => (app.clone(), None),
                };
                let title = if title.is_empty() { app } else { title };
                row.lines(124., title.clone(), note, along);
                if let Some(p) = player {
                    transport(&mut row, p);
                    if p.volume {
                        for (glyph, action) in [
                            (Glyph::Quieter, MediaAction::Quieter),
                            (Glyph::Louder, MediaAction::Louder),
                        ] {
                            row.button(HI, Btn::Media(p.id, action), glyph, 22.)
                        }
                    }
                }
                let (color, ink, press) = match (&cinema.unavailable, cinema.active) {
                    // The processing chain cannot run on this machine.
                    (Some(_), _) => (HI.map(|v| v * 0.5), Ink::Dim, None),
                    (None, true) => (WHITE, Ink::Dark, Some(Btn::Cinema)),
                    (None, false) => (HI, Ink::Bright, Some(Btn::Cinema)),
                };
                row.words(104., color, ink, "Cinema sound", press);
                if *out {
                    row.button(HI, Btn::TakeOut, Glyph::Pip, 22.)
                }
                row.words(50., HI, Ink::Bright, "Exit", Some(Btn::Exit))
            }
            Self::Player(p) => {
                if p.art.is_empty() {
                    row.icon(p.icon.clone())
                } else {
                    let r = [row.x + 2., (HEIGHT - PICTURE) / 2., PICTURE, PICTURE];
                    let (art, icon) = (p.art.clone(), p.icon.clone());
                    row.put(move |c| {
                        if !c.art(r, 7., &art, 1.) {
                            c.icon(r, &icon, 1.)
                        }
                    });
                    row.x += PICTURE + 12.
                }
                let title = if p.title.is_empty() { &p.app } else { &p.title };
                let note = if p.artist.is_empty() {
                    &p.app
                } else {
                    &p.artist
                };
                row.lines(116., title.clone(), note.clone(), played(p));
                row.more(Part::Player(p.id));
                transport(&mut row, p)
            }
            Self::Share {
                id,
                icon,
                title,
                to,
            } => {
                match icon {
                    Some(app) => row.icon(app.clone()),
                    None => row.glyph(Glyph::View),
                }
                row.lines(124., title.clone(), format!("Shared with {to}"), None);
                row.words(50., RED, Ink::Bright, "Stop", Some(Btn::Unshare(*id)))
            }
            Self::Call(call) => draw_call(&mut row, call),
            Self::Threads(threads) => return list(&threads.items),
        }
        row.finish()
    }
}
const AMBER: [f64; 4] = [1., 0.727, 0., 1.];
const BLUE: [f64; 4] = [0.317, 0.635, 1., 1.];
/// T3 Code's own word and dark theme color for a status, and its icon.
pub fn dress(status: Status) -> (&'static str, Glyph, [f64; 4]) {
    match status {
        Status::Approval => ("Approval", Glyph::ThreadApproval, AMBER),
        Status::Input => ("Input", Glyph::ThreadInput, [0.640, 0.702, 1., 1.]),
        Status::Failed => ("Failed", Glyph::ThreadFailed, [1., 0.392, 0.403, 1.]),
        Status::Preparing => ("Setting up", Glyph::ThreadWorking, BLUE),
        Status::Working => ("Working", Glyph::ThreadWorking, BLUE),
        Status::Waiting => ("Waiting", Glyph::ThreadWaiting, [0.639, 0.639, 0.639, 1.]),
        Status::Woke => ("Woke", Glyph::ThreadWoke, AMBER),
        Status::Done => ("Done", Glyph::ThreadDone, [0., 0.832, 0.573, 1.]),
    }
}
/// Threads one below the other, as in T3 Code's sidebar.
fn list(threads: &[Thread]) -> (Canvas, [f32; 2]) {
    let size = [STATUS + 94., threads.len() as f32 * LINE + HEIGHT - LINE];
    let mut c = pill(size);
    for (i, thread) in threads.iter().enumerate() {
        let y = (HEIGHT - LINE) / 2. + i as f32 * LINE;
        let (label, glyph, color) = dress(thread.status);
        c.hit(
            [7., y, size[0] - 14., LINE],
            LINE / 2.,
            Btn::Activity(Part::Thread(i)),
        );
        c.line([16., y, TITLE, LINE], &*thread.title, 13., Ink::Bright);
        c.glyph(glyph, [STATUS, y, 16., LINE], 16., Ink::Color(color));
        c.line([STATUS + 21., y, 64., LINE], label, 12., Ink::Color(color))
    }
    (c, size)
}
/// Someone in a call, ringed while they talk.
pub fn face(c: &mut Canvas, r: Rect, person: &services::Person) {
    let (round, a) = (r[2] / 2., if person.muted { 0.45 } else { 1. });
    c.fill(r, round, HI);
    if !c.art(r, round, &person.picture, a) {
        let first = person.name.chars().next().unwrap_or('?').to_uppercase();
        c.text(r, first.to_string(), r[2] * 0.43)
    }
    if person.speaking {
        c.outline(r, round, 2.5, WHITE)
    }
}
fn draw_call(row: &mut Row, call: &Call) {
    // Whoever talks is among the faces shown.
    let mut people: Vec<_> = call.people.iter().collect();
    if people.len() > FACES {
        people.sort_by_key(|p| !p.speaking);
        people.truncate(FACES - 1)
    }
    let more = call.people.len() - people.len();
    for person in people {
        let r = [row.x, (HEIGHT - PICTURE) / 2., PICTURE, PICTURE];
        let person = person.clone();
        row.put(move |c| face(c, r, &person));
        row.x += FACE_STEP
    }
    if more > 0 {
        let r = [row.x, (HEIGHT - PICTURE) / 2., PICTURE, PICTURE];
        row.put(move |c| {
            c.fill(r, PICTURE / 2., HI);
            c.text(r, format!("+{more}"), 12.)
        });
        row.x += FACE_STEP
    }
    row.x += 6.;
    let talking: Vec<_> = (call.people.iter())
        .filter(|p| p.speaking)
        .map(|p| &*p.name)
        .collect();
    let name = if call.name.is_empty() {
        "Call"
    } else {
        &call.name
    };
    let note = if talking.is_empty() {
        format!("{} in call", call.people.len())
    } else {
        talking.join(", ")
    };
    row.lines(96., name.into(), note, None);
    row.more(Part::Call);
    for (color, action, glyph, size) in call_controls(call) {
        row.button(color, Btn::Call(action), glyph, size)
    }
}
/// The buttons a call has, how each is lit and how large its icon is.
pub fn call_controls(call: &Call) -> [([f64; 4], CallAction, Glyph, f32); 3] {
    let lit = |off| if off { RED_GLASS } else { HI };
    // Deafened, he is not heard either.
    let silent = call.muted || call.deafened;
    let mic = if silent { Glyph::MicOff } else { Glyph::Mic };
    let ears = if call.deafened {
        Glyph::HeadsetOff
    } else {
        Glyph::Headset
    };
    [
        (lit(silent), CallAction::Mute, mic, 21.),
        (lit(call.deafened), CallAction::Deafen, ears, 21.),
        (RED, CallAction::Leave, Glyph::HangUp, 24.),
    ]
}
#[cfg(test)]
pub mod tests {
    use super::*;
    use services::Person;
    pub fn player(id: u32, screen: bool) -> Player {
        Player {
            id,
            screen,
            playing: true,
            app: "Music".into(),
            icon: "multimedia-audio-player".into(),
            title: "A long song title".into(),
            artist: "Somebody".into(),
            position: 65,
            length: 240,
            skips: !screen,
            seeks: true,
            volume: true,
            ..Default::default()
        }
    }
    pub fn call(people: usize) -> Call {
        Call {
            state: Access::Live,
            name: "General".into(),
            people: (0..people)
                .map(|i| Person {
                    name: ["Ada", "Bo", "Cy", "Dee", "Eli", "Flo"][i % 6].into(),
                    speaking: i == 1,
                    muted: i == 2,
                    ..Default::default()
                })
                .collect(),
            ..Default::default()
        }
    }
    pub fn threads(all: &[(&str, Status)]) -> Threads {
        Threads {
            state: Access::Live,
            items: (all.iter())
                .map(|&(title, status)| Thread {
                    id: title.into(),
                    title: title.into(),
                    status,
                })
                .collect(),
        }
    }
    /// Something of everything, for a picture.
    pub fn stage(d: &mut Desktop) {
        let now = &mut d.shell.now;
        now.players = vec![player(1, true), player(2, false)];
        now.call = call(5);
        now.threads = threads(&[
            ("Pick a color for the bar", Status::Input),
            ("Penthouse bedroom", Status::Working),
            ("Launcher tabs", Status::Done),
        ])
    }
    fn shown(r: &Registry) -> Vec<String> {
        draw(&r.desktop).into_iter().map(|s| s.key).collect()
    }
    fn at(r: &mut Registry, ms: u32) {
        super::super::update(r, ms)
    }
    #[test]
    fn pills_come_with_what_begins_and_go_with_what_ends() {
        let mut r = Registry::default();
        at(&mut r, 0);
        at(&mut r, 1000);
        assert!(shown(&r).is_empty());
        r.desktop.shell.now.players = vec![player(4, false)];
        r.desktop.shell.now.call = call(2);
        at(&mut r, 1016);
        at(&mut r, 2000);
        assert_eq!(shown(&r), ["now.call", "now.player.4"]);
        // The call ends: its pill leaves, out of the laser's way at once.
        r.desktop.shell.now.call = Call::default();
        at(&mut r, 2016);
        at(&mut r, 2032);
        let specs = draw(&r.desktop);
        let leaving = specs.iter().find(|s| s.key == "now.call").unwrap();
        assert!(leaving.regions.is_empty() && !leaving.solid);
        at(&mut r, 2600);
        assert_eq!(shown(&r), ["now.player.4"]);
    }
    #[test]
    fn t3_code_shows_only_while_there_is_something_to_see() {
        let mut r = Registry::default();
        r.desktop.shell.now.threads = threads(&[]);
        at(&mut r, 0);
        at(&mut r, 1000);
        assert!(shown(&r).is_empty());
        r.desktop.shell.now.threads = threads(&[("Fix it", Status::Working)]);
        at(&mut r, 1016);
        at(&mut r, 2000);
        assert_eq!(shown(&r), ["now.threads"])
    }
    #[test]
    fn apps_are_let_in_and_turned_off_in_the_control_panel_only() {
        let mut r = Registry::default();
        let path = std::env::temp_dir().join(format!("veron-now-{}.json", std::process::id()));
        let _ = std::fs::remove_file(&path);
        r.desktop.shell.now.load(path.clone());
        let look = |r: &mut Registry, ms: u32| {
            at(r, ms);
            at(r, ms + 900);
            shown(r)
        };
        // Neither asks for anything below the taskbar.
        for state in [Access::Closed, Access::Locked, Access::Asking] {
            r.desktop.shell.now.call = Call { state, ..call(2) };
            r.desktop.shell.now.threads = Threads {
                state,
                ..threads(&[("Fix it", Status::Working)])
            };
            assert!(look(&mut r, 0).is_empty());
            // Pressing the tile then hides nothing.
            click(&mut r, Btn::Source(Source::Calls));
            assert_eq!(r.desktop.shell.now.shown, Shown::default())
        }
        r.desktop.shell.now.call = call(2);
        r.desktop.shell.now.threads = threads(&[("Fix it", Status::Working)]);
        assert_eq!(look(&mut r, 1000), ["now.call", "now.threads"]);
        click(&mut r, Btn::Source(Source::Threads));
        assert_eq!(look(&mut r, 2000), ["now.call"]);
        // It is still off the next time.
        let mut again = State::default();
        again.load(path.clone());
        assert!(again.shown.calls && !again.shown.threads);
        click(&mut r, Btn::Source(Source::Threads));
        assert_eq!(look(&mut r, 3000), ["now.call", "now.threads"]);
        std::fs::remove_file(path).unwrap()
    }
    #[test]
    fn pills_stand_apart_below_the_taskbar_and_make_way_for_the_keyboard() {
        let mut r = Registry::default();
        r.desktop.shell.now.players = (1..9).map(|i| player(i, false)).collect();
        r.desktop.shell.now.call = call(9);
        r.desktop.shell.now.threads = threads(&[("a", Status::Done); 3]);
        at(&mut r, 0);
        at(&mut r, 1000);
        assert!(shown(&r).contains(&"now.threads".into()));
        let bar = taskbar::pose(&r.desktop);
        let boxes: Vec<_> = (draw(&r.desktop).iter())
            .map(|s| {
                let [x, y, _] = Pose(Pose(s.pose).within(bar)).origin();
                let [w, h] = s.size;
                [x - w / 2., x + w / 2., y - h / 2., y + h / 2.]
            })
            .collect();
        assert!(boxes.len() >= 5);
        for (i, a) in boxes.iter().enumerate() {
            assert!(a[3] < -taskbar::HEIGHT * UNIT / 2.);
            assert!(a[0].abs().max(a[1]) <= WIDEST * UNIT / 2. + 1e-3);
            for b in &boxes[..i] {
                let apart = a[0] > b[1] || b[0] > a[1] || a[2] > b[3] || b[2] > a[3];
                assert!(apart, "{a:?} {b:?}")
            }
        }
        // The keyboard comes up over the second row and below the first, as
        // the user sees them, docked and upright.
        click(&mut r, Btn::Open(Panel::Keyboard));
        at(&mut r, 1016);
        at(&mut r, 2000);
        let left = draw(&r.desktop);
        assert!(!left.is_empty() && left.len() < boxes.len());
        let level = |s: &Spec| Pose(Pose(s.pose).within(bar)).origin()[1];
        assert!(
            left.iter()
                .all(|s| (level(s) - level(&left[0])).abs() < 1e-3)
        );
        // How far down from the eyes a surface's edge is.
        let down = |r: &Registry, s: &Spec, edge: f32| {
            let at = Pose(s.pose).translate_local(0., edge * s.size[1] / 2., 0.);
            let [_, y, z] = Pose(Pose(at).within(r.desktop.layout.frame())).origin();
            (-y).atan2(-z)
        };
        for time in [2000, 3000] {
            at(&mut r, time);
            let keys = keyboard::draw(&r.desktop, 1.);
            for pill in draw(&r.desktop) {
                assert!(down(&r, &keys, 1.) > down(&r, &pill, -1.))
            }
            click(&mut r, Btn::Tilt);
            at(&mut r, time + 10)
        }
        // With nothing going on it is back at the taskbar.
        at(&mut r, 4000);
        let nearer = Pose(keyboard::draw(&r.desktop, 1.).pose).origin();
        r.desktop.shell.now = State::default();
        at(&mut r, 4100);
        at(&mut r, 5000);
        let back = Pose(keyboard::draw(&r.desktop, 1.).pose).origin();
        assert!(back[2] < nearer[2] - 0.03, "{nearer:?} {back:?}")
    }
    #[test]
    fn a_crowded_call_shows_who_talks() {
        let mut crowd = call(6);
        for (i, p) in crowd.people.iter_mut().enumerate() {
            p.speaking = i == 5
        }
        let (_, few) = View::Call(call(4)).draw();
        let (_, many) = View::Call(crowd).draw();
        assert_eq!(few, many, "it does not grow with the crowd")
    }
}
