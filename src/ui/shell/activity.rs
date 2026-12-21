//! What the now bar only hints at. Selecting a thread, the people in a call or
//! what plays opens a larger version of the pill it is on, hovering right over
//! it in its place, with more of it: the thread's latest messages laid out as in T3 Code (`talk`),
//! everyone in the call, or the player at a size to look at. Its cross or a
//! press elsewhere puts the panel away, and so does the end of what it shows.
use super::{
    services::{Access, Player, Reading, Status},
    talk::{Page, Setter},
    *,
};
use crate::input::Glide;

/// How far in front of its pill it hovers, in pixels.
const FRONT: f32 = 110.;
/// It hangs at most this far below its pill's middle. A taller one goes up.
const HANG: f32 = 124.;
const PAD: f32 = 12.;
const RADIUS: f32 = 22.;
const HEADER: f32 = 36.;
/// The lane messages are set in, the room beside it, and how much of them is
/// in sight.
const LANE: f32 = 340.;
const MARGIN: f32 = 14.;
const VIEW: [f32; 2] = [90., 380.];
/// Below the messages of a thread that is working.
const WORKING: f32 = 34.;
const PEOPLE: f32 = 260.;
const PERSON: f32 = 34.;
const MOST: usize = 6;
const PLAYER: f32 = 320.;
const COVER: f32 = 84.;
/// The cross in its corner, and the round buttons at its foot.
const CROSS: f32 = 24.;
const BUTTON: f32 = 40.;

