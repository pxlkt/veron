//! What a lobby's host and guests say to each other over one WebSocket. The
//! browser's side of it is web/src/app/lobby.ts. Text messages are JSON.
//! Binary ones start with their `Kind`.
use crate::{
    avatar::{Look, figure::RELAXED},
    environment::{Environment, World},
    geom::{Matrix, Pose},
};
use serde::{Deserialize, Serialize};

/// Where the WebSocket is, and what tells a page that a lobby serves it.
pub const PATH: &str = "/lobby";
pub const ABOUT: &str = "/lobby/about";
/// How a room sounds is there, by its name and as a WAV file.
pub const ACOUSTICS: &str = "/lobby/acoustics/";
/// The files of avatars are there, each by the SHA-256 of what is in it. Those
/// who wear one put it there, and everyone else gets it.
pub const AVATAR: &str = "/lobby/avatar/";
/// The host is always this one of the members.
pub const HOST: u16 = 0;

/// What the host has chosen for everyone to see.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Room {
    /// Without a room it is the environment.
    pub world: Option<World>,
    pub environment: Environment,
    /// Day, sunset and night at 0, 1 and 2.
    pub time: f32,
    pub lights: bool,
    pub glow: bool,
    pub curve: bool,
    pub size: i32,
    /// Something plays, so the room keeps quiet. A host from before this never
    /// says.
    #[serde(default = "plays")]
    pub plays: bool,
}
fn plays() -> bool {
    true
}
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Member {
    pub id: u16,
    pub name: String,
    /// By its place in the room's plan.
    pub seat: usize,
    /// Their microphone is off.
    #[serde(default)]
    pub muted: bool,
    /// Their avatar and what they have on.
    #[serde(default)]
    pub look: Look,
    /// What of the room they have on, by its place among `World::items`.
    #[serde(default)]
    pub item: Option<usize>,
}
/// What someone has said since they last paused. More of it comes as they go
/// on, and may put right what was there.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Caption {
    pub id: u16,
    pub text: String,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Refusal {
    Password,
    Full,
}
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ToGuest {
    /// They are in, as this member.
    Welcome(u16),
    Refused(Refusal),
    Lobby {
        room: Room,
        members: Vec<Member>,
    },
    Caption(Caption),
    /// The host has sent them an avatar, with this on. It is theirs to wear
    /// for as long as the lobby lasts.
    Gift(Look),
}
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum FromGuest {
    /// Before anything else.
    Join {
        name: String,
        password: String,
    },
    Seat(usize),
    Muted(bool),
    Look(Look),
    Item(Option<usize>),
    /// The last picture that has reached them, by its stamp. The host hears it
    /// a few times a second, and sees how much is still on its way.
    Seen(u64),
    /// They cannot show the next picture unless it stands on its own.
    Lost,
}
/// The first byte of a binary message.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u8)]
pub enum Kind {
    /// How the pictures that follow are encoded: their width and height (two
    /// bytes each), and an avcC box's contents.
    Config = 1,
    /// Whether it stands on its own (one byte), when it was shown (`STAMP`),
    /// and an H.264 picture, each of its parts after its length.
    Picture = 2,
    /// When it was heard (`STAMP`), and 10 ms of Opus.
    Sound = 3,
    /// From the host, everyone else's id (two bytes) and `Body`, one after
    /// another. From a guest, their own `Body`.
    Bodies = 4,
    /// `Said`. From the host, whose it is comes before it (two bytes).
    Voice = 5,
}
impl Kind {
    pub fn of(message: &[u8]) -> Option<(Self, &[u8])> {
        let (first, rest) = message.split_first()?;
        let kinds = [
            Self::Config,
            Self::Picture,
            Self::Sound,
            Self::Bodies,
            Self::Voice,
        ];
        Some((*kinds.iter().find(|k| **k as u8 == *first)?, rest))
    }
}
/// Microseconds on the host's clock, little endian.
const STAMP: usize = 8;
pub fn picture(key: bool, stamp: u64, data: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(2 + STAMP + data.len());
    out.extend([Kind::Picture as u8, key as u8]);
    out.extend(stamp.to_le_bytes());
    out.extend(data);
    out
}
pub fn sound(stamp: u64, data: &[u8]) -> Vec<u8> {
    let mut out = vec![Kind::Sound as u8];
    out.extend(stamp.to_le_bytes());
    out.extend(data);
    out
}
/// The most bytes 20 ms of a voice take, as Opus.
pub const VOICE: usize = 400;
/// 20 ms of what someone says.
pub struct Said<'a> {
    /// The lowest 12 bits say when: 10 ms each, by a clock of their own. The
    /// others say how much of it was held back, 20 ms each.
    time: u16,
    pub opus: &'a [u8],
}
impl<'a> Said<'a> {
    const TIMES: i64 = 1 << 12;
    const TIME: i64 = 10_000;
    pub fn write(time: u64, held: usize, opus: &[u8]) -> Vec<u8> {
        let time = (time as i64 % Self::TIMES) | ((held.min(15) as i64) << 12);
        [&(time as u16).to_le_bytes(), opus].concat()
    }
    pub fn read(bytes: &'a [u8]) -> Option<Self> {
        let (time, opus) = bytes.split_first_chunk()?;
        let time = u16::from_le_bytes(*time);
        (!opus.is_empty()).then_some(Self { time, opus })
    }
    /// How long after this it was, in microseconds, or before. That is told
    /// for 20 seconds each way.
    pub fn after(&self, about: i64) -> i64 {
        let all = Self::TIMES * Self::TIME;
        let time = i64::from(self.time) % Self::TIMES * Self::TIME;
        (time - about + all / 2).rem_euclid(all) - all / 2
    }
    pub fn held(&self) -> i64 {
        i64::from(self.time >> 12) * 2 * Self::TIME
    }
}
pub fn voice(id: u16, said: &[u8]) -> Vec<u8> {
    let mut out = vec![Kind::Voice as u8];
    out.extend(id.to_le_bytes());
    out.extend(said);
    out
}
/// Whose voice it is, and what they said.
pub fn spoken(bytes: &[u8]) -> Option<(u16, &[u8])> {
    let (id, said) = bytes.split_first_chunk::<2>()?;
    Some((u16::from_le_bytes(*id), said))
}
/// The stamp at the start of these bytes, and what follows it.
pub fn stamp(bytes: &[u8]) -> Option<(u64, &[u8])> {
    let (stamp, rest) = bytes.split_first_chunk::<STAMP>()?;
    Some((u64::from_le_bytes(*stamp), rest))
}
/// Where someone's head, hands and camera are, from where their seat's eyes
/// are. A hand that is not tracked is not there.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Body {
    pub head: Option<Matrix>,
    pub hands: [Option<Matrix>; 2],
    /// How far each hand's fingers are curled, 0 to 1, from the thumb on.
    pub curls: [[f32; FINGERS]; 2],
    /// They have stood up from their seat.
    pub stands: bool,
    /// They have walked away from it since, and others can have it.
    pub left: bool,
    /// They are in the air.
    pub jumps: bool,
    /// Their hands hold the controllers, as they do while they use the taskbar.
    pub holds: bool,
    /// The camera they take pictures with, which looks along its -z.
    pub camera: Option<Matrix>,
}
const FINGERS: usize = 5;
impl Default for Body {
    fn default() -> Self {
        Self {
            head: None,
            hands: [None; 2],
            curls: [RELAXED; 2],
            stands: false,
            left: false,
            jumps: false,
            holds: false,
            camera: None,
        }
    }
}
/// Nobody gets this far from their seat, in meters.
const FARTHEST: f32 = 50.;
/// After the bits of the parts, those of what they do.
const STANDS: u8 = 1 << 3;
const LEFT: u8 = 1 << 4;
const JUMPS: u8 = 1 << 5;
const HOLDS: u8 = 1 << 6;
/// The bit that says their camera follows, after everything else.
const CAMERA: u8 = 1 << 7;
/// Up, back and where it is: the third axis follows from these.
const PART: usize = 9 * 4;
impl Body {
    /// A byte that says which of head, left and right hand and camera follow
    /// and what they do, then each, a hand with a byte for each finger.
    pub fn write(&self, out: &mut Vec<u8>) {
        let parts = [self.head, self.hands[0], self.hands[1]];
        let bits: u8 = (0..3).map(|i| (parts[i].is_some() as u8) << i).sum();
        // Out of reach, it would have none of this be taken for a body.
        let camera = (self.camera).filter(|at| length(Pose(*at).origin()) < FARTHEST);
        let does = [
            (self.stands, STANDS),
            (self.left, LEFT),
            (self.jumps, JUMPS),
            (self.holds, HOLDS),
            (camera.is_some(), CAMERA),
        ];
        let does: u8 = does.map(|(does, bit)| does as u8 * bit).iter().sum();
        out.push(bits | does);
        let place = |out: &mut Vec<u8>, at: Matrix| {
            for v in (1..4).flat_map(|axis| Pose(at).axis(axis)) {
                out.extend(v.to_le_bytes())
            }
        };
        for (i, part) in parts.into_iter().enumerate() {
            let Some(part) = part else { continue };
            place(out, part);
            if i > 0 {
                out.extend(self.curls[i - 1].map(|v| (v * 255.).round() as u8))
            }
        }
        if let Some(camera) = camera {
            place(out, camera)
        }
    }
    /// Take one off the front. `None` for what no body could be: this comes
    /// from strangers.
    pub fn read(from: &mut &[u8]) -> Option<Self> {
        let (bits, mut rest) = from.split_first()?;
        let (mut parts, mut curls) = ([None; 3], [RELAXED; 2]);
        for (i, part) in parts.iter_mut().enumerate() {
            if bits >> i & 1 == 0 {
                continue;
            }
            let (bytes, after) = rest.split_first_chunk::<PART>()?;
            rest = after;
            *part = Some(placed(bytes)?);
            if i > 0 {
                let (fingers, after) = rest.split_first_chunk::<FINGERS>()?;
                rest = after;
                curls[i - 1] = fingers.map(|v| f32::from(v) / 255.)
            }
        }
        let mut camera = None;
        if bits & CAMERA != 0 {
            let (bytes, after) = rest.split_first_chunk::<PART>()?;
            rest = after;
            camera = Some(placed(bytes)?)
        }
        *from = rest;
        let [head, left, right] = parts;
        Some(Self {
            head,
            hands: [left, right],
            curls,
            stands: bits & STANDS != 0,
            left: bits & LEFT != 0,
            jumps: bits & JUMPS != 0,
            holds: bits & HOLDS != 0,
            camera,
        })
    }
}
fn length(v: [f32; 3]) -> f32 {
    crate::geom::dot(v, v).sqrt()
}
fn placed(bytes: &[u8; PART]) -> Option<Matrix> {
    let v: Vec<f32> = (bytes.as_chunks::<4>().0.iter())
        .map(|v| f32::from_le_bytes(*v))
        .collect();
    let at = |axis: usize| [v[axis * 3], v[axis * 3 + 1], v[axis * 3 + 2]];
    let [up, back, origin] = [at(0), at(1), at(2)];
    let across = length(crate::geom::cross(up, back));
    let sound = (0.5..2.).contains(&length(up))
        && (0.5..2.).contains(&length(back))
        && across > 0.1
        && length(origin) < FARTHEST;
    sound.then(|| Pose(std::array::from_fn(|i| [0., up[i], back[i], origin[i]])).squared())
}
/// How long a name may be.
pub const NAME: usize = 24;
/// A name as it is shown: one line, with something in it.
pub fn name(given: &str) -> String {
    let words = given.split(|c: char| c.is_whitespace() || c.is_control());
    let words: Vec<_> = words.filter(|w| !w.is_empty()).collect();
    let name: String = words.join(" ").chars().take(NAME).collect();
    if name.is_empty() {
        "Guest".into()
    } else {
        name
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn a_body_crosses_whole_and_nonsense_does_not() {
        let head = Pose::aimed([0.1, -0.2, 0.3], 0.7, 0.4);
        let hand = Pose::aimed([-0.3, -0.5, -0.2], -1., 1.);
        let body = Body {
            head: Some(head),
            hands: [None, Some(hand)],
            curls: [RELAXED, [0., 0.2, 0.4, 0.6, 1.]],
            stands: true,
            left: false,
            jumps: true,
            holds: false,
            camera: Some(Pose::aimed([1., 0.4, -2.], 2., -0.3)),
        };
        let mut bytes = vec![];
        body.write(&mut bytes);
        Body::default().write(&mut bytes);
        let mut rest = &bytes[..];
        let read = Body::read(&mut rest).unwrap();
        let near = |a: Matrix, b: Matrix| {
            (a.as_flattened().iter().zip(b.as_flattened())).all(|(a, b)| (a - b).abs() < 1e-5)
        };
        assert!(near(read.head.unwrap(), head) && near(read.hands[1].unwrap(), hand));
        assert_eq!((read.hands[0], read.curls), (None, body.curls));
        assert!(read.stands && !read.left && read.jumps && !read.holds);
        assert!(near(read.camera.unwrap(), body.camera.unwrap()));
        assert_eq!(Body::read(&mut rest), Some(Body::default()));
        assert!(rest.is_empty() && Body::read(&mut rest).is_none());
        // Cut short, flat, not a number, or a world away.
        assert!(Body::read(&mut &bytes[..20]).is_none());
        for (at, value) in [(1, f32::NAN), (1 + 24, f32::INFINITY), (1 + 24, 1e6)] {
            let mut bad = bytes.clone();
            bad[at..at + 4].copy_from_slice(&value.to_le_bytes());
            assert!(Body::read(&mut &bad[..]).is_none(), "{value}")
        }
        let mut flat = vec![1];
        flat.extend([0; PART]);
        assert!(Body::read(&mut &flat[..]).is_none());
        // A camera out of reach is left at home, and the rest goes on.
        let lost = Body {
            camera: Some(Pose::aimed([90., 0., 0.], 0., 0.)),
            ..body
        };
        let mut bytes = vec![];
        lost.write(&mut bytes);
        let read = Body::read(&mut &bytes[..]).unwrap();
        assert!(read.camera.is_none() && read.stands)
    }
    #[test]
    fn it_is_known_when_something_was_said() {
        // 100 s after their clock began, held back for 60 ms.
        let bytes = Said::write(10_000, 3, &[1, 2]);
        let said = Said::read(&bytes).unwrap();
        assert_eq!((said.held(), said.opus), (60_000, &[1, 2][..]));
        for off in [-19_000_000, -30, 0, 7, 19_000_000] {
            assert_eq!(said.after(100_000_000 + off), -off)
        }
        assert!(Said::read(&[1]).is_none() && Said::read(&[1, 2]).is_none())
    }
    #[test]
    fn names_are_one_line() {
        assert_eq!(name("  Fuzzy\n\tFox  "), "Fuzzy Fox");
        assert_eq!(name("\u{7}  "), "Guest");
        assert_eq!(name(&"é".repeat(90)).chars().count(), NAME)
    }
}
