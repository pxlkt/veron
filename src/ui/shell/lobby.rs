//! Watching together. Its card stands in theater's panel, or on its own when
//! it is opened from the control panel: to open a lobby or join one, then who
//! is there, with the host's settings beside them if it is ours. Everyone else
//! has a page there, with how loud they are to us. A code, a name or a
//! password is typed with the keyboard, on a card of its own.
use super::*;
use crate::avatar::{
    Avatar,
    closet::Closet,
    figure::{Build, RELAXED, Stance, gesture},
    photo::Shot,
};
use crate::lobby::{
    self,
    voice::Scene,
    wire::{Body, Member},
};
use crate::scene::Prop;
use std::{collections::HashMap, sync::mpsc};
/// The card, as tall as theater's panel. Then the card that shows what is typed.
pub const CARD: f32 = 340.;
pub const TYPING: [f32; 2] = [640., 142.];
pub const HEIGHT: f32 = 312.;
const TILT: f32 = 10.;
/// A tunnel is named with this many words, and this wide is the gap between
/// their boxes.
const WORDS: usize = 4;
const DASH: f32 = 24.;
const EDGE: f32 = 14.;
const INNER: f32 = CARD - 2. * EDGE;
/// Where theater does not have a host's settings beside the card, they are on
/// one of their own, this wide and this far from it.
const SETTINGS: f32 = 246.;
const APART: f32 = 10.;
/// The card's last buttons, and how far up they begin.
const LAST: f32 = 40.;
const FOOT: f32 = HEIGHT - EDGE - LAST;
/// "Copied" shows this long.
const COPIED: f32 = 1.6;
/// Codes longer than this take two lines.
const LINE: usize = 18;
/// What an address is that Cloudflare makes up each time.
const QUICK: &str = "Quick link";
/// People stand below each other, and in two columns if they are more than
/// there are rows. That is room for all that a lobby holds.
const ROWS: usize = 6;
const ROW: f32 = 33.;
const PICTURE: f32 = 25.;
/// On their own page: how large someone's picture is, and how tall what is
/// beside it.
const PORTRAIT: f32 = 88.;
const BESIDE_IT: f32 = 40.;
/// So many avatars to send at a time.
const ACROSS: usize = 4;
/// Voices are set in steps of a tenth, up to twice as loud.
const PLAIN: i32 = 10;
const LOUDEST: i32 = 20;
/// The question before leaving theater.
const ASK: [f32; 2] = [330., 126.];
/// Without a room, everyone stands this far beside the next, with a floor this
/// far below their eyes.
const BESIDE: f32 = 0.9;
pub const FLOOR: f32 = 1.45;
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
    Type(Field),
    /// Go on with this word of the code.
    Word(usize),
    /// What was typed is meant, or is not.
    Done,
    Back,
    Paste,
    Copy,
    Host,
    /// Go to where the lobby's address is chosen, or back from there.
    Address,
    /// Have it be our own, or a new one each time.
    Own(bool),
    /// Pick a domain at Cloudflare, or do not after all.
    SignIn,
    GiveUp,
    /// Copy where to do that.
    CopyPage,
    /// Close our lobby, or leave someone else's.
    Leave,
    Taller(i32),
    Faster(i32),
    /// Write down what everyone says, or not.
    Captions,
    /// Turn our microphone on or off.
    Mic,
    /// Go to the page of whoever has this id, and back to all of them.
    Who(u16),
    Everyone,
    /// Have them louder or quieter here, or not at all.
    Volume(i32),
    Quiet,
    /// Send them the avatar with this place in the Dressing Room, or show
    /// more of those.
    Give(usize),
    More(i32),
    /// Leave theater and the lobby after all, or neither.
    Exit,
    Stay,
}
/// How someone is heard here.
#[derive(Clone, Copy)]
struct Volume {
    steps: i32,
    quiet: bool,
}
impl Default for Volume {
    fn default() -> Self {
        Self {
            steps: PLAIN,
            quiet: false,
        }
    }
}
impl Volume {
    fn gain(self) -> f32 {
        if self.quiet {
            0.
        } else {
            self.steps as f32 / PLAIN as f32
        }
    }
}
#[derive(Default)]
pub struct State {
    pub link: lobby::Lobby,
    /// We are a browser, which joins lobbies but has none of its own.
    #[cfg(test)]
    pub browser: bool,
    pub field: Option<Field>,
    text: String,
    /// The code being typed, and which of its words is.
    words: [String; WORDS],
    at: usize,
    /// The lobby being joined.
    code: String,
    /// Whether the lobby's address is being chosen, and the page for that has
    /// been opened.
    address: bool,
    opened: bool,
    pasted: Option<mpsc::Receiver<String>>,
    copied: Option<f32>,
    /// The film's window, once theater has it.
    film: Option<Id>,
    /// Everyone else.
    pub people: Vec<tags::Person>,
    /// Who was here in the last frame, or nobody outside of a lobby.
    here: Vec<u16>,
    /// Pictures of everyone, by who they are, and the last frame's code.
    pub(super) portraits: HashMap<u16, String>,
    hosted: bool,
    /// Whose page is open.
    pub who: Option<u16>,
    volumes: HashMap<u16, Volume>,
    /// Which of the host's avatars are shown first, and what they have sent
    /// to whom, by its key.
    first: usize,
    given: Vec<(u16, String)>,
}
/// Those of our avatars that can be sent: everyone has the Tworpian.
fn gifts(closet: &Closet) -> impl Iterator<Item = (usize, &Arc<Avatar>)> {
    let all = closet.avatars.iter().enumerate();
    all.filter(|(_, a)| !a.parts.is_empty())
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
    /// The words so far, as one.
    fn typed(&self) -> String {
        let last = self.words.iter().rposition(|w| !w.is_empty());
        self.words[..=last.unwrap_or(0).max(self.at)].join("-")
    }
    /// A name under a domain of someone's own is in one piece.
    fn dotted(&self) -> bool {
        self.words[0].contains('.')
    }
    /// The same, for a code. Space goes on to the next word, and rubbing out
    /// goes back to the one before.
    fn spell(&mut self, b: Btn) {
        if b == Btn::Key('.') || self.dotted() {
            let mut text = self.typed();
            match b {
                Btn::Code(keyboard::BACKSPACE) => {
                    text.pop();
                }
                Btn::Key(c) if c.is_ascii_alphanumeric() || ".-".contains(c) => {
                    text.push(c.to_ascii_lowercase())
                }
                _ => {}
            }
            self.fill(&text);
            // Rubbed out up to its dot, it goes on where it ends.
            let typed = self.words.iter().rposition(|w| !w.is_empty());
            self.at = typed.unwrap_or(0);
            return;
        }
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
        let most = if code.contains('.') { 1 } else { WORDS };
        let mut words = code.splitn(most, '-');
        self.words = std::array::from_fn(|_| words.next().unwrap_or_default().into());
        let typed = self.words.iter().take_while(|w| !w.is_empty()).count();
        self.at = typed.min(most - 1)
    }
    /// Whether what was typed will do.
    fn fine(&self) -> bool {
        match self.field {
            Some(Field::Code) if self.dotted() => lobby::code(&self.typed()).is_some(),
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
    /// Whether somebody else sits there, or is about to be back.
    pub fn taken(&self, seat: usize) -> bool {
        let own = self.link.own();
        let left = |id| self.link.others.iter().any(|o| o.id == id && o.body.left);
        (self.link.members.iter()).any(|p| p.id != own && p.seat == seat && !left(p.id))
    }
    /// Whether our avatars are shown, to be sent to someone.
    pub fn sends(&self) -> bool {
        self.who.is_some() && self.hosting().is_some()
    }
    /// With others, or about to be.
    pub fn together(&self) -> bool {
        use lobby::Status::*;
        matches!(self.link.status, Opening | Late | Hosting(_) | Watching(_))
    }
    /// The code of our own lobby, while it is open.
    pub fn hosting(&self) -> Option<&str> {
        match &self.link.status {
            lobby::Status::Hosting(code) => Some(code),
            _ => None,
        }
    }
    /// How loud those are who are not as they were.
    fn volumes(&self) -> Vec<(u16, f32)> {
        let mut all: Vec<_> = self.volumes.iter().map(|(id, v)| (*id, v.gain())).collect();
        all.retain(|v| v.1 != 1.);
        all.sort_by_key(|v| v.0);
        all
    }
    pub fn portrait(&self, id: u16) -> Option<&str> {
        self.portraits.get(&id).map(String::as_str)
    }
    /// In someone else's lobby, whose host decides about the room.
    pub fn guest(&self) -> bool {
        self.link.watching()
    }
}
pub fn click(r: &mut Registry, act: Act) {
    let now = r.desktop.now;
    let s = &mut r.desktop.shell;
    let m = &mut s.lobby;
    match act {
        Act::Type(field) => m.edit(field),
        Act::Word(i) => m.at = i.min(WORDS - 1),
        Act::Done => m.done(),
        Act::Back => m.field = None,
        Act::Copy => {
            if let lobby::Status::Hosting(code) = &m.link.status {
                let link = lobby::link(code);
                copy(r, link)
            }
        }
        Act::Paste => {
            let (give, pasted) = mpsc::channel();
            m.pasted = Some(pasted);
            r.command(Command::Paste(give))
        }
        Act::Host => {
            m.address = false;
            m.link.open(s.theater.room(), s.theater.seat())
        }
        Act::Address => m.address = !m.address,
        Act::Own(own) => {
            m.link.settings.own = own;
            m.link.save()
        }
        Act::SignIn => {
            m.opened = false;
            m.link.sign_in()
        }
        Act::GiveUp => m.link.give_up(),
        Act::CopyPage => {
            if let Some(page) = m.link.page().map(String::from) {
                copy(r, page)
            }
        }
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
        Act::Who(id) => (m.who, m.first) = (Some(id), 0),
        Act::Everyone => m.who = None,
        Act::Volume(by) => {
            if let Some(id) = m.who {
                let volume = m.volumes.entry(id).or_default();
                volume.steps = (volume.steps + by).clamp(0, LOUDEST);
                volume.quiet = false
            }
        }
        Act::Quiet => {
            if let Some(id) = m.who {
                let volume = m.volumes.entry(id).or_default();
                volume.quiet = !volume.quiet
            }
        }
        Act::Give(i) => {
            let closet = &s.dressing.closet;
            if let (Some(id), Some(avatar)) = (m.who, closet.avatars.get(i)) {
                let gift = (id, avatar.key.clone());
                if !m.given.contains(&gift) {
                    m.link.give(id, avatar, closet.look_of(avatar));
                    m.given.push(gift)
                }
            }
        }
        Act::More(by) => {
            // One more than there are, for the way to add one.
            let last = gifts(&s.dressing.closet).count() / ACROSS;
            let page = (m.first / ACROSS) as i32 + by;
            m.first = page.clamp(0, last as i32) as usize * ACROSS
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
fn copy(r: &mut Registry, link: String) {
    let link = link.into_bytes();
    let text = ["text/plain;charset=utf-8", "text/plain", "UTF8_STRING"];
    r.desktop.shell.lobby.copied = Some(r.desktop.now);
    let contents = text.map(|v| (v.into(), link.clone().into())).into();
    r.command(Command::Copy(contents))
}
/// The lobby we were in is over: theater ends with its film.
fn end(r: &mut Registry) {
    let film = r.desktop.shell.lobby.film.take();
    if film.is_some() && r.desktop.shell.theater.screen == film {
        theater::exit(r)
    }
}
/// Where a seat's eyes are, or where someone stands without a room. All of it
/// is as large as it is for whoever has our avatar's eyes.
fn stand(room: Option<Matrix>, d: &Desktop, seat: usize, beside: f32) -> Matrix {
    let t = &d.shell.theater;
    match (room, t.world_seat(seat)) {
        (Some(frame), Some(seat)) => Pose(frame).then(seat),
        _ => {
            let small = t.build.small;
            let place = [beside * BESIDE, FLOOR * (1. - small), 0.];
            let mut there = Pose::IDENTITY;
            for i in 0..3 {
                there[i][3] = place[i]
            }
            Pose(d.layout.ground()).then(Pose(there).times(1. / small))
        }
    }
}
/// Where our own seat has us.
pub fn own(d: &Desktop) -> Matrix {
    stand(frame(d), d, d.shell.theater.seat(), 0.)
}
/// The room's place, while there is one.
pub fn frame(d: &Desktop) -> Option<Matrix> {
    let room = d.shell.theater.world(d.now, d.layout.stands())?;
    (room.amount > 0.5).then_some(room.frame)
}
/// Where our head is, from our seat.
pub fn eyes(d: &Desktop) -> Option<Matrix> {
    let own = own(d);
    let head = d.shell.head?;
    Some(Pose(Pose(head).within(own)).squared())
}
/// How we are now, from our seat, as someone would be who is as tall as people
/// are: so it fits an avatar of any size.
pub fn body(d: &Desktop) -> Body {
    let own = own(d);
    let within = |m: Matrix| Pose(Pose(m).within(own)).squared();
    let eyes = eyes(d);
    let small = d.shell.theater.build.small;
    let from = eyes.map_or([0.; 3], |m| Pose(m).origin());
    let to = d.shell.theater.human(from);
    let human = |mut m: Matrix| {
        for i in 0..3 {
            m[i][3] = to[i] + (m[i][3] - from[i]) / small
        }
        m
    };
    let holds = d.shell.theater.menu;
    // The controllers are in their hands as they are, or nobody sees them.
    let curls = |i: usize| match d.curls[i] {
        Some(curls) if holds || d.feels[i] => curls,
        Some(curls) => gesture(curls),
        None => RELAXED,
    };
    Body {
        head: eyes.map(human),
        hands: d.aims.map(|a| a.map(|a| human(within(a)))),
        curls: [curls(0), curls(1)],
        stands: d.shell.theater.stood(),
        left: d.shell.theater.left(),
        jumps: d.shell.theater.jumps(),
        holds,
        camera: camera::shown(d).map(within),
    }
}
/// Tell of whoever has come since the last frame. Those who were here
/// before us have not come.
fn greet(d: &mut Desktop) {
    let s = &mut d.shell;
    let link = &s.lobby.link;
    let own = link.own();
    let inside = link.members.iter().any(|p| p.id == own);
    let here: Vec<u16> = (link.members.iter())
        .filter(|_| inside)
        .map(|p| p.id)
        .collect();
    let was = std::mem::replace(&mut s.lobby.here, here);
    if !inside || !was.contains(&own) {
        return;
    }
    let members = &s.lobby.link.members;
    let silent = s.control.dnd || s.open.is_some();
    for p in members.iter().filter(|p| !was.contains(&p.id)) {
        let notice = services::Notice {
            app: "Lobby".into(),
            message: format!("{} joined", p.name),
            note: format!("{} in the lobby", members.len()),
            glyph: Some(Glyph::Group),
            ..Default::default()
        };
        s.notifications.push(notice, d.now, silent)
    }
}
pub fn update(r: &mut Registry, since: f32) {
    let d = &mut r.desktop;
    let (now, head, body) = (d.now, aside(d), body(d));
    let s = &mut d.shell;
    let was = s.lobby.link.guest();
    s.lobby.link.poll();
    greet(d);
    let s = &mut d.shell;
    if !s.lobby.opened
        && let Some(page) = s.lobby.link.page()
    {
        s.send(services::Request::Page(page.into()));
        s.lobby.opened = true
    }
    let hosts = s.lobby.hosting().is_some();
    if hosts && !std::mem::replace(&mut s.lobby.hosted, hosts) {
        // The code is there, for them to give to others.
        s.theater.side = theater::Side::Host
    }
    s.lobby.hosted = hosts;
    if std::mem::take(&mut s.lobby.link.locked) {
        // Wherever they went while it was asked.
        if !matches!(s.open, Some(Panel::Theater | Panel::Lobby)) {
            s.show(now, Some(Panel::Lobby))
        }
        s.lobby.edit(Field::Key)
    }
    let m = &mut s.lobby;
    if let Some(text) = m.pasted.as_ref().and_then(|p| p.try_recv().ok()) {
        m.pasted = None;
        // A code is all there is, whatever was typed before.
        if m.field == Some(Field::Code) {
            m.fill(&lobby::code(&text).unwrap_or_default())
        }
    }
    m.copied = m.copied.filter(|at| now - at < COPIED);
    // The others, as they are seen.
    let gpu = s.gpu.as_ref();
    let (link, people) = (&mut m.link, &mut m.people);
    people.retain(|p| link.others.iter().any(|o| o.id == p.id));
    for o in &link.others {
        let known = people.iter().position(|p| p.id == o.id);
        let i = known.unwrap_or_else(|| {
            people.push(tags::Person::new(o.id, o.body));
            people.len() - 1
        });
        if let Some(member) = link.members.iter().find(|p| p.id == o.id) {
            people[i].call(&member.name, member.muted);
            people[i].wear(gpu, &member.look, || link.fetch())
        }
        let stance = s.theater.stance(o.seat, &o.body);
        let stance = stance.unwrap_or(Stance::on(FLOOR));
        let item = (link.members.iter().find(|p| p.id == o.id)).and_then(|p| p.item);
        let ring = s.theater.ring(item);
        people[i].update(now, since, o.body, (stance, ring), link.level(o.id))
    }
    for said in link.said.drain(..) {
        if let Some(p) = people.iter_mut().find(|p| p.id == said.id) {
            p.say(now, &said.text)
        }
    }
    listen(d);
    let s = &mut d.shell;
    let m = &mut s.lobby;
    if m.link.watching() {
        let from = m.link.members.first().map_or("", |p| &p.name);
        for look in std::mem::take(&mut m.link.gifts) {
            s.dressing.closet.lend(look, m.link.fetch(), from)
        }
    } else {
        s.dressing.closet.give_back()
    }
    if !m.together() {
        m.volumes.clear();
        m.given.clear()
    }
    let members = &m.link.members;
    m.who = m.who.filter(|id| members.iter().any(|p| p.id == *id));
    portray(m, &mut s.dressing, s.gpu.as_ref());
    let guest = m.link.guest();
    if guest || m.hosting().is_some() {
        s.theater.indoors(now, head)
    }
    let (room, seat) = (s.theater.room(), s.theater.seat());
    let screen = s.theater.screen.filter(|_| s.theater.active());
    let playing = screen.and_then(|id| r.windows.get(&id)?.pid);
    let volume = s.theater.volume.percent() as f32 / 100.;
    m.link.tell(room, seat, body, playing, volume);
    m.link.hold(s.theater.item());
    m.link
        .dress(s.dressing.closet.avatar(), s.dressing.closet.shown());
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
    let member = m.link.members.iter().find(|p| p.id == me);
    if let Some(member) = member.filter(|p| p.seat != seat) {
        s.theater.click(now, Btn::Seat(member.seat), head)
    }
    let known = m.film.filter(|id| r.windows.contains_key(id));
    let ours = |w: &crate::registry::Window| chrome::label(w).0 == lobby::guest::APP;
    match (m.film, known) {
        // Its window opens once, and theater begins.
        (None, _) => {
            if let Some(id) = r.windows.iter().find(|(_, w)| ours(w)).map(|v| *v.0) {
                r.desktop.shell.lobby.film = Some(id);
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
/// Everyone has a picture of how they look now, or as they looked until there
/// is one.
fn portray(m: &mut State, dressing: &mut dressing::State, gpu: Option<&Arc<Gpu>>) {
    let closet = &dressing.closet;
    let own = (m.link.own(), (closet.avatar().clone(), closet.worn()));
    let others = m.people.iter().filter_map(|p| {
        let (avatar, worn) = p.dressing.on()?;
        Some((p.id, (avatar.clone(), worn.to_vec())))
    });
    let members = &m.link.members;
    (m.portraits).retain(|id, _| members.iter().any(|p| p.id == *id));
    if m.sends() {
        for (_, avatar) in gifts(closet) {
            dressing.album.want(gpu, avatar, &Shot::Avatar)
        }
    }
    for (id, (avatar, worn)) in others.chain([own]) {
        let shot = Shot::Portrait(worn);
        dressing.album.want(gpu, &avatar, &shot);
        if let Some(path) = dressing.album.of(&avatar, &shot) {
            m.portraits.insert(id, path);
        }
    }
}
/// Everyone speaks from where they are seen, in a place that sounds as it
/// looks.
fn listen(d: &mut Desktop) {
    // As far as it is in the room, whatever size we are.
    let place = frame(d).unwrap_or_else(|| own(d));
    let within = |m: Matrix| Pose(Pose(m).within(place)).squared();
    let speakers = heads(d).into_iter().map(|(id, at)| (id, within(at)));
    let scene = Scene {
        listener: Some(within(d.shell.head.unwrap_or_else(|| own(d)))),
        speakers: speakers.collect(),
        volumes: d.shell.lobby.volumes(),
        ..Scene::in_room(Some(&d.shell.theater.room()), d.shell.theater.part(d.now))
    };
    d.shell.lobby.link.listen(scene)
}
/// Everyone else and where they sit, while in theater.
fn others(d: &Desktop) -> impl Iterator<Item = (&tags::Person, Pose)> {
    let m = &d.shell.lobby;
    let there = d.shell.theater.amount(d.now) >= 0.5;
    let place = frame(d);
    let me = m.link.members.iter().position(|p| p.id == m.link.own());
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
        .filter_map(|(p, at)| Some((p.id, Pose(at.then(p.eyes()?)).squared())))
        .collect()
}
/// Where their cameras are.
pub fn cameras(d: &Desktop) -> Vec<(u16, Matrix)> {
    others(d)
        .filter_map(|(p, at)| Some((p.id, Pose(at.then(p.body.camera?)).squared())))
        .collect()
}
/// All of them, where they are.
pub fn people(r: &Registry) -> Vec<crate::scene::Person> {
    others(&r.desktop)
        .filter(|(p, _)| p.body.head.is_some() && !p.dressing.seen.is_empty())
        .map(|(p, at)| crate::scene::Person {
            worn: p.dressing.seen.clone(),
            pose: at.0,
        })
        .collect()
}
/// Everyone else who stands, where they are in the room that stands at `frame`.
pub fn swimmers(d: &Desktop, frame: Matrix) -> Vec<super::splash::Swimmer> {
    let members = &d.shell.lobby.link.members;
    let all = others(d).filter(|(p, _)| p.body.stands);
    all.filter_map(|(p, at)| {
        let within = |m: Matrix| Pose(Pose(at.then(m)).within(frame)).origin();
        let (head, eyes) = (within(p.body.head?), within(p.eyes()?));
        let build = p.dressing.figure().map(|f| f.build()).unwrap_or_default();
        let item = members.iter().find(|m| m.id == p.id).and_then(|m| m.item);
        // Their hands are as far from their eyes as they are large.
        let hand = |m: Matrix| {
            let there = within(m);
            std::array::from_fn(|i| eyes[i] + (there[i] - head[i]) * build.small)
        };
        Some(super::splash::Swimmer {
            id: 1 + u32::from(p.id),
            eyes,
            small: build.small,
            ring: (d.shell.theater.ring(item)).then(|| build.waist() * build.small),
            hands: p.body.hands.map(|h| h.map(hand)),
        })
    })
    .collect()
}
/// What of the room everyone has on, by its place among its items, and where
/// that is. The first is our own, if we have any.
pub fn held(d: &Desktop) -> Vec<(usize, Matrix)> {
    let t = &d.shell.theater;
    let (Some(frame), Some(world)) = (frame(d), t.room().world) else {
        return vec![];
    };
    let ground = &world.plan().ground;
    let place = |item: Option<usize>, eyes: Matrix, build: Build| {
        let small = build.small;
        let item = item.filter(|&i| i < world.items().len())?;
        let at = Pose(Pose(eyes).within(frame)).origin();
        let at = Pose(ground.worn(at, build.waist() * small, t.tide(d.now))).sized(small);
        Some((item, Pose(frame).then(at)))
    };
    let own = (d.shell.head).and_then(|head| place(t.item(), head, t.build));
    let members = &d.shell.lobby.link.members;
    let others = others(d).filter_map(|(p, at)| {
        let item = members.iter().find(|m| m.id == p.id)?.item;
        let build = p.dressing.figure().map(|f| f.build()).unwrap_or_default();
        place(item, at.then(p.eyes()?), build)
    });
    own.into_iter().chain(others).collect()
}
/// The same to draw.
pub fn worn(d: &Desktop) -> Vec<Prop> {
    let prop = |(item, pose)| {
        let mesh: &std::sync::Arc<_> = d.shell.theater.items.get::<usize>(item)?;
        Some(Prop {
            mesh: mesh.clone(),
            pose,
        })
    };
    held(d).into_iter().filter_map(prop).collect()
}
/// The card on its own, or the one to type on.
pub fn draw(d: &Desktop, a: f32) -> Spec {
    let m = &d.shell.lobby;
    let c = if m.field.is_some() {
        typing(m)
    } else {
        let left = m.hosting().map_or(0., |_| SETTINGS + APART);
        let mut c = Canvas::new(left + CARD, HEIGHT);
        if left > 0. {
            c.fill([0., 0., SETTINGS, HEIGHT], 22., GLASS);
            heading(&mut c, EDGE, "Host Settings");
            host(&mut c, m, [EDGE, 48.], SETTINGS - 2. * EDGE, d.now)
        }
        card(&mut c, m, &d.shell.dressing, left);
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
    let guest = d.shell.lobby.guest();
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
/// The card, `x` from the left.
pub fn card(c: &mut Canvas, m: &State, dressing: &dressing::State, x: f32) {
    c.fill([x, 0., CARD, HEIGHT], 22., GLASS);
    let left = x + EDGE;
    if let Some(member) = m.link.members.iter().find(|p| Some(p.id) == m.who) {
        return person(c, m, member, dressing, left);
    }
    if m.address && m.link.status == lobby::Status::Off {
        return address(c, m, left);
    }
    let title = match m.link.status {
        lobby::Status::Hosting(_) | lobby::Status::Watching(_) => "People here",
        _ => "Watch together",
    };
    heading(c, left, title);
    let last = [left, FOOT, INNER, LAST];
    match &m.link.status {
        lobby::Status::Off => menu(c, m, left),
        lobby::Status::Opening => wait(c, last, "Opening a tunnel…", "Cancel"),
        lobby::Status::Late => {
            wait(c, last, "Waiting for Cloudflare…", "Cancel");
            for (i, line) in [
                "It can take some minutes today.",
                "Starting over takes longer.",
            ]
            .into_iter()
            .enumerate()
            {
                c.label(
                    [left, 170. + 22. * i as f32, INNER, 20.],
                    line,
                    13.,
                    Ink::Dim,
                )
            }
        }
        lobby::Status::Joining => wait(c, last, "Joining…", "Cancel"),
        lobby::Status::Hosting(_) | lobby::Status::Watching(_) => {
            members(c, m, left);
            let half = (INNER - 8.) / 2.;
            mic(c, m, [left, FOOT, half, LAST]);
            let leave = [left + half + 8., FOOT, half, LAST];
            let label = if m.guest() { "Leave" } else { "Close lobby" };
            c.button(leave, label, Btn::Lobby(Act::Leave))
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
    let join = |c: &mut Canvas| {
        let code = Btn::Lobby(Act::Type(Field::Code));
        c.button([left, 250., INNER, 48.], "Join", code)
    };
    #[cfg(test)]
    if m.browser {
        return join(c);
    }
    let settings = &m.link.settings;
    let password = match settings.password.len() {
        0 => "None".into(),
        n => "•".repeat(n.min(12)),
    };
    let address = match m.link.domain() {
        _ if m.link.signs_in() => "Picking a domain…".into(),
        Some(domain) => domain.host.clone(),
        None => QUICK.into(),
    };
    for (i, (label, value, act)) in [
        ("Name", settings.name.clone(), Act::Type(Field::Name)),
        ("Password", password, Act::Type(Field::Password)),
        ("Address", address, Act::Address),
    ]
    .into_iter()
    .enumerate()
    {
        let r = [left, 44. + i as f32 * 43., INNER, 38.];
        c.fill(r, BUTTON_RADIUS, HI);
        c.line([left + 14., r[1], 80., r[3]], label, 13., Ink::Dim);
        c.line(
            [left + 96., r[1], INNER - 110., r[3]],
            value,
            14.5,
            Ink::Bright,
        );
        c.hit(r, BUTTON_RADIUS, Btn::Lobby(act))
    }
    if let Some(trouble) = &m.link.trouble {
        c.label([left, 169., INNER, 22.], &**trouble, 12.5, Ink::Dim)
    }
    c.primary([left, 192., INNER, 48.], "Host", Btn::Lobby(Act::Host));
    join(c)
}
/// Where our lobbies are found: under a new name each time, or always the same
/// one, under a domain of our own.
fn address(c: &mut Canvas, m: &State, left: f32) {
    let back = [left - 4., 10., 30., 30.];
    c.glyph(Glyph::Left, back, 24., Ink::Bright);
    c.hit(back, 10., Btn::Lobby(Act::Address));
    let title = "Your lobby's address";
    c.line([left + 32., 10., INNER - 32., 30.], title, 16., Ink::Bright);
    let last = [left, FOOT, INNER, LAST];
    if m.link.signs_in() {
        let lines = match m.link.page() {
            Some(_) => [
                "Pick a domain in your browser.",
                "If you see no page, copy its link.",
            ],
            None => ["Asking Cloudflare…", ""],
        };
        for (i, line) in lines.into_iter().enumerate() {
            let r = [left, 112. + 24. * i as f32, INNER, 22.];
            c.label(r, line, 14., Ink::Dim)
        }
        if m.link.page().is_some() {
            let label = if m.copied.is_some() {
                "Copied"
            } else {
                "Copy link"
            };
            let r = [left, FOOT - 48., INNER, LAST];
            c.button(r, label, Btn::Lobby(Act::CopyPage))
        }
        return c.button(last, "Cancel", Btn::Lobby(Act::GiveUp));
    }
    let settings = &m.link.settings;
    let note = match settings.password.len() {
        0 => "Easy to guess, so set a password",
        _ => "Always the same link",
    };
    let own = settings.domain.as_ref().map(|v| (&*v.host, note, true));
    let all = [Some((QUICK, "A new one each time", false)), own];
    for (i, (name, note, own)) in all.into_iter().flatten().enumerate() {
        let r = [left, 52. + i as f32 * 64., INNER, 56.];
        let on = m.link.domain().is_some() == own;
        c.fill(r, BUTTON_RADIUS, if on { WHITE } else { HI });
        let inks = if on {
            [Ink::Dark; 2]
        } else {
            [Ink::Bright, Ink::Dim]
        };
        let line = |y: f32, h: f32| [left + 14., r[1] + y, INNER - 28., h];
        c.line(line(9., 20.), name, 14.5, inks[0]);
        c.line(line(29., 18.), note, 12., inks[1]);
        c.hit(r, BUTTON_RADIUS, Btn::Lobby(Act::Own(own)))
    }
    if let Some(trouble) = &m.link.trouble {
        let r = [left, FOOT - 34., INNER, 24.];
        c.label(r, &**trouble, 12.5, Ink::Dim)
    }
    let label = match &settings.domain {
        Some(_) => "Pick another domain",
        None => "Use your own domain",
    };
    c.button(last, label, Btn::Lobby(Act::SignIn))
}
/// A long code, on two lines of about the same length.
fn halves(code: &str) -> [&str; 2] {
    if code.len() <= LINE {
        return [code, ""];
    }
    let middle = code.len() / 2;
    let breaks = code.match_indices(['-', '.']).map(|(i, _)| i + 1);
    let at = breaks.min_by_key(|i| i.abs_diff(middle)).unwrap_or(middle);
    let (a, b) = code.split_at(at);
    [a, b]
}
/// What a host has to give to others and to choose, from `left` and `top` on.
pub fn host(c: &mut Canvas, m: &State, [left, top]: [f32; 2], wide: f32, now: f32) {
    let r = [left, top, wide, 50.];
    c.fill(r, BUTTON_RADIUS, HI);
    if m.copied.is_some_and(|at| now - at < COPIED) {
        c.text(r, "Copied", 14.)
    } else {
        let [first, second] = halves(m.hosting().unwrap_or_default());
        let line = |y: f32, h: f32| [left + 14., top + y, wide - 54., h];
        if second.is_empty() {
            c.line(line(0., 50.), first, 14.5, Ink::Bright)
        } else {
            c.line(line(6., 19.), first, 13., Ink::Bright);
            c.line(line(25., 19.), second, 13., Ink::Bright)
        }
        let at = [left + wide - 40., top, 30., 50.];
        c.glyph(Glyph::Copy, at, 20., Ink::Dim)
    }
    c.hit(r, BUTTON_RADIUS, Btn::Lobby(Act::Copy));
    let quality = m.link.settings.quality;
    let half = (wide - 8.) / 2.;
    let values = [
        format!("{}p", quality.height),
        format!("{} fps", quality.rate),
    ];
    let acts: [fn(i32) -> Act; 2] = [Act::Taller, Act::Faster];
    let y = top + 58.;
    for (i, (value, act)) in values.into_iter().zip(acts).enumerate() {
        let x = left + i as f32 * (half + 8.);
        c.fill([x, y, half, 42.], BUTTON_RADIUS, HI);
        c.text([x + 24., y, half - 48., 42.], value, 12.5);
        for (at, glyph, by) in [(x, Glyph::Left, -1), (x + half - 26., Glyph::Right, 1)] {
            let r = [at, y, 26., 42.];
            c.glyph(glyph, r, 20., Ink::Bright);
            c.hit(r, BUTTON_RADIUS, Btn::Lobby(act(by)))
        }
    }
    let r = [left, top + 108., wide, 42.];
    c.fill(r, BUTTON_RADIUS, HI);
    c.line([left + 14., r[1], 140., 42.], "Captions", 13.5, Ink::Bright);
    let on = if m.link.settings.captions { 1. } else { 0. };
    c.switch(left + wide - 44., r[1] + 12., on);
    c.hit(r, BUTTON_RADIUS, Btn::Lobby(Act::Captions));
    if let Some(trouble) = &m.link.trouble {
        let r = [left + 2., top + 158., wide - 4., 40.];
        c.line(r, &**trouble, 12.5, Ink::Bright)
    }
}
/// Everyone, the host first, and how many they are.
fn members(c: &mut Canvas, m: &State, left: f32) {
    let all = &m.link.members;
    let count = [left + INNER - 42., 12., 40., 26.];
    c.tail(count, all.len().to_string(), 14., Ink::Dim);
    let columns = if all.len() > ROWS { 2 } else { 1 };
    let each = INNER / columns as f32;
    for (i, member) in all.iter().enumerate().take(ROWS * columns) {
        let x = left + (i / ROWS) as f32 * each;
        let y = 48. + (i % ROWS) as f32 * ROW;
        row(c, m, member, i == 0 && columns == 1, [x, y, each, ROW])
    }
}
/// Someone's own page: how loud they are here, and for the host, what to send
/// them.
fn person(c: &mut Canvas, m: &State, who: &Member, dressing: &dressing::State, left: f32) {
    let back = [left - 4., 10., 30., 30.];
    c.glyph(Glyph::Left, back, 24., Ink::Bright);
    c.hit(back, 10., Btn::Lobby(Act::Everyone));
    c.line(
        [left + 32., 10., INNER - 32., 30.],
        &*who.name,
        16.,
        Ink::Bright,
    );
    let top = 52.;
    tags::face(c, [left, top], PORTRAIT, m.portrait(who.id));
    if m.link.level(who.id).is_some() {
        tags::ring(c, [left, top], PORTRAIT)
    }
    let volume = m.volumes.get(&who.id).copied().unwrap_or_default();
    let x = left + PORTRAIT + 14.;
    let wide = left + INNER - x;
    let r = [x, top, wide, BESIDE_IT];
    c.fill(r, BUTTON_RADIUS, HI);
    c.line([x + 14., top, 70., BESIDE_IT], "Volume", 13.5, Ink::Bright);
    let end = x + wide;
    let value = format!("{} %", volume.steps * 100 / PLAIN);
    let ink = if volume.quiet { Ink::Dim } else { Ink::Bright };
    c.label([end - 82., top, 56., BESIDE_IT], value, 12.5, ink);
    for (at, glyph, by) in [(end - 108., Glyph::Left, -1), (end - 26., Glyph::Right, 1)] {
        let r = [at, top, 26., BESIDE_IT];
        c.glyph(glyph, r, 20., Ink::Bright);
        c.hit(r, BUTTON_RADIUS, Btn::Lobby(Act::Volume(by)))
    }
    let y = top + PORTRAIT - BESIDE_IT;
    let r = [x, y, wide, BESIDE_IT];
    c.fill(r, BUTTON_RADIUS, HI);
    c.line([x + 14., y, 100., BESIDE_IT], "Mute", 13.5, Ink::Bright);
    let on = if volume.quiet { 1. } else { 0. };
    c.switch(end - 44., y + 11., on);
    c.hit(r, BUTTON_RADIUS, Btn::Lobby(Act::Quiet));
    if m.hosting().is_none() {
        return;
    }
    // After those there are comes the way to add one.
    let closet = &dressing.closet;
    let count = gifts(closet).count() + 1;
    let y = 154.;
    c.line([left + 2., y, 200., 22.], "Send an avatar", 13., Ink::Dim);
    if count > ACROSS {
        let end = left + INNER;
        for (x, glyph, by) in [(end - 60., Glyph::Left, -1), (end - 28., Glyph::Right, 1)] {
            let r = [x, y - 2., 28., 26.];
            c.glyph(glyph, r, 20., Ink::Bright);
            c.hit(r, 8., Btn::Lobby(Act::More(by)))
        }
    }
    const GAP: f32 = 10.;
    let size = (INNER - (ACROSS - 1) as f32 * GAP) / ACROSS as f32;
    let all = gifts(closet).map(Some).chain([None]);
    for (k, gift) in all.skip(m.first).take(ACROSS).enumerate() {
        let r = [left + k as f32 * (size + GAP), y + 28., size, size];
        let (below, whole) = (
            [r[0], r[1] + size + 2., size, 18.],
            [r[0], r[1], size, size + 20.],
        );
        c.fill(r, 12., HI);
        let Some((i, avatar)) = gift else {
            c.glyph(Glyph::Plus, r, 28., Ink::Bright);
            c.label(below, "Add", 11., Ink::Dim);
            c.hit(whole, 12., Btn::Dress(dressing::Act::Add));
            continue;
        };
        if let Some(picture) = dressing.album.of(avatar, &Shot::Avatar) {
            c.art(r, 12., &picture, 1.);
        }
        let given = m.given.iter().any(|g| g.0 == who.id && g.1 == avatar.key);
        let (label, ink) = if given {
            ("Sent", Ink::Bright)
        } else {
            (&*avatar.folder.name, Ink::Dim)
        };
        c.label(below, label, 11., ink);
        c.hit(whole, 12., Btn::Lobby(Act::Give(i)))
    }
}
/// Someone's picture and name, a ring round it while they speak, and a mark
/// if their microphone is off or they are not heard here. All but we have a
/// page.
fn row(c: &mut Canvas, m: &State, member: &Member, host: bool, [x, y, w, h]: Rect) {
    let picture = [x + 3., y + (h - PICTURE) / 2.];
    tags::face(c, picture, PICTURE, m.portrait(member.id));
    if m.link.level(member.id).is_some() {
        tags::ring(c, picture, PICTURE)
    }
    if member.id != m.link.own() {
        c.hit([x, y, w, h], 10., Btn::Lobby(Act::Who(member.id)))
    }
    let from = PICTURE + 14.;
    let mut end = w - 2.;
    if m.volumes.get(&member.id).is_some_and(|v| v.gain() == 0.) {
        end -= 20.;
        c.glyph(Glyph::Silent, [x + end, y, 18., h], 17., Ink::Dim)
    }
    if member.muted {
        end -= 20.;
        c.glyph(Glyph::MicOff, [x + end, y, 18., h], 17., Ink::Dim)
    }
    if host {
        end -= 36.;
        c.line([x + end, y, 34., h], "Host", 12., Ink::Dim)
    }
    c.line(
        [x + from, y, end - from - 4., h],
        &*member.name,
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
    if m.dotted() {
        let r = [14., 66., w - 28., 62.];
        c.fill(r, 14., HI);
        c.outline(r, 14., 2., WHITE);
        c.text(r, end_of(&m.typed()), 18.);
        return c;
    }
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
    fn a_domain_is_typed_in_one_piece() {
        let mut m = typed("Veron.my");
        assert!(m.dotted() && m.fine());
        press(&mut m, "-site.");
        assert!(!m.fine());
        press(&mut m, "com");
        assert_eq!((&*m.typed(), m.fine()), ("veron.my-site.com", true));
        // The dash may come before the dot.
        let mut m = typed("my-site.com");
        assert_eq!(&*m.typed(), "my-site.com");
        // Without its dot it is words again.
        press(&mut m, "<<<<");
        assert_eq!(
            (m.at, &m.words[..2]),
            (1, &["my".into(), "site".into()][..])
        );
        press(&mut m, " x");
        assert_eq!((m.at, m.typed(), m.fine()), (2, "my-site-x".into(), true));
        m.fill("veron.my-site.com");
        assert!(m.fine());
        m.fill("a-b-c");
        assert!(!m.dotted())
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