/// A part of the now bar that shows more when it is selected.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[cfg_attr(test, derive(serde::Serialize))]
pub enum Part {
    /// A thread, by its place in the list.
    Thread(usize),
    Call,
    Player(u32),
}
#[derive(Debug, Clone, PartialEq)]
enum Subject {
    Thread(String),
    Call,
    Player(u32),
}
impl Subject {
    /// The pill it is on.
    fn pill(&self) -> String {
        match self {
            Self::Thread(_) => now::THREADS.into(),
            Self::Call => now::CALL.into(),
            Self::Player(id) => now::player_key(*id),
        }
    }
}
/// The thread that is open.
struct Talk {
    title: String,
    status: Status,
    told: Option<Reading>,
    setter: Setter,
    page: Option<Arc<Page>>,
    /// How far up from its end it is scrolled.
    up: f32,
}
#[derive(Default)]
pub struct State {
    subject: Option<Subject>,
    talk: Option<Talk>,
    /// The thread the companion was last asked to read.
    read: Option<String>,
    /// What plays and who is in the call, as last seen, for the way out.
    player: Player,
    call: services::Call,
    /// Where its middle is, its pill's, in pixels right of and below the
    /// taskbar's middle.
    at: [Tween; 2],
    glide: Glide,
    last: f32,
}
impl State {
    /// Whether it stands in the place of this pill.
    pub fn over(&self, pill: &str) -> bool {
        self.subject.as_ref().is_some_and(|s| s.pill() == pill)
    }
    /// Whether a thread's messages are still being set.
    #[cfg(test)]
    pub fn setting(&self) -> bool {
        self.talk.as_ref().is_some_and(|t| t.setter.busy())
    }
    /// What the companion says of a thread.
    pub fn told(&mut self, reading: Reading) {
        let open = matches!(&self.subject, Some(Subject::Thread(id)) if *id == reading.id);
        let Some(talk) = self.talk.as_mut().filter(|_| open) else {
            return;
        };
        let same = (talk.told.as_ref()).is_some_and(|told| told.items == reading.items);
        if !same {
            talk.setter.begin(reading.items.clone(), LANE)
        }
        talk.told = Some(reading)
    }
    /// The stick: up shows what was said before.
    pub fn stick(&mut self, now: f32, v: f32) {
        let dt = (now - std::mem::replace(&mut self.last, now)).clamp(0., 0.1);
        if let Some(by) = self.glide.step(Some(0), v, dt)
            && let Some(talk) = &mut self.talk
        {
            // The glide counts down the page.
            talk.up = (talk.up - by).clamp(0., talk.over())
        }
    }
}
impl Talk {
    fn working(&self) -> Option<f64> {
        self.told.as_ref()?.since
    }
    /// How tall all of it is.
    fn length(&self) -> f32 {
        let page = self.page.as_ref().map_or(0., |p| p.height);
        page + if self.working().is_some() {
            WORKING
        } else {
            0.
        }
    }
    fn view(&self) -> f32 {
        (self.length() + MARGIN).clamp(VIEW[0], VIEW[1])
    }
    /// How much of it is out of sight.
    fn over(&self) -> f32 {
        (self.length() + MARGIN - self.view()).max(0.)
    }
    fn update(&mut self) {
        let Some(page) = self.setter.done() else {
            return;
        };
        // Read further up, it stays where it is read as more is said.
        if self.up > 0.
            && let Some(old) = &self.page
        {
            self.up += page.height - old.height
        }
        self.page = Some(page);
        self.up = self.up.clamp(0., self.over())
    }
}
/// Something on the now bar was selected.
pub fn press(s: &mut Shell, now: f32, part: Part) {
    let subject = match part {
        Part::Thread(i) => match s.now.threads.items.get(i) {
            Some(thread) => Subject::Thread(thread.id.clone()),
            None => return,
        },
        Part::Call => Subject::Call,
        Part::Player(id) => Subject::Player(id),
    };
    let open = s.open == Some(Panel::Activity);
    if open && s.activity.subject.as_ref() == Some(&subject) {
        return s.show(now, None);
    }
    if let Some(to) = s.now.place(&subject.pill()) {
        for (at, to) in s.activity.at.iter_mut().zip(to) {
            if open {
                at.set(now, to, QUICK, Ease::Out)
            } else {
                at.snap(to)
            }
        }
    }
    s.activity.talk = match (&subject, part) {
        (Subject::Thread(_), Part::Thread(i)) => {
            let thread = &s.now.threads.items[i];
            Some(Talk {
                title: thread.title.clone(),
                status: thread.status,
                told: None,
                setter: Setter::default(),
                page: None,
                up: 0.,
            })
        }
        _ => None,
    };
    s.activity.subject = Some(subject);
    s.show(now, Some(Panel::Activity))
}
/// Keep up with what it shows, and have the companion do so.
pub fn update(d: &mut Desktop) {
    follow(d);
    let state = &mut d.shell.activity;
    let read = match &state.subject {
        Some(Subject::Thread(id)) => Some(id),
        _ => None,
    };
    if state.read.as_ref() != read {
        state.read = read.cloned();
        let request = Request::Thread(state.read.clone());
        d.shell.send(request)
    }
}
fn follow(d: &mut Desktop) {
    let (now, s) = (d.now, &mut d.shell);
    let Some(subject) = s.activity.subject.clone() else {
        return;
    };
    if s.open != Some(Panel::Activity) {
        if s.progress(now, Panel::Activity) <= 0. {
            (s.activity.subject, s.activity.talk) = (None, None)
        }
        return;
    }
    let there = match &subject {
        Subject::Thread(id) => {
            if let Some(talk) = &mut s.activity.talk {
                // One that is no longer listed stays open as it was.
                if let Some(thread) = s.now.threads.items.iter().find(|t| t.id == *id) {
                    (talk.title, talk.status) = (thread.title.clone(), thread.status)
                }
                talk.update()
            }
            s.now.threads.state == Access::Live
        }
        Subject::Call => {
            let live = s.now.call.state == Access::Live;
            if live {
                s.activity.call = s.now.call.clone()
            }
            live
        }
        Subject::Player(id) => {
            let player = s.now.players.iter().find(|p| p.id == *id);
            if let Some(player) = player {
                s.activity.player = player.clone()
            }
            player.is_some()
        }
    };
    if !there {
        return s.show(now, None);
    }
    if let Some(to) = s.now.place(&subject.pill()) {
        for (at, to) in s.activity.at.iter_mut().zip(to) {
            at.set(now, to, QUICK, Ease::Out)
        }
    }
}
/// "3m 12s", as T3 Code counts it.
fn lasted(seconds: u64) -> String {
    let (h, m, s) = (seconds / 3600, seconds / 60 % 60, seconds % 60);
    let mut out = vec![];
    for (n, unit) in [(h, "h"), (m, "m"), (s, "s")] {
        if n > 0 || unit == "s" && (m > 0 || h == 0) {
            out.push(format!("{n}{unit}"))
        }
    }
    out.join(" ")
}
fn unix_time() -> f64 {
    let since = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH);
    since.map_or(0., |t| t.as_secs_f64())
}
fn glass(size: [f32; 2]) -> Canvas {
    let mut c = Canvas::new(size[0], size[1]);
    c.fill([0., 0., size[0], size[1]], RADIUS, GLASS);
    c
}
fn cross(c: &mut Canvas, width: f32) {
    let r = [width - CROSS - 6., 6., CROSS, CROSS];
    c.glyph(Glyph::Close, r, 16., Ink::Dim);
    c.hit(r, CROSS / 2., Btn::Decline)
}
/// Round buttons side by side in the middle, their top at `y`.
fn buttons(
    c: &mut Canvas,
    width: f32,
    y: f32,
    all: impl ExactSizeIterator<Item = ([f64; 4], Btn, Glyph, f32)>,
) {
    let step = BUTTON + 10.;
    let left = (width - step * all.len() as f32 + step - BUTTON) / 2.;
    for (i, (color, b, glyph, size)) in all.enumerate() {
        let r = [left + i as f32 * step, y, BUTTON, BUTTON];
        c.fill(r, BUTTON / 2., color);
        c.glyph(glyph, r, size, Ink::Bright);
        c.hit(r, BUTTON / 2., b)
    }
}
fn draw_talk(talk: &Talk) -> (Canvas, [f32; 2]) {
    let (width, view) = (LANE + 2. * MARGIN, talk.view());
    let size = [width, HEADER + view];
    let mut c = glass(size);
    let (label, glyph, color) = now::dress(talk.status);
    let ink = Ink::Color(color);
    c.line(
        [MARGIN, 3., width - 128. - CROSS, 30.],
        &*talk.title,
        13.,
        Ink::Bright,
    );
    let status = width - 100. - CROSS;
    c.glyph(glyph, [status, 3., 16., 30.], 16., ink);
    c.line([status + 21., 3., 72., 30.], label, 12., ink);
    c.fill([0., HEADER - 1., width, 1.], 0., HI);
    cross(&mut c, width);
    let sight = [0., HEADER, width, view - RADIUS / 2.];
    let Some(page) = &talk.page else {
        if talk.told.is_none() {
            c.label([0., HEADER, width, view], "Loading…", 13., Ink::Dim)
        }
        return (c, size);
    };
    // Its end stands at the bottom, and a short one at the top.
    let down = talk.over() - talk.up - MARGIN / 2.;
    let lane = [MARGIN, sight[1], LANE, sight[3]];
    c.page(lane, page, down);
    c.clip(Some(sight));
    for (r, path) in &page.pictures {
        let y = sight[1] + r[1] - down;
        if y < sight[1] + sight[3] && y + r[3] > sight[1] {
            c.art([MARGIN + r[0], y, r[2], r[3]], 8., path, 1.);
        }
    }
    if let Some(since) = talk.working() {
        let y = sight[1] + page.height - down;
        let text = format!(
            "Working for {}",
            lasted((unix_time() - since).max(0.) as u64)
        );
        c.line([MARGIN, y, LANE, 24.], text, 14., Ink::Dim)
    }
    c.clip(None);
    (c, size)
}
fn draw_call(call: &services::Call) -> (Canvas, [f32; 2]) {
    let (people, name) = (&call.people, &call.name);
    // Whoever talks is among those shown.
    let mut shown: Vec<_> = people.iter().collect();
    if shown.len() > MOST {
        shown.sort_by_key(|p| !p.speaking);
        shown.truncate(MOST - 1)
    }
    let more = people.len() - shown.len();
    let rows = shown.len() + usize::from(more > 0);
    let foot = HEADER + rows as f32 * PERSON + 8.;
    let size = [PEOPLE, foot + BUTTON + PAD];
    let mut c = glass(size);
    cross(&mut c, PEOPLE);
    let name = if name.is_empty() { "Call" } else { name };
    c.line(
        [PAD + 2., 5., PEOPLE - 2. * PAD - CROSS, 30.],
        name,
        13.,
        Ink::Bright,
    );
    for (i, person) in shown.into_iter().enumerate() {
        let y = HEADER + i as f32 * PERSON;
        let face = [PAD, y + 3., 28., 28.];
        now::face(&mut c, face, person);
        let ink = if person.muted { Ink::Dim } else { Ink::Bright };
        c.line(
            [PAD + 38., y, PEOPLE - 92., PERSON],
            &*person.name,
            13.,
            ink,
        );
        if person.muted {
            let at = [PEOPLE - PAD - 24., y, 24., PERSON];
            c.glyph(Glyph::MicOff, at, 17., Ink::Dim)
        }
    }
    if more > 0 {
        let y = HEADER + (rows - 1) as f32 * PERSON;
        let line = [PAD + 38., y, PEOPLE - 62., PERSON];
        c.line(line, format!("and {more} more"), 12., Ink::Dim)
    }
    let controls = now::call_controls(call).into_iter();
    buttons(
        &mut c,
        PEOPLE,
        foot,
        controls.map(|(color, action, glyph, size)| (color, Btn::Call(action), glyph, size)),
    );
    (c, size)
}
fn draw_player(p: &Player) -> (Canvas, [f32; 2]) {
    let along = now::played(p);
    let times = if along.is_some() { 30. } else { 0. };
    let size = [PLAYER, PAD + COVER + 8. + times + BUTTON + PAD];
    let mut c = glass(size);
    cross(&mut c, PLAYER);
    let cover = [PAD, PAD, COVER, COVER];
    if p.art.is_empty() || !c.art(cover, 12., &p.art, 1.) {
        c.fill(cover, 12., HI);
        let icon = 44.;
        let at = PAD + (COVER - icon) / 2.;
        c.icon([at, at, icon, icon], &p.icon, 1.)
    }
    let title = if p.title.is_empty() { &p.app } else { &p.title };
    let note = if p.artist.is_empty() {
        &p.app
    } else {
        &p.artist
    };
    let (x, y) = (PAD + COVER + 12., PAD + COVER / 2. - 22.);
    let wide = PLAYER - PAD - x;
    c.line([x, y, wide, 24.], &**title, 15., Ink::Bright);
    c.line([x, y + 24., wide, 20.], &**note, 12., Ink::Dim);
    let mut y = PAD + COVER + 8.;
    if let Some(along) = along {
        let wide = PLAYER - 2. * PAD;
        c.fill([PAD, y + 3., wide, 4.], 2., HI);
        c.fill([PAD, y + 3., wide * along, 4.], 2., WHITE);
        let (from, to) = (now::clock(p.position), now::clock(p.length));
        c.line([PAD, y + 10., 80., 16.], from, 11., Ink::Dim);
        c.tail([PLAYER - PAD - 80., y + 10., 80., 16.], to, 11., Ink::Dim);
        y += times
    }
    let mut controls = now::controls(p);
    if p.volume {
        controls.insert(0, (Glyph::Quieter, services::MediaAction::Quieter));
        controls.push((Glyph::Louder, services::MediaAction::Louder))
    }
    let controls = controls.into_iter();
    buttons(
        &mut c,
        PLAYER,
        y,
        controls.map(|(glyph, action)| (HI, Btn::Media(p.id, action), glyph, 24.)),
    );
    (c, size)
}
pub fn draw(d: &Desktop, a: f32) -> Spec {
    let s = &d.shell;
    let state = &s.activity;
    let (c, [_, h]) = match (&state.subject, &state.talk) {
        (_, Some(talk)) => draw_talk(talk),
        (Some(Subject::Player(_)), _) => draw_player(&state.player),
        _ => draw_call(&state.call),
    };
    let [x, down] = state.at.map(|at| at.value(d.now));
    let up = (h / 2. - HANG).max(0.);
    // It comes up out of its pill.
    let pose =
        Pose(taskbar::pose(d)).translate_local(x * UNIT, (up - down) * UNIT, FRONT * a * UNIT);
    c.finish(Panel::Activity.key(), pose, a)
}
#[cfg(test)]
pub mod tests {
    use super::*;
    use services::Status;
    fn at(r: &mut Registry, ms: u32) {
        super::super::update(r, ms)
    }
    pub fn reading(id: &str) -> Reading {
        Reading {
            id: id.into(),
            items: talk::tests::sample(),
            since: Some(unix_time() - 192.),
        }
    }
    /// Until the messages are set, away from the frame.
    pub fn wait(r: &mut Registry, ms: u32) {
        for _ in 0..500 {
            at(r, ms);
            let talk = r.desktop.shell.activity.talk.as_ref();
            if talk.is_some_and(|t| t.page.is_some()) {
                return;
            }
            std::thread::sleep(std::time::Duration::from_millis(10))
        }
        panic!("it was never set")
    }
    fn open(r: &Registry) -> Option<Panel> {
        r.desktop.shell.open
    }
    #[test]
    fn a_thread_opens_over_its_pill_and_scrolls() {
        let mut r = Registry::default();
        now::tests::stage(&mut r.desktop);
        at(&mut r, 0);
        at(&mut r, 1000);
        let part = |i| Btn::Activity(Part::Thread(i));
        click(&mut r, part(1));
        at(&mut r, 2000);
        assert_eq!(open(&r), Some(Panel::Activity));
        // One the user has gone on from is not shown.
        r.desktop.shell.activity.told(reading("Launcher tabs"));
        assert!(
            r.desktop
                .shell
                .activity
                .talk
                .as_ref()
                .unwrap()
                .told
                .is_none()
        );
        r.desktop.shell.activity.told(reading("Penthouse bedroom"));
        wait(&mut r, 2010);
        let up = |r: &Registry| r.desktop.shell.activity.talk.as_ref().unwrap().up;
        assert_eq!(up(&r), 0., "the latest is in sight");
        let d = &mut r.desktop;
        for i in 0..200 {
            d.shell.activity.stick(3. + i as f32 / 90., -1.)
        }
        let over = d.shell.activity.talk.as_ref().unwrap().over();
        assert!(over > 0. && up(&r) == over, "{over}");
        // It hovers right over its pill, which makes way for it.
        let bar = taskbar::pose(&r.desktop);
        let of = |spec: &Spec| Pose(Pose(spec.pose).within(bar)).origin();
        let panel = draw(&r.desktop, 1.);
        let pill = |r: &Registry| {
            let pills = now::draw(&r.desktop);
            pills.into_iter().find(|s| s.key == now::THREADS)
        };
        assert!(pill(&r).is_none());
        assert_eq!(r.desktop.shell.dim, 0.);
        // Another in its place, then away with it.
        click(&mut r, part(2));
        assert_eq!(open(&r), Some(Panel::Activity));
        click(&mut r, Btn::Decline);
        assert_eq!(open(&r), None);
        at(&mut r, 6000);
        at(&mut r, 7000);
        assert!(r.desktop.shell.activity.talk.is_none());
        let high = panel.size[1];
        let (panel, pill) = (of(&panel), of(&pill(&r).unwrap()));
        assert!((panel[0] - pill[0]).abs() < 1e-3);
        assert!((0. ..high / 2.).contains(&(panel[1] - pill[1])));
        assert!((panel[2] - pill[2] - FRONT * UNIT).abs() < 1e-3)
    }
    #[test]
    fn only_a_thread_in_sight_is_read() {
        let mut r = Registry::default();
        now::tests::stage(&mut r.desktop);
        at(&mut r, 0);
        let read = |r: &Registry| r.desktop.shell.activity.read.clone();
        click(&mut r, Btn::Activity(Part::Thread(1)));
        at(&mut r, 1000);
        assert_eq!(read(&r).as_deref(), Some("Penthouse bedroom"));
        click(&mut r, Btn::Activity(Part::Call));
        at(&mut r, 1010);
        assert_eq!(read(&r), None);
        click(&mut r, Btn::Activity(Part::Thread(1)));
        at(&mut r, 2000);
        r.desktop.shell.show(2., None);
        at(&mut r, 3000);
        at(&mut r, 4000);
        assert_eq!(read(&r), None)
    }
    #[test]
    fn what_ends_takes_its_panel_along() {
        let mut r = Registry::default();
        now::tests::stage(&mut r.desktop);
        at(&mut r, 0);
        at(&mut r, 1000);
        click(&mut r, Btn::Activity(Part::Player(2)));
        at(&mut r, 2000);
        assert!(draw(&r.desktop, 1.).size[1] > 0.15);
        r.desktop.shell.now.players.clear();
        at(&mut r, 2010);
        assert_eq!(open(&r), None);
        click(&mut r, Btn::Activity(Part::Call));
        at(&mut r, 3000);
        assert_eq!(open(&r), Some(Panel::Activity));
        r.desktop.shell.now.call = Default::default();
        at(&mut r, 3010);
        assert_eq!(open(&r), None);
        // A place in the list that is gone by now is nothing.
        r.desktop.shell.now.threads = now::tests::threads(&[("a", Status::Done)]);
        click(&mut r, Btn::Activity(Part::Thread(4)));
        assert_eq!(open(&r), None)
    }
    #[test]
    fn time_is_counted_as_t3_code_does() {
        for (seconds, said) in [
            (0, "0s"),
            (59, "59s"),
            (192, "3m 12s"),
            (300, "5m 0s"),
            (3600, "1h"),
        ] {
            assert_eq!(lasted(seconds), said)
        }
    }
}
