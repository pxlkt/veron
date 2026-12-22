//! Watching together. Its card stands beside theater's panel, where a button
//! opens it, or on its own when it is opened from the control panel: to open
//! a lobby or join one, then who is there, with the host's settings beside
//! them if it is ours. A code, a name or a password is typed with the keyboard, on a card of its own.
use super::*;
use crate::lobby::{
    self,
    avatar::{self, PARTS},
    voice::Scene,
    wire::{Body, Player},
};
use std::sync::mpsc;
/// The card, a host's with both of its sides, and the button in its place
/// while it is closed, all as tall as theater's panel. Then the card that
/// shows what is typed.
pub const CARD: f32 = 340.;
const HOSTING: f32 = 540.;
pub const BUTTON: f32 = 52.;
pub const TYPING: [f32; 2] = [640., 142.];
pub const HEIGHT: f32 = 312.;
const TILT: f32 = 10.;
/// A tunnel is named with this many words, and this wide is the gap between
/// their boxes.
const WORDS: usize = 4;
const DASH: f32 = 24.;
const EDGE: f32 = 14.;
const INNER: f32 = CARD - 2. * EDGE;
/// A host's settings, and the gap between them and everyone there.
const SETTINGS: f32 = 246.;
const APART: f32 = 22.;
/// The card's last buttons, and how far up they begin.
const LAST: f32 = 40.;
const FOOT: f32 = HEIGHT - EDGE - LAST;
/// "Copied" shows this long.
const COPIED: f32 = 1.6;
/// Codes longer than this take two lines.
const LINE: usize = 22;
/// People stand below each other, and in two columns if they are more than
/// there are rows. That is room for all that a lobby holds.
const ROWS: usize = 6;
const ROW: f32 = 33.;
const PICTURE: f32 = 25.;
/// The question before leaving theater.
const ASK: [f32; 2] = [330., 126.];
/// Without a room, everyone stands this far beside the next.
const BESIDE: f32 = 0.9;
/// What can be typed.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[cfg_attr(test, derive(serde::Serialize))]
pub enum Field {
    /// Of the lobby to join.
    Code,
    /// The password it asked for.
    Key,
    Name,
    /// What guests of our own are asked for.
    Password,
}
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[cfg_attr(test, derive(serde::Serialize))]
pub enum Act {
    /// Open or close the card beside theater's panel.
    Card,
    Type(Field),
    /// Go on with this word of the code.
    Word(usize),
    /// What was typed is meant, or is not.
    Done,
    Back,
    Paste,
    Copy,
    Host,
    /// Close our lobby, or leave someone else's.
    Leave,
    Taller(i32),
    Faster(i32),
    /// Write down what everyone says, or not.
    Captions,
    /// Turn our microphone on or off.
    Mic,
    /// Leave theater and the lobby after all, or neither.
    Exit,
    Stay,
}
#[derive(Default)]
pub struct State {
    pub link: lobby::Lobby,
    card: bool,
    /// How much of the card is out.
    pub out: Tween,
    /// How much of a host's other side.
    both: Tween,
    pub field: Option<Field>,
    text: String,
    /// The code being typed, and which of its words is.
    words: [String; WORDS],
    at: usize,
    /// The lobby being joined.
    code: String,
    pasted: Option<mpsc::Receiver<String>>,
    copied: Option<f32>,
    /// The film's window, once theater has it.
    film: Option<Id>,
    /// Everyone else.
    pub people: Vec<tags::Person>,
}
impl State {
    fn edit(&mut self, field: Field) {
        self.text = match field {
            Field::Name => self.link.settings.name.clone(),
            Field::Password => self.link.settings.password.clone(),
            Field::Code | Field::Key => String::new(),
        };
        self.field = Some(field)
    }
    /// A key was pressed while something is typed.
    pub fn key(&mut self, b: Btn) {
        if b == Btn::Code(keyboard::ENTER) {
            return self.done();
        }
        if self.field == Some(Field::Code) {
            return self.spell(b);
        }
        match b {
            Btn::Code(keyboard::BACKSPACE) => {
                self.text.pop();
            }
            Btn::Code(keyboard::SPACE) => self.text.push(' '),
            Btn::Key(c) => self.text.push(c),
            _ => {}
        }
    }
    /// The same, for a code. Space goes on to the next word, and rubbing out
    /// goes back to the one before.
    fn spell(&mut self, b: Btn) {
        let word = &mut self.words[self.at];
        let next = (self.at + 1).min(WORDS - 1);
        match b {
            Btn::Code(keyboard::BACKSPACE) => {
                if word.pop().is_none() {
                    self.at = self.at.saturating_sub(1)
                }
            }
            Btn::Code(keyboard::SPACE) | Btn::Key('-') if !word.is_empty() => self.at = next,
            Btn::Code(keyboard::LEFT) => self.at = self.at.saturating_sub(1),
            Btn::Code(keyboard::RIGHT) => self.at = next,
            Btn::Key(c) if c.is_ascii_alphanumeric() => word.push(c.to_ascii_lowercase()),
            _ => {}
        }
    }
    /// Put a whole code in the words' places.
    fn fill(&mut self, code: &str) {
        let mut words = code.splitn(WORDS, '-');
        self.words = std::array::from_fn(|_| words.next().unwrap_or_default().into());
        let typed = self.words.iter().take_while(|w| !w.is_empty()).count();
        self.at = typed.min(WORDS - 1)
    }
    /// Whether what was typed will do.
    fn fine(&self) -> bool {
        match self.field {
            Some(Field::Code) => {
                // No name is this short, and none has a gap in it.
                let typed = self.words.iter().take_while(|w| !w.is_empty()).count();
                typed >= 3 && self.words[typed..].iter().all(String::is_empty)
            }
            Some(Field::Key) => !self.text.trim().is_empty(),
            Some(Field::Name) => !self.text.trim().is_empty(),
            _ => true,
        }
    }
    fn done(&mut self) {
        if !self.fine() {
            return;
        }
        let Some(field) = self.field.take() else {
            return;
        };
        let text = std::mem::take(&mut self.text);
        match field {
            Field::Code => {
                let words = self.words.iter().filter(|w| !w.is_empty());
                self.join(&words.map(String::as_str).collect::<Vec<_>>().join("-"))
            }
            Field::Key => self.link.join(&self.code, text.trim()),
            Field::Name => {
                self.link.settings.name = lobby::wire::name(&text);
                self.link.save()
            }
            Field::Password => {
                self.link.settings.password = text.trim().into();
                self.link.save()
            }
        }
    }
    /// Go into the lobby with this code, which may ask for a password.
    pub fn join(&mut self, code: &str) {
        self.code = code.into();
        self.link.join(code, "")
    }
    /// How things stand, for the control panel.
    pub fn note(&self) -> &'static str {
        match self.link.status {
            lobby::Status::Off => "Watch with friends",
            lobby::Status::Opening | lobby::Status::Hosting(_) => "Hosting a lobby",
            lobby::Status::Joining => "Joining a lobby",
            lobby::Status::Watching(_) => "In a lobby",
        }
    }
    /// With others, or about to be.
    pub fn together(&self) -> bool {
        use lobby::Status::*;
        matches!(self.link.status, Opening | Hosting(_) | Watching(_))
    }
    /// How wide the card is.
    pub fn wide(&self, now: f32) -> f32 {
        CARD + (HOSTING - CARD) * self.both.value(now).clamp(0., 1.)
    }
    /// In someone else's lobby, whose host decides about the room.
    pub fn guest(&self) -> bool {
        self.link.watching()
    }
}
pub fn click(r: &mut Registry, act: Act) {
    let now = r.desktop.now;
    let s = &mut r.desktop.shell;
    let m = &mut s.multiplayer;
    match act {
        Act::Card => m.card = !m.card,
        Act::Type(field) => m.edit(field),
        Act::Word(i) => m.at = i.min(WORDS - 1),
        Act::Done => m.done(),
        Act::Back => m.field = None,
        Act::Copy => {
            if let lobby::Status::Hosting(code) = &m.link.status {
                let link = lobby::link(code).into_bytes();
                let text = ["text/plain;charset=utf-8", "text/plain", "UTF8_STRING"];
                m.copied = Some(now);
                let contents = text.map(|v| (v.into(), link.clone().into())).into();
                r.command(Command::Copy(contents))
            }
        }
        Act::Paste => {
            let (give, pasted) = mpsc::channel();
            m.pasted = Some(pasted);
            r.command(Command::Paste(give))
        }
        Act::Host => m.link.open(s.theater.room(), s.theater.seat()),
        Act::Leave => {
            let guest = m.link.guest();
            m.link.leave();
            if guest {
                end(r)
            }
        }
        Act::Taller(by) | Act::Faster(by) => {
            let quality = &mut m.link.settings.quality;
            match act {
                Act::Taller(_) => quality.step(by, 0),
                _ => quality.step(0, by),
            }
            m.link.save()
        }
        Act::Captions => {
            let on = &mut m.link.settings.captions;
            *on = !*on;
            m.link.save()
        }
        Act::Mic => {
            let muted = m.link.settings.muted;
            m.link.mute(!muted)
        }
        Act::Stay => s.show(now, None),
        Act::Exit => {
            m.link.leave();
            m.film = None;
            games::quit(r);
            theater::exit(r)
        }
    }
}
/// The lobby we were in is over: theater ends with its film.
fn end(r: &mut Registry) {
    let film = r.desktop.shell.multiplayer.film.take();
    if film.is_some() && r.desktop.shell.theater.screen == film {
        theater::exit(r)
    }
}
/// Where a seat's eyes are, or where someone stands without a room.
fn stand(room: Option<Matrix>, d: &Desktop, seat: usize, beside: f32) -> Matrix {
    match (room, d.shell.theater.world_seat(seat)) {
        (Some(frame), Some(seat)) => Pose(frame).then(seat),
        _ => Pose(d.layout.frame()).translate_local(beside * BESIDE, 0., 0.),
    }
}
/// Where our own seat has us.
pub fn own(d: &Desktop) -> Matrix {
    stand(frame(d), d, d.shell.theater.seat(), 0.)
}
/// The room's place, while there is one.
fn frame(d: &Desktop) -> Option<Matrix> {
    let room = d.shell.theater.world(d.now, d.layout.stands())?;
    (room.amount > 0.5).then_some(room.frame)
}
pub fn update(r: &mut Registry, since: f32) {
    let d = &mut r.desktop;
    let (now, head) = (d.now, aside(d));
    let own = own(d);
    let within = |m: Matrix| Pose(m).within(own);
    let body = Body {
        head: d.shell.head.map(within),
        hands: d.aims.map(|a| a.map(within)),
    };
    let s = &mut d.shell;
    let was = s.multiplayer.link.guest();
    s.multiplayer.link.poll();
    if std::mem::take(&mut s.multiplayer.link.locked) {
        // Wherever they went while it was asked.
        if !matches!(s.open, Some(Panel::Theater | Panel::Lobby)) {
            s.show(now, Some(Panel::Lobby))
        }
        s.multiplayer.edit(Field::Key)
    }
    let m = &mut s.multiplayer;
    if let Some(text) = m.pasted.as_ref().and_then(|p| p.try_recv().ok()) {
        m.pasted = None;
        // A code is all there is, whatever was typed before.
        if m.field == Some(Field::Code) {
            m.fill(&lobby::code(&text).unwrap_or_default())
        }
    }
    m.copied = m.copied.filter(|at| now - at < COPIED);
    // Someone in a lobby always sees that they are.
    let out = m.card || m.link.status != lobby::Status::Off;
    m.out.toggle(now, out, PANEL, Ease::Out);
    let hosting = matches!(m.link.status, lobby::Status::Hosting(_));
    m.both.toggle(now, hosting, PANEL, Ease::Out);
    // The others, as they are seen.
    let (link, people) = (&mut m.link, &mut m.people);
    people.retain(|p| link.others.iter().any(|o| o.id == p.id));
    for o in &link.others {
        let known = people.iter().position(|p| p.id == o.id);
        let i = known.unwrap_or_else(|| {
            people.push(tags::Person::new(o.id, o.body));
            people.len() - 1
        });
        if let Some(player) = link.players.iter().find(|p| p.id == o.id) {
            people[i].call(&player.name, player.muted)
        }
        people[i].update(now, since, o.body, link.level(o.id))
    }
    for said in link.said.drain(..) {
        if let Some(p) = people.iter_mut().find(|p| p.id == said.id) {
            p.say(now, &said.text)
        }
    }
    listen(d);
    let s = &mut d.shell;
    let m = &mut s.multiplayer;
    let (room, seat) = (s.theater.room(), s.theater.seat());
    let guest = m.link.guest();
    let screen = s.theater.screen.filter(|_| s.theater.active());
    let playing = screen.and_then(|id| r.windows.get(&id)?.pid);
    m.link.tell(room, seat, body, playing);
    if !guest {
        if was {
            end(r)
        }
        return;
    }
    // A guest's room is the host's.
    if let Some(room) = m.link.room {
        s.theater.follow(now, room, head)
    }
    let me = m.link.own();
    if let Some(player) = m.link.players.iter().find(|p| p.id == me) {
        s.theater.click(now, Btn::Seat(player.seat), head)
    }
    let known = m.film.filter(|id| r.windows.contains_key(id));
    let ours = |w: &crate::registry::Window| chrome::label(w).0 == lobby::guest::APP;
    match (m.film, known) {
        // Its window opens once, and theater begins.
        (None, _) => {
            if let Some(id) = r.windows.iter().find(|(_, w)| ours(w)).map(|v| *v.0) {
                r.desktop.shell.multiplayer.film = Some(id);
                theater::show(r, id)
            }
        }
        // Who closes it or leaves theater has left the lobby.
        (Some(id), _) => {
            let t = &r.desktop.shell.theater;
            if known.is_none() || !t.active() || t.screen != Some(id) && !t.is_mini(id) {
                click(r, Act::Leave)
            }
        }
    }
}
/// Everyone speaks from where they are seen, in a place that sounds as it
/// looks.
fn listen(d: &mut Desktop) {
    let scene = Scene {
        listener: Some(d.shell.head.unwrap_or_else(|| own(d))),
        speakers: heads(d),
        ..Scene::in_room(Some(&d.shell.theater.room()))
    };
    d.shell.multiplayer.link.listen(scene)
}
/// Everyone else and where they sit, while in theater.
fn others(d: &Desktop) -> impl Iterator<Item = (&tags::Person, Pose)> {
    let m = &d.shell.multiplayer;
    let there = d.shell.theater.amount(d.now) >= 0.5;
    let place = frame(d);
    let me = m.link.players.iter().position(|p| p.id == m.link.own());
    (m.link.others.iter())
        .filter(move |_| there)
        .filter_map(move |o| {
            let person = m.people.iter().find(|p| p.id == o.id)?;
            let beside = o.place as f32 - me.unwrap_or(0) as f32;
            Some((person, Pose(stand(place, d, o.seat, beside))))
        })
}
/// Where their heads are.
pub fn heads(d: &Desktop) -> Vec<(u16, Matrix)> {
    others(d)
        .filter_map(|(p, at)| Some((p.id, at.then(p.body.head?))))
        .collect()
}
/// Where each part of them stands.
pub fn people(r: &Registry) -> Vec<[Matrix; PARTS]> {
    others(&r.desktop)
        .filter_map(|(p, at)| Some(avatar::pose(&p.body)?.map(|m| at.then(m))))
        .collect()
}
/// The card on its own, or the one to type on.
pub fn draw(d: &Desktop, a: f32) -> Spec {
    let m = &d.shell.multiplayer;
    let c = if m.field.is_some() {
        typing(m)
    } else {
        let mut c = Canvas::new(m.wide(d.now), HEIGHT);
        card(&mut c, m, 0., false, d.now);
        c
    };
    let pose = d.shell.above(d, Panel::Lobby, c.size[1], TILT);
    c.finish(Panel::Lobby.key(), pose, a)
}
/// Whether to leave theater, when others are there.
pub fn ask(d: &Desktop, a: f32) -> Spec {
    let [w, h] = ASK;
    let mut c = Canvas::new(w, h);
    c.fill([0., 0., w, h], 22., GLASS);
    let guest = d.shell.multiplayer.guest();
    let (title, note) = if guest {
        ("Leave the lobby?", "Exiting theater takes you out of it.")
    } else {
        ("Close the lobby?", "Exiting theater ends it for everyone.")
    };
    c.line([18., 14., w - 36., 24.], title, 16., Ink::Bright);
    c.line([18., 38., w - 36., 18.], note, 12.5, Ink::Dim);
    let half = (w - 2. * EDGE - 8.) / 2.;
    let y = h - EDGE - LAST;
    c.button([EDGE, y, half, LAST], "Stay", Btn::Lobby(Act::Stay));
    let exit = [EDGE + half + 8., y, half, LAST];
    c.primary(exit, "Exit theater", Btn::Lobby(Act::Exit));
    c.finish(
        Panel::Leave.key(),
        d.shell.above(d, Panel::Leave, h, TILT),
        a,
    )
}
/// The card, `x` from the left. `closes` if there is a button to put in its
/// place.
pub fn card(c: &mut Canvas, m: &State, x: f32, closes: bool, now: f32) {
    let wide = m.wide(now);
    c.fill([x, 0., wide, HEIGHT], 22., GLASS);
    if wide > CARD && wide < HOSTING {
        // On its way from one to the other.
        return;
    }
    let left = x + EDGE;
    let title = match m.link.status {
        lobby::Status::Opening | lobby::Status::Hosting(_) => "Host Settings",
        lobby::Status::Watching(_) => "Players here",
        _ => "Multiplayer",
    };
    heading(c, left, title);
    let off = m.link.status == lobby::Status::Off;
    if closes && off {
        let r = [x + CARD - EDGE - 30., 10., 30., 30.];
        c.glyph(Glyph::Right, r, 22., Ink::Dim);
        c.hit(r, 10., Btn::Lobby(Act::Card))
    }
    let last = [left, FOOT, INNER, LAST];
    match &m.link.status {
        lobby::Status::Off => menu(c, m, left),
        lobby::Status::Opening => wait(c, last, "Opening a tunnel…", "Cancel"),
        lobby::Status::Joining => wait(c, last, "Joining…", "Cancel"),
        lobby::Status::Hosting(code) => {
            host(c, m, left, code, now);
            let left = left + SETTINGS + APART;
            c.fill(
                [left - APART / 2. - 0.5, EDGE, 1., HEIGHT - 2. * EDGE],
                0.,
                HI,
            );
            heading(c, left, "Players here");
            let wide = HOSTING - 2. * EDGE - SETTINGS - APART;
            players(c, m, left, wide);
            mic(c, m, [left, FOOT, wide, LAST])
        }
        lobby::Status::Watching(_) => {
            players(c, m, left, INNER);
            let half = (INNER - 8.) / 2.;
            mic(c, m, [left, FOOT, half, LAST]);
            let leave = [left + half + 8., FOOT, half, LAST];
            c.button(leave, "Leave", Btn::Lobby(Act::Leave))
        }
    }
}
fn heading(c: &mut Canvas, left: f32, title: &str) {
    c.line([left + 2., 12., 200., 26.], title, 16., Ink::Bright)
}
/// Our own microphone, white while it is on.
fn mic(c: &mut Canvas, m: &State, r: Rect) {
    let on = !m.link.settings.muted;
    let (color, ink, glyph, label) = if on {
        (WHITE, Ink::Dark, Glyph::Mic, "Mic on")
    } else {
        (HI, Ink::Bright, Glyph::MicOff, "Muted")
    };
    c.fill(r, BUTTON_RADIUS, color);
    let [x, y, w, h] = r;
    let from = x + (w - 78.) / 2.;
    c.glyph(glyph, [from, y, 20., h], 20., ink);
    c.line([from + 27., y, 60., h], label, 13., ink);
    c.hit(r, BUTTON_RADIUS, Btn::Lobby(Act::Mic))
}
fn wait(c: &mut Canvas, last: Rect, what: &str, stop: &str) {
    c.label([last[0], 138., INNER, 24.], what, 14., Ink::Dim);
    c.button(last, stop, Btn::Lobby(Act::Leave))
}
fn menu(c: &mut Canvas, m: &State, left: f32) {
    let settings = &m.link.settings;
    let password = match settings.password.len() {
        0 => "None".into(),
        n => "•".repeat(n.min(12)),
    };
    for (i, (label, value, field)) in [
        ("Name", settings.name.clone(), Field::Name),
        ("Password", password, Field::Password),
    ]
    .into_iter()
    .enumerate()
    {
        let r = [left, 52. + i as f32 * 52., INNER, 46.];
        c.fill(r, BUTTON_RADIUS, HI);
        c.line([left + 14., r[1], 80., r[3]], label, 13., Ink::Dim);
        c.line(
            [left + 96., r[1], INNER - 110., r[3]],
            value,
            14.5,
            Ink::Bright,
        );
        c.hit(r, BUTTON_RADIUS, Btn::Lobby(Act::Type(field)))
    }
    if let Some(trouble) = &m.link.trouble {
        c.label([left, 160., INNER, 26.], &**trouble, 12.5, Ink::Dim)
    }
    c.primary([left, 192., INNER, 48.], "Host", Btn::Lobby(Act::Host));
    let join = Btn::Lobby(Act::Type(Field::Code));
    c.button([left, 250., INNER, 48.], "Join", join)
}
/// A long code, on two lines of about the same length.
fn halves(code: &str) -> [&str; 2] {
    if code.len() <= LINE {
        return [code, ""];
    }
    let middle = code.len() / 2;
    let breaks = code.match_indices('-').map(|(i, _)| i + 1);
    let at = breaks.min_by_key(|i| i.abs_diff(middle)).unwrap_or(middle);
    let (a, b) = code.split_at(at);
    [a, b]
}
fn host(c: &mut Canvas, m: &State, left: f32, code: &str, now: f32) {
    let r = [left, 48., SETTINGS, 50.];
    c.fill(r, BUTTON_RADIUS, HI);
    if m.copied.is_some_and(|at| now - at < COPIED) {
        c.text(r, "Copied", 14.)
    } else {
        let [first, second] = halves(code);
        let wide = SETTINGS - 54.;
        if second.is_empty() {
            c.line([left + 14., 48., wide, 50.], first, 14.5, Ink::Bright)
        } else {
            c.line([left + 14., 54., wide, 19.], first, 13., Ink::Bright);
            c.line([left + 14., 73., wide, 19.], second, 13., Ink::Bright)
        }
        let at = [left + SETTINGS - 40., 48., 30., 50.];
        c.glyph(Glyph::Copy, at, 20., Ink::Dim)
    }
    c.hit(r, BUTTON_RADIUS, Btn::Lobby(Act::Copy));
    let quality = m.link.settings.quality;
    let half = (SETTINGS - 8.) / 2.;
    let values = [
        format!("{}p", quality.height),
        format!("{} fps", quality.rate),
    ];
    let acts: [fn(i32) -> Act; 2] = [Act::Taller, Act::Faster];
    for (i, (value, act)) in values.into_iter().zip(acts).enumerate() {
        let x = left + i as f32 * (half + 8.);
        c.fill([x, 106., half, 42.], BUTTON_RADIUS, HI);
        c.text([x + 28., 106., half - 56., 42.], value, 13.5);
        for (at, glyph, by) in [(x, Glyph::Left, -1), (x + half - 30., Glyph::Right, 1)] {
            let r = [at, 106., 30., 42.];
            c.glyph(glyph, r, 22., Ink::Bright);
            c.hit(r, BUTTON_RADIUS, Btn::Lobby(act(by)))
        }
    }
    let r = [left, 156., SETTINGS, 42.];
    c.fill(r, BUTTON_RADIUS, HI);
    c.line([left + 14., 156., 160., 42.], "Captions", 13.5, Ink::Bright);
    let on = if m.link.settings.captions { 1. } else { 0. };
    c.switch(left + SETTINGS - 44., 168., on);
    c.hit(r, BUTTON_RADIUS, Btn::Lobby(Act::Captions));
    if let Some(trouble) = &m.link.trouble {
        let r = [left + 2., 206., SETTINGS - 4., 40.];
        c.line(r, &**trouble, 12.5, Ink::Bright)
    }
    let last = [left, FOOT, SETTINGS, LAST];
    c.button(last, "Close lobby", Btn::Lobby(Act::Leave))
}
/// Everyone, the host first, and how many they are.
fn players(c: &mut Canvas, m: &State, left: f32, wide: f32) {
    let all = &m.link.players;
    let count = [left + wide - 42., 12., 40., 26.];
    c.tail(count, all.len().to_string(), 14., Ink::Dim);
    let columns = if all.len() > ROWS { 2 } else { 1 };
    let each = wide / columns as f32;
    for (i, player) in all.iter().enumerate().take(ROWS * columns) {
        let x = left + (i / ROWS) as f32 * each;
        let y = 48. + (i % ROWS) as f32 * ROW;
        row(c, m, player, i == 0 && columns == 1, [x, y, each, ROW])
    }
}
/// Someone's picture and name, a ring round it while they speak, and a mark
/// if their microphone is off.
fn row(c: &mut Canvas, m: &State, player: &Player, host: bool, [x, y, w, h]: Rect) {
    let picture = [x + 3., y + (h - PICTURE) / 2.];
    tags::face(c, picture, PICTURE);
    if m.link.level(player.id).is_some() {
        tags::ring(c, picture, PICTURE)
    }
    let from = PICTURE + 14.;
    let mut end = w - 2.;
    if player.muted {
        end -= 20.;
        c.glyph(Glyph::MicOff, [x + end, y, 18., h], 17., Ink::Dim)
    }
    if host {
        end -= 36.;
        c.line([x + end, y, 34., h], "Host", 12., Ink::Dim)
    }
    c.line(
        [x + from, y, end - from - 4., h],
        &*player.name,
        14.,
        Ink::Bright,
    )
}
/// What is typed, over the keyboard: a code word by word, as its tunnel is
/// named, or one line of anything else.
pub fn typing(m: &State) -> Canvas {
    let mut c = Canvas::new(TYPING[0], TYPING[1]);
    let Some(field) = m.field else { return c };
    let [w, h] = TYPING;
    c.fill([0., 0., w, h], 22., GLASS);
    c.button([14., 14., 38., 38.], Glyph::Left, Btn::Lobby(Act::Back));
    let (title, done) = match field {
        Field::Code => ("Join a lobby", "Join"),
        Field::Key => ("The host's password", "Join"),
        Field::Name => ("Your name", "Done"),
        Field::Password => ("Password for guests", "Done"),
    };
    c.line([64., 14., 300., 38.], title, 15., Ink::Bright);
    let r = [w - 102., 14., 88., 38.];
    if m.fine() {
        c.primary(r, done, Btn::Lobby(Act::Done))
    } else {
        c.fill(r, BUTTON_RADIUS, HI);
        c.label(r, done, 13., Ink::Dim)
    }
    if field != Field::Code {
        let r = [14., 66., w - 28., 62.];
        c.fill(r, 14., HI);
        // Its end stays in view.
        c.text(r, end_of(&m.text), 18.);
        return c;
    }
    let paste = Btn::Lobby(Act::Paste);
    c.button([w - 148., 14., 38., 38.], Glyph::Paste, paste);
    let wide = (w - 28. - (WORDS - 1) as f32 * DASH) / WORDS as f32;
    for (i, word) in m.words.iter().enumerate() {
        let r = [14. + i as f32 * (wide + DASH), 66., wide, 62.];
        if i > 0 {
            c.fill([r[0] - DASH / 2. - 5., 96., 10., 2.], 1., [1., 1., 1., 0.5])
        }
        c.fill(r, 14., HI);
        if i == m.at {
            c.outline(r, 14., 2., WHITE)
        }
        c.text(r, &**word, 16.);
        c.hit(r, 14., Btn::Lobby(Act::Word(i)))
    }
    c
}
/// As much of the end of a text as there is room for.
fn end_of(text: &str) -> String {
    const ROOM: usize = 46;
    let count = text.chars().count();
    text.chars().skip(count.saturating_sub(ROOM)).collect()
}
#[cfg(test)]
mod tests {
    use super::*;
    use keyboard::{BACKSPACE, SPACE};

