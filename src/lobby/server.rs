//! The host's side of a lobby: a web server on this computer alone, which the
//! tunnel makes reachable. It hands out the browser's Veron and speaks `wire`
//! with everyone who joins.
use super::{
    hall::{Hall, Media, Talk, Wants},
    voice::acoustics,
    wire::{self, Body, FromGuest, Kind, Refusal, ToGuest},
};
use crate::avatar::folder::LARGEST;
use anyhow::{Context, Result};
use axum::{
    Json, Router,
    extract::{
        Path as Name, Request, State, WebSocketUpgrade,
        ws::{Message, WebSocket},
    },
    http::{HeaderMap, StatusCode, Uri, header},
    response::{IntoResponse, Response},
    routing::get,
    serve::ListenerExt,
};
use std::{collections::HashMap, path::Path, sync::Arc, time::Duration};
use tokio::{
    sync::{Semaphore, broadcast::error::RecvError},
    time::{Instant, MissedTickBehavior, interval, sleep, timeout},
};

/// Where everyone is goes out this often, and comes in as often.
pub const BODIES: Duration = Duration::from_millis(33);
/// A connection that says nothing for this long is over. Every `PING` it is
/// asked to.
const SILENCE: Duration = Duration::from_secs(30);
const PING: Duration = Duration::from_secs(10);
/// How long one has to say who they are, and to take a message.
const PATIENCE: Duration = Duration::from_secs(15);
/// A wrong password is answered only after this.
const WRONG: Duration = Duration::from_secs(1);
/// Pictures this old, in microseconds, are not sent on, nor any while so much
/// of what was sent is still on its way: it only gets later. They go on once
/// all of that is there.
const BEHIND: u64 = 700_000;
/// Guests have only short things to say. The longest is what they look like.
const LONGEST: usize = 48 << 10;
/// How many packets of a voice may come at once, and how many a second: no
/// more than there are when someone speaks, and what waited before it.
const SPOKEN: [f32; 2] = [60., 55.];
/// Connections at a time, those that have yet to join too.
const CONNECTIONS: usize = 48;
/// Files of avatars that come in at a time, and how long one may take.
const PARCELS: usize = 6;
const DELIVERY: Duration = Duration::from_secs(120);

