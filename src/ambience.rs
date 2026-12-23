//! What a room is heard to do by itself while nothing plays in it: water that
//! laps at the shore, a fridge that hums. And how its pool sounds when someone splashes,
//! and its floors as they walk, which is hardly heard over a film. A world's file says which of
//! assets/ambience a part of it has, scripts/ambience.py makes them, and
//! web/src/app/ambience.ts plays them in a browser.
use crate::{environment::tide, files, lobby::voice};
use anyhow::{Context, Result, ensure};
use pipewire as pw;
use pw::{
    spa::{pod::Pod, utils::Direction},
    stream::{StreamFlags, StreamRc},
};
use std::{
    cell::RefCell,
    rc::Rc,
    sync::Arc,
    time::{Duration, Instant},
};

const RATE: usize = voice::RATE as usize;
/// It is gone this many seconds after a film begins, and there again so long
/// after it stops: by then a film that was only looked for is on again.
const FALL: f32 = 1.5;
const RISE: f32 = 4.;
/// Where it goes round, its end is blended into its beginning for this long.
const BLEND: usize = RATE / 20;
/// If nobody has said for this long that it is to be heard, nobody is there.
const ALONE: Duration = Duration::from_secs(2);

/// What is to be heard.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Bed {
    /// One of assets/ambience.
    pub name: Option<&'static str>,
    /// How loud, from 0 to 1.
    pub loud: f32,
}
/// What someone does that is heard.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Noise {
    Splash,
    /// On this floor of steps.ogg: `Tread` in world/walk.rs, and then water.
    Step(usize),
}
/// How hard they do it, from 0 to 1, and how loud that is to each ear.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Struck {
    pub noise: Noise,
    pub hard: f32,
    pub ears: [f32; 2],
}
/// assets/ambience/splash.ogg has eight, each this many seconds, from a hand's to a
/// whole body's, and steps.ogg five for each kind of floor.
const TAKE: usize = 3 * RATE;
const STEP: usize = RATE;
/// No more are heard at once.
const AT_ONCE: usize = 16;
/// Which part of its file that is, the `n`th there is: never the same twice in a row.
fn take(noise: Noise, hard: f32, n: usize) -> std::ops::Range<usize> {
    let (i, long) = match noise {
        Noise::Splash if hard < 0.35 => (n % 4, TAKE),
        Noise::Splash if hard < 0.7 => (4 + n % 2, TAKE),
        Noise::Splash => (6 + n % 2, TAKE),
        Noise::Step(on) => (5 * on + n % 5, STEP),
    };
    i * long..(i + 1) * long
}
struct Shot {
    sound: Sound,
    at: usize,
    end: usize,
    ears: [f32; 2],
}
/// Whole seconds of sound that go round.
type Sound = Arc<Vec<[f32; 2]>>;

