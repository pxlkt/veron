//! How someone walks: what their feet do, and what the rest of the body does
//! with them, worked out from how their head moves over the floor. It is the
//! same whether they walk through their own room, are carried by a stick, or
//! are someone else in a lobby. web/src/avatar/gait.ts is the same in the browser.
//!
//! One round is two steps. The left foot leaves the floor as it begins and
//! the right one half a round later, and one that is on the floor stays where
//! it is until it leaves.
use super::turn::*;
use crate::geom::{dot, wrap};
use std::f32::consts::{PI, TAU};

/// They walk from the one speed on, in meters a second, and stand below the
/// other. All that comes with it is there in full from `FULL`.
const WALKS: [f32; 2] = [0.3, 0.15];
const FULL: f32 = 0.7;
/// Nobody goes faster. More than that is a frame that took long.
const FASTEST: f32 = 4.;
/// How soon the measured speed follows, and what they lean by.
const FOLLOWS: f32 = 9.;
const LATE: f32 = 3.;
/// A foot of someone who stands steps once it is this far from where it
/// belongs, in lengths of a leg, or turned this far from the body. It takes so long.
const STRAY: f32 = 0.18;
const PIVOT: f32 = 0.6;
const STEP: f32 = 0.26;
/// Further than this it belongs somewhere else.
const JUMP: f32 = 0.7;
/// How high a foot goes, in lengths of a leg: at any speed, and with it.
const LIFT: [f32; 2] = [0.075, 0.05];
/// How far the toes point up as a foot lands and down as it leaves, and how
/// far the ball of the foot is from the ankle.
const HEEL: f32 = 0.3;
const TOES: f32 = 0.65;
const BALL: f32 = 0.14;
/// Going sideways, one foot passes in front of the other by this much.
const PASS: f32 = 0.11;
/// How much of what a leg lacks at its longest step the hips go down for. The
/// heel that has left the floor already makes up for the rest.
const SINK: f32 = 0.65;
/// How high someone without legs hops, in lengths of the legs they lack.
const HOP: f32 = 0.09;
/// Legs that hang trail behind by the way that takes so many seconds, and their
/// toes point down this far.
const TRAILS: f32 = 0.12;
const POINTS: f32 = 0.6;

