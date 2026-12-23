//! What everyone does to the water of a pool: src/environment/world/splash.rs has how
//! it moves, and this what is in it, from where everyone is seen.
//! web/src/ui/shell/splash.ts is the same in the browser.
use super::super::Desktop;
use super::lobby;
use crate::{
    ambience::{Noise, Struck},
    environment::{
        splash::{Dip, Splash},
        walk::{STANDS, hangs},
    },
    geom::{Matrix, Pose},
};

/// How wide someone as tall as people are is under water, the tube round them and a
/// hand, and how high those are.
const BODY: f32 = 0.22;
const TUBE: [f32; 2] = [0.42, 0.2];
const HAND: [f32; 2] = [0.09, 0.16];
/// The water that others stir lifts whoever floats by this much of it.
const LIFTS: f32 = 0.7;
/// What is left of what people are heard to do while a film plays.
const FILM: f32 = 0.12;

/// Someone in the room, in its own frame.
pub struct Swimmer {
    pub id: u32,
    pub eyes: [f32; 3],
    pub small: f32,
    /// How far down the ring is that they have on.
    pub ring: Option<f32>,
    pub hands: [Option<[f32; 3]>; 2],
}
/// What of them may be in the water.
pub fn dips(floor: f32, who: &Swimmer) -> Vec<Dip> {
    let [x, y, z] = who.eyes;
    let over = y - floor - STANDS * who.small;
    let feet = if over > 0. { hangs(over).1 } else { 0. };
    let mut out = vec![Dip {
        id: 4 * who.id,
        at: [x, floor + feet, z],
        wide: BODY * who.small.sqrt(),
        high: (y - floor - feet).max(0.1),
    }];
    if let Some(down) = who.ring {
        let [wide, high] = TUBE.map(|v| v * who.small);
        out.push(Dip {
            id: 4 * who.id + 1,
            at: [x, y - down - high / 2., z],
            wide,
            high,
        })
    }
    for (i, hand) in who.hands.iter().enumerate() {
        if let Some([x, y, z]) = *hand {
            let [wide, high] = HAND;
            out.push(Dip {
                id: 4 * who.id + 2 + i as u32,
                at: [x, y - high / 2., z],
                wide,
                high,
            })
        }
    }
    out
}
pub fn update(d: &mut Desktop, since: f32) {
    let world = d.shell.theater.room().world;
    let there = lobby::frame(d).zip(world);
    let Some((frame, world, pool)) =
        there.and_then(|(f, w)| Some((f, w, w.plan().ground.pool.as_ref()?)))
    else {
        d.shell.splash = None;
        return;
    };
    let ground = &world.plan().ground;
    let tide = d.shell.theater.tide(d.now);
    let dips: Vec<_> = (swimmers(d, frame).iter())
        .flat_map(|who| dips(ground.floor([who.eyes[0], who.eyes[2]]), who))
        .collect();
    let s = &mut d.shell;
    let splash = s.splash.get_or_insert_with(|| Splash::new(pool));
    splash.update(ground, tide, &dips, since);
    if let Some(walk) = s.theater.walks() {
        let up = splash.at([walk.at[0], walk.at[2]]) * LIFTS;
        walk.stir += (up - walk.stir) * (1. - (-since * 10.).exp())
    }
}
/// Have it heard where someone hit the water.
pub fn sound(d: &mut Desktop) {
    let splash = d.shell.splash.as_mut();
    for hit in splash.map_or(vec![], |s| std::mem::take(&mut s.hits)) {
        hear(d, hit.at, Noise::Splash, hit.hard)
    }
}
/// Have something heard from there, in the room's frame. A film all but hides it.
pub fn hear(d: &mut Desktop, [x, y, z]: [f32; 3], noise: Noise, hard: f32) {
    let frame = lobby::frame(d);
    let s = &mut d.shell;
    let (Some(frame), Some(head), Some(ambience)) = (frame, s.head, &mut s.ambience) else {
        return;
    };
    let there = Pose(frame).translate_local(x, y, z);
    let [x, y, z] = Pose(Pose(there).within(head)).origin();
    let far = x.hypot(y).hypot(z);
    // Never from one side alone: every room gives some of it back.
    let side = 0.7 * x / far.max(0.5);
    let film = if s.theater.room().plays { FILM } else { 1. };
    let loud = f32::from(s.theater.volume.percent()) / 100. * film / (1. + far / 4.);
    let ears = [1. - side, 1. + side].map(|v| (v / 2.).sqrt() * loud * 1.2);
    ambience.strike(Struck { noise, hard, ears })
}
/// Everyone who stands, us first.
pub fn swimmers(d: &Desktop, frame: Matrix) -> Vec<Swimmer> {
    let within = |m: Matrix| Pose(Pose(m).within(frame)).origin();
    let t = &d.shell.theater;
    let build = t.build;
    let own = (d.shell.head).filter(|_| t.stood()).map(|head| Swimmer {
        id: 0,
        eyes: within(head),
        small: build.small,
        ring: t.ring(t.item()).then(|| build.waist() * build.small),
        hands: d.aims.map(|a| a.map(within)),
    });
    own.into_iter().chain(lobby::swimmers(d, frame)).collect()
}
