//! veron's way into the headset and out again. The compositor and its
//! apps run with or without one: SteamVR, the headset and the link to it
//! come and go, and only the picture and the hands go with them.
//!
//! Connecting takes SteamVR up to seconds, and letting go waits for the
//! thread that draws the eyes, so both happen on a thread of their own and
//! never hold the apps up.
use super::{Library, Refusal, Session, free, passthrough::Passthrough, scene::SceneApp};
use crate::{
    input::{Actions, Controllers, Sample},
    pace::Beat,
    registry::Matrix,
    scene::{
        Scene,
        cast::Audience,
        presenter::{Event, Presenter},
    },
    vulkan::Gpu,
};
use anyhow::Result;
use std::{
    sync::Arc,
    thread::JoinHandle,
    time::{Duration, Instant},
};

/// How often, and for how long, veron tries.
#[derive(Clone, Copy)]
pub struct Pace {
    /// Between looks for SteamVR, and between tries.
    pub retry: Duration,
    /// Unasked, it goes in only once SteamVR has been up this long: a game
    /// that SteamVR was started for has shown itself by then.
    pub settle: Duration,
    /// How long being asked holds, while SteamVR is still starting.
    pub patience: Duration,
}
impl Default for Pace {
    fn default() -> Self {
        Self {
            retry: Duration::from_secs(2),
            settle: Duration::from_secs(8),
            patience: Duration::from_secs(90),
        }
    }
}
/// What veron wants while it is out.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Wish {
    /// To be asked first.
    Stay,
    /// In, whoever has the scene: the user asked for it, before this time.
    Asked(Instant),
    /// Back in when SteamVR next starts, unless a game gets there first.
    /// Not into the server it was sent out of, whose scene belongs to a
    /// game now, or whose user has closed veron there. `up` is the server
    /// that is waited on, and since when it has been seen.
    Return {
        not: Option<u32>,
        up: Option<(u32, Instant)>,
    },
}
impl Wish {
    const RETURN: Self = Self::Return {
        not: None,
        up: None,
    };
}
/// The eyes and hands. The presenter borrows the session's function tables,
/// so it is declared, and its thread joined, before the session ends; the
/// passthrough is turned off through them too.
struct Attached {
    presenter: Presenter,
    passthrough: Passthrough,
    session: Session,
    server: Option<u32>,
    since: Instant,
}
enum State {
    Out,
    Coming(JoinHandle<Result<Connection, Refusal>>),
    In(Box<Attached>),
    Going(JoinHandle<()>),
}
/// Where veron stands with the headset, for whoever asked.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Standing {
    In,
    /// Trying, or waiting to; with what is in the way, once known.
    Coming(Option<String>),
    Out(String),
}
pub struct Headset {
    library: Library,
    gpu: Arc<Gpu>,
    pace: Pace,
    state: State,
    wish: Wish,
    looked: Option<Instant>,
    refused: Option<Refusal>,
    /// Empty but while `In`: they read through the session's tables too.
    pub controllers: Controllers,
}
type Connection = (Box<Attached>, Actions);
fn attach(library: Library, gpu: Arc<Gpu>, asked: bool) -> Result<Connection, Refusal> {
    if !asked && !free(library)? {
        return Err(Refusal::Occupied);
    }
    let server = (library.server)();
    let session = Session::new(library)?;
    let actions = session.actions()?;
    gpu.suits(&session)
        .map_err(|e| Refusal::Never(format!("{e:#}")))?;
    let presenter = SceneApp::new(&session)
        .and_then(|vr| Presenter::start(vr, gpu, actions.aims()))
        .map_err(|e| Refusal::Later(format!("{e:#}")))?;
    let passthrough = Passthrough::new(&session);
    let attached = Attached {
        presenter,
        passthrough,
        session,
        server,
        since: Instant::now(),
    };
    Ok((Box::new(attached), actions))
}
fn join<T>(thread: JoinHandle<T>) -> Option<T> {
    thread
        .join()
        .map_err(|_| eprintln!("a headset thread panicked"))
        .ok()
}
impl Headset {
    /// Out, and going in once SteamVR is there and its scene is free.
    pub fn new(library: Library, gpu: Arc<Gpu>, pace: Pace) -> Self {
        Self {
            library,
            gpu,
            pace,
            state: State::Out,
            wish: Wish::RETURN,
            looked: None,
            refused: None,
            controllers: Controllers::default(),
        }
    }
    fn attached(&self) -> Option<&Attached> {
        match &self.state {
            State::In(a) => Some(a),
            _ => None,
        }
    }
    pub fn head(&self) -> Option<Matrix> {
        self.attached()?.session.head()
    }
    /// How raw tracking stands in the room now. Recentering SteamVR changes it.
    pub fn floor(&self) -> Option<Matrix> {
        self.attached()?.session.floor()
    }
    /// Show the real world where the scene has its color, or stop. Whether
    /// the headset can.
    pub fn passthrough(&mut self, on: bool) -> bool {
        match &mut self.state {
            State::In(a) => a.passthrough.show(on),
            _ => false,
        }
    }
    /// The user wants veron in the headset now.
    pub fn ask(&mut self) {
        if self.attached().is_none() {
            self.wish = Wish::Asked(Instant::now() + self.pace.patience);
            (self.looked, self.refused) = (None, None)
        }
    }
    pub fn standing(&self) -> Standing {
        let why = self.refused.as_ref().map(Refusal::to_string);
        match (&self.state, self.wish) {
            (State::In(_), _) => Standing::In,
            (State::Out | State::Going(_), Wish::Stay | Wish::Return { not: Some(_), .. }) => {
                Standing::Out(why.unwrap_or_else(|| "SteamVR closed veron's view".into()))
            }
            _ => Standing::Coming(why),
        }
    }
    /// Draw this from now on.
    pub fn show(&self, scene: Arc<Scene>) {
        if let Some(a) = self.attached() {
            a.presenter.show(scene)
        }
    }
    /// The headset's clock, while in.
    pub fn beat(&self) -> Option<Beat> {
        self.attached()?.presenter.beat()
    }
    /// Show the whole view to these from now on, while in.
    pub fn cast(&self, to: &Audience) {
        if let Some(a) = self.attached() {
            a.presenter.cast(to)
        }
    }
    /// Photograph the scene. Whether anyone is there to do it.
    pub fn shoot(&self, scene: Arc<Scene>, corners: [[f32; 3]; 4]) -> bool {
        let Some(a) = self.attached() else {
            return false;
        };
        a.presenter.shoot(scene, corners);
        true
    }
    /// A screenshot, once it is ready.
    pub fn developed(&mut self) -> Option<Result<crate::capture::Image>> {
        match self.attached()?.presenter.event()? {
            Event::Shot(image) => Some(image),
            Event::Ended(e) => {
                self.lost(&e);
                None
            }
        }
    }
    /// One frame: go in or out as the moment asks, and read the hands while
    /// in.
    pub fn poll(&mut self, game: bool) -> Option<Sample> {
        self.settle();
        let State::In(a) = &self.state else {
            self.look();
            return None;
        };
        if a.session.told_to_quit() {
            eprintln!("SteamVR asked veron to leave the headset");
            let not = a.server;
            self.leave(Wish::Return { not, up: None });
            return None;
        }
        match self.controllers.poll(game)? {
            Ok(sample) => Some(sample),
            Err(e) => {
                self.lost(&e);
                None
            }
        }
    }
    /// Take in what a thread has finished.
    fn settle(&mut self) {
        let done = match &self.state {
            State::Coming(thread) => thread.is_finished(),
            State::Going(thread) => thread.is_finished(),
            _ => false,
        };
        if !done {
            return;
        }
        match std::mem::replace(&mut self.state, State::Out) {
            State::Coming(thread) => match join(thread) {
                Some(Ok((a, actions))) => {
                    eprintln!("in the headset");
                    self.controllers.set(Some(actions));
                    (self.state, self.refused) = (State::In(a), None)
                }
                Some(Err(why)) => self.refuse(why),
                None => self.refuse(Refusal::Never("veron failed to connect".into())),
            },
            State::Going(thread) => {
                join(thread);
                eprintln!("out of the headset, apps keep running")
            }
            state => self.state = state,
        }
    }
    fn refuse(&mut self, why: Refusal) {
        if self.refused.as_ref() != Some(&why) {
            eprintln!("not in the headset: {why}")
        }
        match (&why, self.wish) {
            (Refusal::Never(_), _) => self.wish = Wish::Stay,
            // The game that has the scene keeps it.
            (Refusal::Occupied, Wish::Return { up, .. }) => {
                self.wish = Wish::Return {
                    not: up.map(|(server, _)| server),
                    up: None,
                }
            }
            _ => {}
        }
        self.refused = Some(why)
    }
    /// Try to go in, if it is time to.
    fn look(&mut self) {
        let now = Instant::now();
        if !matches!(self.state, State::Out)
            || self.wish == Wish::Stay
            || (self.looked).is_some_and(|at| now - at < self.pace.retry)
        {
            return;
        }
        self.looked = Some(now);
        let server = (self.library.server)();
        let asked = match &mut self.wish {
            Wish::Asked(until) if now < *until => true,
            Wish::Asked(_) => {
                self.wish = Wish::RETURN;
                return;
            }
            Wish::Return { not, up } => {
                let Some(server) = server.filter(|s| Some(*s) != *not) else {
                    // The one it was sent out of is gone.
                    if server.is_none() {
                        *not = None
                    }
                    *up = None;
                    return;
                };
                let since = match up {
                    Some((known, since)) if *known == server => *since,
                    _ => now,
                };
                *up = Some((server, since));
                if now - since < self.pace.settle {
                    return;
                }
                false
            }
            Wish::Stay => return,
        };
        if server.is_none() {
            return self.refuse(Refusal::Absent);
        }
        let (library, gpu) = (self.library, self.gpu.clone());
        self.state = State::Coming(std::thread::spawn(move || attach(library, gpu, asked)))
    }
    /// The connection broke. A SteamVR that is still up may take veron back,
    /// but not one that dropped it as soon as it was in.
    fn lost(&mut self, why: &anyhow::Error) {
        eprintln!("lost the headset: {why:#}");
        let Some(a) = self.attached() else { return };
        let brief = a.since.elapsed() < self.pace.settle;
        let not = a.server.filter(|_| brief);
        self.refused = Some(Refusal::Later(format!("{why:#}")));
        self.leave(Wish::Return { not, up: None })
    }
    fn leave(&mut self, wish: Wish) {
        self.wish = wish;
        self.looked = None;
        self.controllers.set(None);
        if let State::In(a) = std::mem::replace(&mut self.state, State::Out) {
            self.state = State::Going(std::thread::spawn(move || drop(a)))
        }
    }
}
impl Drop for Headset {
    fn drop(&mut self) {
        // Out of SteamVR in good order before the process ends.
        self.controllers.set(None);
        match std::mem::replace(&mut self.state, State::Out) {
            State::Coming(thread) => drop(join(thread)),
            State::Going(thread) => drop(join(thread)),
            State::In(a) => drop(a),
            State::Out => {}
        }
    }
}
