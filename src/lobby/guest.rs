//! The guest's side of a lobby in Veron: a connection to someone else's, whose
//! film plays in a window of mpv that theater has on its screen.
use super::{
    matroska::Writer,
    tunnel::{DOMAIN, bound},
    voice::Ears,
    wire::{self, Body, Caption, FromGuest, Kind, Player, Refusal, Room, ToGuest, stamp},
};
use anyhow::{Context, Result};
use bytes::Bytes;
use futures_util::{SinkExt, StreamExt};
use std::{
    ffi::OsString,
    io::Write,
    process::{Child, Command, Stdio},
    sync::mpsc,
    time::Duration,
};
use tokio::{sync::mpsc as queue, time::timeout};
use tokio_tungstenite::{connect_async_with_config, tungstenite::Message};

/// The app ID of the film's window.
pub const APP: &str = "veron-lobby";
/// A new name takes a while to be known everywhere: how often it is tried,
/// and how long apart.
const TRIES: usize = 4;
const APART: Duration = Duration::from_secs(2);
const PATIENCE: Duration = Duration::from_secs(12);
/// A host that says nothing for this long is gone. It asks how we are more
/// often than that.
const SILENCE: Duration = Duration::from_secs(30);
/// This many messages wait for the player before pictures are left out.
const WAITING: usize = 512;