    fn typed(text: &str) -> State {
        let mut m = State::default();
        m.edit(Field::Code);
        press(&mut m, text);
        m
    }
    fn press(m: &mut State, text: &str) {
        for c in text.chars() {
            m.key(match c {
                ' ' => Btn::Code(SPACE),
                '<' => Btn::Code(BACKSPACE),
                c => Btn::Key(c),
            })
        }
    }
    #[test]
    fn space_goes_on_to_the_next_word() {
        let mut m = typed("Seasonal  deck-organisms sf");
        assert_eq!(m.words, ["seasonal", "deck", "organisms", "sf"]);
        // Another space has nowhere to go.
        press(&mut m, " x");
        assert_eq!((m.at, &*m.words[3]), (3, "sfx"));
        // Rubbing out goes back through the words.
        press(&mut m, "<<<<<");
        assert_eq!((m.at, &*m.words[2]), (2, "organism"));
    }
    #[test]
    fn a_code_has_three_words_or_four_and_no_gap() {
        for (text, fine) in [
            ("", false),
            ("one two", false),
            ("one two three", true),
            ("one two three four", true),
        ] {
            assert_eq!(typed(text).fine(), fine, "{text}")
        }
        let mut m = typed("one two three four");
        m.words[1].clear();
        assert!(!m.fine());
        m.fill("a-b-c-d-e");
        assert_eq!(m.words, ["a", "b", "c", "d-e"]);
        assert!(m.fine());
        m.fill("a-b-c");
        assert_eq!((m.at, m.fine()), (3, true));
    }
}
