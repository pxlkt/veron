//! Someone in their avatar, as they are at this moment. The head goes where
//! theirs is, the hands reach for theirs, and the rest follows from the seat
//! they are in, or from how they walk. web/src/avatar/figure.ts is the same in the browser.
//!
//! All of it is worked out as the model has its axes, y up and facing +z,
//! from where the seat's eyes are.
use super::{
    gait::Gait,
    hold::{self, Closed},
    rig::{Arm, Chain, Grip, Leg, Rig, Shift, TALL, full},
    turn::*,
};
use crate::geom::{Matrix, Pose, dot};
use std::f32::consts::{FRAC_PI_2, PI, TAU};

const UP: Point = [0., 1., 0.];
const DOWN: Point = [0., -1., 0.];
const AHEAD: Point = [0., 0., 1.];

/// How they are, all in meters from the seat's eyes: down is below them and
/// ahead is toward the screen.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Stance {
    /// Arms and legs a little apart, to be looked at.
    Shown,
    /// Their feet are on the floor, or hang by so much of `air`, from 0 to 1, over
    /// it or in water. Then `floor` is as far down as they hang.
    Standing {
        floor: f32,
        air: f32,
    },
    Seated(Rest),
}
impl Stance {
    /// With both feet on a floor this far down.
    pub fn on(floor: f32) -> Self {
        Self::Standing { floor, air: 0. }
    }
}
#[derive(Clone, Copy, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Rest {
    /// How far down the cushion is, how far behind the eyes the back of the
    /// seat rises from it, and how far that leans back, from upright.
    pub cushion: f32,
    pub back: f32,
    pub lean: f32,
    /// How far ahead the cushion ends.
    pub front: f32,
    /// How far down the floor is, or what the legs lie on.
    pub feet: f32,
    /// The legs lie along it.
    pub lying: bool,
    pub arms: Option<Arms>,
}
/// What the arms of someone who sits lie on.
#[derive(Clone, Copy, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Arms {
    /// How far to either side they begin, and how wide they are.
    pub apart: f32,
    pub wide: f32,
    /// How far down their top is, and how far ahead they end.
    pub top: f32,
    pub front: f32,
}
impl Rest {
    /// Ahead and up along the back of the seat, and away from it.
    fn back(&self) -> [Point; 2] {
        let (s, c) = self.lean.sin_cos();
        [[0., c, -s], [0., s, c]]
    }
    /// Where the back of the seat and the cushion meet.
    fn corner(&self) -> Point {
        [0., -self.cushion, -self.back]
    }
    /// What is this thick and swings is on the seat rather than in it.
    fn keep(&self, at: Point, thick: f32) -> Point {
        let mut at = at;
        let [_, off] = self.back();
        let into = thick - dot(sub(at, self.corner()), off);
        if into > 0. && at[1] > -self.cushion - thick {
            at = add(at, off, into)
        }
        // Past the front of the cushion there is room down to the floor.
        let low = if at[2] < self.front || self.lying {
            self.cushion
        } else {
            self.feet
        };
        at[1] = at[1].max(thick - low);
        if let Some(arms) = self
            .arms
            .filter(|a| at[1] < thick - a.top && at[2] < a.front)
        {
            let most = (arms.apart - thick).max(0.);
            at[0] = at[0].clamp(-most, most)
        }
        at
    }
}
/// What is known of them now.
#[derive(Clone, Copy, Debug)]
pub struct Now<'a> {
    /// Where their eyes are, and where their hands point from.
    pub head: Matrix,
    pub hands: [Option<Matrix>; 2],
    /// How far each finger is curled, from the thumb on.
    pub curls: [[f32; 5]; 2],
    /// Whether the controllers are seen in their hands.
    pub holds: bool,
    pub stance: Stance,
    /// They have a ring round their waist, as `Ground::worn` has it.
    pub ring: bool,
    /// How open, wide and round the mouth is.
    pub mouth: [f32; 3],
    pub expression: Option<&'a str>,
}
/// Where every bone is and how it is turned from its rest.
#[derive(Clone, Debug, Default)]
pub struct Posed {
    pub at: Vec<Point>,
    pub turns: Vec<Turn>,
}
pub struct Figure {
    pub rig: Rig,
    pub posed: Posed,
    /// By model, how much of each morph there is.
    pub morphs: Vec<Vec<f32>>,
    swings: Vec<Swing>,
    /// The body faces this way while they stand.
    yaw: f32,
    gait: Gait,
    /// Where their own head was.
    was: Point,
    /// How they were before they sat down or got up, where their head was
    /// then, and how far they are from there.
    before: Option<(Posed, Point, f32)>,
    sits: bool,
    /// How much of the way their hands have closed round the controllers, and
    /// how much of it they have come to lie on a ring.
    holds: f32,
    rings: f32,
    /// How much each bone of each finger is curled.
    curls: [Closed; 2],
    /// Where those are, how they are turned and how large they are.
    pub held: [Option<Held>; 2],
    /// Whether whoever this is looks out of it. Then its head is not seen,
    /// and all of it goes by where that is.
    pub own: bool,
    face: Face,
    fresh: bool,
}
#[derive(Clone, Copy, Debug)]
pub struct Held {
    at: Point,
    turn: Turn,
    size: f32,
}
/// Where the ends of a chain's bones are, and how fast.
struct Swing(Vec<[Point; 2]>);
struct Face {
    mouth: [f32; 3],
    /// How long until the next blink, below 0 while there is one.
    blink: f32,
    /// Where the eyes look off to, and until when.
    look: [f32; 2],
    still: f32,
    seed: u32,
    /// Expressions that are coming or going, and how much there is of each.
    worn: Vec<(String, f32)>,
}

