//! The guest's side of a lobby in Veron: a connection to someone else's, whose
//! film plays in a window that theater has on its screen.
use super::{
    player::Player,
    voice::Ears,
    wire::{self, Body, Caption, FromGuest, Kind, Member, Refusal, Room, ToGuest, stamp},
};
use crate::avatar::{Avatar, Fetch, Look, folder::LARGEST};
use anyhow::Result;
use bytes::Bytes;
use futures_util::{SinkExt, StreamExt};
use std::{ffi::OsString, sync::mpsc, time::Duration};
use tokio::{
    sync::mpsc as queue,
    time::{Instant, MissedTickBehavior, interval, timeout, timeout_at},
};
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
/// The host hears this often which picture was the last to come.
const SAY: Duration = Duration::from_millis(200);

pub enum Told {
    Welcome(u16),
    Lobby(Room, Vec<Member>),
    /// Where everyone else is.
    Bodies(Vec<(u16, Body)>),
    Caption(Caption),
    /// The host has sent us this.
    Gift(Look),
    /// It wants a password, or another than it was given.
    Locked,
    /// It is over, or never began, and why.
    Over(&'static str),
}
enum Say {
    Seat(usize),
    Muted(bool),
    Look(Look),
    Item(Option<usize>),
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
/// Where the lobby with this code is, for a WebSocket or for files. One in
/// development is on this computer.
fn address(code: &str, protocol: [&str; 2], path: &str) -> String {
    let [plain, secure] = protocol;
    match code.strip_prefix("localhost:") {
        Some(port) => format!("{plain}://localhost:{port}{path}"),
        None => format!("{secure}://{}{path}", super::host(code)),
    }
}
const FILES: [&str; 2] = ["http", "https"];
/// A file of an avatar takes no longer than this to come or go.
const DELIVERY: Duration = Duration::from_secs(120);
fn agent() -> ureq::Agent {
    use ureq::tls::{TlsConfig, TlsProvider};
    let tls = TlsConfig::builder()
        .provider(TlsProvider::NativeTls)
        .build();
    let config = ureq::Agent::config_builder().timeout_global(Some(DELIVERY));
    config.tls_config(tls).build().into()
}
/// Gets files of avatars from the lobby with this code.
pub fn fetch(code: &str) -> Fetch {
    let (from, agent) = (address(code, FILES, wire::AVATAR), agent());
    std::sync::Arc::new(move |sum| {
        let mut answer = agent.get(format!("{from}{sum}")).call()?;
        let bytes = answer
            .body_mut()
            .with_config()
            .limit(LARGEST)
            .read_to_vec()?;
        anyhow::ensure!(crate::avatar::sum(&bytes) == sum, "it is another file");
        Ok(bytes.into())
    })
}
/// Bring the lobby with this code these files of our avatar, by their names.
/// It takes them once it has heard that we wear them.
pub fn bring(code: &str, avatar: std::sync::Arc<Avatar>, files: Vec<String>) {
    let to = address(code, FILES, wire::AVATAR);
    std::thread::spawn(move || {
        let agent = agent();
        let bring = |name: &str| -> Result<()> {
            let (bytes, sum) = (avatar.get(name)?, &avatar.parts[name]);
            let mut tries = 0;
            loop {
                match agent.put(format!("{to}{sum}")).send(&bytes[..]) {
                    Ok(_) => return Ok(()),
                    Err(e) if tries == TRIES => return Err(e.into()),
                    Err(_) => tries += 1,
                }
                std::thread::sleep(APART / 4 * tries as u32)
            }
        };
        for name in files {
            if let Err(e) = bring(&name) {
                eprintln!("lobby: {name}: {e:#}")
            }
        }
    });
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
        let address = address(code, ["ws", "wss"], wire::PATH);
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
    pub fn hold(&self, item: Option<usize>) {
        let _ = self.say.send(Say::Item(item));
    }
    pub fn look(&self, look: Look) {
        let _ = self.say.send(Say::Look(look));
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
    let mut player: Option<Player> = None;
    // The last picture that came, and the last the host knows of.
    let (mut seen, mut told) = (0, 0);
    let mut saying = interval(SAY);
    saying.set_missed_tick_behavior(MissedTickBehavior::Delay);
    let mut heard = Instant::now();
    loop {
        let lost = async {
            match &mut player {
                Some(player) => player.says.recv().await,
                None => std::future::pending().await,
            }
        };
        tokio::select! {
            lost = lost => {
                let Some(lost) = lost else {
                    return Ok("The film's window has closed");
                };
                timeout(PATIENCE, socket.send(text(&lost)?)).await??
            }
            _ = saying.tick(), if seen != told => {
                told = seen;
                timeout(PATIENCE, socket.send(text(&FromGuest::Seen(seen))?)).await??
            }
            say = said.recv() => {
                let message = match say {
                    None => {
                        let _ = timeout(APART, socket.close(None)).await;
                        return Ok("");
                    }
                    Some(Say::Seat(seat)) => text(&FromGuest::Seat(seat))?,
                    Some(Say::Muted(muted)) => text(&FromGuest::Muted(muted))?,
                    Some(Say::Item(item)) => text(&FromGuest::Item(item))?,
                    Some(Say::Look(look)) => text(&FromGuest::Look(look))?,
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
            message = timeout_at(heard + SILENCE, socket.next()) => {
                heard = Instant::now();
                let Some(message) = message? else {
                    return Ok("The lobby has closed");
                };
                match message? {
                    Message::Text(text) => match serde_json::from_str(&text)? {
                        ToGuest::Welcome(id) => {
                            player = Some(Player::open(display.clone(), ears.clock.clone())?);
                            let _ = tell.send(Told::Welcome(id));
                        }
                        ToGuest::Refused(Refusal::Password) => {
                            let _ = tell.send(Told::Locked);
                            return Ok("");
                        }
                        ToGuest::Refused(Refusal::Full) => return Ok("The lobby is full"),
                        ToGuest::Lobby { room, members } => {
                            let _ = tell.send(Told::Lobby(room, members));
                        }
                        ToGuest::Caption(caption) => {
                            let _ = tell.send(Told::Caption(caption));
                        }
                        ToGuest::Gift(look) => {
                            let _ = tell.send(Told::Gift(look));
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
                        Some((Kind::Sound, rest)) => {
                            if let Some((at, opus)) = stamp(rest) {
                                ears.film(at as i64, bytes.slice_ref(opus))
                            }
                        }
                        Some((kind, rest)) => if let Some(player) = &mut player {
                            if kind == Kind::Picture
                                && let Some((at, _)) = rest.get(1..).and_then(stamp)
                            {
                                seen = at
                            }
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
#[test]
fn a_code_says_where_its_lobby_is() {
    let of = |code| address(code, ["ws", "wss"], wire::PATH);
    assert_eq!(
        of("seasonal-deck-organisms-sf"),
        "wss://seasonal-deck-organisms-sf.trycloudflare.com/lobby"
    );
    assert_eq!(of("localhost:80"), "ws://localhost:80/lobby")
}
