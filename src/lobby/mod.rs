//! Watching together. A lobby's host has the server, its tunnel and the
//! encoders; a guest, in a browser or in another Veron, has a connection to
//! it. This is what the interface knows of either: `status` says how things
//! stand, and everything else follows from it. `ui/shell/lobby.rs` draws it.
pub mod avatar;
pub mod film;
pub mod guest;
pub mod hall;
mod matroska;
mod server;
mod sound;
mod tunnel;
pub mod wire;
use film::Quality;
use hall::Hall;
use serde::{Deserialize, Serialize};
use std::{
    ffi::OsString,
    path::PathBuf,
    sync::Arc,
    time::{Duration, Instant},
};
use wire::{Body, HOST, Player, Room};

/// Whether this could be the name of a tunnel.
fn is_code(text: &str) -> bool {
    let fine = |c: char| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-';
    (1..=63).contains(&text.len()) && text.chars().all(fine)
}
/// The code in what someone pasted or typed: a code, or a whole address.
pub fn code(text: &str) -> Option<String> {
    let text = text.trim().to_ascii_lowercase();
    let text = text.split_once("://").map_or(&*text, |v| v.1);
    let text = text.split(['/', '?', '#']).next()?;
    let text = text.strip_suffix(tunnel::DOMAIN).unwrap_or(text);
    is_code(text).then(|| text.into())
}
/// Where a browser finds the lobby with this code.
pub fn link(code: &str) -> String {
    format!("https://{code}{}", tunnel::DOMAIN)
}
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    pub name: String,
    /// What guests are asked for. Empty, they are not.
    pub password: String,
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
    /// Guests come in with this code.
    Hosting(String),
    Joining,
    /// In someone else's lobby, as this player.
    Watching(u16),
}
/// How long a closed lobby's guests have to be told.
const GOODBYE: Duration = Duration::from_millis(700);
struct Host {
    hall: Arc<Hall>,
    /// Tests do without.
    tunnel: Option<tunnel::Tunnel>,
    /// Only while someone listens.
    sound: Option<sound::Sound>,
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
    pub players: Vec<Player>,
    /// What the host has chosen, for a guest.
    pub room: Option<Room>,
    pub others: Vec<Other>,
    host: Option<Host>,
    guest: Option<guest::Link>,
    /// Open lobbies on this computer alone.
    #[cfg(test)]
    pub local: bool,
    /// When the host was last told where we are.
    stood: Option<Instant>,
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
    /// Which of the players we are.
    pub fn own(&self) -> u16 {
        match self.status {
            Status::Watching(id) => id,
            _ => HOST,
        }
    }
    /// Open one, with the room like this and the host in this seat.
    pub fn open(&mut self, room: Room, seat: usize) {
        self.leave();
        let hall = Hall::new(&self.settings.name, &self.settings.password, room, seat);
        let server = server::Server::start(hall.clone(), &crate::files::at("web/dist"));
        let started = server.and_then(|server| {
            #[cfg(test)]
            if self.local {
                return Ok((None, server));
            }
            Ok((Some(tunnel::Tunnel::open(server.port)?), server))
        });
        match started {
            Ok((tunnel, server)) => {
                self.players = hall.players();
                self.status = match tunnel {
                    Some(_) => Status::Opening,
                    None => Status::Hosting(format!("localhost:{}", server.port)),
                };
                self.host = Some(Host {
                    hall,
                    tunnel,
                    sound: None,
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
        self.guest = Some(guest::Link::join(
            code,
            &self.settings.name,
            password,
            display,
        ));
        self.status = Status::Joining
    }
    /// Close our own, or leave someone else's.
    pub fn leave(&mut self) {
        self.host = None;
        self.guest = None;
        self.status = Status::Off;
        self.trouble = None;
        self.room = None;
        self.players.clear();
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
        if let Some(host) = &self.host {
            let hall = host.hall.clone();
            while let Some(told) = self.tunnel().and_then(tunnel::Tunnel::told) {
                match told {
                    tunnel::Told::Open(code) => self.status = Status::Hosting(code),
                    tunnel::Told::Closed(_) => self.over("Cloudflare gave no tunnel"),
                }
            }
            if self.host.is_some() {
                self.trouble = hall.trouble();
                self.players = hall.players();
                bodies = Some(hall.others(HOST))
            }
        }
        while let Some(told) = self.guest.as_ref().and_then(guest::Link::told) {
            match told {
                guest::Told::Welcome(id) => self.status = Status::Watching(id),
                guest::Told::Lobby(room, players) => {
                    self.room = Some(room);
                    self.players = players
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
        let players = &self.players;
        self.others.retain(|o| players.iter().any(|p| p.id == o.id))
    }
    /// Everyone is here now.
    fn stand(&mut self, bodies: &[(u16, Body)]) {
        for &(id, body) in bodies {
            let Some(place) = self.players.iter().position(|p| p.id == id) else {
                continue;
            };
            let seat = self.players[place].seat;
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
    pub fn tell(&mut self, room: Room, seat: usize, body: Body, playing: Option<u32>) {
        if let Some(host) = &mut self.host {
            host.hall.arrange(room, seat);
            host.hall.stand(HOST, body);
            if host.hall.watched() {
                let hall = &host.hall;
                let sound = host
                    .sound
                    .get_or_insert_with(|| sound::Sound::new(hall.clone()));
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
        for text in ["", "two words", "https://example.com/", "a.b", "é"] {
            assert_eq!(code(text), "", "{text}")
        }
        assert_eq!(code(&link("a-b")), "a-b")
    }
    #[test]
    fn settings_are_one_flat_file() {
        let kept: Settings = serde_json::from_str(r#"{"height":720,"name":"Fox"}"#).unwrap();
        assert_eq!((kept.quality.height, kept.quality.rate), (720, 60));
        assert_eq!((&*kept.name, &*kept.password), ("Fox", ""))
    }
}