/// Arms never quite straighten.
const STRAIGHT: f32 = 0.995;
/// What lies in a hand is held with these fingers at least: this much of the
/// way that they close round it. The other two do as they like.
const KEEPS: [f32; 5] = [0., 0., 0.75, 0.8, 0.8];
/// How soon hands close round the controllers, and how soon fingers curl.
const CLOSES: f32 = 12.;
const CURLS: f32 = 20.;
/// How far down a head turns that has the chest go along with it.
const NODS: f32 = 0.35;
/// Where elbows point: out, down and back.
const ELBOW: Point = [0.35, -0.8, -0.45];
/// How much the shoulder goes along with the arm.
const SHRUG: f32 = 0.14;
/// Of the head's turning, the share that each of these has.
const FOLLOW: [f32; 2] = [0.22, 0.55];
/// A hand or a heel that lies on something is this far over it.
const LIES: f32 = 0.035;
/// Whoever leans back farther than this lies flat.
const FLAT: f32 = 1.2;
/// How far the fingers are curled of a hand that lies on something.
const SPREAD: [f32; 5] = [0.1, 0.12, 0.12, 0.14, 0.18];
/// How far a relaxed finger is curled.
pub const RELAXED: [f32; 5] = [0.15, 0.2, 0.25, 0.3, 0.35];
/// What fingers do whose controller only guesses at them, from what of it is
/// touched and held: the thumb rests on it, the index finger on its trigger and
/// the others hold it. Together those mean what they do in VRChat, so that who
/// knows it there can wave, point and more here.
pub fn gesture(curls: [f32; 5]) -> [f32; 5] {
    let [thumb, index, middle, ..] = curls;
    let (thumb, pulls) = (thumb > 0.5, index > 0.75);
    match (middle > 0.5, index < 0.2) {
        // A fist, or with the thumb off it a thumbs up.
        (true, false) if !thumb => [0., 1., 1., 1., 1.],
        (true, false) if pulls => [1.; 5],
        // Pointing, or a finger gun.
        (true, true) => [thumb as u8 as f32, 0., 1., 1., 1.],
        // Victory, or an open hand.
        (false, true) if thumb => [1., 0., 0., 1., 1.],
        (false, true) => [0.; 5],
        // Rock and roll.
        (false, false) if thumb && pulls => [1., 0., 1., 1., 0.],
        _ => curls,
    }
}
/// A body turns once the head has gone this far round.
const ROUND: f32 = 0.7;
/// Whoever sits keeps their hips on the seat, and their back turns this far
/// round after their head at most, this much of it already at the hips.
const TWISTS: [f32; 2] = [1.2, 0.3];
/// Behind oneself is behind either shoulder: which one it was, it stays, until
/// the head is this far round the other way.
const EITHER: f32 = 2.4;
const TURNS: f32 = 9.;
/// The hips go round with a leg that is ahead by this much, and the chest the
/// other way.
const TWIST: f32 = 0.13;
/// How far arms swing against the legs, in arm's lengths.
const ARMS: f32 = 0.42;
/// How long it takes to sit down or to get up.
const RISE: f32 = 0.45;
/// How long the legs would be of someone who has none, for how high the eyes are.
const LEGS: f32 = 0.7;
/// Someone who sits can lean this far ahead and to the side, and be this much
/// shorter than their back is long.
const BOWS: [f32; 2] = [0.9, 0.5];
const SLUMPS: f32 = 0.88;
/// How thick a shin is to the back.
const SHIN: f32 = 0.05;
/// A tail behind someone who sits goes round to the side: at its root, along
/// the next few bones, and along the rest. Between the arms of a chair it has
/// to come round to the front.
const ASIDE: [f32; 3] = [1.25, 0.75, 0.55];
const ROUND_FRONT: [f32; 3] = [1.35, 1.45, 0.3];
const NARROW: f32 = 0.35;
/// How far below the eyes a ring is that is round the waist of someone as tall as
/// people are.
pub const WAIST: f32 = 0.64;
/// The same for a body without legs, which is mostly head: it sits in the ring where it
/// is widest, and so higher out of the water.
const LEGLESS: f32 = 0.93;
/// Where on it a hand lies: to its side, over its middle and ahead of that.
const ON_RING: Point = [0.36, 0.185, 0.15];
/// A tail goes up over it, and down on the other side.
const OVER: [f32; 3] = [1.0, -0.25, -1.35];
/// How far it points down.
const DROOPS: f32 = 0.3;
/// Springs are worked out this many times a second.
const RATE: f32 = 120.;
/// Swings a second, for a chain that is limp and for one that hardly gives.
const SWINGS: [f32; 2] = [0.9, 6.];
/// The share of a walk that what swings does without lagging behind.
const ALONG: f32 = 0.8;
/// Further than this in one go is no movement, but another place.
const JUMP: f32 = 0.7;
const SHUT: f32 = 0.16;
/// How far eyes turn: to the side and up.
const SIGHT: [f32; 2] = [0.16, 0.1];
const CHANGE: f32 = 7.;
const LIPS: f32 = 22.;

