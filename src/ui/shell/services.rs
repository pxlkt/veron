//! The companion process owns blocking desktop I/O: app catalog, D-Bus,
//! PipeWire. Only typed messages on two queues cross the frame boundary.
use super::*;
use crate::{files, input::Controllers, link::Link};
use anyhow::Result;
use serde::{Deserialize, Serialize};
use std::process::Command;

/// Positional audio only needs to follow windows and the head loosely.
const POSITION_INTERVAL: f32 = 0.2;

/// Feedback for something the user did: a haptic pulse train from
/// `haptics.json` and, for most cues, a sound. veron comes with none: they are
/// WAV files of the same name in the user's `sounds` folder.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Cue {
    Press,
    /// A light tap, like a countdown's.
    Tick,
    Pickup,
    Place,
    Open,
    VoiceStart,
    VoiceStop,
    TheaterEnter,
    TheaterExit,
    GameOn,
    GameOff,
}
/// Where a cue's sound plays.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Sound {
    /// At the thing that was touched.
    Placed,
    /// The same wherever the user looks.
    Ambient,
}
impl Cue {
    pub const ALL: [Self; 11] = [
        Self::Press,
        Self::Tick,
        Self::Pickup,
        Self::Place,
        Self::Open,
        Self::VoiceStart,
        Self::VoiceStop,
        Self::TheaterEnter,
        Self::TheaterExit,
        Self::GameOn,
        Self::GameOff,
    ];
    /// Key in `haptics.json` and, for cues with a sound, file stem in the
    /// `sounds` folder.
    pub fn name(self) -> &'static str {
        match self {
            Self::Press => "press",
            Self::Tick => "tick",
            Self::Pickup => "pickup",
            Self::Place => "place",
            Self::Open => "open",
            Self::VoiceStart => "voice-start",
            Self::VoiceStop => "voice-stop",
            Self::TheaterEnter => "theater-enter",
            Self::TheaterExit => "theater-exit",
            Self::GameOn => "game-on",
            Self::GameOff => "game-off",
        }
    }
    /// Key of its pulses in `haptics.json`. Game mode has no sound of its
    /// own and borrows dictation's rising and falling patterns.
    pub fn haptic(self) -> &'static str {
        match self {
            Self::GameOn => Self::VoiceStart.name(),
            Self::GameOff => Self::VoiceStop.name(),
            _ => self.name(),
        }
    }
    /// A press, a tick and game mode are felt and not heard. Dictation and theater
    /// belong to the whole desktop; the rest happen at a place.
    pub fn sound(self) -> Option<Sound> {
        match self {
            Self::Press | Self::Tick | Self::GameOn | Self::GameOff => None,
            Self::Pickup | Self::Place | Self::Open => Some(Sound::Placed),
            Self::VoiceStart | Self::VoiceStop | Self::TheaterEnter | Self::TheaterExit => {
                Some(Sound::Ambient)
            }
        }
    }
}
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum MediaAction {
    Previous,
    Next,
    Back,
    Toggle,
    Forward,
    Quieter,
    Louder,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum CallAction {
    /// Ask Discord for leave to see its calls.
    Connect,
    Mute,
    Deafen,
    Leave,
}
#[derive(Debug, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Request {
    Launch(String),
    /// Show this folder, in whatever they have for that.
    Folder(String),
    /// Show this page, in their browser.
    Page(String),
    Sound {
        name: &'static str,
        pan: Option<f32>,
    },
    /// The theater screen's client, or none outside theater.
    Screen {
        pid: Option<u32>,
    },
    /// For one of the players told of.
    Media {
        id: u32,
        action: MediaAction,
    },
    Call(CallAction),
    /// Ask T3 Code for leave to see its threads.
    Threads {},
    /// Tell what this thread in T3 Code says from now on, or none.
    Thread(Option<String>),
    Cinema(bool),
    /// How loud the theater screen is, in percent of what its app makes it.
    Volume(u8),
    /// Stereo position per client process, -1 left to 1 right.
    Positions(BTreeMap<u32, f32>),
    /// Whether dictation listens, which mutes other apps' microphones.
    Dictating(bool),
    /// Open a capture card in a window, by its ID.
    Capture(String),
    /// What an app asked to be shown, as a PipeWire stream.
    Shared {
        id: u32,
        node: u32,
        serial: u64,
        size: [u32; 2],
        what: super::share::What,
    },
    /// The app is shown nothing, or no longer.
    Unshared(u32),
    /// Look for Steam's games again.
    Games {},
    /// Play a game, `anyway` when its saves could not be synced.
    Play {
        id: u32,
        anyway: bool,
    },
    Quit {},
}
#[derive(Debug, Default, Clone, Deserialize)]
#[serde(default)]
pub struct App {
    pub id: String,
    pub name: String,
    pub icon: String,
    /// The X11 class its windows carry, when its entry names one.
    pub wm_class: String,
    /// The program its entry runs, as written in its Exec line.
    pub exec: String,
    /// Steam's app ID, when it is Steam's entry for a game.
    pub game: Option<u32>,
    /// Whether it is a terminal, where shells have keys of their own.
    pub terminal: bool,
}
/// One of Steam's games.
#[derive(Debug, Default, Clone, Deserialize)]
#[serde(default)]
pub struct Game {
    /// Steam's app ID.
    pub id: u32,
    pub name: String,
    pub installed: bool,
    /// Steam opens it instead, outside veron.
    pub outside: bool,
    /// What to show of it: labels and values.
    pub stats: Vec<(String, String)>,
    /// Picture files, empty where Steam has none.
    pub poster: String,
    pub hero: String,
    pub logo: String,
    pub banner: String,
}
/// One of the user's categories in Steam's library, its games by app ID.
#[derive(Debug, Default, Clone, Deserialize)]
#[serde(default)]
pub struct Category {
    pub name: String,
    pub games: Vec<u32>,
}
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Phase {
    #[default]
    #[serde(rename = "")]
    Idle,
    Syncing,
    Starting,
    Running,
    Saving,
}
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Trouble {
    #[default]
    #[serde(rename = "")]
    None,
    Failed,
    /// Steam has to be told which save to keep.
    Conflict,
    /// Only the saves could not be fetched. It can be played anyway.
    Unsynced,
}
/// Where a game is between Play and its saves being back in the cloud.
#[derive(Debug, Default, Clone, Deserialize)]
#[serde(default)]
pub struct Progress {
    pub id: u32,
    pub phase: Phase,
    pub note: String,
    pub trouble: Trouble,
}
impl App {
    /// Whether a window with this app ID or X11 class is this app's.
    pub fn owns(&self, class: &str) -> bool {
        let stem = self.id.strip_suffix(".desktop").unwrap_or(&self.id);
        let same = |v: &str| !v.is_empty() && v.eq_ignore_ascii_case(class);
        same(stem) || same(stem.rsplit('.').next().unwrap_or(stem)) || same(&self.wm_class)
    }
}
#[derive(Debug, Default, Clone, Deserialize)]
#[serde(default)]
pub struct Notice {
    pub id: u64,
    pub app: String,
    pub icon: String,
    pub message: String,
    pub time: String,
    pub image: String,
    /// Small print under the message, for notices from veron itself.
    #[serde(skip)]
    pub note: String,
    /// Its picture in place of an app's icon, for notices from veron itself.
    #[serde(skip)]
    pub glyph: Option<Glyph>,
    /// A button on the card, for notices from veron itself.
    #[serde(skip)]
    pub action: Option<Btn>,
}
/// Something that plays, or lately did.
#[derive(Debug, Default, Clone, Deserialize)]
#[serde(default)]
pub struct Player {
    pub id: u32,
    /// It belongs to the window on the theater screen.
    pub screen: bool,
    pub playing: bool,
    pub app: String,
    pub icon: String,
    pub title: String,
    pub artist: String,
    /// A picture file, or empty.
    pub art: String,
    /// Seconds. A length of 0 is not known.
    pub position: u64,
    pub length: u64,
    /// What it can do: next and previous, seeking, its own volume.
    pub skips: bool,
    pub seeks: bool,
    pub volume: bool,
}
/// How far getting to see an app's goings-on is.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Access {
    /// Nothing goes on.
    #[default]
    #[serde(rename = "")]
    Nothing,
    /// The app does not run, and has not been asked to show anything.
    Closed,
    /// The app has not been asked to show anything.
    Locked,
    /// The app is asking the user.
    Asking,
    Live,
}
#[derive(Debug, Default, Clone, Deserialize)]
#[serde(default)]
pub struct Person {
    pub name: String,
    /// A picture file, or empty.
    pub picture: String,
    pub speaking: bool,
    pub muted: bool,
}
/// The voice call in Discord.
#[derive(Debug, Default, Clone, Deserialize)]
#[serde(default)]
pub struct Call {
    pub state: Access,
    pub name: String,
    pub people: Vec<Person>,
    /// The user's own microphone and ears.
    pub muted: bool,
    pub deafened: bool,
}
/// What a thread in T3 Code is up to, in its sidebar's words.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Status {
    Approval,
    Input,
    Failed,
    Preparing,
    Working,
    Waiting,
    /// Its snooze ran out.
    Woke,
    Done,
}
#[derive(Debug, Clone, Deserialize)]
pub struct Thread {
    pub id: String,
    pub title: String,
    pub status: Status,
}
/// The few threads in T3 Code worth showing.
#[derive(Debug, Default, Clone, Deserialize)]
#[serde(default)]
pub struct Threads {
    pub state: Access,
    pub items: Vec<Thread>,
}
/// What the thread the user has open says.
#[derive(Debug, Clone, Deserialize)]
pub struct Reading {
    pub id: String,
    pub items: Vec<super::talk::Message>,
    /// Since when it has been working, in Unix time, if it is.
    pub since: Option<f64>,
}
/// A capture card.
#[derive(Debug, Default, Clone, Deserialize)]
#[serde(default)]
pub struct Capture {
    pub id: String,
    pub name: String,
    /// The size and rate it is shown at.
    pub note: String,
    /// The process whose window shows it, while one does.
    pub pid: Option<u32>,
}
#[derive(Debug, Default, Clone, Deserialize)]
#[serde(default)]
pub struct Cinema {
    pub active: bool,
    /// Why the processing chain cannot run on this machine.
    pub unavailable: Option<String>,
}
#[derive(Debug, Deserialize)]
#[serde(tag = "event", rename_all = "snake_case")]
pub enum Message {
    Apps {
        items: Vec<App>,
    },
    Notification(Notice),
    Media {
        items: Vec<Player>,
    },
    Call(Call),
    Threads(Threads),
    Thread(Reading),
    Cinema(Cinema),
    /// Whether what is on the screen makes sound.
    Heard {
        on: bool,
    },
    Games {
        items: Vec<Game>,
        categories: Vec<Category>,
    },
    Game(Progress),
    Captures {
        items: Vec<Capture>,
    },
    Share(super::share::Ask),
    /// An app is done with what it asked to be shown.
    Unshare {
        id: u32,
    },
}
type Pulse = [f32; 4];
pub struct Services {
    link: Link<Request, Message>,
    pulses: BTreeMap<&'static str, Vec<Pulse>>,
    positioned: f32,
}
/// Each cue's pulses as `[delay, duration, frequency, amplitude]`, by
/// `Cue::haptic`.
fn pulses(table: &serde_json::Value) -> BTreeMap<&'static str, Vec<Pulse>> {
    Cue::ALL
        .into_iter()
        .map(|cue| {
            let list = table[cue.haptic()]["pulses"].as_array();
            let pulses = list.into_iter().flatten().map(|p| {
                ["delay", "duration", "frequency", "amplitude"]
                    .map(|key| p[key].as_f64().unwrap_or_default() as f32)
            });
            (cue.haptic(), pulses.collect())
        })
        .collect()
}
fn haptics() -> serde_json::Value {
    std::fs::read(files::at("assets/haptics.json"))
        .ok()
        .and_then(|bytes| serde_json::from_slice(&bytes).ok())
        .unwrap_or_else(|| {
            eprintln!("haptics.json unavailable, haptics are off");
            Default::default()
        })
}
impl Services {
    pub fn start(wayland: &std::ffi::OsStr, x11: Option<&str>) -> Result<Self> {
        let mut cmd = Command::new("python3");
        cmd.arg("-B")
            .arg(files::at("services/desktop.py"))
            .arg(files::user("sounds"))
            .env("WAYLAND_DISPLAY", wayland)
            .env_remove("WAYLAND_SOCKET")
            .env_remove(crate::vr::NAME)
            .env_remove("DISPLAY");
        if let Some(x) = x11 {
            cmd.env("DISPLAY", x);
        }
        Ok(Self {
            link: Link::spawn("desktop services", cmd, Request::Quit {})?,
            pulses: pulses(&haptics()),
            positioned: f32::NEG_INFINITY,
        })
    }
    pub fn send(&self, request: Request) {
        self.link.send(request)
    }
    pub fn receive(&self) -> Option<Message> {
        self.link.receive()
    }
}
/// Play this frame's cues and the game's rumble, and keep each client's
/// audio where its window is.
pub fn feedback(r: &mut Registry, controllers: Option<&Controllers>) {
    let d = &mut r.desktop;
    let cues = std::mem::take(&mut d.cues);
    if let Some(c) = controllers {
        let pulses = crate::gamepad::rumble::pulses(d.rumble);
        for (hand, pulse) in pulses.into_iter().enumerate() {
            if let Some(Err(e)) = pulse.map(|p| c.pulse(hand, p)) {
                eprintln!("rumble: {e}")
            }
        }
    }
    let Some(service) = &mut d.shell.services else {
        return;
    };
    let head = d.shell.head;
    let center = d.layout.center;
    if d.now - service.positioned >= POSITION_INTERVAL {
        service.positioned = d.now;
        let positions = r
            .windows
            .values()
            .filter_map(|w| Some((w.pid?, pan(head, w.transform, center))))
            .collect();
        service.send(Request::Positions(positions))
    }
    for (cue, hand, at) in cues {
        if let Some(sound) = cue.sound() {
            service.send(Request::Sound {
                name: cue.name(),
                pan: (sound == Sound::Placed).then(|| pan(head, at, center)),
            })
        }
        let Some(c) = controllers else { continue };
        for &pulse in &service.pulses[cue.haptic()] {
            if let Err(e) = c.pulse(hand, pulse) {
                eprintln!("haptic: {e}")
            }
        }
    }
}
/// Where a source sits between the ears: -1 hard left, 1 hard right.
pub fn pan(head: Option<Matrix>, source: Matrix, center: [f32; 3]) -> f32 {
    let eye = head.map_or(center, |h| Pose(h).origin());
    let right = head.map_or([1., 0., 0.], |h| Pose(h).axis(0));
    let v: [f32; 3] = std::array::from_fn(|i| source[i][3] - eye[i]);
    let length = v.iter().map(|a| a * a).sum::<f32>().sqrt().max(0.01);
    v.iter().zip(right).map(|(a, b)| a * b).sum::<f32>() / length
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn wire_format_matches_the_companion() {
        let line = |r| serde_json::to_string(&r).unwrap();
        assert_eq!(
            line(Request::Launch("a.desktop".into())),
            r#"{"launch":"a.desktop"}"#
        );
        assert_eq!(
            line(Request::Media {
                id: 3,
                action: MediaAction::Back
            }),
            r#"{"media":{"id":3,"action":"back"}}"#
        );
        assert_eq!(line(Request::Call(CallAction::Mute)), r#"{"call":"mute"}"#);
        let folder = Request::Folder("/a b".into());
        assert_eq!(line(folder), r#"{"folder":"/a b"}"#);
        assert_eq!(line(Request::Volume(80)), r#"{"volume":80}"#);
        let page = Request::Page("https://a.b/?c".into());
        assert_eq!(line(page), r#"{"page":"https://a.b/?c"}"#);
        assert_eq!(line(Request::Threads {}), r#"{"threads":{}}"#);
        assert_eq!(line(Request::Quit {}), r#"{"quit":{}}"#);
        assert_eq!(line(Request::Dictating(true)), r#"{"dictating":true}"#);
        assert_eq!(line(Request::Games {}), r#"{"games":{}}"#);
        let play = Request::Play {
            id: 10,
            anyway: false,
        };
        assert_eq!(line(play), r#"{"play":{"id":10,"anyway":false}}"#);
        let game = r#"{"event":"game","id":10,"phase":"","trouble":"unsynced"}"#;
        assert!(matches!(
            serde_json::from_str(game).unwrap(),
            Message::Game(Progress {
                phase: Phase::Idle,
                trouble: Trouble::Unsynced,
                ..
            })
        ));
        assert_eq!(
            line(Request::Sound {
                name: Cue::TheaterEnter.name(),
                pan: None
            }),
            r#"{"sound":{"name":"theater-enter","pan":null}}"#
        );
        let cinema = r#"{"event":"cinema","active":false,"unavailable":"Install swh-plugins"}"#;
        assert!(matches!(
            serde_json::from_str(cinema).unwrap(),
            Message::Cinema(Cinema {
                active: false,
                unavailable: Some(_)
            })
        ));
        let notice = r#"{"event":"notification","id":7,"app":"Chat","message":"hi"}"#;
        assert!(matches!(
            serde_json::from_str(notice).unwrap(),
            Message::Notification(Notice { id: 7, .. })
        ));
        assert!(matches!(
            serde_json::from_str(r#"{"event":"media","items":[{"id":3}]}"#).unwrap(),
            Message::Media { items } if items[0].id == 3
        ));
        let call = r#"{"event":"call","state":"live","people":[{"name":"Ada"}]}"#;
        assert!(matches!(
            serde_json::from_str(call).unwrap(),
            Message::Call(Call { state: Access::Live, people, .. }) if people.len() == 1
        ));
        let threads =
            r#"{"event":"threads","state":"","items":[{"id":"t","title":"a","status":"done"}]}"#;
        assert!(matches!(
            serde_json::from_str(threads).unwrap(),
            Message::Threads(Threads { state: Access::Nothing, items })
                if items[0].status == Status::Done
        ));
        let thread =
            r#"{"event":"thread","id":"t","items":[{"mine":true,"text":"hi"}],"since":null}"#;
        assert!(matches!(
            serde_json::from_str(thread).unwrap(),
            Message::Thread(Reading { items, since: None, .. }) if items[0].mine
        ));
        assert_eq!(line(Request::Thread(None)), r#"{"thread":null}"#);
    }
    #[test]
    fn a_press_is_felt_and_the_other_cues_are_heard() {
        let table = haptics();
        let pulses = pulses(&table);
        // A press has nothing but its haptic.
        assert!(!pulses["press"].is_empty());
        // Every entry in the table is a cue, so a renamed one cannot go quiet.
        for key in table.as_object().unwrap().keys() {
            assert!(key == "_doc" || pulses.contains_key(key.as_str()), "{key}");
        }
        for cue in Cue::ALL {
            let felt_only = [Cue::Press, Cue::Tick, Cue::GameOn, Cue::GameOff].contains(&cue);
            assert_eq!(cue.sound().is_none(), felt_only, "{cue:?}");
            assert!(!pulses[cue.haptic()].is_empty(), "{cue:?}");
        }
        let names: Vec<_> = Cue::ALL
            .into_iter()
            .filter(|c| c.sound().is_some())
            .map(Cue::name)
            .collect();
        assert_eq!(
            names,
            [
                "pickup",
                "place",
                "open",
                "voice-start",
                "voice-stop",
                "theater-enter",
                "theater-exit"
            ]
        );
        assert_eq!(Cue::Open.sound(), Some(Sound::Placed));
        assert_eq!(Cue::VoiceStart.sound(), Some(Sound::Ambient));
        // Cues missing from the table are silent in the hand, not an error.
        assert!(super::pulses(&Default::default())["press"].is_empty())
    }
    #[test]
    fn pan_follows_the_head() {
        let at = |x: f32| [[1., 0., 0., x], [0., 1., 0., 1.4], [0., 0., 1., -1.]];
        assert!(pan(None, at(1.), [0., 1.4, 0.]) > 0.5);
        assert!(pan(None, at(-1.), [0., 1.4, 0.]) < -0.5);
        // Facing +X, something further along -Z is on the left.
        let head = [[0., 0., -1., 0.], [0., 1., 0., 1.4], [1., 0., 0., 0.]];
        assert!(pan(Some(head), at(0.), [0., 1.4, 0.]) < -0.5)
    }
}