type Files = HashMap<String, (&'static str, bytes::Bytes)>;
#[derive(Clone)]
struct Shared {
    hall: Arc<Hall>,
    files: Arc<Files>,
    open: Arc<Semaphore>,
    parcels: Arc<Semaphore>,
}
pub struct Server {
    pub port: u16,
    /// Guests in a browser get a page that is older than veron.
    pub old: bool,
    runtime: Option<tokio::runtime::Runtime>,
}
impl Server {
    /// `page` is the directory with the browser's Veron, built.
    pub fn start(hall: Arc<Hall>, page: &Path) -> Result<Self> {
        let mut files = Files::new();
        read(page, page, &mut files)
            .with_context(|| format!("the browser's Veron is not in {}", page.display()))?;
        let shared = Shared {
            hall,
            files: Arc::new(files),
            open: Arc::new(Semaphore::new(CONNECTIONS)),
            parcels: Arc::new(Semaphore::new(PARCELS)),
        };
        let runtime = tokio::runtime::Builder::new_multi_thread()
            .worker_threads(2)
            .thread_name("lobby")
            .enable_all()
            .build()?;
        let listener = runtime.block_on(tokio::net::TcpListener::bind(("127.0.0.1", 0)))?;
        let port = listener.local_addr()?.port();
        let app = Router::new()
            .route(wire::PATH, get(connect))
            .route(wire::ABOUT, get(about))
            .route(&format!("{}{{name}}", wire::ACOUSTICS), get(answer))
            .route(
                &format!("{}{{sum}}", wire::AVATAR),
                get(wardrobe).put(parcel),
            )
            .fallback(get(file))
            .with_state(shared);
        // Small messages do not wait for more.
        let listener = listener.tap_io(|socket| {
            let _ = socket.set_nodelay(true);
        });
        runtime.spawn(async move {
            if let Err(e) = axum::serve(listener, app).await {
                eprintln!("lobby: {e}")
            }
        });
        let old = old(page);
        if old {
            eprintln!("lobby: {} is out of date: scripts/build.sh", page.display())
        }
        Ok(Self {
            port,
            old,
            runtime: Some(runtime),
        })
    }
}
impl Drop for Server {
    fn drop(&mut self) {
        if let Some(runtime) = self.runtime.take() {
            runtime.shutdown_background()
        }
    }
}
/// Whether something of what the page is built from has changed since it was. An
/// installed veron has only the page.
fn old(page: &Path) -> bool {
    let changed = |path: &Path| path.metadata().and_then(|v| v.modified()).ok();
    let Some((web, built)) = page.parent().zip(changed(&page.join("index.html"))) else {
        return false;
    };
    // The page draws the rooms with veron's own shaders.
    let shader = |path: &Path| path.extension().is_some_and(|v| v == "glsl");
    let mut left = vec![
        (web.join("src"), false),
        (web.join("assets"), false),
        (web.join("generated"), false),
        (web.join("../src"), true),
    ];
    while let Some((path, shaders)) = left.pop() {
        if let Ok(dir) = std::fs::read_dir(&path) {
            left.extend(dir.flatten().map(|v| (v.path(), shaders)))
        } else if (!shaders || shader(&path)) && changed(&path).is_some_and(|at| at > built) {
            return true;
        }
    }
    changed(&web.join("index.html")).is_some_and(|at| at > built)
}
/// All files under `dir`, by their paths on the server.
fn read(root: &Path, dir: &Path, files: &mut Files) -> Result<()> {
    for entry in std::fs::read_dir(dir)? {
        let path = entry?.path();
        if path.is_dir() {
            read(root, &path, files)?;
            continue;
        }
        let kind = match path.extension().and_then(|v| v.to_str()) {
            Some("html") => "text/html; charset=utf-8",
            Some("js") => "text/javascript",
            Some("css") => "text/css",
            Some("json") => "application/json",
            Some("wasm") => "application/wasm",
            Some("png") => "image/png",
            Some("avif") => "image/avif",
            Some("svg") => "image/svg+xml",
            Some("woff2") => "font/woff2",
            _ => "application/octet-stream",
        };
        // Browsers ask for a space like this.
        let name = path.strip_prefix(root)?.to_string_lossy();
        let name = name.replace(' ', "%20");
        files.insert(format!("/{name}"), (kind, std::fs::read(&path)?.into()));
    }
    Ok(())
}
async fn file(State(shared): State<Shared>, uri: Uri) -> Response {
    let path = match uri.path() {
        "/" => "/index.html",
        path => path,
    };
    let Some((kind, bytes)) = shared.files.get(path) else {
        return StatusCode::NOT_FOUND.into_response();
    };
    // What is under assets has its contents in its name.
    let cache = if path.starts_with("/assets/") {
        "public, max-age=31536000, immutable"
    } else {
        "no-cache"
    };
    let headers = [
        (header::CONTENT_TYPE, *kind),
        (header::CACHE_CONTROL, cache),
        (header::X_CONTENT_TYPE_OPTIONS, "nosniff"),
    ];
    (headers, bytes.clone()).into_response()
}
/// Whose lobby it is, and whether it asks for a password.
async fn about(State(shared): State<Shared>) -> impl IntoResponse {
    let about = serde_json::json!({
        "host": shared.hall.host(), "password": shared.hall.locked(),
    });
    ([(header::CACHE_CONTROL, "no-store")], Json(about))
}
/// What the place with this name makes of a sound.
async fn answer(Name(name): Name<String>) -> Response {
    let Some(place) = acoustics::of(name.trim_end_matches(".wav")) else {
        return StatusCode::NOT_FOUND.into_response();
    };
    let headers = [
        (header::CONTENT_TYPE, "audio/wav"),
        (header::CACHE_CONTROL, "public, max-age=86400"),
    ];
    let wav = tokio::task::spawn_blocking(|| place.wav()).await;
    (headers, wav.unwrap_or_default()).into_response()
}
/// A file of an avatar that someone here wears. Only those who are here know
/// what it is called.
async fn wardrobe(State(shared): State<Shared>, Name(sum): Name<String>) -> Response {
    let Some(bytes) = shared.hall.worn(&sum) else {
        // It may be on its way.
        let headers = [(header::CACHE_CONTROL, "no-store")];
        return (StatusCode::NOT_FOUND, headers).into_response();
    };
    let headers = [
        (header::CONTENT_TYPE, "application/octet-stream"),
        (
            header::CACHE_CONTROL,
            "private, max-age=31536000, immutable",
        ),
        (header::X_CONTENT_TYPE_OPTIONS, "nosniff"),
    ];
    (headers, bytes).into_response()
}
/// Someone brings a file of the avatar they have said they wear.
async fn parcel(
    State(shared): State<Shared>,
    Name(sum): Name<String>,
    headers: HeaderMap,
    request: Request,
) -> StatusCode {
    if !own(&headers) {
        return StatusCode::FORBIDDEN;
    }
    match shared.hall.wants(&sum) {
        Wants::HasIt => return StatusCode::OK,
        Wants::Unknown => return StatusCode::NOT_FOUND,
        Wants::Wanted => {}
    }
    let Ok(_place) = shared.parcels.acquire().await else {
        return StatusCode::SERVICE_UNAVAILABLE;
    };
    let body = axum::body::to_bytes(request.into_body(), LARGEST as usize);
    let Ok(Ok(bytes)) = timeout(DELIVERY, body).await else {
        return StatusCode::PAYLOAD_TOO_LARGE;
    };
    let hall = shared.hall.clone();
    let hung = tokio::task::spawn_blocking(move || hall.hang(&sum, bytes)).await;
    match hung {
        Ok(true) => StatusCode::OK,
        _ => StatusCode::UNPROCESSABLE_ENTITY,
    }
}
/// Whether a page of this very server asks, or something that is no page.
fn own(headers: &HeaderMap) -> bool {
    let text = |name| headers.get(name).and_then(|v| v.to_str().ok());
    let Some(origin) = text(header::ORIGIN) else {
        return true;
    };
    let from = origin.split_once("://").map(|(_, host)| host);
    from.is_some() && from == text(header::HOST)
}
async fn connect(
    State(shared): State<Shared>,
    headers: HeaderMap,
    upgrade: WebSocketUpgrade,
) -> Response {
    if !own(&headers) {
        return StatusCode::FORBIDDEN.into_response();
    }
    let Ok(place) = shared.open.clone().try_acquire_owned() else {
        return StatusCode::SERVICE_UNAVAILABLE.into_response();
    };
    upgrade
        .max_message_size(LONGEST)
        .max_frame_size(LONGEST)
        .on_upgrade(move |mut socket| async move {
            let _place = place;
            let hall = shared.hall;
            let Some(id) = enter(&mut socket, &hall).await else {
                return;
            };
            // Whatever ends the connection, they are gone from the list.
            let _gone = scopeguard::guard(hall.clone(), |hall| hall.leave(id));
            attend(&mut socket, &hall, id).await;
        })
}
async fn say(socket: &mut WebSocket, message: Message) -> Option<()> {
    timeout(PATIENCE, socket.send(message)).await.ok()?.ok()
}
async fn tell(socket: &mut WebSocket, what: &ToGuest) -> Option<()> {
    say(
        socket,
        Message::Text(serde_json::to_string(what).ok()?.into()),
    )
    .await
}
/// Wait for someone to say who they are and let them in.
async fn enter(socket: &mut WebSocket, hall: &Hall) -> Option<u16> {
    let first = timeout(PATIENCE, socket.recv()).await.ok()??.ok()?;
    let Ok(FromGuest::Join { name, password }) = serde_json::from_str(first.to_text().ok()?) else {
        return None;
    };
    match hall.join(&name, &password) {
        Ok(id) => match tell(socket, &ToGuest::Welcome(id)).await {
            Some(()) => Some(id),
            None => {
                hall.leave(id);
                None
            }
        },
        Err(why) => {
            if why == Refusal::Password {
                sleep(WRONG).await
            }
            tell(socket, &ToGuest::Refused(why)).await;
            None
        }
    }
}
/// How things are now, and what the host has sent them.
async fn news(socket: &mut WebSocket, hall: &Hall, id: u16) -> Option<()> {
    tell(socket, &hall.lobby()).await?;
    for look in hall.gifts(id) {
        tell(socket, &ToGuest::Gift(look)).await?
    }
    Some(())
}
/// Which pictures a guest gets.
#[derive(Default)]
struct Flow {
    /// Each picture follows from the one before, and they have that.
    follows: bool,
    /// The first picture of these, the last one, and the last that has
    /// reached them.
    began: u64,
    sent: u64,
    seen: u64,
}
impl Flow {
    /// Whether this one goes out at `now`, or why not is seen to.
    fn passes(&mut self, media: &Media, now: u64, hall: &Hall) -> bool {
        let old = now.saturating_sub(media.stamp) > BEHIND;
        if old || self.sent.saturating_sub(self.seen.max(self.began)) > BEHIND {
            self.follows = false
        }
        if !self.follows {
            if old || self.seen < self.sent {
                return false;
            }
            if !media.fresh {
                hall.ask();
                return false;
            }
            (self.follows, self.began) = (true, media.stamp)
        }
        self.sent = media.stamp;
        true
    }
}
/// Pass everything on to a guest, and take what they say, until they go.
async fn attend(socket: &mut WebSocket, hall: &Hall, id: u16) -> Option<()> {
    let mut changes = hall.changes();
    news(socket, hall, id).await?;
    let (config, mut media) = hall.watch();
    if let Some(config) = config {
        say(socket, Message::Binary(config.bytes)).await?
    }
    let mut flow = Flow::default();
    let mut talk = hall.talk();
    let [most, rate] = SPOKEN;
    let (mut may, mut spoke) = (most, Instant::now());
    let mut told = vec![];
    let mut bodies = interval(BODIES);
    bodies.set_missed_tick_behavior(MissedTickBehavior::Delay);
    let mut ping = interval(PING);
    let mut heard = Instant::now();
    loop {
        tokio::select! {
            // Voices do not wait for pictures, which there may always be more of.
            biased;
            next = talk.recv() => match next {
                // They know what they say themselves.
                Ok(Talk::Voice(from, _)) if from == id => {}
                Ok(Talk::Voice(_, bytes)) => say(socket, Message::Binary(bytes)).await?,
                Ok(Talk::Caption(caption)) => tell(socket, &ToGuest::Caption(caption)).await?,
                Err(RecvError::Lagged(_)) => {}
                Err(RecvError::Closed) => return None,
            },
            message = socket.recv() => {
                heard = Instant::now();
                match message?.ok()? {
                    Message::Text(text) => {
                        match serde_json::from_str(&text) {
                            Ok(FromGuest::Seat(seat)) => hall.sit(id, seat),
                            Ok(FromGuest::Muted(muted)) => hall.mute(id, muted),
                            Ok(FromGuest::Item(item)) => hall.hold(id, item),
                            Ok(FromGuest::Look(look)) => hall.dress(id, look),
                            Ok(FromGuest::Seen(stamp)) => flow.seen = flow.sent.min(stamp),
                            Ok(FromGuest::Lost) => flow.follows = false,
                            _ => {}
                        }
                    }
                    Message::Binary(bytes) => {
                        match Kind::of(&bytes) {
                            Some((Kind::Bodies, mut rest)) => {
                                if let Some(body) = Body::read(&mut rest) {
                                    hall.stand(id, body)
                                }
                            }
                            Some((Kind::Voice, said)) => {
                                may = most.min(may + spoke.elapsed().as_secs_f32() * rate);
                                spoke = Instant::now();
                                if may >= 1. {
                                    may -= 1.;
                                    hall.say(id, said)
                                }
                            }
                            _ => {}
                        }
                    }
                    Message::Close(_) => return None,
                    _ => {}
                }
            }
            _ = bodies.tick() => {
                if hall.closed() {
                    return say(socket, Message::Close(None)).await;
                }
                // Not as often as anyone changes something, or a guest who does
                // nothing else would keep the film from the others.
                if changes.has_changed().ok()? {
                    changes.mark_unchanged();
                    news(socket, hall, id).await?
                }
                let now = hall.bodies(id);
                if now != told {
                    say(socket, Message::Binary(now.clone().into())).await?;
                    told = now
                }
            }
            _ = ping.tick() => {
                if heard.elapsed() > SILENCE {
                    return None;
                }
                say(socket, Message::Ping(Default::default())).await?
            }
            next = media.recv() => match next {
                Ok(media) => {
                    if !media.picture || flow.passes(&media, hall.stamp(), hall) {
                        say(socket, Message::Binary(media.bytes)).await?
                    }
                }
                Err(RecvError::Lagged(_)) => {
                    // How the pictures are encoded may have been among it.
                    let (config, next) = hall.watch();
                    media = next;
                    if let Some(config) = config {
                        say(socket, Message::Binary(config.bytes)).await?
                    }
                    flow.follows = false
                }
                Err(RecvError::Closed) => return None,
            },
        }
    }
}
#[test]
fn who_falls_behind_goes_on_from_a_whole_picture() {
    let hall = Hall::new("Pxl", "", super::hall::tests::room(None), 0);
    let mut flow = Flow::default();
    let pass = |flow: &mut Flow, i: u64, fresh, waited: u64| {
        let stamp = i * 100_000;
        let media = Media {
            fresh,
            picture: true,
            stamp,
            bytes: Default::default(),
        };
        flow.passes(&media, stamp + waited, &hall)
    };
    // The first to show stands on its own.
    assert!(!pass(&mut flow, 1, false, 0) && hall.asked());
    assert!((2..9).all(|i| pass(&mut flow, i, i == 2, 0)));
    // None of it has reached them, and there is no use in more until it has.
    flow.seen = 200_000;
    assert!(pass(&mut flow, 10, false, 0));
    assert!(!pass(&mut flow, 11, false, 0) && !pass(&mut flow, 12, true, 0));
    assert!(!hall.asked());
    flow.seen = 1_000_000;
    assert!(!pass(&mut flow, 13, false, 0) && hall.asked());
    assert!(pass(&mut flow, 14, true, 0) && pass(&mut flow, 15, false, 0));
    // Nor in what has waited here.
    flow.seen = 1_500_000;
    assert!(!pass(&mut flow, 16, false, BEHIND + 1) && !hall.asked());
    assert!(!pass(&mut flow, 17, false, 0) && hall.asked());
    // What comes after a long time is not what they are behind with.
    assert!((40..47).all(|i| pass(&mut flow, i, i == 40, 0)));
}
#[test]
fn tells_a_page_older_than_what_it_is_from() -> Result<()> {
    let dir = scopeguard::guard(
        std::env::temp_dir().join(format!("veron-old-{}", std::process::id())),
        |dir| {
            let _ = std::fs::remove_dir_all(dir);
        },
    );
    let page = dir.join("web/dist");
    let start = std::time::SystemTime::UNIX_EPOCH;
    let write = |name: &str, seconds: u64| -> Result<()> {
        let path = dir.join(name);
        std::fs::create_dir_all(path.parent().unwrap())?;
        let file = std::fs::File::create(path)?;
        Ok(file.set_modified(start + Duration::from_secs(seconds))?)
    };
    assert!(!old(&page));
    write("web/dist/index.html", 10)?;
    // Installed, there is nothing beside it.
    assert!(!old(&page));
    write("web/src/ui/shell/camera.ts", 9)?;
    write("src/main.rs", 11)?;
    assert!(!old(&page));
    for name in [
        "web/src/ui/shell/camera.ts",
        "src/room.glsl",
        "web/index.html",
    ] {
        write(name, 11)?;
        assert!(old(&page), "{name}");
        write(name, 9)?;
        assert!(!old(&page), "{name}")
    }
    Ok(())
}
#[test]
fn hands_out_the_page() -> Result<()> {
    use std::io::{Read, Write};
    const CLOSE: &str = "Connection: close\r\n";
    let dir = scopeguard::guard(
        std::env::temp_dir().join(format!("veron-page-{}", std::process::id())),
        |dir| {
            let _ = std::fs::remove_dir_all(dir);
        },
    );
    std::fs::create_dir_all(dir.join("assets"))?;
    std::fs::write(dir.join("index.html"), "the page")?;
    std::fs::write(dir.join("assets/Living Room.png"), "a room")?;
    let room = super::hall::tests::room(None);
    let server = Server::start(Hall::new("Pxl", "paws", room, 0), &dir)?;
    let ask = |path: &str, more: &str| -> Result<String> {
        let mut socket = std::net::TcpStream::connect(("127.0.0.1", server.port))?;
        write!(socket, "GET {path} HTTP/1.1\r\nHost: here\r\n{more}\r\n")?;
        socket.set_read_timeout(Some(Duration::from_secs(2)))?;
        let mut answer = vec![];
        // One that stays open has said all it will.
        let _ = socket.read_to_end(&mut answer);
        Ok(String::from_utf8_lossy(&answer).into_owned())
    };
    assert!(ask("/", CLOSE)?.ends_with("the page"));
    assert!(ask("/assets/Living%20Room.png", CLOSE)?.ends_with("a room"));
    assert!(ask("/../Cargo.toml", CLOSE)?.starts_with("HTTP/1.1 404"));
    assert!(ask("/lobby/acoustics/Cabin.wav", CLOSE)?.contains("WAVEfmt"));
    assert!(ask("/lobby/acoustics/Elsewhere.wav", CLOSE)?.starts_with("HTTP/1.1 404"));
    let about = ask(wire::ABOUT, CLOSE)?;
    assert!(about.contains(r#""host":"Pxl""#) && about.contains(r#""password":true"#));
    // Pages of others may not connect.
    let socket = "Connection: Upgrade\r\nUpgrade: websocket\r\nSec-WebSocket-Version: 13\r\n\
                  Sec-WebSocket-Key: dGhlIHNhbXBsZSBub25jZQ==\r\nOrigin: https://elsewhere\r\n";
    assert!(ask(wire::PATH, socket)?.starts_with("HTTP/1.1 403"));
    Ok(())
}