/// From how the desktop has its axes to how a model does, or back.
fn flip([x, y, z]: Point) -> Point {
    [-x, y, -z]
}
fn placed(m: Matrix) -> (Point, Turn) {
    let p = Pose(m);
    let [x, y, z] = [p.axis(0), p.axis(1), p.axis(2)].map(flip);
    (flip(p.origin()), axes([x.map(|v| -v), y, z.map(|v| -v)]))
}
impl Posed {
    fn rest(rig: &Rig) -> Self {
        Self {
            at: rig.bones.iter().map(|b| b.at).collect(),
            turns: vec![NONE; rig.bones.len()],
        }
    }
    /// Where a point of the model is that goes with this bone.
    pub fn point(&self, rig: &Rig, bone: usize, rest: Point) -> Point {
        let by = turn(self.turns[bone], sub(rest, rig.at(bone)));
        add(self.at[bone], by, 1.)
    }
    /// Every bone below those that are `set` goes with the one above it.
    fn follow(&mut self, rig: &Rig, set: &[bool]) {
        for (i, b) in rig.bones.iter().enumerate() {
            if let Some(above) = b.above.filter(|_| !set[i]) {
                self.at[i] = self.point(rig, above, b.at);
                self.turns[i] = self.turns[above]
            }
        }
    }
}
/// Two bones that reach from `from` to `to`, and bend toward `pole`.
struct Bent {
    joint: Point,
    end: Point,
    turns: [Turn; 2],
}
fn bend(ways: [Point; 2], rest: Point, from: Point, to: Point, pole: Point) -> Bent {
    let [a, b] = ways.map(length);
    let reach = sub(to, from);
    let along = unit(reach);
    let far = length(reach).clamp((a - b).abs() + 1e-3, (a + b) * STRAIGHT);
    let side = unit(add(pole, along, -dot(pole, along)));
    // Where the joint is along the way, and how far off it.
    let on = (a * a - b * b + far * far) / (2. * far);
    let off = (a * a - on * on).max(0.).sqrt();
    let joint = add(add(from, along, on), side, off);
    let end = add(from, along, far);
    let turned = |way: Point, now: Point| then(frame(now, side), back(frame(way, rest)));
    Bent {
        turns: [
            turned(ways[0], sub(joint, from)),
            turned(ways[1], sub(end, joint)),
        ],
        joint,
        end,
    }
}
impl Figure {
    pub fn new(rig: Rig, seed: u32) -> Self {
        let face = Face {
            mouth: [0.; 3],
            blink: 1.5,
            look: [0.; 2],
            still: 1.,
            seed: seed.wrapping_mul(2654435761) | 1,
            worn: vec![],
        };
        Self {
            posed: Posed::rest(&rig),
            morphs: rig.models.iter().map(|m| m.morphs.clone()).collect(),
            swings: (rig.chains.iter())
                .map(|c| Swing(vec![[[0.; 3]; 2]; c.links.len()]))
                .collect(),
            yaw: 0.,
            gait: Gait::default(),
            was: [0.; 3],
            before: None,
            sits: false,
            holds: 0.,
            rings: 0.,
            curls: [[[0.; 3]; 5]; 2],
            held: [None; 2],
            own: false,
            fresh: true,
            face,
            rig,
        }
    }
    /// Go on to how they are now, `since` seconds after the last time.
    pub fn step(&mut self, now: &Now, since: f32) {
        let since = since.clamp(0., 0.1);
        let before = self.posed.at[self.rig.head];
        let (mut goal, mut set) = (Posed::rest(&self.rig), vec![false; self.rig.bones.len()]);
        if now.stance == Stance::Shown {
            self.show(&mut goal, &mut set)
        } else {
            self.sit(now, since, &mut goal, &mut set)
        }
        self.face(now, since, &mut goal, &mut set);
        goal.follow(&self.rig, &set);
        let far = length(sub(goal.at[self.rig.head], before)) > JUMP;
        self.settle(now, since, self.fresh || far, &mut goal);
        // Nothing that swings goes through what they lie or stand on.
        self.swing(goal, now.stance, since, self.fresh || far);
        // The controllers go with the hands, wherever those got to.
        for (held, arm) in self.held.iter_mut().zip(&self.rig.arms) {
            if let (Some(held), Some(arm)) = (held, arm) {
                let hand = self.posed.turns[arm.hand];
                held.turn = then(hand, held.turn);
                held.at = add(self.posed.at[arm.hand], turn(hand, held.at), 1.)
            }
        }
        self.fresh = false
    }
    /// Nobody sits one moment and stands the next.
    fn settle(&mut self, now: &Now, since: f32, fresh: bool, goal: &mut Posed) {
        let sits = matches!(now.stance, Stance::Seated(_));
        let (here, _) = placed(now.head);
        let last = std::mem::replace(&mut self.was, here);
        if fresh || now.stance == Stance::Shown {
            self.before = None
        } else if sits != self.sits {
            self.before = Some((self.posed.clone(), last, 0.))
        }
        self.sits = sits;
        let Some((was, then, t)) = &mut self.before else {
            return;
        };
        *t += since / RISE;
        if *t >= 1. {
            self.before = None;
            return;
        }
        let k = *t * *t * (3. - 2. * *t);
        // All of them comes along with their head, which looks where it does.
        let moved = sub(here, *then);
        for i in 0..goal.at.len() {
            goal.at[i] = lerp(add(was.at[i], moved, 1.), goal.at[i], k);
            if i != self.rig.head {
                goal.turns[i] = mix(was.turns[i], goal.turns[i], k)
            }
        }
    }
    /// Bones above their children keep what was chosen for them, and all
    /// others go along.
    fn show(&self, goal: &mut Posed, set: &mut [bool]) {
        for (i, (arm, side)) in self.rig.arms.iter().zip([1., -1.]).enumerate() {
            let Some(arm) = arm else { continue };
            let way = unit(self.rig.way(arm.upper, arm.lower));
            let down = unit([side * 0.54, -0.84, 0.04]);
            // One that was made with its arms down stays as it is.
            if way[1] > down[1] {
                goal.turns[arm.upper] = between(way, down);
                set[arm.upper] = true;
                goal.follow(&self.rig, set)
            }
            let curls = self.closes(i, RELAXED.map(|v| [v; 3]), RELAXED, 0.);
            self.curl(arm, curls, goal, set)
        }
    }
    /// How large they are for someone as tall as people are.
    pub fn small(&self) -> f32 {
        super::rig::small(self.rig.eyes)
    }
    /// How far below their eyes a ring is that they have on.
    pub fn waist(&self) -> f32 {
        self.build().waist() * self.small()
    }
    /// How large they are, and how they are made to sit.
    pub fn build(&self) -> Build {
        let rig = &self.rig;
        let legs = || rig.legs.iter().flatten();
        let first = rig.trunk.first().copied().unwrap_or(rig.head);
        Build {
            small: self.small(),
            sits: rig.hips.map(|_| Sits {
                long: length(rig.way(first, rig.head)),
                thigh: legs()
                    .next()
                    .map_or(0., |l| length(rig.way(l.upper, l.lower))),
                thick: [rig.seat, rig.back],
                eyes: sub(rig.eyes, rig.at(rig.head)),
            }),
        }
    }
    fn sit(&mut self, now: &Now, since: f32, goal: &mut Posed, set: &mut [bool]) {
        let rig = &self.rig;
        let (mut eyes, look) = placed(now.head);
        let base = rig.at(rig.head);
        let to_eyes = sub(rig.eyes, base);
        // The trunk goes from the hips to the head in a line.
        let first = rig.trunk.first().copied().unwrap_or(rig.head);
        let way = rig.way(first, rig.head);
        let long = length(way);
        let build = self.build();
        let (small, real) = (build.small, eyes);
        match now.stance {
            // Nobody is taller than they are.
            Stance::Standing { floor, .. } => {
                eyes[1] = ((eyes[1] + floor) * rig.eyes[1] / TALL).min(rig.eyes[1]) - floor
            }
            // How far they lean from how they sit is as large as they are.
            Stance::Seated(rest) => eyes = add(build.eyes(&rest), eyes, small),
            Stance::Shown => {}
        }
        let legs = rig.legs.iter().flatten();
        let legs =
            legs.map(|l| length(rig.way(l.upper, l.lower)) + length(rig.way(l.lower, l.foot)));
        let legs = legs.reduce(f32::max);
        let long_legs = legs.unwrap_or(rig.eyes[1] * LEGS).max(0.05);
        if let Stance::Standing { air, .. } = now.stance {
            let (at, has) = (eyes, legs.is_some());
            self.gait.go(at, self.yaw, long_legs, has, air, since)
        } else {
            self.gait.stop()
        }
        let stride = self.gait.now;
        eyes[1] += stride.up;
        let mut head = sub(eyes, turn(look, to_eyes));
        // Whoever looks at themselves bends all of their neck for it, and their
        // chest stays under and behind their eyes. The head alone would turn
        // round them, and have them look out of their chest.
        let tip = head;
        if self.own {
            let level = match now.stance {
                Stance::Seated(rest) => rest.lean,
                _ => 0.,
            };
            let down = level - NODS - turn(look, AHEAD)[1].clamp(-1., 1.).asin();
            let nod = about([1., 0., 0.], -down.max(0.));
            head = sub(eyes, turn(then(look, nod), to_eyes))
        }
        // They face where the head does, seen from above. Of one that looks
        // straight up or down, its top says where.
        let (nose, top) = (turn(look, AHEAD), turn(look, UP));
        let facing = add(nose, top, -nose[1]);
        let yaw = facing[0].atan2(facing[2]);
        let yaw = yaw + stride.round(yaw);
        let seated = matches!(now.stance, Stance::Seated(_)) && rig.hips.is_some();
        if seated {
            let near = if self.fresh || !self.sits {
                0.
            } else {
                self.yaw
            };
            let mut off = crate::geom::wrap(yaw);
            if off.abs() > EITHER && off * near < 0. {
                off = EITHER.copysign(near)
            }
            let past = off - off.clamp(-ROUND, ROUND);
            let to = past.clamp(-TWISTS[0], TWISTS[0]);
            self.yaw = near + (to - near) * (1. - (-since * TURNS).exp())
        } else if rig.hips.is_none() || self.fresh {
            self.yaw = yaw
        } else {
            let off = crate::geom::wrap(yaw - self.yaw);
            let past = off - off.clamp(-ROUND, ROUND);
            let soon = 1.5 + 5. * stride.much;
            self.yaw += past + (off - past) * (1. - (-since * soon).exp())
        }
        let body = about(UP, self.yaw);
        let hips = match now.stance {
            _ if rig.hips.is_none() => sub(head, turn(body, way)),
            Stance::Seated(rest) => {
                let Sits { thigh, thick, .. } = build.sits.unwrap_or_default();
                if self.own {
                    slouch(&rest, long, thigh, thick, head)
                } else {
                    // How far their head is from where it is as they lean back.
                    let leant = turn(about([1., 0., 0.], -rest.lean), to_eyes);
                    let moved = add(sub(real, turn(look, to_eyes)), leant, 1.);
                    let hips;
                    [hips, head] = seat(&rest, long, thigh, thick, moved.map(|v| v * small));
                    eyes = add(head, turn(look, to_eyes), 1.);
                    hips
                }
            }
            Stance::Standing { floor, .. } => {
                let under = sub(head, turn(body, way));
                // Crouched as low as they go, they lean.
                let low = rig.seat - floor;
                let y = under[1].max(low);
                let lean = (long * long - (head[1] - y).powi(2)).max(0.).sqrt();
                let ahead = turn(body, AHEAD);
                let lean = if y > under[1] { lean } else { 0. };
                let [x, _, z] = add(under, ahead, -lean);
                [x, y, z]
            }
            Stance::Shown => return,
        };
        // Feet belong under where the hips would be without a step in them.
        let still = hips;
        let hips = add(hips, stride.lean, -1.);
        let hips = add(hips, turn(body, [1., 0., 0.]), stride.sway);
        let line = sub(head, hips);
        let along = |yaw: f32| {
            if rig.trunk.is_empty() {
                return look;
            }
            let body = about(UP, yaw);
            then(between(unit(turn(body, way)), unit(line)), body)
        };
        let trunk = along(self.yaw);
        let stretch = if long > 1e-3 { length(line) / long } else { 1. };
        let turned = then(back(trunk), look);
        for &b in &rig.trunk {
            let share = if b == rig.chest {
                FOLLOW[0]
            } else if rig.at(b)[1] > rig.at(rig.chest)[1] {
                FOLLOW[1]
            } else {
                0.
            };
            // The back of someone who sits turns little by little.
            let trunk = if seated && share == 0. {
                let up = rig.way(first, b)[1] / rig.way(first, rig.chest)[1].max(1e-3);
                along(self.yaw * (TWISTS[1] + (1. - TWISTS[1]) * up.clamp(0., 1.)))
            } else {
                trunk
            };
            goal.at[b] = add(hips, turn(trunk, rig.way(first, b)), stretch);
            goal.turns[b] = then(trunk, mix(NONE, turned, share));
            if stride.much > 0. {
                let by = if Some(b) == rig.hips {
                    -stride.swing()
                } else if share > 0. {
                    stride.swing()
                } else {
                    0.
                };
                goal.turns[b] = then(about(UP, by * TWIST), goal.turns[b])
            }
            set[b] = true
        }
        goal.at[rig.head] = if self.own { tip } else { head };
        goal.turns[rig.head] = look;
        set[rig.head] = true;
        goal.follow(rig, set);

        // Hands lie on the legs, so those go first.
        self.stand(now.stance, still, long_legs, since, goal, set);
        let rig = &self.rig;
        let chest = goal.turns[rig.chest];
        let close = now.holds as u8 as f32;
        self.holds += (close - self.holds) * (1. - (-since * CLOSES).exp());
        self.held = [None; 2];
        let ring = (now.ring && !seated) as u8 as f32;
        self.rings += (ring - self.rings)
            * if self.fresh {
                1.
            } else {
                1. - (-since * CLOSES).exp()
            };
        let ring = add(eyes, UP, -self.waist());
        for i in 0..2 {
            let side = if i == 0 { 1. } else { -1. };
            if let Some(arm) = &rig.arms[i] {
                let hand = now.hands[i].map(|m| {
                    let (at, turned) = placed(m);
                    let (eyes_then, _) = placed(now.head);
                    let (wrist, hand) = hold::wrist(arm, i, self.holds, small);
                    let far = sub(add(at, turn(turned, wrist), 1.), eyes_then);
                    self.held[i] = now.holds.then(|| Held {
                        at: turn(back(hand), wrist.map(|v| -v * small)),
                        turn: back(hand),
                        size: small,
                    });
                    (add(eyes, far, small), then(turned, hand))
                });
                let idle = match now.stance {
                    Stance::Seated(rest) if seated => Idle::Sits(rest, hips),
                    _ => {
                        let on = ON_RING.map(|v| v * small);
                        let on = add(ring, turn(body, [side * on[0], on[1], on[2]]), 1.);
                        let lies = frame([-side * 0.8, -0.25, 1.], [side * 0.3, -1., 0.]);
                        Idle::Hangs {
                            swings: [-side * stride.swing(), stride.much],
                            ring: (on, then(body, lies), self.rings),
                        }
                    }
                };
                reach(rig, arm, side, hand, idle, chest, goal, set);
                let lies = (seated || now.ring) && hand.is_none();
                let to = if lies { SPREAD } else { now.curls[i] };
                let k = if self.fresh {
                    1.
                } else {
                    1. - (-since * CURLS).exp()
                };
                let to = self.closes(i, arm.closed, to, self.holds);
                for (curls, to) in self.curls[i]
                    .as_flattened_mut()
                    .iter_mut()
                    .zip(to.as_flattened())
                {
                    *curls += (to - *curls) * k
                }
                self.curl(arm, self.curls[i], goal, set)
            }
        }
        if let Stance::Seated(rest) = now.stance
            && seated
        {
            self.tuck(rest.arms.is_some_and(|a| a.apart < NARROW), goal, set)
        } else if self.rings > 0.01 {
            self.lift(goal, set)
        }
        self.hang(goal, set)
    }
    /// The skirt goes with the legs.
    fn hang(&self, goal: &mut Posed, set: &mut [bool]) {
        for chain in self.rig.chains.iter().filter(|c| !c.follows.is_empty()) {
            let bone = chain.links[0].bone;
            let above = self.rig.bones[bone].above.unwrap_or(bone);
            let mut all = 1. - chain.follows.iter().map(|f| f.1).sum::<f32>();
            let mut by = goal.turns[above];
            for &(leg, share) in &chain.follows {
                all += share;
                by = mix(by, goal.turns[leg], share / all.max(1e-6))
            }
            goal.at[bone] = goal.point(&self.rig, above, self.rig.at(bone));
            goal.turns[bone] = by;
            set[bone] = true
        }
        goal.follow(&self.rig, set)
    }
    /// How much each bone of a hand's fingers is curled that would be like
    /// `curls` with nothing in it. It is `closed` this much round a controller.
    fn closes(&self, hand: usize, closed: Closed, curls: [f32; 5], holds: f32) -> Closed {
        let round = |closed: Closed, holds: f32| -> Closed {
            std::array::from_fn(|f| {
                let curl = curls[f].max(KEEPS[f] * holds).clamp(0., 1.);
                closed[f].map(|most| curl * (1. + (most - 1.) * holds))
            })
        };
        match self.rig.grips[hand] {
            Some(Grip::Still(g)) if self.held[hand].is_none() || !full(&g) => g.map(|v| [v; 3]),
            Some(Grip::Round(closed)) if self.held[hand].is_none() => round(closed, 1.),
            _ => round(closed, holds),
        }
    }
    fn curl(&self, arm: &Arm, curls: Closed, goal: &mut Posed, set: &mut [bool]) {
        for (i, finger) in arm.fingers.iter().enumerate() {
            let most = hold::most(i);
            let mut by = NONE;
            for (k, &(bone, axis)) in finger.iter().enumerate() {
                by = then(by, about(axis, most[k.min(2)] * curls[i][k.min(2)]));
                let above = self.rig.bones[bone].above.unwrap_or(bone);
                goal.at[bone] = goal.point(&self.rig, above, self.rig.at(bone));
                goal.turns[bone] = then(goal.turns[arm.hand], by);
                set[bone] = true
            }
        }
    }
    /// Legs, for someone whose hips are here.
    fn stand(
        &mut self,
        stance: Stance,
        hips: Point,
        long: f32,
        since: f32,
        goal: &mut Posed,
        set: &mut [bool],
    ) {
        let rig = &self.rig;
        let body = about(UP, self.yaw);
        for (i, leg) in rig.legs.iter().enumerate() {
            let Some(leg) = leg else { continue };
            let side = if i == 0 { 1. } else { -1. };
            let from = goal.point(
                rig,
                rig.bones[leg.upper].above.unwrap_or(0),
                rig.at(leg.upper),
            );
            let ankle = rig.at(leg.foot)[1];
            let (to, pole, sole) = match stance {
                Stance::Seated(rest) => {
                    let x = from[0];
                    let ways = [rig.way(leg.upper, leg.lower), rig.way(leg.lower, leg.foot)];
                    let [thigh, shin] = ways.map(length);
                    let floor = ankle - rest.feet;
                    if rest.lying {
                        // One knee is up a little more than the other.
                        let bent = if i == 0 { 0.975 } else { 0.93 };
                        let floor = SHIN - rest.feet;
                        let down = (from[1] - floor).max(0.);
                        let long = (thigh + shin) * bent;
                        let to = [
                            x,
                            floor,
                            from[2] + (long * long - down * down).max(0.).sqrt(),
                        ];
                        (
                            to,
                            [side * 0.05, 1., 0.1],
                            about([1., 0., 0.], -FRAC_PI_2 * 0.85),
                        )
                    } else {
                        // Thighs along the cushion. Short legs do not reach
                        // the floor.
                        let y = floor.max(from[1] - shin * 0.96);
                        let to = [x, y, from[2] + thigh * 0.98];
                        (to, [side * 0.03, 1., 0.6], NONE)
                    }
                }
                Stance::Standing { floor, .. } => {
                    let first = rig.hips.unwrap_or(rig.head);
                    let home = add(hips, turn(body, rig.way(first, leg.foot)), 1.);
                    let home = [home[0], ankle - floor, home[2]];
                    let (at, sole) = self.gait.foot(i, home, self.yaw, long, since);
                    (at, turn(body, [side * 0.08, 0., 1.]), sole)
                }
                Stance::Shown => return,
            };
            let ways = [rig.way(leg.upper, leg.lower), rig.way(leg.lower, leg.foot)];
            let bent = bend(ways, AHEAD, from, to, pole);
            place(leg, &bent, from, goal, set);
            // A foot that does not get to the ground hangs a little.
            let short = (length(sub(to, bent.end)) * 8.).min(1.);
            let hang = then(bent.turns[1], about([1., 0., 0.], 0.35));
            goal.turns[leg.foot] = mix(sole, hang, short)
        }
        goal.follow(rig, set)
    }
    /// The bones of a tail that points back, each with its share of `turns`: of
    /// its root, of the next few and of the rest.
    fn tail(&self, turns: [f32; 3]) -> Vec<(usize, f32)> {
        let (Some(&root), Some(&tip)) = (self.rig.tail.first(), self.rig.tail.last()) else {
            return vec![];
        };
        let way = self.rig.way(root, tip);
        if way[2] > -0.6 * length(way) {
            return vec![];
        }
        let [first, next, rest] = turns;
        let bones = self.rig.tail.len();
        let near = bones.div_ceil(3).max(2);
        let mut round = 0.;
        let tail = self.rig.tail.iter().enumerate();
        tail.map(|(i, &bone)| {
            round += match i {
                0 => first,
                i if i < near => next / (near - 1) as f32,
                _ => rest / (bones - near) as f32,
            };
            (bone, round)
        })
        .collect()
    }
    /// A tail that would go through a ring goes over it.
    fn lift(&self, goal: &mut Posed, set: &mut [bool]) {
        for (bone, up) in self.tail(OVER) {
            let above = self.rig.bones[bone].above.unwrap_or(bone);
            goal.at[bone] = goal.point(&self.rig, above, self.rig.at(bone));
            let up = then(about(UP, self.yaw), about([1., 0., 0.], up));
            goal.turns[bone] = mix(goal.turns[above], up, self.rings);
            set[bone] = true
        }
    }
    /// A tail that would go through the back of the seat goes round to a side.
    fn tuck(&self, narrow: bool, goal: &mut Posed, set: &mut [bool]) {
        for (bone, round) in self.tail(if narrow { ROUND_FRONT } else { ASIDE }) {
            let above = self.rig.bones[bone].above.unwrap_or(bone);
            goal.at[bone] = goal.point(&self.rig, above, self.rig.at(bone));
            // Level, however far they lean back.
            goal.turns[bone] = then(about(UP, round), about([1., 0., 0.], -DROOPS));
            set[bone] = true
        }
    }
    fn face(&mut self, now: &Now, since: f32, goal: &mut Posed, set: &mut [bool]) {
        let (rig, f) = (&self.rig, &mut self.face);
        let mut random = || {
            f.seed ^= f.seed << 13;
            f.seed ^= f.seed >> 17;
            f.seed ^= f.seed << 5;
            f.seed as f32 / u32::MAX as f32
        };
        f.blink -= since;
        if f.blink < -SHUT {
            f.blink = 1.2 + 4.5 * random()
        }
        f.still -= since;
        if f.still < 0. {
            f.still = 0.4 + 2.6 * random();
            f.look = [random() - 0.5, random() - 0.5]
        }
        let shut = if f.blink < 0. {
            (-f.blink / SHUT * PI).sin()
        } else {
            0.
        };
        for (m, to) in f.mouth.iter_mut().zip(now.mouth) {
            *m += (to.clamp(0., 1.) - *m) * (1. - (-since * LIPS).exp())
        }
        // Expressions come and go, and take the mouth and the lids with them.
        if let Some(id) = now.expression
            && rig.face.expressions.contains_key(id)
            && !f.worn.iter().any(|w| w.0 == id)
        {
            f.worn.push((id.into(), 0.))
        }
        let mut free = [1f32; 2];
        for (id, amount) in &mut f.worn {
            let to = if now.expression == Some(id) { 1. } else { 0. };
            let by = (since * CHANGE).min(1.);
            *amount += (to - *amount).clamp(-by, by);
            let (_, leaves) = &rig.face.expressions[id];
            for (free, leaves) in free.iter_mut().zip(leaves) {
                if !leaves {
                    *free = free.min(1. - *amount)
                }
            }
        }
        f.worn.retain(|w| w.1 > 0.);
        for (to, m) in self.morphs.iter_mut().zip(&rig.models) {
            to.copy_from_slice(&m.morphs)
        }
        let smooth = |t: f32| t * t * (3. - 2. * t);
        let mouth = rig.face.mouth.iter().zip(f.mouth.map(|m| m * free[0]));
        let blink = rig.face.blink.iter().map(|b| (b, shut * free[1]));
        let worn = f
            .worn
            .iter()
            .map(|(id, a)| (&rig.face.expressions[id].0, smooth(*a)));
        let mut turns = std::collections::BTreeMap::new();
        for (Shift { morphs, turns: by }, amount) in mouth.chain(blink).chain(worn) {
            for &(model, morph, most) in morphs {
                self.morphs[model][morph] += most * amount
            }
            for &(bone, most) in by {
                let before = turns.entry(bone).or_insert(NONE);
                *before = then(*before, mix(NONE, most, amount))
            }
        }
        let [x, y] = f.look;
        let look = then(about(UP, x * SIGHT[0]), about([1., 0., 0.], y * SIGHT[1]));
        for &eye in &rig.sight {
            turns.insert(eye, look);
        }
        for (bone, by) in turns {
            let above = rig.bones[bone].above.unwrap_or(bone);
            goal.at[bone] = goal.point(rig, above, rig.at(bone));
            goal.turns[bone] = then(goal.turns[above], by);
            set[bone] = true
        }
    }
    /// What swings lags behind where the pose would have it.
    fn swing(&mut self, goal: Posed, stance: Stance, since: f32, fresh: bool) {
        let rig = &self.rig;
        let mut loose = vec![None; rig.bones.len()];
        for (c, chain) in rig.chains.iter().enumerate() {
            for (l, link) in chain.links.iter().enumerate() {
                loose[link.bone] = Some((c, l))
            }
        }
        let got = self.gait.got(since);
        let steps = ((since * RATE).round() as usize).clamp(1, 12);
        let h = since / steps as f32;
        // The body itself is where it is to be, so it can be bumped into.
        let round: Vec<_> = (rig.capsules.iter())
            .map(|c| [c.from, c.to].map(|p| goal.point(rig, c.bone, p)))
            .collect();
        let mut out = goal.clone();
        for (i, b) in rig.bones.iter().enumerate() {
            let Some(above) = b.above else { continue };
            let swung = then(out.turns[above], back(goal.turns[above]));
            let by = turn(swung, sub(goal.at[i], goal.at[above]));
            out.at[i] = add(out.at[above], by, 1.);
            out.turns[i] = then(swung, goal.turns[i]);
            let Some((c, l)) = loose[i] else { continue };
            let (chain, state) = (&rig.chains[c], &mut self.swings[c].0[l]);
            let reach = turn(out.turns[i], chain.links[l].reach);
            let pull = Pull {
                chain,
                from: out.at[i],
                along: unit(reach),
                long: length(reach),
                clear: &chain.links[l].clear,
                round: &round,
                out: chain.out.map(|o| turn(out.turns[i], o)),
                thick: chain.links[l].thick,
                stance,
            };
            if fresh {
                *state = [add(pull.from, pull.goal(), pull.long), [0.; 3]]
            } else {
                state[0] = add(state[0], got, ALONG)
            }
            for _ in 0..steps {
                pull.step(state, h)
            }
            let now = unit(sub(state[0], pull.from));
            out.turns[i] = then(between(pull.along, now), out.turns[i])
        }
        self.posed = out
    }
    /// What takes each bone of a model from its rest to where it is, as the
    /// desktop has its axes, from the seat's eyes. One's own head and neck are
    /// all in one place under the collar: nobody sees past their chin there.
    pub fn bones(&self, model: usize) -> Vec<Matrix> {
        let m = &self.rig.models[model];
        let rig = &self.rig;
        let above = |&b: &usize| rig.at(b)[1] > rig.at(rig.chest)[1];
        let neck = rig.trunk.last().copied().filter(above);
        let under = flip(self.posed.at[neck.unwrap_or(rig.head)]);
        (m.bones.iter().zip(&m.model.bones))
            .map(|(&b, rest)| {
                if self.own && (rig.crown[b] || neck == Some(b)) {
                    return under.map(|v| [0., 0., 0., v]);
                }
                let t = self.posed.turns[b];
                let at = flip(sub(self.posed.at[b], turn(t, sub(rest.at, m.moved))));
                let axis = |v| flip(turn(t, v));
                let [x, y, z] = [axis([1., 0., 0.]), axis(UP), axis(AHEAD)];
                std::array::from_fn(|i| [x[i], y[i], z[i], at[i]])
            })
            .collect()
    }
    /// The same for the model of the controllers. One that is in no hand is
    /// nowhere to be seen.
    pub fn controllers(&self) -> [Matrix; 2] {
        self.held.map(|held| {
            held.map_or([[0.; 4]; 3], |Held { at, turn: t, size }| {
                let axis = |v| flip(turn(t, v)).map(|v| v * size);
                let [x, y, z] = [axis([1., 0., 0.]), axis(UP), axis(AHEAD)];
                let at = flip(at);
                std::array::from_fn(|i| [x[i], y[i], z[i], at[i]])
            })
        })
    }
    /// The lowest and highest corners of what is there of some of their
    /// models, as the desktop has its axes.
    pub fn bounds(&self, models: std::ops::Range<usize>) -> [Point; 2] {
        self.reach(models, |_| true)
    }
    /// The same of their head, with what they have on it.
    pub fn head(&self) -> [Point; 2] {
        self.reach(0..self.rig.models.len(), |bone| self.rig.crown[bone])
    }
    /// And of what hangs on some of the rig's bones.
    fn reach(&self, models: std::ops::Range<usize>, counts: impl Fn(usize) -> bool) -> [Point; 2] {
        let (mut low, mut high) = ([f32::INFINITY; 3], [f32::NEG_INFINITY; 3]);
        for i in models {
            let bones = self.bones(i);
            let ours = &self.rig.models[i].bones;
            for p in &self.rig.models[i].model.parts {
                for (corner, rest) in p.corners.iter().zip(&p.rest) {
                    // The bone that has the most of it says where it is.
                    let most = (0..4).max_by_key(|&k| rest.weights[k]).unwrap_or(0);
                    let most = rest.bones[most] as usize;
                    if !counts(ours[most]) {
                        continue;
                    }
                    let bone = Pose(bones[most]);
                    let at = bone.apply([corner[0], corner[1], corner[2]]);
                    for k in 0..3 {
                        low[k] = low[k].min(at[k]);
                        high[k] = high[k].max(at[k])
                    }
                }
            }
        }
        [low, high]
    }
    /// Between their eyes, as the desktop has its axes.
    pub fn eyes(&self) -> Matrix {
        let head = self.rig.head;
        let at = self.posed.point(&self.rig, head, self.rig.eyes);
        let at = flip(at);
        let t = self.posed.turns[head];
        let axis = |v| flip(turn(t, v));
        let [x, y, z] = [axis([-1., 0., 0.]), axis(UP), axis([0., 0., -1.])];
        std::array::from_fn(|i| [x[i], y[i], z[i], at[i]])
    }
}
/// What of a figure says where its eyes are, before it is anywhere.
#[derive(Clone, Copy, Debug, PartialEq)]
#[cfg_attr(test, derive(serde::Serialize))]
pub struct Build {
    /// How large it is for someone as tall as people are.
    pub small: f32,
    /// Without hips it has its eyes where the seat does.
    pub sits: Option<Sits>,
}
/// How long the back and the thighs are, how thick what they sit on and lean
/// on is, and how far the eyes are from the head's own place.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
#[cfg_attr(test, derive(serde::Serialize))]
pub struct Sits {
    pub long: f32,
    pub thigh: f32,
    pub thick: [f32; 2],
    pub eyes: Point,
}
impl Default for Build {
    fn default() -> Self {
        Self {
            small: 1.,
            sits: None,
        }
    }
}
impl Build {
    /// How far below the eyes a ring is, for someone as tall as people are.
    pub fn waist(&self) -> f32 {
        if self.sits.is_some() { WAIST } else { LEGLESS }
    }
    /// How high the eyes are of whoever stands.
    pub fn tall(&self) -> f32 {
        self.small * TALL
    }
    /// Where the eyes are, from the seat's, of whoever looks ahead there.
    fn eyes(&self, rest: &Rest) -> Point {
        let Some(sits) = self.sits else {
            return [0.; 3];
        };
        // Their head is where it is as they lean back, but upright.
        let leant = turn(about([1., 0., 0.], -rest.lean), sits.eyes);
        let moved = sub(leant, sits.eyes).map(|v| v * self.small);
        let [_, head] = seat(rest, sits.long, sits.thigh, sits.thick, moved);
        add(head, sits.eyes, 1.)
    }
    /// The same as the desktop has its axes.
    pub fn eyes_in(&self, rest: &Rest) -> Point {
        flip(self.eyes(rest))
    }
}
/// Where the hips and the head of someone who sits are: the hips stay on the
/// seat, and the head goes where `moved` takes it from leaning back, as far as
/// their back lets it.
fn seat(rest: &Rest, long: f32, thigh: f32, thick: [f32; 2], moved: Point) -> [Point; 2] {
    let ([up, off], [below, behind]) = (rest.back(), thick);
    // Of one who lies flat, only their back is on something.
    let along = (below - rest.lean.sin() * behind) / rest.lean.cos().max(0.05);
    let along = along.clamp(-below, below);
    let mut hips = add(add(rest.corner(), off, behind), up, along);
    // Knees come over the edge. Whoever is too short for that slides ahead,
    // and leans back farther.
    let mut lean = rest.lean;
    if !rest.lying {
        let slides = (rest.front + SHIN - hips[2] - thigh).clamp(0., long * 0.6);
        hips[2] += slides;
        lean = (lean.sin() + slides / long).min(0.95).asin()
    }
    let (s, c) = lean.sin_cos();
    let line = add([0., c * long, -s * long], moved, 1.);
    let flat = line[1].hypot(line[2]);
    let back = (-line[2]).atan2(line[1]).clamp(-BOWS[0], lean);
    let aside = line[0].atan2(flat).clamp(-BOWS[1], BOWS[1]);
    let far = length(line).clamp(long * SLUMPS, long);
    let ((s, c), (x, flat)) = (back.sin_cos(), aside.sin_cos());
    [hips, add(hips, [x, c * flat, -s * flat], far)]
}
/// Where the hips of our own are, whose head has to be where ours is: they stay
/// where the seat has them as far as their back lets them. Whoever is lower
/// than that slides ahead, and whoever bends over far enough is behind it.
fn slouch(rest: &Rest, long: f32, thigh: f32, [below, behind]: [f32; 2], head: Point) -> Point {
    let up = below - rest.cushion;
    let back = behind - rest.back;
    let home = if rest.lying {
        back
    } else {
        back.max(rest.front + SHIN - thigh)
    };
    let [least, most] = [SLUMPS, 1.].map(|k| {
        let long = long * k;
        (long * long - (head[1] - up).powi(2)).max(0.).sqrt()
    });
    let ahead = home - head[2];
    let ahead = if ahead < 0. {
        (least + 2. * ahead).max(ahead.min(-least))
    } else {
        ahead.max(least)
    };
    [0., up, (head[2] + ahead.clamp(-most, most)).max(back)]
}
fn place(leg: &Leg, bent: &Bent, from: Point, goal: &mut Posed, set: &mut [bool]) {
    let bones = [leg.upper, leg.lower, leg.foot];
    for (bone, at) in bones.into_iter().zip([from, bent.joint, bent.end]) {
        goal.at[bone] = at;
        set[bone] = true
    }
    [goal.turns[leg.upper], goal.turns[leg.lower]] = bent.turns
}
/// What an arm does that has no hand to reach for.
#[derive(Clone, Copy)]
enum Idle {
    /// It swings this far ahead, for so much of a walk. Or it lies on a ring, there
    /// and turned like this, by so much.
    Hangs {
        swings: [f32; 2],
        ring: (Point, Turn, f32),
    },
    /// It lies on the seat's, or on the legs of someone with hips here.
    Sits(Rest, Point),
}
/// An arm toward its hand, or to where it rests.
#[allow(clippy::too_many_arguments)]
fn reach(
    rig: &Rig,
    arm: &Arm,
    side: f32,
    hand: Option<(Point, Turn)>,
    idle: Idle,
    chest: Turn,
    goal: &mut Posed,
    set: &mut [bool],
) {
    let ways = [rig.way(arm.upper, arm.lower), rig.way(arm.lower, arm.hand)];
    let long: f32 = ways.into_iter().map(length).sum();
    let from = goal.at[arm.upper];
    let to = match (&hand, idle) {
        (Some(hand), _) => hand.0,
        (None, Idle::Hangs { swings, ring }) => {
            let [ahead, much] = swings;
            // Bent a little as it comes forward, and hardly as it goes back.
            let by = [side * 0.22, -1., 0.1 + 0.04 * much + ARMS * ahead];
            let bent = 0.96 - 0.03 * much - 0.09 * ahead.max(0.);
            let hangs = add(from, turn(chest, unit(by)), long * bent);
            lerp(hangs, ring.0, ring.2)
        }
        (None, Idle::Sits(rest, hips)) => match rest.arms {
            Some(arms) if from[2] + long * 0.6 < arms.front + 0.1 => [
                side * (arms.apart + arms.wide / 2.),
                LIES - arms.top,
                (from[2] + long * 0.55).min(arms.front - 0.03),
            ],
            // Beside whoever lies flat.
            _ if rest.lean > FLAT => {
                let out = side * (0.16 + rig.back);
                [out, LIES - rest.cushion, from[2] + long * 0.8]
            }
            // On the thighs, as far down those as is easy.
            _ => {
                let leg = &rig.legs[(side < 0.) as usize];
                let (hip, knee) = leg.as_ref().map_or_else(
                    || {
                        (
                            add(hips, [side, 0., 0.], 0.12),
                            add(hips, [side * 0.12, 0., long * 0.5], 1.),
                        )
                    },
                    |l| (goal.at[l.upper], goal.at[l.lower]),
                );
                let along = sub(knee, hip);
                let over = add(hip, UP, rig.thigh + LIES);
                // Where the thigh leaves what the arm reaches.
                let off = sub(over, from);
                let [a, b] = [dot(along, along).max(1e-6), dot(along, off)];
                let c = dot(off, off) - (long * 0.93).powi(2);
                let far = ((b * b - a * c).max(0.).sqrt() - b) / a;
                add(over, along, far.clamp(0., 0.85))
            }
        },
    };
    let mut from = from;
    if let Some(shoulder) = arm.shoulder {
        let rest = turn(chest, unit(ways[0]));
        let shrug = mix(NONE, between(rest, unit(sub(to, from))), SHRUG);
        goal.turns[shoulder] = then(shrug, goal.turns[shoulder]);
        set[shoulder] = true;
        from = goal.point(rig, shoulder, rig.at(arm.upper))
    }
    let [x, y, z] = ELBOW;
    let pole = turn(chest, [side * x, y, z]);
    let bent = bend(ways, [0., 0., -1.], from, to, pole);
    for (bone, at) in [
        (arm.upper, from),
        (arm.lower, bent.joint),
        (arm.hand, bent.end),
    ] {
        goal.at[bone] = at;
        set[bone] = true
    }
    let [upper, lower] = bent.turns;
    goal.turns[arm.upper] = upper;
    // The forearm goes half the way round with the hand.
    let turned = match (hand, idle) {
        (Some(hand), _) => hand.1,
        (None, Idle::Hangs { ring, .. }) => mix(lower, then(ring.1, back(arm.palm)), ring.2),
        // Flat on what it lies on.
        (None, Idle::Sits(..)) => {
            then(frame([-side * 0.15, 0., 1.], [0., -1., 0.]), back(arm.palm))
        }
    };
    let round = twist(then(back(lower), turned), unit(ways[1]));
    goal.turns[arm.lower] = then(lower, mix(NONE, round, 0.5));
    goal.turns[arm.hand] = turned;
    goal.follow(rig, set)
}
/// What acts on the end of one bone in a chain.
struct Pull<'a> {
    chain: &'a Chain,
    from: Point,
    along: Point,
    long: f32,
    clear: &'a [f32],
    round: &'a [[Point; 2]],
    out: Option<Point>,
    thick: f32,
    stance: Stance,
}
impl Pull<'_> {
    fn goal(&self) -> Point {
        unit(lerp(self.along, DOWN, self.chain.gravity))
    }
    fn step(&self, [at, speed]: &mut [Point; 2], h: f32) {
        let [limp, firm] = SWINGS;
        let w = TAU * (limp + (firm - limp) * self.chain.stiffness);
        let goal = add(self.from, self.goal(), self.long);
        *speed = add(*speed, sub(goal, *at), w * w * h);
        let slow = 1. / (1. + 2. * self.chain.drag.max(0.05) * w * h);
        *speed = speed.map(|v| v * slow);
        let before = *at;
        *at = add(*at, *speed, h);
        for (&[a, b], &clear) in self.round.iter().zip(self.clear) {
            let on = nearest(*at, a, b);
            let off = sub(*at, on);
            if length(off) >= clear {
                continue;
            }
            *at = match self.out {
                Some(out) => {
                    let along = dot(off, out);
                    let far = clear * clear - dot(off, off) + along * along;
                    add(*at, out, far.sqrt() - along)
                }
                None => add(on, unit(off), clear),
            }
        }
        match self.stance {
            Stance::Shown => {}
            Stance::Standing { floor, .. } => at[1] = at[1].max(self.thick - floor),
            Stance::Seated(rest) => *at = rest.keep(*at, self.thick),
        }
        let mut along = unit(sub(*at, self.from));
        let angle = dot(along, self.along).clamp(-1., 1.).acos();
        if angle > self.chain.limit {
            let part = mix(NONE, between(self.along, along), self.chain.limit / angle);
            along = turn(part, self.along)
        }
        *at = add(self.from, along, self.long);
        // What stopped it takes its speed too, but not more than it had.
        if h > 0. {
            let moved = sub(*at, before).map(|v| v / h);
            let most = length(*speed);
            *speed = if length(moved) > most {
                unit(moved).map(|v| v * most)
            } else {
                moved
            }
        }
    }
}
