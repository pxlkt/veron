//! Someone in their avatar, as they are at this moment. The head goes where
//! theirs is, the hands reach for theirs, and the rest follows from the seat
//! they are in, or from how they walk. web/src/avatar/figure.ts is the same in the browser.
//!
//! All of it is worked out as the model has its axes, y up and facing +z,
//! from where the seat's eyes are.
use super::{
    gait::Gait,
    rig::{Arm, Chain, Leg, Rig, Shift},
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
    Standing {
        floor: f32,
    },
    Seated(Rest),
}
#[derive(Clone, Copy, Debug, PartialEq, serde::Serialize)]
pub struct Rest {
    /// How far down the cushion is.
    pub cushion: f32,
    /// How far ahead the hips are when they sit as they should.
    pub hips: f32,
    /// How far down the floor is, or what the legs lie on.
    pub feet: f32,
    /// The legs lie along it.
    pub lying: bool,
}
/// What is known of them now.
#[derive(Clone, Copy, Debug)]
pub struct Now<'a> {
    /// Where their eyes are, and where their hands point from.
    pub head: Matrix,
    pub hands: [Option<Matrix>; 2],
    /// How far each finger is curled, from the thumb on.
    pub curls: [[f32; 5]; 2],
    pub stance: Stance,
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
    face: Face,
    fresh: bool,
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
/// People's eyes are about this high. Someone in a smaller body reaches less
/// far with it.
const TALL: f32 = 1.5;
/// A laser starts this far ahead of the wrist and above it.
const WRIST: [f32; 2] = [0.12, 0.03];
/// Where elbows point: out, down and back.
const ELBOW: Point = [0.35, -0.8, -0.45];
/// How much the shoulder goes along with the arm.
const SHRUG: f32 = 0.14;
/// Of the head's turning, the share that each of these has.
const FOLLOW: [f32; 2] = [0.22, 0.55];
/// How far a relaxed finger is curled.
pub const RELAXED: [f32; 5] = [0.15, 0.2, 0.25, 0.3, 0.35];
/// How far each bone of a finger turns when it is curled, and of a thumb.
const CURL: [f32; 3] = [1.25, 1.6, 1.1];
const THUMB: [f32; 3] = [0.35, 0.5, 0.8];
/// A body turns once the head has gone this far round.
const ROUND: f32 = 0.7;
/// The hips go round with a leg that is ahead by this much, and the chest the
/// other way.
const TWIST: f32 = 0.13;
/// How far arms swing against the legs, in arm's lengths.
const ARMS: f32 = 0.42;
/// How long it takes to sit down or to get up.
const RISE: f32 = 0.45;
/// How long the legs would be of someone who has none, for how high the eyes are.
const LEGS: f32 = 0.7;
/// A tail behind someone who sits goes round to the side: at its root, and
/// along the rest of it.
const ASIDE: [f32; 2] = [1.3, 1.2];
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
        let ground = match now.stance {
            Stance::Shown => f32::MIN,
            Stance::Standing { floor } => -floor,
            Stance::Seated(rest) if rest.lying => -rest.cushion,
            Stance::Seated(rest) => -rest.feet,
        };
        self.swing(goal, ground, since, self.fresh || far);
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
        for (arm, side) in self.rig.arms.iter().zip([1., -1.]) {
            let Some(arm) = arm else { continue };
            let way = unit(self.rig.way(arm.upper, arm.lower));
            let down = unit([side * 0.54, -0.84, 0.04]);
            // One that was made with its arms down stays as it is.
            if way[1] > down[1] {
                goal.turns[arm.upper] = between(way, down);
                set[arm.upper] = true;
                goal.follow(&self.rig, set)
            }
            self.curl(arm, RELAXED, goal, set)
        }
    }
    fn sit(&mut self, now: &Now, since: f32, goal: &mut Posed, set: &mut [bool]) {
        let rig = &self.rig;
        let (mut eyes, look) = placed(now.head);
        let small = (rig.eyes[1] / TALL).clamp(0.2, 1.);
        let base = rig.at(rig.head);
        let to_eyes = sub(rig.eyes, base);
        // Whoever is shorter than the seat's eyes are high sits lower.
        match now.stance {
            Stance::Seated(rest) if let Some(hips) = rig.hips => {
                let high = rig.eyes[1] - rig.at(hips)[1] + rig.seat;
                eyes[1] -= (rest.cushion - high).max(0.)
            }
            Stance::Standing { floor } => {
                eyes[1] = (eyes[1] + floor) * (rig.eyes[1] / TALL).min(1.) - floor
            }
            _ => {}
        }
        let legs = rig.legs.iter().flatten();
        let legs =
            legs.map(|l| length(rig.way(l.upper, l.lower)) + length(rig.way(l.lower, l.foot)));
        let legs = legs.reduce(f32::max);
        let long_legs = legs.unwrap_or(rig.eyes[1] * LEGS).max(0.05);
        if let Stance::Standing { .. } = now.stance {
            let (at, has) = (eyes, legs.is_some());
            self.gait.go(at, self.yaw, long_legs, has, since)
        } else {
            self.gait.stop()
        }
        let stride = self.gait.now;
        eyes[1] += stride.up;
        let head = sub(eyes, turn(look, to_eyes));
        // They face where the head does, seen from above. Of one that looks
        // straight up or down, its top says where.
        let (nose, top) = (turn(look, AHEAD), turn(look, UP));
        let facing = add(nose, top, -nose[1]);
        let yaw = facing[0].atan2(facing[2]);
        let yaw = yaw + stride.round(yaw);
        let seated = matches!(now.stance, Stance::Seated(_)) && rig.hips.is_some();
        if seated {
            self.yaw = 0.
        } else if rig.hips.is_none() || self.fresh {
            self.yaw = yaw
        } else {
            let off = crate::geom::wrap(yaw - self.yaw);
            let past = off - off.clamp(-ROUND, ROUND);
            let soon = 1.5 + 5. * stride.much;
            self.yaw += past + (off - past) * (1. - (-since * soon).exp())
        }
        let body = about(UP, self.yaw);

        // The trunk goes from the hips to the head in a line.
        let first = rig.trunk.first().copied().unwrap_or(rig.head);
        let way = rig.way(first, rig.head);
        let long = length(way);
        let hips = match now.stance {
            _ if rig.hips.is_none() => sub(head, turn(body, way)),
            Stance::Seated(rest) => seat(head, long, rest, rig.seat),
            Stance::Standing { floor } => {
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
        let trunk = if rig.trunk.is_empty() {
            look
        } else {
            then(between(unit(turn(body, way)), unit(line)), body)
        };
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
        goal.at[rig.head] = head;
        goal.turns[rig.head] = look;
        set[rig.head] = true;
        goal.follow(rig, set);

        let chest = goal.turns[rig.chest];
        for i in 0..2 {
            let side = if i == 0 { 1. } else { -1. };
            if let Some(arm) = &rig.arms[i] {
                let hand = now.hands[i].map(|m| {
                    let (at, turned) = placed(m);
                    let [ahead, over] = WRIST;
                    let wrist = add(
                        add(at, turn(turned, AHEAD), -ahead),
                        turn(turned, UP),
                        -over,
                    );
                    let (eyes_then, _) = placed(now.head);
                    let wrist = add(eyes, sub(wrist, eyes_then), small);
                    // The fingers go where the laser does, and the palms
                    // face each other.
                    let palm = frame(turn(turned, AHEAD), turn(turned, [-side, 0., 0.]));
                    (wrist, then(palm, back(arm.palm)))
                });
                // They hang, and swing against the legs.
                let swing = (!seated).then_some([-side * stride.swing(), stride.much]);
                reach(rig, arm, side, hand, [hips, line], swing, chest, goal, set);
                self.curl(arm, rig.grips[i].unwrap_or(now.curls[i]), goal, set)
            }
        }
        self.stand(now.stance, still, long_legs, since, goal, set);
        if seated {
            self.tuck(goal, set)
        }
    }
    fn curl(&self, arm: &Arm, curls: [f32; 5], goal: &mut Posed, set: &mut [bool]) {
        for (i, finger) in arm.fingers.iter().enumerate() {
            let most = if i == 0 { THUMB } else { CURL };
            let mut by = NONE;
            for (k, &(bone, axis)) in finger.iter().enumerate() {
                by = then(by, about(axis, most[k.min(2)] * curls[i].clamp(0., 1.)));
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
                    let x = from[0] + side * 0.03;
                    let ways = [rig.way(leg.upper, leg.lower), rig.way(leg.lower, leg.foot)];
                    let [thigh, shin] = ways.map(length);
                    let floor = ankle - rest.feet;
                    if rest.lying {
                        let to = [x, floor, from[2] + (thigh + shin) * 0.97];
                        (
                            to,
                            [side * 0.12, 1., 0.1],
                            about([1., 0., 0.], -FRAC_PI_2 * 0.85),
                        )
                    } else {
                        // Thighs along the cushion. Short legs do not reach
                        // the floor.
                        let y = floor.max(from[1] - shin * 0.96);
                        let to = [x, y, from[2] + thigh * 0.98];
                        (to, [side * 0.1, 1., 0.6], NONE)
                    }
                }
                Stance::Standing { floor } => {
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
    /// A tail that would go through the back of the seat goes round to a side.
    fn tuck(&self, goal: &mut Posed, set: &mut [bool]) {
        let (Some(&root), Some(&tip)) = (self.rig.tail.first(), self.rig.tail.last()) else {
            return;
        };
        let way = self.rig.way(root, tip);
        if way[2] > -0.6 * length(way) {
            return;
        }
        let rest = self.rig.tail.len().max(2) - 1;
        let mut by = goal.turns[root];
        for (i, &bone) in self.rig.tail.iter().enumerate() {
            let angle = if i == 0 {
                ASIDE[0]
            } else {
                ASIDE[1] / rest as f32
            };
            by = then(by, about(UP, angle));
            let above = self.rig.bones[bone].above.unwrap_or(bone);
            goal.at[bone] = goal.point(&self.rig, above, self.rig.at(bone));
            goal.turns[bone] = by;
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
    fn swing(&mut self, goal: Posed, ground: f32, since: f32, fresh: bool) {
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
                ground,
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
    /// desktop has its axes, from the seat's eyes.
    pub fn bones(&self, model: usize) -> Vec<Matrix> {
        let m = &self.rig.models[model];
        (m.bones.iter().zip(&m.model.bones))
            .map(|(&b, rest)| {
                let t = self.posed.turns[b];
                let at = flip(sub(self.posed.at[b], turn(t, rest.at)));
                let axis = |v| flip(turn(t, v));
                let [x, y, z] = [axis([1., 0., 0.]), axis(UP), axis(AHEAD)];
                std::array::from_fn(|i| [x[i], y[i], z[i], at[i]])
            })
            .collect()
    }
    /// The lowest and highest corners of what is there of some of their
    /// models, as the desktop has its axes.
    pub fn bounds(&self, models: std::ops::Range<usize>) -> [Point; 2] {
        let (mut low, mut high) = ([f32::INFINITY; 3], [f32::NEG_INFINITY; 3]);
        for i in models {
            let bones = self.bones(i);
            for p in &self.rig.models[i].model.parts {
                for (corner, rest) in p.corners.iter().zip(&p.rest) {
                    // The bone that has the most of it says where it is.
                    let most = (0..4).max_by_key(|&k| rest.weights[k]).unwrap_or(0);
                    let bone = Pose(bones[rest.bones[most] as usize]);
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
        let at = flip(self.posed.point(&self.rig, head, self.rig.eyes));
        let t = self.posed.turns[head];
        let axis = |v| flip(turn(t, v));
        let [x, y, z] = [axis([-1., 0., 0.]), axis(UP), axis([0., 0., -1.])];
        std::array::from_fn(|i| [x[i], y[i], z[i], at[i]])
    }
}
/// Where the hips of someone who sits are, so that their back is as long as
/// it is: on the cushion, as near as can be to where they belong.
fn seat(head: Point, long: f32, rest: Rest, thick: f32) -> Point {
    let y = thick - rest.cushion;
    let up = head[1] - y;
    let x = head[0].clamp(-0.12, 0.12);
    let aside = head[0] - x;
    let flat = long * long - up * up - aside * aside;
    if up > 0. && flat < 0. {
        // They get up a little.
        let up = (long * long - aside * aside).max(0.).sqrt();
        return [x, (head[1] - up).max(y), head[2]];
    }
    let off = flat.max(0.).sqrt();
    let ways = [head[2] + off, head[2] - off];
    let near = |z: f32| (z - rest.hips).abs();
    let z = if near(ways[0]) < near(ways[1]) || rest.lying {
        ways[0]
    } else {
        ways[1]
    };
    [x, y, z]
}
fn place(leg: &Leg, bent: &Bent, from: Point, goal: &mut Posed, set: &mut [bool]) {
    let bones = [leg.upper, leg.lower, leg.foot];
    for (bone, at) in bones.into_iter().zip([from, bent.joint, bent.end]) {
        goal.at[bone] = at;
        set[bone] = true
    }
    [goal.turns[leg.upper], goal.turns[leg.lower]] = bent.turns
}
/// An arm toward its hand, or to where it rests.
#[allow(clippy::too_many_arguments)]
fn reach(
    rig: &Rig,
    arm: &Arm,
    side: f32,
    hand: Option<(Point, Turn)>,
    [hips, line]: [Point; 2],
    swing: Option<[f32; 2]>,
    chest: Turn,
    goal: &mut Posed,
    set: &mut [bool],
) {
    let ways = [rig.way(arm.upper, arm.lower), rig.way(arm.lower, arm.hand)];
    let long: f32 = ways.into_iter().map(length).sum();
    let from = goal.at[arm.upper];
    let to = hand.map(|h| h.0).unwrap_or_else(|| {
        if let Some([ahead, much]) = swing {
            // Bent a little as it comes forward, and hardly as it goes back.
            let by = [side * 0.22, -1., 0.1 + 0.04 * much + ARMS * ahead];
            let bent = 0.96 - 0.03 * much - 0.09 * ahead.max(0.);
            add(from, turn(chest, unit(by)), long * bent)
        } else {
            // On the thighs, or beside them if those lie flat.
            let ahead = unit(add(
                AHEAD,
                line,
                -dot(AHEAD, unit(line)) * 0.6 / length(line).max(0.1),
            ));
            let on = add(hips, ahead, long * 0.55);
            [on[0] + side * 0.15, on[1] + rig.seat * 0.3, on[2]]
        }
    });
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
    let turned = hand.map_or(lower, |h| h.1);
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
    ground: f32,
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
            if length(off) < clear {
                *at = add(on, unit(off), clear)
            }
        }
        at[1] = at[1].max(self.ground);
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