/// An Ogg file with Opus in it, as scripts/ambience.py leaves it: its last
/// second is its first again, and is left out here.
fn read(file: &[u8]) -> Result<Vec<[f32; 2]>> {
    let mut packets = vec![];
    let (mut rest, mut packet) = (file, vec![]);
    while !rest.is_empty() {
        ensure!(rest.starts_with(b"OggS"), "not an Ogg file");
        let count = *rest.get(26).context("half a page")? as usize;
        let lengths = rest.get(27..27 + count).context("half a page")?;
        rest = &rest[27 + count..];
        for &len in lengths {
            let part;
            (part, rest) = rest.split_at_checked(len as usize).context("half a page")?;
            packet.extend(part);
            // One that is full goes on in the next.
            if len < 255 {
                packets.push(std::mem::take(&mut packet))
            }
        }
    }
    let head = packets.first().filter(|p| p.starts_with(b"OpusHead"));
    let head = head.and_then(|p| p.get(9..12)).context("not Opus")?;
    ensure!(head[0] == 2, "not in stereo");
    let skip = u16::from_le_bytes([head[1], head[2]]) as usize;
    let mut decoder = opus::Decoder::new(voice::RATE, opus::Channels::Stereo)?;
    let mut out: Vec<[f32; 2]> = vec![];
    let mut heard = vec![[0f32; 2]; RATE * 120 / 1000];
    for packet in packets.iter().skip(2) {
        let count = decoder.decode_float(packet, heard.as_flattened_mut(), false)?;
        out.extend(&heard[..count])
    }
    out.drain(..skip.min(out.len()));
    let long = (out.len() as f32 / RATE as f32).round() as usize;
    let long = long.saturating_sub(1) * RATE;
    ensure!(long > 0 && out.len() >= long + BLEND, "too short");
    for i in 0..BLEND {
        let t = i as f32 / BLEND as f32;
        out[i] = [0, 1].map(|c| out[long + i][c] * (1. - t) + out[i][c] * t)
    }
    out.truncate(long);
    Ok(out)
}
struct Voice {
    name: &'static str,
    /// None while it is being read, or if it cannot be.
    sound: Option<Sound>,
    at: usize,
    /// From 0 to 1. It is heard as loud as the square of this, so that it comes
    /// from nowhere.
    up: f32,
}
/// All that is heard: the bed there is, and those before it on their way out.
#[derive(Default)]
struct Beds {
    bed: Bed,
    voices: Vec<Voice>,
    splash: Option<Sound>,
    steps: Option<Sound>,
    shots: Vec<Shot>,
    /// How many there have been.
    struck: usize,
}
impl Beds {
    fn strike(&mut self, Struck { noise, hard, ears }: Struck) {
        self.struck += 1;
        let sound = match noise {
            Noise::Splash => &self.splash,
            Noise::Step(_) => &self.steps,
        };
        let Some(sound) = sound.as_ref().filter(|_| self.shots.len() < AT_ONCE) else {
            return;
        };
        let part = take(noise, hard, self.struck);
        let loud = 0.3 + 0.7 * hard;
        self.shots.push(Shot {
            sound: sound.clone(),
            at: part.start,
            end: part.end,
            ears: ears.map(|v| v * loud),
        })
    }
    /// Gives a name whose sound is needed.
    fn tell(&mut self, bed: Bed) -> Option<&'static str> {
        self.bed = bed;
        let name = bed.name.filter(|_| bed.loud > 0.)?;
        if self.voices.iter().any(|v| v.name == name) {
            return None;
        }
        self.voices.push(Voice {
            name,
            sound: None,
            at: 0,
            up: 0.,
        });
        Some(name)
    }
    /// It begins where it would be at `tide`, the time that waves go by, so that
    /// what is heard of them is in time with them.
    fn came(&mut self, name: &str, sound: Sound, tide: f32) {
        if let Some(v) = self.voices.iter_mut().find(|v| v.name == name) {
            v.at = (tide * RATE as f32) as usize % sound.len();
            v.sound = Some(sound)
        }
    }
    /// Whether anything is heard, now or soon.
    fn heard(&self) -> bool {
        !self.voices.is_empty() || !self.shots.is_empty()
    }
    fn play(&mut self, out: &mut [[f32; 2]]) {
        let Bed { name, loud } = self.bed;
        for v in &mut self.voices {
            let wanted = if name == Some(v.name) { loud } else { 0. };
            // As loud as it is to be, squared as `up` is.
            let to = wanted.max(0.).sqrt();
            let Some(sound) = &v.sound else { continue };
            for out in &mut *out {
                v.up = if v.up < to {
                    (v.up + 1. / (RISE * RATE as f32)).min(to)
                } else {
                    (v.up - 1. / (FALL * RATE as f32)).max(to)
                };
                let gain = v.up * v.up;
                for (out, v) in out.iter_mut().zip(sound[v.at]) {
                    *out += v * gain
                }
                v.at = (v.at + 1) % sound.len()
            }
        }
        for shot in &mut self.shots {
            let long = shot.sound.len();
            let left = &shot.sound[shot.at.min(long)..shot.end.min(long)];
            for (out, v) in out.iter_mut().zip(left) {
                *out = [0, 1].map(|c| out[c] + v[c] * shot.ears[c])
            }
            shot.at += out.len()
        }
        self.shots.retain(|s| s.at < s.end);
        // Later it begins where the waves are by then.
        self.voices
            .retain(|v| v.up > 0. || name == Some(v.name) && loud > 0.)
    }
}
enum Order {
    Bed(Bed),
    Came(&'static str, Sound),
    Struck(Struck),
    Quit,
}
/// Plays them, on a thread of its own from the first one on.
pub struct Ambience {
    orders: pw::channel::Sender<Order>,
    waiting: Option<pw::channel::Receiver<Order>>,
    told: Option<(Bed, Instant)>,
    thread: Option<std::thread::JoinHandle<()>>,
}
impl Default for Ambience {
    fn default() -> Self {
        let (orders, waiting) = pw::channel::channel();
        Self {
            orders,
            waiting: Some(waiting),
            told: None,
            thread: None,
        }
    }
}
impl Ambience {
    /// Say each frame what is to be heard.
    pub fn tell(&mut self, bed: Bed) {
        let now = Instant::now();
        let same = |(was, at): (Bed, Instant)| was == bed && now - at < ALONE / 4;
        if self.told.is_some_and(same) {
            return;
        }
        // Most rooms have none.
        if bed.name.is_some() {
            self.start()
        }
        self.told = Some((bed, now));
        if self.thread.as_ref().is_some_and(|t| !t.is_finished()) {
            let _ = self.orders.send(Order::Bed(bed));
        }
    }
}
impl Ambience {
    fn start(&mut self) {
        let Some(orders) = self.waiting.take() else {
            return;
        };
        let back = self.orders.clone();
        self.thread = Some(std::thread::spawn(move || {
            if let Err(e) = run(orders, back) {
                eprintln!("a room's sound: {e:#}")
            }
        }))
    }
    /// Someone did that just now.
    pub fn strike(&mut self, struck: Struck) {
        self.start();
        if self.thread.as_ref().is_some_and(|t| !t.is_finished()) {
            let _ = self.orders.send(Order::Struck(struck));
        }
    }
}
impl Drop for Ambience {
    fn drop(&mut self) {
        let _ = self.orders.send(Order::Quit);
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}
const SPLASH: &str = "splash";
const STEPS: &str = "steps";
/// Read one of them, while what is heard goes on.
fn fetch(name: &'static str, back: pw::channel::Sender<Order>) {
    std::thread::spawn(move || {
        let path = files::at(&format!("assets/ambience/{name}.ogg"));
        let sound = std::fs::read(path).map_err(Into::into);
        match sound.and_then(|file| read(&file)) {
            Ok(sound) => {
                let _ = back.send(Order::Came(name, Arc::new(sound)));
            }
            Err(e) => eprintln!("the sound of a room, {name}: {e:#}"),
        }
    });
}
fn run(orders: pw::channel::Receiver<Order>, back: pw::channel::Sender<Order>) -> Result<()> {
    pw::init();
    let main = pw::main_loop::MainLoopRc::new(None)?;
    let context = pw::context::ContextRc::new(&main, None)?;
    let core = context.connect_rc(None)?;
    let beds = Rc::new(RefCell::new(Beds::default()));
    let told = Rc::new(std::cell::Cell::new(Instant::now()));
    let stream = StreamRc::new(
        core,
        "veron-room",
        pw::properties::properties! {
            *pw::keys::MEDIA_TYPE => "Audio",
            *pw::keys::MEDIA_CATEGORY => "Playback",
            // Without a role the system has its volume apart from other apps'.
            *pw::keys::NODE_DESCRIPTION => "Veron room",
            // A splash is heard as it is seen.
            *pw::keys::NODE_LATENCY => "1024/48000",
        },
    )?;
    let _playing = stream
        .add_local_listener_with_user_data((beds.clone(), told.clone()))
        .process(|stream, (beds, told)| {
            let mut beds = beds.borrow_mut();
            if told.get().elapsed() > ALONE {
                beds.bed.loud = 0.
            }
            voice::fill(stream, |out| beds.play(out));
            if !beds.heard() {
                let _ = stream.set_active(false);
            }
        })
        .register()?;
    let format = voice::format(2)?;
    let format = Pod::from_bytes(&format).context("no format")?;
    let flags = StreamFlags::AUTOCONNECT | StreamFlags::MAP_BUFFERS | StreamFlags::INACTIVE;
    stream.connect(Direction::Output, None, flags, &mut [format])?;
    let quit = main.downgrade();
    for name in [SPLASH, STEPS] {
        fetch(name, back.clone())
    }
    let _orders = orders.attach(main.loop_(), move |order| match order {
        Order::Bed(bed) => {
            told.set(Instant::now());
            if let Some(name) = beds.borrow_mut().tell(bed) {
                fetch(name, back.clone())
            }
        }
        Order::Came(SPLASH, sound) => beds.borrow_mut().splash = Some(sound),
        Order::Came(STEPS, sound) => beds.borrow_mut().steps = Some(sound),
        Order::Struck(struck) => {
            beds.borrow_mut().strike(struck);
            let _ = stream.set_active(true);
        }
        Order::Came(name, sound) => {
            beds.borrow_mut().came(name, sound, tide());
            let _ = stream.set_active(true);
        }
        Order::Quit => {
            if let Some(main) = quit.upgrade() {
                main.quit()
            }
        }
    });
    main.run();
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{environment::World, lobby::voice::acoustics};

    /// Seconds of it, and how loud each tenth of them is.
    fn play(beds: &mut Beds, seconds: f32) -> Vec<f32> {
        let mut out = vec![[0.; 2]; (seconds * RATE as f32) as usize];
        out.chunks_mut(1000).for_each(|out| beds.play(out));
        let loud = |v: &[[f32; 2]]| {
            let v = v.as_flattened();
            (v.iter().map(|v| v * v).sum::<f32>() / v.len() as f32).sqrt()
        };
        out.chunks(RATE / 10).map(loud).collect()
    }
    fn bed(name: &'static str, loud: f32) -> Bed {
        Bed {
            name: Some(name),
            loud,
        }
    }
    #[test]
    fn a_film_has_the_room_go_quiet() {
        let mut beds = Beds::default();
        assert_eq!(beds.tell(bed("pool", 1.)), Some("pool"));
        // It is on its way, and is asked for once.
        assert_eq!(beds.tell(bed("pool", 1.)), None);
        assert!(play(&mut beds, 0.2).iter().all(|v| *v == 0.) && beds.heard());
        beds.came("pool", Arc::new(vec![[0.1; 2]; RATE]), 0.);
        let up = play(&mut beds, RISE + 0.5);
        assert!(up.is_sorted() && up[5] < 0.01 && (up.last().unwrap() - 0.1).abs() < 1e-4);
        // The film plays.
        beds.tell(bed("pool", 0.));
        let down = play(&mut beds, FALL + 0.2);
        assert!(down.iter().rev().is_sorted() && *down.last().unwrap() == 0.);
        assert!(!beds.heard());
        // Half as loud is four times quieter to the ear's power, and no more.
        assert!(beds.tell(bed("pool", 0.5)).is_some());
        beds.came("pool", Arc::new(vec![[0.1; 2]; RATE]), 0.);
        let half = play(&mut beds, RISE + 0.5);
        assert!((half.last().unwrap() - 0.05).abs() < 1e-4);
        // Through a door one goes as the other comes.
        assert_eq!(beds.tell(bed("diner", 0.5)), Some("diner"));
        beds.came("diner", Arc::new(vec![[0.1; 2]; RATE]), 0.);
        assert!(play(&mut beds, 0.5).iter().all(|v| *v > 0.01));
        play(&mut beds, RISE);
        assert_eq!(beds.voices.len(), 1);
        assert_eq!(beds.voices[0].name, "diner")
    }
    #[test]
    fn what_is_done_is_heard_once_and_from_where_it_is() {
        let named = |name| {
            let path = files::at(&format!("assets/ambience/{name}.ogg"));
            read(&std::fs::read(path).unwrap()).unwrap()
        };
        let (splash, steps) = (named(SPLASH), named(STEPS));
        assert_eq!([splash.len(), steps.len()], [8 * TAKE, 25 * STEP]);
        // Each begins at once and is over before the next.
        for take in splash.chunks(TAKE).chain(steps.chunks(STEP)) {
            let loud = |v: &[[f32; 2]]| v.as_flattened().iter().fold(0f32, |a, v| a.max(v.abs()));
            let first = loud(&take[..RATE / 10]);
            assert!(first > 0.02, "{first}");
            assert!(loud(&take[take.len() - RATE / 50..]) < 0.002);
            assert!(loud(take) < 0.7)
        }
        for i in 0..100 {
            for noise in [Noise::Splash, Noise::Step(i % 5)] {
                let hard = i as f32 / 100.;
                assert_ne!(take(noise, hard, i), take(noise, hard, i + 1))
            }
        }
        let mut beds = Beds::default();
        let struck = Struck {
            noise: Noise::Splash,
            hard: 1.,
            ears: [1., 0.],
        };
        // Before it is there, nothing waits for it.
        beds.strike(struck);
        assert!(!beds.heard());
        beds.splash = Some(Arc::new(splash));
        beds.strike(struck);
        let mut out = vec![[0.; 2]; RATE];
        beds.play(&mut out);
        assert!(out.iter().any(|v| v[0].abs() > 0.05) && out.iter().all(|v| v[1] == 0.));
        play(&mut beds, 2.1);
        assert!(!beds.heard());
        for _ in 0..50 {
            beds.strike(struck)
        }
        assert_eq!(beds.shots.len(), AT_ONCE)
    }
    #[test]
    #[ignore = "plays the pool, a film over it and the diner for some seconds"]
    fn a_room_is_heard() {
        let mut ambience = Ambience::default();
        for (bed, seconds) in [
            (bed("pool", 1.), 7),
            (bed("pool", 0.), 3),
            (bed("diner", 1.), 6),
            // Nobody says anything any more.
            (Bed::default(), 0),
        ] {
            for _ in 0..seconds * 60 {
                ambience.tell(bed);
                std::thread::sleep(Duration::from_millis(16))
            }
        }
        std::thread::sleep(ALONE + Duration::from_secs(2));
        assert!(!ambience.thread.as_ref().unwrap().is_finished())
    }
    #[test]
    fn it_is_heard_where_the_waves_are() {
        let mut beds = Beds::default();
        beds.tell(bed("pool", 1.));
        beds.came("pool", Arc::new(vec![[0.; 2]; 48 * RATE]), 48. * 7. + 5.);
        assert_eq!(beds.voices[0].at, 5 * RATE)
    }
    #[test]
    fn every_bed_goes_round_quietly() {
        let parts = World::ALL
            .into_iter()
            .flat_map(|w| (0..w.plan().parts.len()).filter_map(move |p| acoustics::named(w, p)));
        let names = parts.filter_map(|p| acoustics::of(p)?.ambience);
        for name in names.collect::<std::collections::BTreeSet<_>>() {
            let file = std::fs::read(files::at(&format!("assets/ambience/{name}.ogg"))).unwrap();
            let sound = read(&file).unwrap();
            let step = |a: [f32; 2], b: [f32; 2]| (a[0] - b[0]).abs().max((a[1] - b[1]).abs());
            let most = (sound.array_windows())
                .map(|&[a, b]| step(a, b))
                .fold(0., f32::max);
            let seam = step(sound[0], *sound.last().unwrap());
            assert!(seam <= most, "{name}: {seam} over {most}");
            let loud = sound.as_flattened().iter().map(|v| v * v).sum::<f32>();
            let loud = 10. * (loud / sound.len() as f32 / 2.).log10();
            eprintln!("{name}: {} s, {loud:.1} dB", sound.len() / RATE);
            // Someone who speaks is at about -20.
            assert!((-60. ..-32.).contains(&loud), "{name}: {loud}");
        }
        assert!(read(b"RIFF").is_err())
    }
}
