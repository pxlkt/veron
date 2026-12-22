//! Watching together. Its card stands beside theater's panel, where a button
//! opens it, or on its own when it is opened from the control panel: to open
//! a lobby or join one, then the host's settings, or whose lobby one is in. A
//! code, a name or a password is typed with the keyboard, on a card of its own.
use super::*;
use crate::lobby::{
    self,
    avatar::{self, PARTS},
    wire::Body,
};
use std::sync::mpsc;
/// The card and the button in its place while it is closed, both as tall as
/// theater's panel, and the card that shows what is typed.
pub const CARD: f32 = 340.;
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
/// "Copied" shows this long.
const COPIED: f32 = 1.6;
/// Codes longer than this take two lines.
const LINE: usize = 34;
/// Rows of people there is room for, in two columns, for a host and a guest.
const ROWS: [usize; 2] = [4, 9];
const ROW: f32 = 20.;
/// Where others are comes many times a second, but less often than a frame:
/// they get there this much of the way each second.
const EASE: f32 = 16.;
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
}
#[derive(Default)]
pub struct State {
    pub link: lobby::Lobby,
    card: bool,
    /// How much of the card is out.
    pub out: Tween,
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
    /// Everyone else as they are seen, on their way to where they are.
    seen: Vec<(u16, Body)>,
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
/// The room's place, while there is one.
fn frame(d: &Desktop) -> Option<Matrix> {
    let room = d.shell.theater.world(d.now, d.layout.stands())?;
    (room.amount > 0.5).then_some(room.frame)
}
pub fn update(r: &mut Registry, since: f32) {
    let d = &mut r.desktop;
    let (now, head) = (d.now, aside(d));
    let place = frame(d);
    let own = stand(place, d, d.shell.theater.seat(), 0.);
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
    // The others, as they are seen.
    let k = 1. - (-since * EASE).exp();
    let toward = |from: Option<Matrix>, to: Option<Matrix>| match (from, to) {
        (Some(from), Some(to)) => Some(Pose(Pose(from).blend(to, k)).squared()),
        (_, to) => to,
    };
    let seen = std::mem::take(&mut m.seen);
    m.seen = (m.link.others.iter())
        .map(|o| {
            let from = seen.iter().find(|v| v.0 == o.id).map_or(o.body, |v| v.1);
            let body = Body {
                head: toward(from.head, o.body.head),
                hands: [0, 1].map(|i| toward(from.hands[i], o.body.hands[i])),
            };
            (o.id, body)
        })
        .collect();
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
/// Where each part of everyone else stands in the room, while in theater.
pub fn people(r: &Registry) -> Vec<[Matrix; PARTS]> {
    let d = &r.desktop;
    let m = &d.shell.multiplayer;
    if d.shell.theater.amount(d.now) < 0.5 {
        return vec![];
    }
    let place = frame(d);
    let me = m.link.players.iter().position(|p| p.id == m.link.own());
    let people = m.link.others.iter().zip(&m.seen);
    people
        .filter_map(|(o, (_, body))| {
            let beside = o.place as f32 - me.unwrap_or(0) as f32;
            let at = Pose(stand(place, d, o.seat, beside));
            Some(avatar::pose(body)?.map(|m| at.then(m)))
        })
        .collect()
}
/// The card on its own, or the one to type on.
pub fn draw(d: &Desktop, a: f32) -> Spec {
    let m = &d.shell.multiplayer;
    let c = if m.field.is_some() {
        typing(m)
    } else {
        let mut c = Canvas::new(CARD, HEIGHT);
        card(&mut c, m, 0., false, d.now);
        c
    };
    let pose = d.shell.above(d, Panel::Lobby, c.size[1], TILT);
    c.finish(Panel::Lobby.key(), pose, a)
}
/// The card, `x` from the left. `closes` if there is a button to put in its
/// place.
pub fn card(c: &mut Canvas, m: &State, x: f32, closes: bool, now: f32) {
    c.fill([x, 0., CARD, HEIGHT], 22., GLASS);
    let left = x + EDGE;
    let title = match m.link.status {
        lobby::Status::Opening | lobby::Status::Hosting(_) => "Host Settings",
        _ => "Multiplayer",
    };
    c.line([left + 2., 12., 200., 26.], title, 16., Ink::Bright);
    let off = m.link.status == lobby::Status::Off;
    if closes && off {
        let r = [x + CARD - EDGE - 30., 10., 30., 30.];
        c.glyph(Glyph::Right, r, 22., Ink::Dim);
        c.hit(r, 10., Btn::Lobby(Act::Card))
    }
    let last = [left, HEIGHT - EDGE - 40., INNER, 40.];
    match &m.link.status {
        lobby::Status::Off => menu(c, m, left),
        lobby::Status::Opening => wait(c, last, "Opening a tunnel…", "Cancel"),
        lobby::Status::Joining => wait(c, last, "Joining…", "Cancel"),
        lobby::Status::Hosting(code) => host(c, m, last, code, now),
        lobby::Status::Watching(_) => {
            players(c, m, [left, 50.], ROWS[1]);
            c.button(last, "Leave", Btn::Lobby(Act::Leave))
        }
    }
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
fn host(c: &mut Canvas, m: &State, last: Rect, code: &str, now: f32) {
    let left = last[0];
    let r = [left, 48., INNER, 50.];
    c.fill(r, BUTTON_RADIUS, HI);
    if m.copied.is_some_and(|at| now - at < COPIED) {
        c.text(r, "Copied", 14.)
    } else {
        let [first, second] = halves(code);
        let wide = INNER - 58.;
        if second.is_empty() {
            c.line([left + 14., 48., wide, 50.], first, 14.5, Ink::Bright)
        } else {
            c.line([left + 14., 54., wide, 19.], first, 13., Ink::Bright);
            c.line([left + 14., 73., wide, 19.], second, 13., Ink::Bright)
        }
        let at = [left + INNER - 40., 48., 30., 50.];
        c.glyph(Glyph::Copy, at, 20., Ink::Dim)
    }
    c.hit(r, BUTTON_RADIUS, Btn::Lobby(Act::Copy));
    let quality = m.link.settings.quality;
    let half = (INNER - 8.) / 2.;
    let values = [
        format!("{}p", quality.height),
        format!("{} fps", quality.rate),
    ];
    let acts: [fn(i32) -> Act; 2] = [Act::Taller, Act::Faster];
    for (i, (value, act)) in values.into_iter().zip(acts).enumerate() {
        let x = left + i as f32 * (half + 8.);
        c.fill([x, 106., half, 42.], BUTTON_RADIUS, HI);
        c.text([x + 36., 106., half - 72., 42.], value, 14.);
        for (at, glyph, by) in [(x, Glyph::Left, -1), (x + half - 36., Glyph::Right, 1)] {
            let r = [at, 106., 36., 42.];
            c.glyph(glyph, r, 22., Ink::Bright);
            c.hit(r, BUTTON_RADIUS, Btn::Lobby(act(by)))
        }
    }
    match &m.link.trouble {
        Some(trouble) => c.line([left + 2., 158., INNER, 18.], &**trouble, 12.5, Ink::Bright),
        None => players(c, m, [left, 156.], ROWS[0]),
    }
    c.button(last, "Close lobby", Btn::Lobby(Act::Leave))
}
/// Everyone, the host first, one column after the other.
fn players(c: &mut Canvas, m: &State, [left, top]: [f32; 2], rows: usize) {
    let all = &m.link.players;
    let title = format!("{} watching", all.len());
    c.line([left + 2., top, 200., 16.], title, 12., Ink::Dim);
    // The last place says how many more there are, if there are.
    let room = 2 * rows;
    let shown = if all.len() > room {
        room - 1
    } else {
        all.len()
    };
    let half = INNER / 2.;
    let at = |i: usize, wide: f32| {
        let (column, row) = (i / rows, i % rows);
        let x = left + 2. + column as f32 * half;
        [x, top + 19. + row as f32 * ROW, wide, ROW]
    };
    for (i, player) in all.iter().take(shown).enumerate() {
        let wide = if i == 0 { half - 48. } else { half - 10. };
        c.line(at(i, wide), &*player.name, 13.5, Ink::Bright);
        if i == 0 {
            let [x, y, ..] = at(i, wide);
            c.line([x + half - 42., y, 34., ROW], "Host", 11.5, Ink::Dim)
        }
    }
    if all.len() > shown {
        let more = format!("{} more", all.len() - shown);
        c.line(at(shown, half - 10.), more, 13.5, Ink::Dim)
    }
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