pub enum Told {
    Welcome(u16),
    Lobby(Room, Vec<Player>),
    /// Where everyone else is.
    Bodies(Vec<(u16, Body)>),
    Caption(Caption),
    /// It wants a password, or another than it was given.
    Locked,
    /// It is over, or never began, and why.
    Over(&'static str),
}
enum Say {
    Seat(usize),
    Muted(bool),
    Body(Body),
    Voice(Bytes),
}
/// Says what the microphone hears, for as long as there is a connection.
#[derive(Clone)]
pub struct Mouth(queue::WeakUnboundedSender<Say>);
impl Mouth {
    pub fn say(&self, opus: Bytes) {
        if let Some(say) = self.0.upgrade() {
            let _ = say.send(Say::Voice(opus));
        }
    }
}
pub struct Link {
    say: queue::UnboundedSender<Say>,
    told: mpsc::Receiver<Told>,
}
/// Where the lobby with this code is. One in development is on this computer.
fn address(code: &str) -> String {
    match code.strip_prefix("localhost:") {
        Some(port) => format!("ws://localhost:{port}{}", wire::PATH),
        None => format!("wss://{code}{DOMAIN}{}", wire::PATH),
    }
}
impl Link {
    /// `display` is where the film's window opens, and `ears` hear the others.
    pub fn join(
        code: &str,
        name: &str,
        password: &str,
        display: Option<OsString>,
        ears: Ears,
    ) -> Self {
        let (say, said) = queue::unbounded_channel();
        let (tell, told) = mpsc::channel();
        let address = address(code);
        let join = FromGuest::Join {
            name: name.into(),
            password: password.into(),
        };
        std::thread::spawn(move || {
            let runtime = tokio::runtime::Builder::new_current_thread()
                .enable_all()
                .build();
            let over = match runtime {
                Ok(runtime) => runtime.block_on(attend(&address, join, said, &tell, display, ears)),
                Err(e) => Err(e.into()),
            };
            let _ = tell.send(Told::Over(over.unwrap_or_else(|e| {
                eprintln!("lobby: {e:#}");
                "The connection was lost"
            })));
        });
        Self { say, told }
    }
    pub fn told(&self) -> Option<Told> {
        self.told.try_recv().ok()
    }
    pub fn sit(&self, seat: usize) {
        let _ = self.say.send(Say::Seat(seat));
    }
    pub fn stand(&self, body: Body) {
        let _ = self.say.send(Say::Body(body));
    }
    pub fn mute(&self, muted: bool) {
        let _ = self.say.send(Say::Muted(muted));
    }
    pub fn mouth(&self) -> Mouth {
        Mouth(self.say.downgrade())
    }
}
/// Be there until it is over, and say why it is. Dropping the link's `say`
/// ends it.
async fn attend(
    address: &str,
    join: FromGuest,
    mut said: queue::UnboundedReceiver<Say>,
    tell: &mpsc::Sender<Told>,
    display: Option<OsString>,
    ears: Ears,
) -> Result<&'static str> {
    let mut tries = 0;
    let mut socket = loop {
        if said.is_closed() {
            return Ok("");
        }
        // A voice is many small messages, and none waits for the next.
        let connecting = connect_async_with_config(address, None, true);
        match timeout(PATIENCE, connecting).await {
            Ok(Ok((socket, _))) => break socket,
            failed => {
                tries += 1;
                if tries == TRIES {
                    if let Ok(Err(e)) = failed {
                        eprintln!("lobby: {e}")
                    }
                    return Ok("No lobby has this code");
                }
                tokio::time::sleep(APART).await
            }
        }
    };
    let text = |v: &FromGuest| serde_json::to_string(v).map(|v| Message::Text(v.into()));
    socket.send(text(&join)?).await?;
    let mut player = None;
    loop {
        tokio::select! {
            say = said.recv() => {
                let message = match say {
                    None => {
                        let _ = timeout(APART, socket.close(None)).await;
                        return Ok("");
                    }
                    Some(Say::Seat(seat)) => text(&FromGuest::Seat(seat))?,
                    Some(Say::Muted(muted)) => text(&FromGuest::Muted(muted))?,
                    Some(Say::Voice(opus)) => {
                        let bytes = [&[Kind::Voice as u8], &opus[..]].concat();
                        Message::Binary(bytes.into())
                    }
                    Some(Say::Body(body)) => {
                        let mut bytes = vec![Kind::Bodies as u8];
                        body.write(&mut bytes);
                        Message::Binary(bytes.into())
                    }
                };
                timeout(PATIENCE, socket.send(message)).await??
            }
            message = timeout(SILENCE, socket.next()) => {
                let Some(message) = message? else {
                    return Ok("The lobby has closed");
                };
                match message? {
                    Message::Text(text) => match serde_json::from_str(&text)? {
                        ToGuest::Welcome(id) => {
                            player = Some(Screen::open(display.clone())?);
                            let _ = tell.send(Told::Welcome(id));
                        }
                        ToGuest::Refused(Refusal::Password) => {
                            let _ = tell.send(Told::Locked);
                            return Ok("");
                        }
                        ToGuest::Refused(Refusal::Full) => return Ok("The lobby is full"),
                        ToGuest::Lobby { room, players } => {
                            let _ = tell.send(Told::Lobby(room, players));
                        }
                        ToGuest::Caption(caption) => {
                            let _ = tell.send(Told::Caption(caption));
                        }
                    },
                    Message::Binary(bytes) => match Kind::of(&bytes) {
                        Some((Kind::Bodies, rest)) => {
                            let _ = tell.send(Told::Bodies(bodies(rest)));
                        }
                        Some((Kind::Voice, rest)) => {
                            if let Some((id, opus)) = wire::spoken(rest) {
                                ears.hear(id, bytes.slice_ref(opus))
                            }
                        }
                        Some(_) => if let Some(player) = &mut player {
                            player.show(bytes)
                        },
                        None => {}
                    },
                    Message::Close(_) => return Ok("The lobby has closed"),
                    _ => {}
                }
            }
        }
    }
}
fn bodies(mut rest: &[u8]) -> Vec<(u16, Body)> {
    let mut out = vec![];
    while let Some((id, mut after)) = rest.split_first_chunk::<2>()
        && let Some(body) = Body::read(&mut after)
    {
        out.push((u16::from_le_bytes(*id), body));
        rest = after
    }
    out
}
/// mpv, playing what comes in. It ends with this, or when its window is
/// closed.
struct Screen {
    child: Child,
    messages: mpsc::SyncSender<Bytes>,
    /// Pictures were left out, and those that follow from them show nothing.
    lost: bool,
}
impl Screen {
    fn open(display: Option<OsString>) -> Result<Self> {
        let mut command = Command::new("mpv");
        command
            .args(["--no-config", "--no-terminal", "--force-window=immediate"])
            .arg(format!("--wayland-app-id={APP}"))
            .args(["--title=Lobby", "--osc=no", "--osd-level=0"])
            // It is there to be watched, and only the host decides what.
            .args(["--input-default-bindings=no", "--input-vo-keyboard=no"])
            .args(["--cursor-autohide=always", "--hwdec=auto-safe"])
            // The pictures say their size, which may change.
            .arg("--video-aspect-override=no")
            // Wait a little, so that what comes late is still on time.
            .args(["--cache=yes", "--cache-pause-initial=yes"])
            .args(["--cache-pause-wait=0.25", "--demuxer-max-bytes=64MiB"])
            .arg("-")
            .env_remove("DISPLAY")
            .stdin(Stdio::piped());
        if let Some(display) = display {
            command.env("WAYLAND_DISPLAY", display);
        }
        let mut child = bound(&mut command).spawn().context("mpv does not start")?;
        let mut input = child.stdin.take().context("mpv's input")?;
        let (messages, coming) = mpsc::sync_channel::<Bytes>(WAITING);
        std::thread::spawn(move || {
            let mut file = Writer::default();
            for message in coming {
                if input.write_all(&write(&mut file, &message)).is_err() {
                    break;
                }
            }
        });
        Ok(Self {
            child,
            messages,
            lost: false,
        })
    }
    fn show(&mut self, message: Bytes) {
        let picture = message[0] == Kind::Picture as u8;
        let whole = picture && message.get(1) == Some(&1);
        self.lost &= !whole;
        if picture && self.lost {
            return;
        }
        // One that is stuck must not hold up the connection.
        if self.messages.try_send(message).is_err() {
            self.lost = true
        }
    }
}
impl Drop for Screen {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}
/// What a message adds to the film.
fn write(file: &mut Writer, message: &[u8]) -> Vec<u8> {
    let written = match Kind::of(message) {
        Some((Kind::Config, rest)) => {
            rest.split_first_chunk::<4>().map(|([a, b, c, d], config)| {
                let size = [u16::from_le_bytes([*a, *b]), u16::from_le_bytes([*c, *d])];
                file.configure(size, config)
            })
        }
        Some((Kind::Picture, [key, rest @ ..])) => {
            stamp(rest).map(|(at, data)| file.picture(*key == 1, at, data))
        }
        Some((Kind::Sound, rest)) => stamp(rest).map(|(at, data)| file.sound(at, data)),
        _ => None,
    };
    written.unwrap_or_default()
}
#[test]
fn a_code_says_where_its_lobby_is() {
    assert_eq!(
        address("seasonal-deck-organisms-sf"),
        "wss://seasonal-deck-organisms-sf.trycloudflare.com/lobby"
    );
    assert_eq!(address("localhost:80"), "ws://localhost:80/lobby")
}
