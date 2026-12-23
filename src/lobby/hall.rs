//! Who is in a lobby and what it shows. The compositor's thread, the encoders
//! and every guest's connection share one, and none holds it for long.
use super::wire::{self, Body, Caption, HOST, Kind, Member, Refusal, Room, ToGuest};
use crate::{
    avatar::{self, Avatar, Look, folder::LARGEST},
    environment::World,
};
use std::{
    collections::{HashMap, HashSet},
    sync::{
        Arc, Mutex, MutexGuard, PoisonError,
        atomic::{AtomicBool, AtomicUsize, Ordering},
    },
    time::Instant,
};
use tokio::sync::{broadcast, watch};

/// The host and everyone else.
pub const MOST: usize = 12;
/// A guest who falls this many messages behind skips to the next picture that
/// stands on its own. Pictures and sounds together, it is about two seconds.
const BACKLOG: usize = 256;

/// A message with pictures or sound, for every guest alike.
#[derive(Clone)]
pub struct Media {
    /// Nothing that came before it is needed to show it.
    pub fresh: bool,
    /// Follows from the picture before it.
    pub picture: bool,
    /// When it was shown or heard, on the host's clock.
    pub stamp: u64,
    pub bytes: bytes::Bytes,
}
/// What someone says, as sound for everyone else or in writing.
#[derive(Clone)]
pub enum Talk {
    /// Whose it is, and the message as guests get it.
    Voice(u16, bytes::Bytes),
    Caption(Caption),
}
/// Who falls this many of these behind misses some. It is a few seconds.
const SPOKEN: usize = 512;
struct State {
    room: Room,
    members: Vec<Member>,
    bodies: Vec<(u16, Body)>,
    next: u16,
    /// Which film is on. One that is over may still have a picture on its way.
    film: u64,
    /// Why guests see or hear nothing, if something is wrong.
    trouble: Option<String>,
    /// How the pictures are encoded, for whoever comes now.
    config: Option<Media>,
    /// The files of avatars that are worn or were sent, by their sums.
    wardrobe: HashMap<String, bytes::Bytes>,
    /// Those the host has sent, which stay, and who has yet to be told.
    lent: HashSet<String>,
    gifts: Vec<(u16, Look)>,
}
/// The most that everyone's avatars take, all in all.
const HOLDS: usize = 512 << 20;
pub struct Hall {
    state: Mutex<State>,
    password: String,
    /// Told whenever `room`, `members` or `gifts` is another.
    changed: watch::Sender<()>,
    media: broadcast::Sender<Media>,
    talk: broadcast::Sender<Talk>,
    guests: AtomicUsize,
    closed: AtomicBool,
    /// Someone needs a picture that stands on its own.
    whole: AtomicBool,
    epoch: Instant,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Wants {
    HasIt,
    Wanted,
    Unknown,
}
impl State {
    fn worn(&self, sum: &str) -> bool {
        (self.members.iter()).any(|p| p.look.parts.values().any(|s| s == sum))
    }
    /// Have all files of an avatar that is here.
    fn keep(&mut self, avatar: &Avatar) {
        for (name, sum) in &*avatar.parts {
            if let (false, Ok(bytes)) = (self.wardrobe.contains_key(sum), avatar.get(name)) {
                self.wardrobe.insert(sum.clone(), bytes);
            }
        }
    }
    /// Whether they have walked away from their seat.
    fn left(&self, id: u16) -> bool {
        self.bodies.iter().any(|b| b.0 == id && b.1.left)
    }
    /// The seats that anyone but this one has.
    fn taken(&self, but: Option<u16>) -> Vec<usize> {
        let others = self.members.iter().filter(|p| Some(p.id) != but);
        others
            .filter(|p| !self.left(p.id))
            .map(|p| p.seat)
            .collect()
    }
    /// They have a seat again, whichever they had.
    fn back(&mut self, id: u16) {
        if let Some(body) = self.bodies.iter_mut().find(|b| b.0 == id) {
            body.1.left = false
        }
    }
    /// Whoever sits where this one does now moves over.
    fn make_room(&mut self, for_whom: usize) {
        let Member { id, seat, .. } = self.members[for_whom];
        for i in 0..self.members.len() {
            let Member {
                id: other,
                seat: theirs,
                ..
            } = self.members[i];
            if other != id && theirs == seat && !self.left(other) {
                self.move_over(i, seat)
            }
        }
    }
    /// Find them another seat, as near to this one as there is.
    fn move_over(&mut self, i: usize, near: usize) {
        let taken = self.taken(Some(self.members[i].id));
        self.members[i].seat = free(self.room.world, &taken, near)
    }
    /// What nobody wears any more is gone, unless it was sent to someone.
    fn tidy(&mut self) {
        let mut wardrobe = std::mem::take(&mut self.wardrobe);
        wardrobe.retain(|sum, _| self.lent.contains(sum) || self.worn(sum));
        self.wardrobe = wardrobe
    }
}
/// A seat nobody has, as near to `wanted` as there is.
fn free(world: Option<World>, taken: &[usize], wanted: usize) -> usize {
    let Some(world) = world else { return wanted };
    let seats = &world.plan().seats;
    let place = |seat: usize| {
        let m = world.seat_frame(seat);
        [m[0][3], m[1][3], m[2][3]]
    };
    let to = place(wanted.min(seats.len() - 1));
    let far = |seat: usize| {
        let at = place(seat);
        (0..3).map(|i| (at[i] - to[i]).powi(2)).sum::<f32>()
    };
    (0..seats.len())
        .filter(|seat| !taken.contains(seat))
        .min_by(|a, b| far(*a).total_cmp(&far(*b)))
        // More people than seats share the last.
        .unwrap_or(seats.len() - 1)
}
impl Hall {
    pub fn new(name: &str, password: &str, room: Room, seat: usize) -> Arc<Self> {
        let host = Member {
            id: HOST,
            name: wire::name(name),
            seat,
            muted: false,
            look: Look::default(),
            item: None,
        };
        Arc::new(Self {
            state: Mutex::new(State {
                room,
                members: vec![host],
                bodies: vec![],
                next: HOST + 1,
                film: 0,
                trouble: None,
                config: None,
                wardrobe: HashMap::new(),
                lent: HashSet::new(),
                gifts: vec![],
            }),
            password: password.into(),
            changed: watch::channel(()).0,
            media: broadcast::channel(BACKLOG).0,
            talk: broadcast::channel(SPOKEN).0,
            guests: AtomicUsize::new(0),
            closed: AtomicBool::new(false),
            whole: AtomicBool::new(false),
            epoch: Instant::now(),
        })
    }
    fn state(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }
    /// The host's clock, which pictures and sound are stamped with.
    pub fn stamp(&self) -> u64 {
        self.epoch.elapsed().as_micros() as u64
    }
    /// It is over, for everyone in it.
    pub fn close(&self) {
        self.closed.store(true, Ordering::Release);
        self.changed.send_replace(());
    }
    pub fn closed(&self) -> bool {
        self.closed.load(Ordering::Acquire)
    }
    pub fn locked(&self) -> bool {
        !self.password.is_empty()
    }
    /// Whether anyone is there to show anything to.
    pub fn watched(&self) -> bool {
        self.guests.load(Ordering::Relaxed) > 0
    }
    pub fn host(&self) -> String {
        self.state().members[0].name.clone()
    }
    pub fn members(&self) -> Vec<Member> {
        self.state().members.clone()
    }
    /// What everyone is told when any of it changes.
    pub fn lobby(&self) -> ToGuest {
        let state = self.state();
        ToGuest::Lobby {
            room: state.room,
            members: state.members.clone(),
        }
    }
    pub fn changes(&self) -> watch::Receiver<()> {
        self.changed.subscribe()
    }
    /// The host has the room like this, and sits here.
    pub fn arrange(&self, room: Room, seat: usize) {
        let mut state = self.state();
        if state.room == room && state.members[0].seat == seat {
            return;
        }
        let moved = state.room.world != room.world;
        state.room = room;
        state.members[0].seat = seat;
        state.back(HOST);
        if moved {
            // Everyone finds a seat in another room.
            let mut taken = vec![seat];
            let near = room.world.map(|w| w.plan().home);
            for i in 1..state.members.len() {
                let Member { id, seat, .. } = state.members[i];
                let theirs = free(room.world, &taken, near.unwrap_or(seat));
                state.members[i].seat = theirs;
                state.members[i].item = None;
                state.back(id);
                taken.push(theirs)
            }
        } else {
            state.make_room(0)
        }
        drop(state);
        self.changed.send_replace(());
    }
    pub fn join(&self, name: &str, password: &str) -> Result<u16, Refusal> {
        if !same(password.as_bytes(), self.password.as_bytes()) {
            return Err(Refusal::Password);
        }
        let mut state = self.state();
        if state.members.len() >= MOST {
            return Err(Refusal::Full);
        }
        let id = state.next;
        state.next = state.next.checked_add(1).unwrap_or(HOST + 1);
        let world = state.room.world;
        let seat = free(
            world,
            &state.taken(None),
            world.map_or(0, |w| w.plan().home),
        );
        let name = wire::name(name);
        state.members.push(Member {
            id,
            name,
            seat,
            muted: false,
            look: Look::default(),
            item: None,
        });
        self.guests.fetch_add(1, Ordering::Relaxed);
        drop(state);
        self.changed.send_replace(());
        Ok(id)
    }
    pub fn leave(&self, id: u16) {
        let mut state = self.state();
        state.members.retain(|p| p.id != id);
        state.bodies.retain(|b| b.0 != id);
        state.gifts.retain(|g| g.0 != id);
        state.tidy();
        self.guests.fetch_sub(1, Ordering::Relaxed);
        drop(state);
        self.changed.send_replace(());
    }
    /// They take a seat, if it is there and nobody has it.
    pub fn sit(&self, id: u16, seat: usize) {
        let mut state = self.state();
        let Some(world) = state.room.world else {
            return;
        };
        if state.taken(None).contains(&seat) || seat >= world.plan().seats.len() {
            return;
        }
        if let Some(member) = state.members.iter_mut().find(|p| p.id == id) {
            member.seat = seat
        }
        state.back(id);
        drop(state);
        self.changed.send_replace(());
    }
    pub fn mute(&self, id: u16, muted: bool) {
        let mut state = self.state();
        let Some(member) = state.members.iter_mut().find(|p| p.id == id) else {
            return;
        };
        if std::mem::replace(&mut member.muted, muted) != muted {
            drop(state);
            self.changed.send_replace(());
        }
    }
    /// They have this on of what the room has, or nothing.
    pub fn hold(&self, id: u16, item: Option<usize>) {
        let mut state = self.state();
        let items = state.room.world.map_or(0, |w| w.items().len());
        let item = item.filter(|&i| i < items);
        let Some(member) = state.members.iter_mut().find(|p| p.id == id) else {
            return;
        };
        if std::mem::replace(&mut member.item, item) != item {
            drop(state);
            self.changed.send_replace(());
        }
    }
    /// They look like this from now on.
    pub fn dress(&self, id: u16, look: Look) {
        let mut state = self.state();
        let Some(member) = state.members.iter_mut().find(|p| p.id == id) else {
            return;
        };
        if member.look == look || !look.sound() {
            return;
        }
        member.look = look;
        state.tidy();
        drop(state);
        self.changed.send_replace(());
    }
    /// The host's own avatar, whose files are here already.
    pub fn show_off(&self, avatar: &Avatar, look: Look) {
        self.dress(HOST, look);
        self.state().keep(avatar)
    }
    /// The host sends one of theirs to a guest.
    pub fn give(&self, id: u16, avatar: &Avatar, look: Look) {
        let mut state = self.state();
        if !state.members.iter().any(|p| p.id == id) {
            return;
        }
        state.lent.extend(avatar.parts.values().cloned());
        state.keep(avatar);
        state.gifts.push((id, look));
        drop(state);
        self.changed.send_replace(());
    }
    /// What they have been sent since they were last told.
    pub fn gifts(&self, id: u16) -> Vec<Look> {
        let mut state = self.state();
        let (theirs, others) = std::mem::take(&mut state.gifts)
            .into_iter()
            .partition(|g| g.0 == id);
        state.gifts = others;
        let theirs: Vec<(u16, Look)> = theirs;
        theirs.into_iter().map(|g| g.1).collect()
    }
    /// Whether a file with this sum is worn by anyone and yet to come.
    pub fn wants(&self, sum: &str) -> Wants {
        let state = self.state();
        if state.wardrobe.contains_key(sum) {
            Wants::HasIt
        } else if state.worn(sum) {
            Wants::Wanted
        } else {
            Wants::Unknown
        }
    }
    /// Take a file that somebody wears. Whether it was what it should be.
    pub fn hang(&self, sum: &str, bytes: bytes::Bytes) -> bool {
        if bytes.len() as u64 > LARGEST || avatar::sum(&bytes) != sum {
            return false;
        }
        let mut state = self.state();
        let held: usize = state.wardrobe.values().map(|b| b.len()).sum();
        let fits = state.worn(sum) && held + bytes.len() <= HOLDS;
        if fits {
            state.wardrobe.insert(sum.into(), bytes);
        }
        fits
    }
    pub fn worn(&self, sum: &str) -> Option<bytes::Bytes> {
        self.state().wardrobe.get(sum).cloned()
    }
    /// They say this, a `Said`.
    pub fn say(&self, id: u16, said: &[u8]) {
        if wire::Said::read(said).is_some_and(|said| said.opus.len() <= wire::VOICE) {
            let message = wire::voice(id, said).into();
            let _ = self.talk.send(Talk::Voice(id, message));
        }
    }
    pub fn caption(&self, caption: Caption) {
        let _ = self.talk.send(Talk::Caption(caption));
    }
    pub fn talk(&self) -> broadcast::Receiver<Talk> {
        self.talk.subscribe()
    }
    /// They are here now. A seat that someone comes back to may have been taken
    /// in the meantime: the host has it all the same, and a guest finds another.
    pub fn stand(&self, id: u16, body: Body) {
        let mut state = self.state();
        let back = state.left(id) && !body.left;
        match state.bodies.iter_mut().find(|b| b.0 == id) {
            Some(known) => known.1 = body,
            None => state.bodies.push((id, body)),
        }
        let Some(i) = state.members.iter().position(|p| p.id == id) else {
            return;
        };
        let seat = state.members[i].seat;
        if !back || !state.taken(Some(id)).contains(&seat) {
            return;
        }
        if id == HOST {
            state.make_room(i)
        } else {
            state.move_over(i, seat)
        }
        drop(state);
        self.changed.send_replace(());
    }
    /// Where everyone but this one is.
    pub fn others(&self, id: u16) -> Vec<(u16, Body)> {
        let state = self.state();
        state.bodies.iter().filter(|b| b.0 != id).copied().collect()
    }
    /// The same, as one message.
    pub fn bodies(&self, id: u16) -> Vec<u8> {
        let mut out = vec![Kind::Bodies as u8];
        for (id, body) in self.others(id) {
            out.extend(id.to_le_bytes());
            body.write(&mut out)
        }
        out
    }
    /// How the pictures are encoded, if there are any yet, and all that comes
    /// from now on. The first to show is one that stands on its own, which is
    /// asked for.
    pub fn watch(&self) -> (Option<Media>, broadcast::Receiver<Media>) {
        let state = self.state();
        let media = self.media.subscribe();
        self.ask();
        (state.config.clone(), media)
    }
    /// Someone cannot show the next picture unless it stands on its own.
    pub fn ask(&self) {
        self.whole.store(true, Ordering::Release)
    }
    /// Whether the next picture has to, for the one who sees to it.
    pub fn asked(&self) -> bool {
        self.whole.swap(false, Ordering::AcqRel)
    }
    /// Another film begins. Only what comes with its number is shown.
    pub fn film(&self) -> u64 {
        let mut state = self.state();
        state.film += 1;
        state.config = None;
        state.trouble = None;
        state.film
    }
    pub fn fail(&self, why: String) {
        eprintln!("lobby: {why}");
        self.state().trouble = Some(why)
    }
    pub fn trouble(&self) -> Option<String> {
        self.state().trouble.clone()
    }
    pub fn configure(&self, film: u64, size: [u32; 2], config: &[u8]) {
        let mut bytes = vec![Kind::Config as u8];
        bytes.extend(size.into_iter().flat_map(|v| (v as u16).to_le_bytes()));
        bytes.extend(config);
        let config = Media {
            fresh: true,
            picture: false,
            stamp: 0,
            bytes: bytes.into(),
        };
        let mut state = self.state();
        if film != state.film {
            return;
        }
        state.config = Some(config.clone());
        let _ = self.media.send(config);
    }
    pub fn show(&self, film: u64, key: bool, stamp: u64, data: &[u8]) {
        let media = Media {
            fresh: key,
            picture: true,
            stamp,
            bytes: wire::picture(key, stamp, data).into(),
        };
        let state = self.state();
        if film == state.film {
            let _ = self.media.send(media);
        }
    }
    pub fn sound(&self, stamp: u64, data: &[u8]) {
        let _ = self.media.send(Media {
            fresh: true,
            picture: false,
            stamp,
            bytes: wire::sound(stamp, data).into(),
        });
    }
}
/// Whether two are the same, in a time that does not say where they differ.
fn same(a: &[u8], b: &[u8]) -> bool {
    a.len() == b.len() && a.iter().zip(b).fold(0, |all, (a, b)| all | (a ^ b)) == 0
}
#[cfg(test)]
pub mod tests {
    use super::*;
    use crate::environment::Environment;
    pub fn room(world: Option<World>) -> Room {
        Room {
            world,
            environment: Environment::Black,
            time: 1.,
            lights: false,
            glow: true,
            curve: false,
            size: 0,
            plays: false,
        }
    }
    #[test]
    fn everyone_has_a_seat_of_their_own() {
        let home = World::Cinema.plan().home;
        let hall = Hall::new("Pxl", "", room(Some(World::Cinema)), home);
        let ids: Vec<_> = (0..4).map(|_| hall.join("a", "").unwrap()).collect();
        let seats = |hall: &Hall| hall.members().iter().map(|p| p.seat).collect::<Vec<_>>();
        let apart = |seats: &[usize]| {
            let mut seats = seats.to_vec();
            seats.sort();
            seats.windows(2).all(|v| v[0] != v[1])
        };
        assert!(apart(&seats(&hall)), "{:?}", seats(&hall));
        // A seat someone has is not taken, nor one that is not there.
        let before = seats(&hall);
        hall.sit(ids[0], before[2]);
        hall.sit(ids[0], 999);
        assert_eq!(seats(&hall), before);
        // The host takes theirs all the same, and they move over.
        hall.arrange(room(Some(World::Cinema)), before[1]);
        assert_eq!(seats(&hall)[0], before[1]);
        assert!(apart(&seats(&hall)));
        // One that someone has walked away from is there for others, and for
        // them only until then.
        let [first, second] = [ids[0], ids[1]];
        let gone = |left| Body {
            stands: left,
            left,
            ..Default::default()
        };
        let theirs = seats(&hall)[2];
        hall.stand(second, gone(true));
        hall.sit(first, theirs);
        assert_eq!(seats(&hall)[1..3], [theirs; 2]);
        hall.stand(second, gone(false));
        assert_eq!(seats(&hall)[1], theirs);
        assert!(apart(&seats(&hall)));
        // The host has theirs back whoever sits there.
        let own = seats(&hall)[0];
        hall.stand(HOST, gone(true));
        hall.sit(first, own);
        assert_eq!(seats(&hall)[1], own);
        hall.stand(HOST, gone(false));
        assert_eq!(seats(&hall)[0], own);
        assert!(apart(&seats(&hall)));
        // Another room has other seats.
        let other = World::Penthouse;
        hall.arrange(room(Some(other)), other.plan().home);
        let there = seats(&hall);
        assert!(there.iter().all(|s| *s < other.plan().seats.len()));
        hall.leave(ids[1]);
        assert_eq!(hall.members().len(), 4)
    }
    #[test]
    fn the_password_is_asked_and_the_room_fills() {
        let hall = Hall::new("Pxl", "paws", room(None), 0);
        assert_eq!(hall.join("a", ""), Err(Refusal::Password));
        assert_eq!(hall.join("a", "pawz"), Err(Refusal::Password));
        assert!(!hall.watched());
        for _ in 1..MOST {
            hall.join("a", "paws").unwrap();
        }
        assert!(hall.watched());
        assert_eq!(hall.join("a", "paws"), Err(Refusal::Full))
    }
    #[test]
    fn what_is_said_goes_to_everyone() {
        let hall = Hall::new("Pxl", "", room(None), 0);
        let id = hall.join("a", "").unwrap();
        let mut talk = hall.talk();
        hall.say(id, &[7; 40]);
        // What cannot be 20 ms of a voice is not passed on.
        hall.say(id, &[]);
        hall.say(id, &[7; 2]);
        hall.say(id, &[7; wire::VOICE + 3]);
        let text = "Hello".to_string();
        hall.caption(Caption { id, text });
        let Ok(Talk::Voice(from, bytes)) = talk.try_recv() else {
            panic!("no voice")
        };
        let Some((Kind::Voice, rest)) = Kind::of(&bytes) else {
            panic!("another kind")
        };
        assert_eq!((from, wire::spoken(rest)), (id, Some((id, &[7; 40][..]))));
        assert!(matches!(talk.try_recv(), Ok(Talk::Caption(c)) if c.text == "Hello"));
        assert!(talk.try_recv().is_err());
        hall.mute(id, true);
        hall.mute(99, true);
        assert_eq!(hall.members().iter().filter(|p| p.muted).count(), 1);
        // Nobody has what is not in the room.
        let held = |hall: &Hall| hall.members().iter().filter(|p| p.item.is_some()).count();
        hall.hold(id, Some(0));
        assert_eq!(held(&hall), 0);
        hall.arrange(room(Some(World::WavePool)), 0);
        hall.hold(id, Some(9));
        assert_eq!(held(&hall), 0);
        hall.hold(id, Some(0));
        assert_eq!(held(&hall), 1);
        hall.arrange(room(Some(World::Cinema)), 0);
        assert_eq!(held(&hall), 0)
    }
    #[test]
    fn only_what_someone_wears_is_kept_and_only_as_long() {
        let hall = Hall::new("Pxl", "", room(None), 0);
        let id = hall.join("a", "").unwrap();
        let body = bytes::Bytes::from_static(b"a body");
        let sum = avatar::sum(&body);
        assert_eq!(hall.wants(&sum), Wants::Unknown);
        assert!(!hall.hang(&sum, body.clone()));
        let parts = Arc::new([("body.glb".to_string(), sum.clone())].into());
        let look = |worn: &str| Look {
            parts: Arc::clone(&parts),
            worn: vec![worn.into()],
            expression: None,
        };
        // What could not be a wardrobe's is not worn.
        hall.dress(id, look("../hat"));
        assert_eq!(hall.wants(&sum), Wants::Unknown);
        hall.dress(id, look("hat"));
        assert_eq!(hall.wants(&sum), Wants::Wanted);
        assert!(!hall.hang(&sum, bytes::Bytes::from_static(b"another")));
        assert!(hall.hang(&sum, body.clone()));
        assert_eq!(
            (hall.wants(&sum), hall.worn(&sum)),
            (Wants::HasIt, Some(body))
        );
        hall.leave(id);
        assert_eq!(hall.worn(&sum), None)
    }
    #[test]
    fn what_the_host_sends_reaches_who_it_is_for_and_stays() {
        let hall = Hall::new("Pxl", "", room(None), 0);
        let ids = [(); 2].map(|_| hall.join("a", "").unwrap());
        let avatar = avatar::tests::fox();
        let look = Look {
            parts: avatar.parts.clone(),
            ..Look::default()
        };
        let mut changes = hall.changes();
        changes.mark_unchanged();
        hall.give(99, &avatar, look.clone());
        assert!(!changes.has_changed().unwrap());
        hall.give(ids[0], &avatar, look.clone());
        assert!(changes.has_changed().unwrap());
        assert!(hall.gifts(ids[1]).is_empty());
        assert_eq!(hall.gifts(ids[0]), [look]);
        assert!(hall.gifts(ids[0]).is_empty());
        // Nobody wears it yet, and it is there for whoever comes to.
        hall.leave(ids[1]);
        assert!(avatar.parts.values().all(|sum| hall.worn(sum).is_some()))
    }
    #[test]
    fn who_comes_late_gets_a_whole_picture() {
        let hall = Hall::new("Pxl", "", room(None), 0);
        let film = hall.film();
        hall.configure(film, [2, 2], &[9]);
        hall.show(film, true, 1, &[1]);
        assert!(!hall.asked());
        let (config, mut next) = hall.watch();
        let last = |m: &Media| *m.bytes.last().unwrap();
        assert_eq!(last(&config.unwrap()), 9);
        // It is asked for once.
        assert!(hall.asked() && !hall.asked());
        hall.sound(7, &[5]);
        assert_eq!(last(&next.try_recv().unwrap()), 5);
        // The one before it has nothing more to show.
        hall.film();
        hall.show(film, true, 8, &[6]);
        assert!(hall.watch().0.is_none() && next.try_recv().is_err())
    }
}
