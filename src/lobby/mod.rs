//! Watching together. A lobby's host has the server, its tunnel and the
//! encoders; a guest, in a browser or in another Veron, has a connection to
//! it. This is what the interface knows of either: `status` says how things
//! stand, and everything else follows from it. `ui/shell/lobby.rs` draws it.
mod codec;
pub mod domain;
mod due;
pub mod film;
pub mod guest;
pub mod hall;
mod player;
mod server;
mod sound;
mod track;
mod tunnel;
pub mod voice;
pub mod wire;
use crate::{
    avatar::{Avatar, Fetch, Look},
    dictation::captions,
};
use domain::Domain;
use film::Quality;
use hall::{Hall, Talk};
use serde::{Deserialize, Serialize};
use std::{
    collections::BTreeSet,
    ffi::OsString,
    path::PathBuf,
    sync::Arc,
    time::{Duration, Instant},
};
use voice::{Scene, Voice};
use wire::{Body, Caption, HOST, Member, Room};

/// Whether this could be the name of a quick tunnel.
fn is_code(text: &str) -> bool {
    let fine = |c: char| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-';
    (1..=63).contains(&text.len()) && text.chars().all(fine)
}
/// Whether this could be a name under a domain of someone's own.
fn is_host(text: &str) -> bool {
    let fine = |v: &str| is_code(v) && !v.starts_with('-') && !v.ends_with('-');
    let last = text.rsplit('.').next().unwrap_or_default();
    // An address made of numbers is no name.
    let named = last.contains(|c: char| c.is_ascii_lowercase());
    text.len() <= 253 && text.contains('.') && named && text.split('.').all(fine)
}
/// The code in what someone pasted or typed: a code, or a whole address. A
/// lobby under a domain of the host's own has all of its name for a code.
pub fn code(text: &str) -> Option<String> {
    let text = text.trim().to_ascii_lowercase();
    let text = text.split_once("://").map_or(&*text, |v| v.1);
    let text = text.split(['/', '?', '#']).next()?;
    let code = text.strip_suffix(tunnel::DOMAIN).unwrap_or(text);
    (is_code(code) || is_host(text)).then(|| code.into())
}
/// The computer that has the lobby with this code.
pub fn host(code: &str) -> String {
    let domain = if code.contains('.') {
        ""
    } else {
        tunnel::DOMAIN
    };
    format!("{code}{domain}")
}
/// Where a browser finds it.
pub fn link(code: &str) -> String {
    format!("https://{}", host(code))
}
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    pub name: String,
    /// What guests are asked for. Empty, they are not.
    pub password: String,
    /// Our microphone is off.
    pub muted: bool,
    /// Whether everyone reads what is said in our own lobby.
    pub captions: bool,
    /// The host's own domain, if they ever picked one, and whether lobbies open
    /// there rather than under a new name each time.
    pub domain: Option<Domain>,
    pub own: bool,
    #[serde(flatten)]
    pub quality: Quality,
}
impl Default for Settings {
    fn default() -> Self {
        // As the system knows them, until they say otherwise.
        let mut name = std::env::var("USER").unwrap_or_default();
        if let Some(first) = name.get_mut(..1) {
            first.make_ascii_uppercase()
        }
        Self {
            name: wire::name(&name),
            password: String::new(),
            muted: false,
            captions: false,
            domain: None,
            own: false,
            quality: Quality::default(),
        }
    }
}
#[derive(Clone, Debug, Default, PartialEq)]
pub enum Status {
    #[default]
    Off,
    /// The tunnel is being made.
    Opening,
    /// It is made, and Cloudflare takes its time to make its name known.
    Late,
    /// Guests come in with this code.
    Hosting(String),
    Joining,
    /// In someone else's lobby, as this member.
    Watching(u16),
}
/// How long a closed lobby's guests have to be told.
const GOODBYE: Duration = Duration::from_millis(700);
/// A host that has not taken something in is told again after this long.
const AGAIN: Duration = Duration::from_secs(2);
struct Host {
    hall: Arc<Hall>,
    /// Tests do without.
    tunnel: Option<tunnel::Tunnel>,
    /// Only while someone listens.
    sound: Option<sound::Sound>,
    /// Writes down what everyone says.
    captions: Option<captions::Worker>,
    server: Option<server::Server>,
}
impl Drop for Host {
    /// Guests hear that it is over before the way to them is gone.
    fn drop(&mut self) {
        self.hall.close();
        let way = (self.tunnel.take(), self.server.take());
        std::thread::spawn(move || {
            std::thread::sleep(GOODBYE);
            drop(way)
        });
    }
}
/// Whoever is in the lobby with us, where they are now and how they are seen.
#[derive(Clone, Debug, PartialEq)]
pub struct Other {
    pub id: u16,
    pub seat: usize,
    /// How many have come before them: without a room, they stand in a row.
    pub place: usize,
    pub body: Body,
}
#[derive(Default)]
pub struct Lobby {
    pub settings: Settings,
    path: Option<PathBuf>,
    /// Where windows of apps we start open.
    pub display: Option<OsString>,
    pub status: Status,
    /// Why the last one ended, or what is wrong with this one.
    pub trouble: Option<String>,
    /// The lobby asks for a password, and has not had the right one.
    pub locked: bool,
    /// Everyone, the host first.
    pub members: Vec<Member>,
    /// What the host has chosen, for a guest.
    pub room: Option<Room>,
    pub others: Vec<Other>,
    /// While they pick a domain, and where.
    signing: Option<domain::SignIn>,
    page: Option<String>,
    host: Option<Host>,
    guest: Option<guest::Link>,
    /// The lobby we are a guest in.
    code: String,
    /// How we look, as its host was told, and the files of it they have.
    shown: Option<Look>,
    brought: BTreeSet<String>,
    /// Everyone's voices, ours too.
    voice: Option<Voice>,
    /// What has been said and not yet shown.
    pub said: Vec<Caption>,
    /// Avatars the host has sent us, not yet in the Dressing Room.
    pub gifts: Vec<Look>,
    /// Open lobbies on this computer alone.
    #[cfg(test)]
    pub local: bool,
    /// What we say and hear in tests.
    #[cfg(test)]
    pub stage: voice::Stage,
    /// When the host was last told where we are.
    stood: Option<Instant>,
    /// What we last told the host that we have on, and when.
    held: Option<(Option<usize>, Instant)>,
}
impl Lobby {
    pub fn load(&mut self, path: PathBuf) {
        let read = std::fs::read(&path).ok();
        self.settings = read
            .and_then(|v| serde_json::from_slice(&v).ok())
            .unwrap_or_default();
        self.path = Some(path)
    }
    pub fn save(&self) {
        if let Some(path) = &self.path {
            crate::files::save(path, &self.settings)
        }
    }
    pub fn guest(&self) -> bool {
        self.guest.is_some()
    }
    pub fn watching(&self) -> bool {
        matches!(self.status, Status::Watching(_))
    }
    /// Which of the members we are.
    pub fn own(&self) -> u16 {
        match self.status {
            Status::Watching(id) => id,
            _ => HOST,
        }
    }
    /// The name our lobbies always have, unless they get a new one each time.
    pub fn domain(&self) -> Option<&Domain> {
        self.settings.domain.as_ref().filter(|_| self.settings.own)
    }
    /// Have them sign in to Cloudflare and pick a domain for our lobbies.
    pub fn sign_in(&mut self) {
        self.trouble = None;
        self.give_up();
        let old = self.settings.domain.clone();
        let (program, folder) = (tunnel::program(), domain::folder());
        self.signing = Some(domain::SignIn::start(program, folder, old))
    }
    pub fn give_up(&mut self) {
        (self.signing, self.page) = (None, None)
    }
    pub fn signs_in(&self) -> bool {
        self.signing.is_some()
    }
    /// The page to do that on, once there is one.
    pub fn page(&self) -> Option<&str> {
        self.page.as_deref()
    }
    /// Open one, with the room like this and the host in this seat.
    pub fn open(&mut self, room: Room, seat: usize) {
        self.leave();
        self.give_up();
        let hall = Hall::new(&self.settings.name, &self.settings.password, room, seat);
        let server = server::Server::start(hall.clone(), &crate::files::at("web/dist"));
        let started = server.and_then(|server| {
            #[cfg(test)]
            if self.local {
                return Ok((None, server));
            }
            Ok((
                Some(tunnel::Tunnel::open(server.port, self.domain())?),
                server,
            ))
        });
        match started {
            Ok((tunnel, server)) => {
                self.members = hall.members();
                self.voice = Some(self.speak(&hall));
                self.status = match tunnel {
                    Some(_) => Status::Opening,
                    None => Status::Hosting(format!("localhost:{}", server.port)),
                };
                self.host = Some(Host {
                    hall,
                    tunnel,
                    sound: None,
                    captions: None,
                    server: Some(server),
                })
            }
            Err(e) => {
                eprintln!("lobby: {e:#}");
                self.trouble = Some(e.to_string())
            }
        }
    }
    pub fn join(&mut self, code: &str, password: &str) {
        self.leave();
        let display = self.display.clone();
        let voice = self.voice();
        self.code = code.into();
        self.guest = Some(guest::Link::join(
            code,
            &self.settings.name,
            password,
            display,
            voice.ears(),
        ));
        self.voice = Some(voice);
        self.status = Status::Joining
    }
    fn voice(&self) -> Voice {
        #[allow(unused_mut)]
        let mut voice = Voice::default();
        #[cfg(test)]
        {
            voice.stage = self.stage.clone()
        }
        voice
    }
    /// Have everyone in our own lobby hear us, and hear them.
    fn speak(&self, hall: &Arc<Hall>) -> Voice {
        let mut voice = self.voice();
        voice.mute(self.settings.muted);
        let (ears, mut talk) = (voice.ears(), hall.talk());
        std::thread::spawn(move || {
            use tokio::sync::broadcast::error::RecvError;
            loop {
                match talk.blocking_recv() {
                    Ok(Talk::Voice(id, message)) if id != HOST => {
                        // Past what guests need to tell it from the rest.
                        ears.hear(id, message.slice(3..))
                    }
                    Err(RecvError::Closed) => return,
                    _ => {}
                }
            }
        });
        // The hall is over before its last voice is.
        let hall = Arc::downgrade(hall);
        voice.start(
            HOST,
            Box::new(move |opus| {
                if let Some(hall) = hall.upgrade() {
                    hall.say(HOST, &opus)
                }
            }),
        );
        voice
    }
    /// Turn our microphone on or off, for now and the next time.
    pub fn mute(&mut self, muted: bool) {
        self.settings.muted = muted;
        self.save();
        if let Some(voice) = &mut self.voice {
            voice.mute(muted)
        }
        if let Some(guest) = &self.guest {
            guest.mute(muted)
        }
    }
    /// Who is speaking, and how loud.
    pub fn level(&self, id: u16) -> Option<f32> {
        self.voice.as_ref()?.told().levels.get(&id).copied()
    }
    /// Close our own, or leave someone else's.
    pub fn leave(&mut self) {
        self.voice = None;
        self.said.clear();
        self.gifts.clear();
        self.host = None;
        self.guest = None;
        self.shown = None;
        self.brought.clear();
        self.status = Status::Off;
        self.trouble = None;
        self.room = None;
        self.members.clear();
        self.others.clear()
    }
    fn over(&mut self, why: impl Into<String>) {
        self.leave();
        self.trouble = Some(why.into()).filter(|v| !v.is_empty())
    }
    fn tunnel(&self) -> Option<&tunnel::Tunnel> {
        self.host.as_ref()?.tunnel.as_ref()
    }
    /// Hear what has happened since the last frame.
    pub fn poll(&mut self) {
        let mut bodies = None;
        while let Some(told) = self.signing.as_ref().and_then(domain::SignIn::told) {
            match told {
                domain::Told::Page(url) => self.page = Some(url),
                domain::Told::Done(domain) => {
                    self.give_up();
                    (self.settings.domain, self.settings.own) = (Some(domain), true);
                    self.save()
                }
                domain::Told::Failed(why) => {
                    self.give_up();
                    self.trouble = Some(why)
                }
            }
        }
        if let Some(host) = &self.host {
            let hall = host.hall.clone();
            while let Some(told) = self.tunnel().and_then(tunnel::Tunnel::told) {
                match told {
                    tunnel::Told::Late => self.status = Status::Late,
                    tunnel::Told::Open(code) => self.status = Status::Hosting(code),
                    tunnel::Told::Gone => self.over("Cloudflare lost your domain. Pick it again."),
                    tunnel::Told::Closed(_) => self.over("Cloudflare gave no tunnel"),
                }
            }
            if let Some(host) = &mut self.host {
                hall.mute(HOST, self.settings.muted);
                self.trouble = hall.trouble();
                if let Some(voice) = &self.voice {
                    self.trouble = self.trouble.take().or(voice.told().trouble.clone());
                    write(host, voice, self.settings.captions)
                }
                if host.server.as_ref().is_some_and(|s| s.old) {
                    let old = || "The browser version is out of date".into();
                    self.trouble = self.trouble.take().or_else(|| Some(old()))
                }
                while let Some(told) = host.captions.as_ref().and_then(|c| c.receive()) {
                    match told {
                        captions::Message::Said(id, text) => {
                            let caption = Caption { id, text };
                            hall.caption(caption.clone());
                            self.said.push(caption)
                        }
                        captions::Message::Failed(why) => {
                            hall.fail(why);
                            self.settings.captions = false
                        }
                    }
                }
                if self.settings.captions && host.captions.as_ref().is_some_and(|c| c.closed()) {
                    hall.fail("The captions stopped".into());
                    self.settings.captions = false
                }
                self.members = hall.members();
                bodies = Some(hall.others(HOST))
            }
        }
        while let Some(told) = self.guest.as_ref().and_then(guest::Link::told) {
            match told {
                guest::Told::Welcome(id) => {
                    self.status = Status::Watching(id);
                    if let (Some(voice), Some(guest)) = (&mut self.voice, &self.guest) {
                        let mouth = guest.mouth();
                        voice.mute(self.settings.muted);
                        guest.mute(self.settings.muted);
                        voice.start(id, Box::new(move |opus| mouth.say(opus)))
                    }
                }
                guest::Told::Caption(caption) => self.said.push(caption),
                guest::Told::Gift(look) => self.gifts.push(look),
                guest::Told::Lobby(room, members) => {
                    self.room = Some(room);
                    self.members = members
                }
                guest::Told::Bodies(all) => bodies = Some(all),
                guest::Told::Locked => self.locked = true,
                guest::Told::Over(why) => self.over(why),
            }
        }
        if let Some(bodies) = bodies {
            self.stand(&bodies)
        }
        // Who has left is no longer seen.
        let members = &self.members;
        self.others.retain(|o| members.iter().any(|p| p.id == o.id))
    }
    /// Have everyone here now, and speak this loud, without a lobby.
    #[cfg(test)]
    pub fn pretend(&mut self, heads: &[(u16, crate::geom::Matrix)], levels: &[(u16, f32)]) {
        let body = |head| Body {
            head: Some(head),
            ..Body::default()
        };
        let bodies: Vec<_> = heads.iter().map(|(id, head)| (*id, body(*head))).collect();
        self.stand(&bodies);
        self.voice.get_or_insert_default().pretend(levels)
    }
    /// Everyone is here now.
    fn stand(&mut self, bodies: &[(u16, Body)]) {
        for &(id, body) in bodies {
            let Some(place) = self.members.iter().position(|p| p.id == id) else {
                continue;
            };
            let seat = self.members[place].seat;
            match self.others.iter_mut().find(|o| o.id == id) {
                Some(o) => {
                    // In another seat, they are not carried there.
                    (o.seat, o.place) = (seat, place);
                    o.body = body
                }
                None => self.others.push(Other {
                    id,
                    seat,
                    place,
                    body,
                }),
            }
        }
    }
    /// Tell the others how the room is, for a host, and where we are.
    /// `playing` is the process on the screen, and `volume` how loud the host has it.
    pub fn tell(&mut self, room: Room, seat: usize, body: Body, playing: Option<u32>, volume: f32) {
        if let Some(host) = &mut self.host {
            host.hall.arrange(room, seat);
            host.hall.stand(HOST, body);
            if host.hall.watched() {
                let hall = &host.hall;
                let sound = host
                    .sound
                    .get_or_insert_with(|| sound::Sound::new(hall.clone()));
                sound.at(volume);
                sound.listen(playing)
            } else {
                host.sound = None
            }
        } else if let Some(guest) = self.guest.as_ref().filter(|_| self.watching()) {
            let now = Instant::now();
            if self.stood.is_none_or(|at| now - at >= server::BODIES) {
                self.stood = Some(now);
                guest.stand(body)
            }
        }
    }
    /// Have everyone see this on us, of what the room has.
    pub fn hold(&mut self, item: Option<usize>) {
        if let Some(host) = &self.host {
            host.hall.hold(HOST, item)
        } else if let Some(guest) = self.guest.as_ref().filter(|_| self.watching()) {
            let me = self.members.iter().find(|p| p.id == self.own());
            // Again after a while, should the host have been elsewhere by then.
            let known = me.is_some_and(|p| p.item == item);
            let told = self
                .held
                .is_some_and(|(was, at)| was == item && at.elapsed() < AGAIN);
            if !known && !told {
                self.held = Some((item, Instant::now()));
                guest.hold(item)
            }
        }
    }
    /// Have everyone see us like this, in this avatar.
    pub fn dress(&mut self, avatar: &Arc<Avatar>, look: Look) {
        if let Some(host) = &self.host {
            if host.hall.watched() && self.shown.as_ref() != Some(&look) {
                host.hall.show_off(avatar, look.clone());
                self.shown = Some(look)
            }
        } else if let Some(guest) = self.guest.as_ref().filter(|_| self.watching()) {
            if self.shown.as_ref() == Some(&look) {
                return;
            }
            guest.look(look.clone());
            // They have what was brought to them until we wear another.
            if self.shown.as_ref().is_some_and(|s| s.parts != look.parts) {
                self.brought.clear()
            }
            if !look.parts.is_empty() && !avatar.is_theirs() {
                let needs = avatar
                    .folder
                    .needs(&look.worn)
                    .into_iter()
                    .map(String::from);
                let new = needs.filter(|name| self.brought.insert(name.clone()));
                guest::bring(&self.code, avatar.clone(), new.collect())
            }
            self.shown = Some(look)
        }
    }
    /// Send a guest one of our avatars, to wear while they are here.
    pub fn give(&self, id: u16, avatar: &Avatar, look: Look) {
        if let Some(host) = &self.host {
            host.hall.give(id, avatar, look)
        }
    }
    /// Where the files of everyone's avatars come from.
    pub fn fetch(&self) -> Fetch {
        if let Some(host) = &self.host {
            let hall = Arc::downgrade(&host.hall);
            return Arc::new(move |sum| {
                let bytes = hall.upgrade().and_then(|hall| hall.worn(sum));
                bytes.ok_or_else(|| anyhow::anyhow!("it has not come yet"))
            });
        }
        guest::fetch(&self.code)
    }
    /// Everyone speaks from where they are now.
    pub fn listen(&mut self, scene: Scene) {
        if let Some(voice) = &mut self.voice {
            voice.scene(scene)
        }
    }
    /// Ask for a seat. It is ours once the host says so.
    pub fn sit(&self, seat: usize) {
        if let Some(guest) = &self.guest {
            guest.sit(seat)
        }
    }
    /// Who the screen is to be encoded for, and how, while anyone watches.
    pub fn film(&self) -> Option<(&Arc<Hall>, Quality)> {
        let host = self.host.as_ref().filter(|h| h.hall.watched())?;
        Some((&host.hall, self.settings.quality))
    }
}
/// Have what everyone says written down, or no longer.
fn write(host: &mut Host, voice: &Voice, on: bool) {
    if !on {
        if let Some(worker) = host.captions.take() {
            voice.tap(None);
            // It may be in the middle of something, and is waited for.
            std::thread::spawn(move || drop(worker));
        }
        return;
    }
    if host.captions.is_some() {
        return;
    }
    match captions::spawn() {
        Ok(worker) => {
            let to = std::sync::Mutex::new(worker.requests());
            voice.tap(Some(Arc::new(move |id, samples: &[f32]| {
                let whole = |v: &f32| (v * 32767.).clamp(-32767., 32767.) as i16;
                let samples = samples.iter().map(whole).collect();
                if let Ok(to) = to.lock() {
                    let _ = to.send(captions::Request::Hear(id, samples));
                }
            })));
            host.captions = Some(worker)
        }
        Err(e) => host.hall.fail(format!("There are no captions: {e}")),
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn a_code_is_found_in_whatever_was_pasted() {
        let code = |text| code(text).unwrap_or_default();
        for text in [
            "seasonal-deck-organisms-sf",
            " Seasonal-Deck-Organisms-SF\n",
            "https://seasonal-deck-organisms-sf.trycloudflare.com",
            "https://seasonal-deck-organisms-sf.trycloudflare.com/?a#b",
            "seasonal-deck-organisms-sf.trycloudflare.com/",
        ] {
            assert_eq!(code(text), "seasonal-deck-organisms-sf", "{text}")
        }
        for text in ["veron.my-site.com", "https://Veron.My-Site.com/?a#b"] {
            assert_eq!(code(text), "veron.my-site.com", "{text}")
        }
        for text in [
            "",
            "two words",
            "é",
            "a..b",
            ".com",
            "-a.b",
            "a.b:80",
            "10.0.0.1",
        ] {
            assert_eq!(code(text), "", "{text}")
        }
        for text in ["a-b", "a.b"] {
            assert_eq!(super::code(&link(text)).as_deref(), Some(text))
        }
        assert_eq!(link("a.b"), "https://a.b")
    }
    #[test]
    fn settings_are_one_flat_file() {
        let kept: Settings = serde_json::from_str(r#"{"height":720,"name":"Fox"}"#).unwrap();
        assert_eq!((kept.quality.height, kept.quality.rate), (720, 60));
        assert_eq!((&*kept.name, &*kept.password), ("Fox", ""))
    }
}