#[derive(Clone, Copy, Debug)]
struct Foot {
    at: Point,
    from: Point,
    yaw: f32,
    /// How far the toes point down.
    roll: f32,
    /// How far through its step it is.
    step: f32,
}
#[derive(Default)]
pub struct Gait {
    was: Option<Point>,
    /// Over the floor, and the same a little later.
    speed: Point,
    late: Point,
    walks: bool,
    /// How much their legs hang, over the floor or in water.
    air: f32,
    /// How far through a round they are, and how far they came just now.
    round: f32,
    by: f32,
    feet: [Option<Foot>; 2],
    pub now: Stride,
}
/// What there is to know of a step, for all that goes along with it.
#[derive(Clone, Copy, Debug, Default)]
pub struct Stride {
    /// How much of a walk it is, from 0 to 1.
    pub much: f32,
    /// Which way they go, and how far that is ahead and to the left.
    way: Point,
    along: [f32; 2],
    /// How far they get in one round, and the share of it that a foot is off
    /// the floor for.
    long: f32,
    air: f32,
    /// How far a foot is ahead of the hips when it lands.
    lead: f32,
    /// How far ahead the left leg is, from -1 to 1. The right one is as far
    /// behind.
    pub left: f32,
    /// How far the eyes go up, and what the hips go from under the head by.
    pub up: f32,
    pub lean: Point,
    pub sway: f32,
}
impl Stride {
    /// How far a leg is ahead as the body sees it, which is what the trunk
    /// and the arms go against.
    pub fn swing(&self) -> f32 {
        self.left * self.along[0] * self.much
    }
    /// How much further round the body is than the head, which faces `yaw`:
    /// someone who goes aside turns that way a little, and away from it if
    /// they back off.
    pub fn round(&self, yaw: f32) -> f32 {
        let off = wrap(self.way[0].atan2(self.way[2]) - yaw);
        0.4 * (2. * off).sin() * self.much
    }
}
impl Gait {
    /// How far they got just now, over the floor.
    pub fn got(&self, since: f32) -> Point {
        self.speed.map(|v| v * since)
    }
    /// They sit, or are only shown.
    pub fn stop(&mut self) {
        *self = Self::default()
    }
    /// Go on to where their head is now. `legs` is how long those are, or
    /// would be if they had any, and `yaw` is where the body faces. Nobody walks
    /// by as much as their legs hang, which `air` is.
    pub fn go(&mut self, head: Point, yaw: f32, legs: f32, has: bool, air: f32, since: f32) {
        if since <= 0. {
            return;
        }
        self.air = air;
        let moved = self.was.map_or([0.; 3], |was| sub(head, was));
        let moved = [moved[0], 0., moved[2]];
        self.was = Some(head);
        if length(moved) > JUMP {
            (self.speed, self.late) = ([0.; 3], [0.; 3])
        } else {
            let fast = length(moved) / since;
            let now = moved.map(|v| v / since * (FASTEST / fast.max(FASTEST)));
            let soon = |k: f32| 1. - (-since * k).exp();
            self.speed = lerp(self.speed, now, soon(FOLLOWS));
            self.late = lerp(self.late, self.speed, soon(LATE))
        }
        let fast = length(self.speed);
        let walked = self.walks;
        self.walks = fast > WALKS[walked as usize];
        let way = unit(self.speed);
        let (s, c) = yaw.sin_cos();
        let along = [way[0] * s + way[2] * c, way[0] * c - way[2] * s];
        // Legs swing at their own pace: longer ones take fewer steps, and
        // more speed is in part a longer step and in part a quicker one.
        let pace = fast / (9.81 * legs).sqrt();
        let short = (1. - 0.25 * along[1].abs()) * (1. - 0.2 * (-along[0]).max(0.));
        let air = 0.36 + 0.12 * pace.min(1.);
        let long = (2. * pace.powf(0.6) * legs * short).min(legs / (1. - air));
        let lead = long * (1. - air) / 2.;
        if self.walks && !walked {
            // The foot that is further behind goes first.
            let behind = self.feet.map(|f| f.map_or(0., |f| dot(f.at, way)));
            self.round = if behind[1] < behind[0] { 0.5 } else { 0. }
        }
        self.by = if self.walks {
            fast * since / long.max(1e-3)
        } else {
            0.
        };
        self.round = (self.round + self.by).fract();
        let much = (fast / FULL).min(1.);
        let much = much * much * (3. - 2. * much) * (1. - self.air);
        let (left, over) = (TAU * (self.round - air / 2.)).sin_cos();
        let low = legs - (legs * legs - lead * lead).max(0.).sqrt();
        let lean = add([0.; 3], self.speed, 0.03);
        let lean = add(lean, sub(self.speed, self.late), 0.07);
        let most = 0.14 / length(lean).max(0.14);
        self.now = Stride {
            much,
            way,
            along,
            long,
            air,
            lead,
            left,
            // Highest as one leg passes the other.
            up: if has {
                -SINK * low * (0.25 + 0.75 * left * left) * much
            } else {
                HOP * legs * (1. - left * left) * much
            },
            lean: lean.map(|v| v * most * legs * (1. - self.air)),
            // Over the leg that is on the floor.
            sway: -over * legs * much * if has { 0.028 } else { 0.1 },
        }
    }
    /// Where the ankle of a foot is that belongs at `home` while they stand,
    /// and how the foot is turned. The left one is 0.
    pub fn foot(
        &mut self,
        i: usize,
        home: Point,
        yaw: f32,
        legs: f32,
        since: f32,
    ) -> (Point, Turn) {
        let now = self.now;
        let steps = self.feet[1 - i].is_some_and(|f| f.step < 1.);
        let far = |f: &Foot| length(sub([home[0], f.at[1], home[2]], f.at));
        let mut foot = self.feet[i]
            .filter(|f| far(f) < JUMP.max(legs))
            .unwrap_or(Foot {
                at: home,
                from: home,
                yaw,
                roll: 0.,
                step: 1.,
            });
        let side = if i == 0 { 1. } else { -1. };
        let ahead = |yaw: f32| [yaw.sin(), 0., yaw.cos()];
        let part = (self.round + i as f32 / 2.).fract();
        let up = self.walks && part < now.air;
        if foot.step >= 1. {
            let off = far(&foot) > STRAY * legs || wrap(yaw - foot.yaw).abs() > PIVOT;
            // One that would only just get off the floor waits for its turn.
            if (up && part < now.air * 0.7) || (!self.walks && off && !steps) {
                (foot.from, foot.step) = (foot.at, 0.)
            }
        }
        if foot.step < 1. {
            // How much of what is left of the step they do now.
            let left = now.air - (part - self.by);
            let by = if up {
                self.by / left.max(1e-6)
            } else {
                since / STEP / (1. - foot.step)
            };
            let by = by.min(1.);
            foot.step = if by < 1. {
                foot.step + (1. - foot.step) * by
            } else {
                1.
            };
            foot.yaw += wrap(yaw - foot.yaw) * by;
            let mut to = home;
            if self.walks {
                // Where the hips will be by then, and ahead of that.
                let still = (now.air - part).max(0.) * now.long;
                to = add(to, now.way, now.lead + still);
                to = add(to, ahead(yaw), side * PASS * legs * now.along[1].abs())
            }
            let t = foot.step;
            foot.at = lerp(foot.from, to, t * t * (3. - 2. * t));
            let high = LIFT[0] + LIFT[1] * now.much;
            foot.at[1] += high * legs * (PI * t).sin();
        }
        // The heel leaves the floor first and is back on it first.
        let smooth = |t: f32| t * t * (3. - 2. * t);
        let roll = if !self.walks {
            0.
        } else if foot.step < 1. {
            TOES + (-HEEL - TOES) * smooth(foot.step)
        } else {
            let t = (part - now.air).max(0.) / (1. - now.air);
            TOES * smooth(((t - 0.55) / 0.45).max(0.)) - HEEL * (1. - t / 0.15).max(0.)
        };
        let roll = roll * now.along[0].max(0.) * now.much;
        if self.air > 0. {
            let behind = add(home, self.late, -TRAILS);
            foot.at = lerp(foot.at, behind, self.air);
            foot.yaw += wrap(yaw - foot.yaw) * self.air
        }
        foot.roll += (roll - foot.roll) * (1. - (-since * 25.).exp());
        self.feet[i] = Some(foot);
        let (s, c) = foot.roll.max(0.).sin_cos();
        let mut at = add(foot.at, ahead(foot.yaw), BALL * legs * (1. - c));
        at[1] += BALL * legs * s;
        (
            at,
            then(
                about([0., 1., 0.], foot.yaw),
                about([1., 0., 0.], foot.roll + POINTS * self.air),
            ),
        )
    }
}
