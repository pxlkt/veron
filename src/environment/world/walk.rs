//! Where one can walk in a world: its floors, and what stands on them. The
//! browser does the same in web/src/ui/walk.ts.
use super::{
    Point,
    waves::{Pool, Sea},
};
use crate::geom::{Matrix, Pose};

/// Two corners, in x and z.
pub type Area = [[f32; 2]; 2];
/// How wide someone who walks is, to either side.
const GIRTH: f32 = 0.18;
/// How high the eyes are of someone who stands and is as tall as people are.
pub const STANDS: f32 = 1.6;
/// Meters a second, how fast that is reached, and how fast it is lost.
pub const SPEED: f32 = 1.7;
/// Who runs is so many times as fast.
pub const RUN: f32 = 1.9;
/// How fast a jump leaves the floor, and what brings them back to it.
const LEAP: f32 = 3.;
const FALL: f32 = 9.8;
const STARTS: f32 = 6.;
const STOPS: f32 = 9.;
/// How much of the way up or down a step the eyes get in a second.
const CLIMB: f32 = 9.;
/// No step up is higher than this, and what is further down than that is
/// fallen to.
const STEP: f32 = 0.65;
const DROP: f32 = 0.45;
/// How far above the water the eyes of whoever fell into it stay.
const AFLOAT: f32 = 0.45;
/// And those of whoever swims, whom waves lift.
const SWIMS: f32 = 0.2;
/// Water carries all of someone who floats, none of whoever is this far above
/// where they float, and more the deeper they go. It also slows them down, which
/// is how soon they are done bobbing.
const GIVES: f32 = 0.35;
const DRAGS: f32 = 5.;
/// A wave does not throw anyone faster than this.
const HEAVES: f32 = 2.5;
/// Whoever comes down deep keeps their eyes this far above the water.
const GASPS: f32 = 0.08;
/// Knees that a floor under water bends push back by so much for each meter, and
/// stop as soon.
const KNEES: f32 = 160.;
const BENDS: f32 = 20.;
/// Kicking gets whoever floats up as fast as this.
const KICKS: f32 = 1.9;
/// Who is up to here in water, as a share of how tall they are, is slowed down
/// by this much of their speed, and carried along by it by this much.
const CHEST: f32 = 0.75;
const WADES: f32 = 0.55;
const CARRIED: f32 = 0.75;
/// A stick pushed less than this far is at rest.
const REST: f32 = 0.18;
/// Getting out of a seat takes this long.
const RISE: f32 = 0.7;
/// A stride is no longer than this, so that nobody steps through a wall.
const STRIDE: f32 = 0.05;

/// What a floor is, for whoever hears steps on it, in the order that
/// assets/ambience/steps.ogg has them.
#[derive(Clone, Copy, Debug, Default, PartialEq, serde::Deserialize)]
#[cfg_attr(test, derive(serde::Serialize))]
pub enum Tread {
    #[default]
    Wood,
    /// Outside, with nothing below.
    Boards,
    Carpet,
    /// In a hall.
    Tile,
}
/// Somewhere to stand.
#[derive(Clone, serde::Deserialize)]
#[cfg_attr(test, derive(serde::Serialize))]
#[serde(deny_unknown_fields)]
pub struct Floor {
    pub area: Area,
    /// How high it is where z is least, and how much it rises for each meter
    /// from there.
    pub height: f32,
    #[serde(default)]
    pub slope: f32,
    /// The middle and the radius of a circle that ends it as well.
    #[serde(default)]
    pub round: Option<([f32; 2], f32)>,
    #[serde(default)]
    pub tread: Tread,
}
impl Floor {
    pub fn new(area: Area, height: f32) -> Self {
        Self {
            area,
            height,
            slope: 0.,
            round: None,
            tread: Tread::Wood,
        }
    }
    pub fn of(self, tread: Tread) -> Self {
        Self { tread, ..self }
    }
    fn at(&self, [_, z]: [f32; 2]) -> f32 {
        self.height + self.slope * (z - self.area[0][1])
    }
    fn holds(&self, [x, z]: [f32; 2]) -> bool {
        let [a, b] = self.area;
        a[0] <= x
            && x <= b[0]
            && a[1] <= z
            && z <= b[1]
            && (self.round).is_none_or(|([mx, mz], r)| (x - mx).hypot(z - mz) <= r)
    }
}
#[derive(Default)]
#[cfg_attr(test, derive(serde::Serialize))]
pub struct Ground {
    /// Each lies over those before it.
    pub floors: Vec<Floor>,
    /// What is in the way.
    pub walls: Vec<Area>,
    /// How high the water is that whoever walks off the floors falls into.
    /// Without it the first floor goes on for ever.
    pub water: Option<f32>,
    /// Water that has a floor, to wade and swim in.
    pub pool: Option<Pool>,
}
impl Ground {
    pub fn floor(&self, at: [f32; 2]) -> f32 {
        self.under(at).unwrap_or(self.floors[0].at(at))
    }
    /// The floor there, unless there is only water.
    pub fn under(&self, at: [f32; 2]) -> Option<f32> {
        match self.floors.iter().rev().find(|f| f.holds(at)) {
            Some(floor) => Some(floor.at(at)),
            None if self.water.is_some() => None,
            None => Some(self.floors[0].at(at)),
        }
    }
    /// What the floor there is.
    pub fn tread(&self, at: [f32; 2]) -> Tread {
        let floor = self.floors.iter().rev().find(|f| f.holds(at));
        floor.unwrap_or(&self.floors[0]).tread
    }
    /// The water of the pool there, if it is over the floor.
    pub fn sea(&self, at: [f32; 2], tide: f32) -> Option<Sea> {
        let sea = self.pool.as_ref()?.at(at, tide)?;
        (sea.height > self.floor(at)).then_some(sea)
    }
    /// Where a ring is that someone has round their waist whose eyes are there,
    /// with their waist this far below. The higher the water gets there, the more
    /// the ring lies as that does.
    pub fn worn(&self, [x, y, z]: Point, waist: f32, tide: f32) -> Matrix {
        const APART: f32 = 0.3;
        const NEAR: f32 = 0.3;
        let waist = y - waist;
        let sea = |x, z| self.sea([x, z], tide).map(|s| s.height);
        let on = sea(x, z).map_or(0., |on| ease((on - waist) / NEAR + 1.));
        let rise = |a: Option<f32>, b: Option<f32>| {
            a.zip(b).map_or(0., |(a, b)| on * (b - a) / (2. * APART))
        };
        let (dx, dz) = (
            rise(sea(x - APART, z), sea(x + APART, z)),
            rise(sea(x, z - APART), sea(x, z + APART)),
        );
        let unit = |v: Point| {
            let long = crate::geom::dot(v, v).sqrt();
            v.map(|v| v / long)
        };
        let (up, right) = (unit([-dx, 1., -dz]), unit([1., dx, 0.]));
        let back = crate::geom::cross(right, up);
        let at = [x, waist, z];
        std::array::from_fn(|i| [right[i], up[i], back[i], at[i]])
    }
    /// Where someone gets to who goes from one place toward another a little
    /// way off, and is so high above the floor.
    fn stride(&self, from: [f32; 2], to: [f32; 2], lift: f32) -> Option<[f32; 2]> {
        let to = self.clear(to)?;
        let Some(floor) = self.under(from) else {
            return Some(to);
        };
        let most = floor + STEP + lift;
        // Who has come down right beside what is too high gets away from it.
        let fits = self.under(to).is_none_or(|h| h <= most)
            && (self.roomy(to, most) || !self.roomy(from, most));
        fits.then_some(to)
    }
    /// Whether nothing right beside them is higher than that.
    fn roomy(&self, [x, z]: [f32; 2], most: f32) -> bool {
        (0..8).all(|i| {
            let (s, c) = (i as f32 * std::f32::consts::FRAC_PI_4).sin_cos();
            let beside = [x + GIRTH * s, z + GIRTH * c];
            self.under(beside).is_none_or(|h| h <= most)
        })
    }
    /// The nearest place to `at` that is clear of what stands near it, if
    /// there is one a few steps away.
    pub fn clear(&self, mut at: [f32; 2]) -> Option<[f32; 2]> {
        for _ in 0..12 {
            let was = at;
            for &wall in &self.walls {
                at = out(at, wall)
            }
            if (at[0] - was[0]).abs() + (at[1] - was[1]).abs() < 1e-5 {
                return Some(at);
            }
        }
        None
    }
    /// Where whoever sits at `[x, z]` stands up, facing `ahead`: near, and
    /// before the seat rather than behind it.
    fn beside(&self, [x, z]: [f32; 2], ahead: [f32; 2]) -> [f32; 2] {
        let mut best = ([x, z], f32::INFINITY);
        for ring in 0..40 {
            let r = ring as f32 * 0.1;
            for turn in 0..16 {
                let (s, c) = (turn as f32 * std::f32::consts::TAU / 16.).sin_cos();
                let far = r * (1.5 - 0.5 * (s * ahead[0] + c * ahead[1]));
                let at = [x + r * s, z + r * c];
                // Rounding, which the browser has another of, decides neither
                // which of two is nearer nor whether one touches a wall.
                let free = |to: [f32; 2]| (to[0] - at[0]).hypot(to[1] - at[1]) < 1e-4;
                if far < best.1 - 1e-4
                    && self.under(at).is_some()
                    && self.clear(at).is_some_and(free)
                {
                    best = (at, far)
                }
            }
        }
        best.0
    }
}
/// From 0 to 1, slowly at both ends.
pub fn ease(t: f32) -> f32 {
    let t = t.clamp(0., 1.);
    t * t * (3. - 2. * t)
}
/// How much someone's legs hang whose eyes are this far above where they would be
/// if they stood, from 0 to 1, and how much further up their feet are than that.
pub fn hangs(over: f32) -> (f32, f32) {
    const TUCK: f32 = 0.08;
    let air = ease(over / 0.25);
    (air, over.max(0.) + TUCK * air)
}
/// Where the eyes of someone as tall as people are would be, for the feet of whoever
/// is `small` to be where they are. Their own are at `y`, and the floor, if there is
/// one, is this far below 0.
pub fn human(y: f32, floor: Option<f32>, small: f32, jumps: bool) -> f32 {
    match floor.map(|floor| (floor, y + floor - STANDS * small)) {
        Some((floor, over)) if !jumps || over <= 0. => (y + floor) / small - floor,
        there => {
            let (_, up) = hangs(there.map_or(1., |v| v.1));
            let tucked = up - there.map_or(1., |v| v.1);
            y + (STANDS - tucked) * (1. - small)
        }
    }
}
/// `at`, moved out of a wall by the shortest way.
fn out([x, z]: [f32; 2], [a, b]: Area) -> [f32; 2] {
    let near = [x.clamp(a[0], b[0]), z.clamp(a[1], b[1])];
    let (dx, dz) = (x - near[0], z - near[1]);
    let far = dx.hypot(dz);
    if far >= GIRTH {
        return [x, z];
    }
    if far > 1e-6 {
        let k = GIRTH / far;
        return [near[0] + dx * k, near[1] + dz * k];
    }
    let ways = [x - a[0], b[0] - x, z - a[1], b[1] - z];
    let i = (0..4)
        .min_by(|&i, &j| ways[i].total_cmp(&ways[j]))
        .unwrap_or(0);
    match i {
        0 => [a[0] - GIRTH, z],
        1 => [b[0] + GIRTH, z],
        2 => [x, a[1] - GIRTH],
        _ => [x, b[1] + GIRTH],
    }
}

/// Someone who has got up, in the world's own frame.
#[derive(Clone, Copy, Debug)]
pub struct Walk {
    /// Their eyes.
    pub at: Point,
    velocity: [f32; 2],
    /// Where they sat, where they stand up to, and how long since they began.
    from: Point,
    to: [f32; 2],
    up: f32,
    /// How high they have jumped, and how fast they rise.
    lift: f32,
    rises: f32,
    /// How long since there was nothing under them any more.
    fell: Option<f32>,
    /// How high their eyes are as they stand.
    tall: f32,
    /// The time that waves go by, and how far above them the eyes stay of
    /// whoever has something on that floats.
    pub tide: f32,
    pub buoy: Option<f32>,
    /// What waves do not know of: how much higher the water is where they are for
    /// what everyone does in it.
    pub stir: f32,
    /// The water has lifted them off its floor. How fast they rise in it, and
    /// where it had them float just now.
    floats: bool,
    heaves: f32,
    level: Option<f32>,
}
impl Walk {
    /// Out of a seat, where one looks along `seat`, by someone whose eyes are
    /// at `from` and `tall` above the floor as they stand.
    pub fn begin(ground: &Ground, seat: Matrix, from: Point, tall: f32) -> Self {
        let seat = Pose(seat);
        let (eye, back) = (seat.origin(), seat.axis(2));
        Self {
            at: from,
            velocity: [0.; 2],
            from,
            to: ground.beside([eye[0], eye[2]], [-back[0], -back[2]]),
            up: 0.,
            lift: 0.,
            rises: 0.,
            fell: None,
            tall,
            tide: 0.,
            buoy: None,
            stir: 0.,
            floats: false,
            heaves: 0.,
            level: None,
        }
    }
    /// The same, once they stand.
    pub fn beside(ground: &Ground, seat: Matrix, tall: f32) -> Self {
        let mut walk = Self::begin(ground, seat, Pose(seat).origin(), tall);
        walk.update(ground, [0.; 2], [0.; 2], RISE);
        walk
    }
    /// They are someone else now, whose eyes are this high.
    pub fn grow(&mut self, tall: f32) {
        self.at[1] += tall - self.tall;
        self.tall = tall
    }
    /// Someone holds them up there, over the water.
    #[cfg(test)]
    pub fn hold(&mut self, y: f32) {
        (self.at[1], self.heaves) = (y, 0.)
    }
    /// Off the floor, if they are on it. Who floats kicks.
    pub fn jump(&mut self) {
        if self.level.is_some_and(|l| (self.at[1] - l).abs() < 0.15) {
            self.heaves = self.heaves.max(KICKS)
        } else if self.up >= RISE && !self.jumps() && !self.floats {
            self.rises = LEAP
        }
    }
    /// Whether they are in the air.
    pub fn jumps(&self) -> bool {
        self.lift > 0. || self.rises > 0. || self.fell.is_some()
    }
    pub fn floats(&self) -> bool {
        self.floats
    }
    /// For how many seconds they have been falling, or lain in the water.
    pub fn fell(&self) -> Option<f32> {
        self.fell
    }
    /// How far they are up, from 0 to 1.
    pub fn risen(&self) -> f32 {
        let t = (self.up / RISE).min(1.);
        t * t * (3. - 2. * t)
    }
    pub fn speed(&self) -> f32 {
        self.velocity[0].hypot(self.velocity[1])
    }
    /// `push` is where to and how fast, 1 being a walk, in the world's frame. Their
    /// head is really `aside` from `at`, as they lean and step about, and that
    /// is what walls stop.
    pub fn update(&mut self, ground: &Ground, push: [f32; 2], aside: [f32; 2], dt: f32) {
        if self.up < RISE {
            // Rounding, which the browser has another of, takes no frame more.
            self.up += dt + 1e-6;
            let k = self.risen();
            let to = [self.to[0], ground.floor(self.to) + self.tall, self.to[1]];
            self.at = std::array::from_fn(|i| self.from[i] + (to[i] - self.from[i]) * k);
            return;
        }
        if let Some((since, water)) = self.fell.as_mut().zip(ground.water) {
            *since += dt;
            self.rises -= FALL * dt;
            // The water catches them softly.
            let left = water + AFLOAT - self.at[1];
            let falls = (self.rises * dt).max(left * (1. - (-CLIMB * dt).exp()));
            let k = (-STOPS / 3. * dt).exp();
            self.velocity = self.velocity.map(|v| v * k);
            let [x, y, z] = self.at;
            let at = [x + self.velocity[0] * dt, z + self.velocity[1] * dt];
            let [x, z] = ground.clear(at).unwrap_or([x, z]);
            self.at = [x, y + falls, z];
            return;
        }
        let was = [self.at[0] + aside[0], self.at[2] + aside[1]];
        let sea = ground.sea(was, self.tide);
        let deep = sea.map_or(0., |sea| sea.height - ground.floor(was));
        let into = (deep / (CHEST * self.tall)).min(1.);
        let wants = push.map(|v| v * SPEED * (1. - WADES * into));
        let by = [wants[0] - self.velocity[0], wants[1] - self.velocity[1]];
        let far = by[0].hypot(by[1]);
        let faster = wants[0].hypot(wants[1]) >= self.speed();
        let most = if faster { STARTS } else { STOPS } * dt;
        let k = if far > most { most / far } else { 1. };
        self.velocity = std::array::from_fn(|i| self.velocity[i] + by[i] * k);
        let speed = self.speed();
        let steps = (speed * dt / STRIDE).ceil().max(1.);
        let mut at = was;
        for _ in 0..steps as usize {
            // Nobody is pushed about who only leans over something.
            if speed == 0. {
                break;
            }
            let by = self.velocity.map(|v| v * dt / steps);
            // What is too high to step on is walked along as well.
            let to = [by, [by[0], 0.], [0., by[1]]]
                .into_iter()
                .find_map(|by| ground.stride(at, [at[0] + by[0], at[1] + by[1]], self.lift));
            let Some(to) = to else { break };
            at = to;
            if ground.under(at).is_none() {
                self.fell = Some(0.);
                break;
            }
        }
        // What stops them stops them: they do not run on against it. Nor are
        // they any faster for having been moved out of it.
        if dt > 0. {
            let went = [0, 1].map(|i| (at[i] - was[i]) / dt);
            let k = (speed / went[0].hypot(went[1]).max(1e-6)).min(1.);
            self.velocity = went.map(|v| v * k)
        }
        if self.fell.is_some() {
            (self.at[0], self.at[2]) = (at[0] - aside[0], at[1] - aside[1]);
            return;
        }
        // The water takes them along, forth and back, as far as walls let it.
        if let Some(sea) = sea {
            let by = sea.flow * CARRIED * into * into * dt;
            at = ground
                .stride(at, [at[0], at[1] + by], self.lift)
                .unwrap_or(at)
        }
        let stands = ground.floor(at) + self.tall;
        let buoy = self.buoy.unwrap_or(SWIMS) * self.tall / STANDS;
        let sea = ground.sea(at, self.tide).map(|s| s.height + self.stir);
        let there = |y| [at[0] - aside[0], y, at[1] - aside[1]];
        // Whom a wave sets down is not done with it before their legs have them.
        let lands = self.floats && (self.heaves.abs() > 0.05 || (self.at[1] - stands).abs() > 0.01);
        if let Some(lifted) = sea.map(|s| s + buoy).filter(|l| *l > stands || lands) {
            if !self.floats {
                self.heaves = self.rises
            }
            self.heave(lifted, stands, dt);
            let y = self.at[1].max(lifted - buoy + GASPS);
            if y > self.at[1] {
                self.heaves = self.heaves.max(0.)
            }
            (self.lift, self.rises, self.floats) = (0., 0., true);
            self.at = there(y);
            return;
        }
        (self.floats, self.level) = (false, None);
        let eyes = stands;
        let k = 1. - (-CLIMB * dt).exp();
        let mut low = self.at[1] - self.lift;
        if low - eyes > DROP {
            self.lift += low - eyes;
            low = eyes
        }
        self.lift += self.rises * dt - FALL * dt * dt / 2.;
        self.rises -= FALL * dt;
        if self.lift <= 0. {
            (self.lift, self.rises) = (0., 0.)
        }
        self.at = there(low + (eyes - low) * k + self.lift)
    }
    /// Up and down in water that has them float at `lifted`: they have weight, so
    /// they fall into it, go under and come up again. Where they stand is as low as
    /// their knees let them.
    fn heave(&mut self, lifted: f32, stands: f32, dt: f32) {
        if dt <= 0. {
            return;
        }
        let from = self.level.replace(lifted).unwrap_or(lifted);
        let rate = ((lifted - from) / dt).clamp(-HEAVES, HEAVES);
        let steps = (dt * 90.).ceil().max(1.);
        let dt = dt / steps;
        for i in 0..steps as usize {
            let level = from + (lifted - from) * (i + 1) as f32 / steps;
            let holds = (1. + (level - self.at[1]) / GIVES).clamp(0., 2.5);
            let drag = DRAGS * holds.min(1.) * dt;
            let bent = stands - self.at[1];
            // Legs that stand carry what the water does not.
            let least = if bent > 0. { 0. } else { -1. };
            let up = FALL * (holds - 1.).max(least);
            self.heaves = (self.heaves + up * dt + drag * rate) / (1. + drag);
            if bent > 0. {
                self.heaves = (self.heaves + KNEES * bent * dt) / (1. + BENDS * dt)
            }
            self.at[1] += self.heaves * dt
        }
    }
}
/// Whether a stick is pushed at all.
pub fn pushed([x, y]: [f32; 2]) -> bool {
    x.hypot(y) > REST
}
/// Where a stick or keys push someone who looks from `head`, in the frame that
/// is in. `[x, y]` is right and forward. It is as much as nothing near rest.
pub fn push([x, y]: [f32; 2], head: Matrix) -> [f32; 2] {
    let far = x.hypot(y);
    if far <= REST {
        return [0.; 2];
    }
    let much = ((far - REST) / (1. - REST)).min(1.) / far;
    let head = Pose(head);
    // Of one who looks straight up or down, the top of the head says where.
    let (back, up) = (head.axis(2), head.axis(1));
    let ahead = [up[0] * back[1] - back[0], up[2] * back[1] - back[2]];
    let long = ahead[0].hypot(ahead[1]).max(1e-6);
    let [ax, az] = ahead.map(|v| v / long * much);
    [ax * y - az * x, az * y + ax * x]
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::environment::World;
    use std::collections::{HashMap, HashSet, VecDeque};

    /// What there is of the mesh from above, its lowest and highest, and its
    /// corners.
    fn things(world: World) -> Vec<(Area, [f32; 2], [[f32; 2]; 3])> {
        (world.meshes().iter())
            .flat_map(|mesh| mesh.indices.chunks(3).map(move |t| (mesh, t)))
            .filter_map(|(mesh, t)| {
                let p = [0, 1, 2].map(|i| mesh.vertices[t[i] as usize]);
                // One brushes past leaves.
                if p[0][6] == super::super::Material::Leaf as u8 as f32 {
                    return None;
                }
                let range = |a: usize| {
                    let v = p.map(|v| v[a]);
                    [v[0].min(v[1]).min(v[2]), v[0].max(v[1]).max(v[2])]
                };
                let ([x0, x1], high, [z0, z1]) = (range(0), range(1), range(2));
                // The ceiling, the sky and long rails are not in the way.
                (x1 - x0 < 12. && z1 - z0 < 12.).then_some((
                    [[x0, z0], [x1, z1]],
                    high,
                    p.map(|v| [v[0], v[2]]),
                ))
            })
            .collect()
    }
    /// How far it is to a triangle, from above.
    fn away(at: [f32; 2], t: [[f32; 2]; 3]) -> f32 {
        let less = |a: [f32; 2], b: [f32; 2]| [a[0] - b[0], a[1] - b[1]];
        let cross = |a: [f32; 2], b: [f32; 2]| a[0] * b[1] - a[1] * b[0];
        let side = [0, 1, 2].map(|i| cross(less(t[(i + 1) % 3], t[i]), less(at, t[i])));
        let flat = cross(less(t[1], t[0]), less(t[2], t[0])).abs() < 1e-6;
        if !flat && (side.iter().all(|&s| s >= 0.) || side.iter().all(|&s| s <= 0.)) {
            return 0.;
        }
        (0..3)
            .map(|i| {
                let (from, along) = (less(at, t[i]), less(t[(i + 1) % 3], t[i]));
                let long = (along[0] * along[0] + along[1] * along[1]).max(1e-9);
                let k = ((from[0] * along[0] + from[1] * along[1]) / long).clamp(0., 1.);
                (from[0] - along[0] * k).hypot(from[1] - along[1] * k)
            })
            .fold(f32::INFINITY, f32::min)
    }
    /// Where they stand up to from a seat.
    fn up(world: World, seat: usize) -> [f32; 2] {
        let seat = world.seat_frame(seat);
        Walk::begin(&world.plan().ground, seat, Pose(seat).origin(), STANDS).to
    }
    /// Everywhere one gets to on foot from the home seat, in tenths of a meter.
    fn reached(world: World, plan: &super::super::Plan) -> HashSet<[i32; 2]> {
        let key = |at: [f32; 2]| at.map(|v| (v * 10.).round() as i32);
        let start = up(world, plan.home);
        let mut known = HashSet::from([key(start)]);
        let mut next = VecDeque::from([start]);
        while let Some(at) = next.pop_front() {
            for (dx, dz) in [(0.1, 0.), (-0.1, 0.), (0., 0.1), (0., -0.1)] {
                let to = [at[0] + dx, at[1] + dz];
                let Some(clear) = plan.ground.stride(at, to, 0.) else {
                    continue;
                };
                if plan.ground.under(clear).is_none() {
                    continue;
                }
                if (clear[0] - at[0]).hypot(clear[1] - at[1]) < 0.03 {
                    continue;
                }
                if known.insert(key(clear)) {
                    assert!(known.len() < 200_000, "{world:?} has no end");
                    next.push_back(clear)
                }
            }
        }
        known
    }
    /// This near is what stops someone.
    const SEEN: f32 = GIRTH + 0.1;
    /// What stops someone is there to be seen: nothing is in the way that is
    /// not near what looks like it.
    #[test]
    fn nothing_unseen_is_in_the_way() {
        let mut all = vec![];
        for world in World::ALL {
            let plan = world.plan();
            let known = reached(world, plan);
            // How high the floor is that they are stopped on.
            let mut stops = HashMap::new();
            for k in &known {
                for (dx, dz) in [(1, 0), (-1, 0), (0, 1), (0, -1)] {
                    let to = [k[0] + dx, k[1] + dz];
                    let [from, at] = [*k, to].map(|k| k.map(|v| v as f32 / 10.));
                    let gets = |to: [f32; 2]| (to[0] - at[0]).hypot(to[1] - at[1]) < 0.05;
                    if plan.ground.clear(from).is_some_and(|c| c == from)
                        && plan.ground.under(at).is_some()
                        && !plan.ground.stride(from, at, 0.).is_some_and(gets)
                    {
                        let floor: &mut f32 = stops.entry(to).or_insert(f32::INFINITY);
                        *floor = floor.min(plan.ground.floor(from))
                    }
                }
            }
            for mesh in &world.meshes() {
                for t in mesh.indices.chunks(3) {
                    let p = [0, 1, 2].map(|i| mesh.vertices[t[i] as usize]);
                    let high = p[0][1].max(p[1][1]).max(p[2][1]);
                    let low = p[0][1].min(p[1][1]).min(p[2][1]);
                    let flat = p.map(|v| [v[0], v[2]]);
                    // Only what is that near is worth a closer look.
                    let [x, z] = [0, 1].map(|a| {
                        let v = flat.map(|v| v[a]);
                        let ends = [
                            v[0].min(v[1]).min(v[2]) - SEEN,
                            v[0].max(v[1]).max(v[2]) + SEEN,
                        ];
                        ends.map(|v| (v * 10.) as i32)
                    });
                    if low > 3. {
                        continue;
                    }
                    stops.retain(|&k, &mut floor| {
                        if k[0] < x[0] || k[0] > x[1] || k[1] < z[0] || k[1] > z[1] {
                            return true;
                        }
                        let at = k.map(|v| v as f32 / 10.);
                        high < floor + 0.1 || low > floor + 1.9 || away(at, flat) > SEEN
                    })
                }
            }
            // The penthouse has glass between its posts.
            let glass = |z: i32| world == World::Penthouse && (36..=42).contains(&z);
            let mut bad: Vec<_> = stops.into_keys().filter(|k| !glass(k[1])).collect();
            bad.sort();
            if !bad.is_empty() {
                all.push((world, bad))
            }
        }
        assert!(all.is_empty(), "in tenths of a meter: {all:?}")
    }
    #[test]
    fn nobody_walks_into_what_there_is() {
        for world in World::ALL {
            let plan = world.plan();
            let things = things(world);
            // Rows of chairs are close, and one goes past them sideways.
            // The steps round the lake's deck are high.
            let shins = match world {
                World::Cinema => 0.85,
                World::Lake => STEP,
                World::Penthouse | World::WavePool => 0.5,
            };
            let known = reached(world, plan);
            let free: Vec<_> = known.iter().map(|k| k.map(|v| v as f32 / 10.)).collect();
            // By where they are, as there are many.
            let cell = |v: f32| (v / 0.5).floor() as i32;
            let mut near: HashMap<[i32; 2], Vec<_>> = HashMap::new();
            for thing in &things {
                let [a, b] = thing.0;
                for x in cell(a[0] - 0.06)..=cell(b[0] + 0.06) {
                    for z in cell(a[1] - 0.06)..=cell(b[1] + 0.06) {
                        near.entry([x, z]).or_default().push(thing)
                    }
                }
            }
            let bad: Vec<_> = (free.iter())
                .filter_map(|&[x, z]| {
                    let floor = plan.ground.floor([x, z]);
                    // One can come down right beside a high step.
                    if !plan.ground.roomy([x, z], floor + STEP) {
                        return None;
                    }
                    let hit = near.get(&[cell(x), cell(z)])?.iter().find(|thing| {
                        let (_, [low, high], shape) = thing;
                        // From their shins to their eyes.
                        *high > floor + shins && *low < floor + 1.7 && away([x, z], *shape) < 0.06
                    })?;
                    Some(([x, z], **hit))
                })
                .collect();
            assert!(
                bad.is_empty(),
                "{world:?}: {} {:?}",
                bad.len(),
                &bad[..bad.len().min(12)]
            );
            // Every part of it is to be reached, and so is every seat.
            for (i, seat) in plan.seats.iter().enumerate() {
                let [x, z] = up(world, i);
                let near = free.iter().any(|f| (f[0] - x).hypot(f[1] - z) < 0.15);
                assert!(near, "{world:?}: {}{} at {x} {z}", seat.row, seat.number)
            }
            // And in the cabin the porch, the sofa, the bed, the stove and the sink.
            let cabin = [
                [-2.6, 35.],
                [-1.9, 39.6],
                [-0.8, 41.6],
                [1.6, 39.3],
                [2.3, 41.6],
            ];
            for [x, z] in cabin.into_iter().filter(|_| world == World::Lake) {
                let near = free.iter().any(|f| (f[0] - x).hypot(f[1] - z) < 0.15);
                assert!(near, "{world:?}: {x} {z}")
            }
        }
    }
    #[test]
    fn walking_starts_and_stops_gently_and_slides_along_walls() {
        let ground = Ground {
            floors: vec![
                Floor::new([[-9.; 2], [9.; 2]], 0.),
                Floor::new([[2., -9.], [9.; 2]], 0.3),
            ],
            walls: vec![[[-9., -3.], [9., -2.9]]],
            ..Default::default()
        };
        let mut w = Walk::begin(
            &ground,
            Pose::aimed([0., 1.1, 0.], 0., 0.),
            [0., 1.1, 0.],
            STANDS,
        );
        let dt = 1. / 90.;
        let go = |w: &mut Walk, push, seconds: f32| {
            for _ in 0..(seconds / dt) as usize {
                w.update(&ground, push, [0.; 2], dt)
            }
        };
        // First they get up.
        go(&mut w, [0., -1.], RISE + 0.05);
        assert!((w.at[1] - STANDS).abs() < 1e-3 && w.risen() == 1.);
        w.update(&ground, [0., -1.], [0.; 2], dt);
        assert!(w.speed() < 0.3 * SPEED);
        go(&mut w, [0., -1.], 0.5);
        assert!((w.speed() - SPEED).abs() < 1e-3);
        // Up against the wall they stand still, and slide along it.
        go(&mut w, [0., -1.], 3.);
        assert!(
            (w.at[2] + 2.9 - GIRTH).abs() < 1e-3 && w.speed() < 0.02,
            "{w:?}"
        );
        go(&mut w, [0.7, -0.7], 3.);
        assert!(
            w.at[0] > 2.5 && (w.at[1] - 0.3 - STANDS).abs() < 0.01,
            "{w:?}"
        );
        go(&mut w, [0., 0.], 0.5);
        assert_eq!(w.speed(), 0.)
    }
    #[test]
    fn a_jump_leaves_the_floor_and_lands_on_it() {
        let ground = Ground {
            floors: vec![
                Floor::new([[-9.; 2], [9.; 2]], 0.),
                Floor::new([[-9., -9.], [9., -1.]], 0.3),
            ],
            ..Default::default()
        };
        let seat = [0., 1.1, 0.];
        let mut w = Walk::begin(&ground, Pose::aimed(seat, 0., 0.), seat, STANDS);
        // Not while they get up.
        w.jump();
        assert!(!w.jumps());
        let dt = 1. / 90.;
        let step = |w: &mut Walk, push| w.update(&ground, push, [0.; 2], dt);
        for _ in 0..90 {
            step(&mut w, [0.; 2])
        }
        w.jump();
        let (mut top, mut frames) = (0f32, 0);
        while w.jumps() {
            // There is nothing to jump from up there.
            w.jump();
            step(&mut w, [0., -RUN]);
            top = top.max(w.lift);
            frames += 1
        }
        assert!((0.4..0.5).contains(&top), "{top}");
        assert!((50..60).contains(&frames), "{frames}");
        assert!(w.speed() > 1.5 * SPEED);
        // They have come down on the step, or are about to be up on it.
        for _ in 0..60 {
            step(&mut w, [0.; 2])
        }
        assert!(
            w.at[2] < -1. && (w.at[1] - 0.3 - STANDS).abs() < 0.01,
            "{w:?}"
        )
    }
    #[test]
    fn who_walks_off_the_edge_falls_into_the_water() {
        // A round deck with a step below it, which is too high to get back up.
        let round = |r, height| Floor {
            round: Some(([0.; 2], r)),
            ..Floor::new([[-9.; 2], [9.; 2]], height)
        };
        let ground = Ground {
            floors: vec![round(4., -1.), round(3., 0.)],
            water: Some(-2.),
            ..Default::default()
        };
        let mut w = Walk::beside(&ground, Pose::aimed([0., 1.1, 0.], 0., 0.), STANDS);
        assert_eq!((w.at, w.risen()), ([0., STANDS, 0.], 1.));
        let dt = 1. / 90.;
        let mut go = |push, until: &dyn Fn(&Walk) -> bool| {
            let mut lowest = f32::INFINITY;
            for _ in 0..900 {
                w.update(&ground, push, [0.; 2], dt);
                lowest = lowest.min(w.at[1]);
                if until(&w) {
                    return (w, lowest);
                }
            }
            panic!("{w:?}")
        };
        let (down, _) = go([1., 0.], &|w| w.at[0] > 3.02);
        assert!(down.jumps() && down.fell().is_none());
        go([0.; 2], &|w| !w.jumps());
        let (_, lowest) = go([0.; 2], &|w| w.speed() == 0.);
        assert!((lowest + 1. - STANDS).abs() < 1e-3, "{lowest}");
        // They get no further back than under the edge.
        go([-1., 0.3], &|w| w.at[2] > 1.);
        let (at, _) = go([1., 0.], &|w| w.fell().is_some());
        assert!(at.at[0].hypot(at.at[2]) > 4. && at.at[1] > STANDS - 1.01);
        // A stick no longer helps them, and they stay above the water.
        let (at, lowest) = go([-1., 0.], &|w| w.fell() > Some(2.));
        assert!(at.at[0].hypot(at.at[2]) > 4. && at.speed() < 0.02);
        assert!(at.at[1] == lowest && (lowest + 2. - AFLOAT).abs() < 1e-3);
    }
    #[test]
    fn waves_lift_whoever_floats_and_nobody_on_the_beach() {
        let ground = &World::WavePool.plan().ground;
        let pool = ground.pool.as_ref().unwrap();
        let begin = |z: f32| {
            let seat = Pose::aimed([0., ground.floor([0., z]) + STANDS, z], 0., 0.);
            Walk::beside(ground, seat, STANDS)
        };
        // The least and the most of how high their eyes are, and how far they went.
        let ride = |mut w: Walk, buoy: Option<f32>| {
            w.buoy = buoy;
            let (from, mut ends, mut floated) = (w.at, [f32::MAX, f32::MIN], 0);
            for i in 0..90 * pool.sets as usize {
                w.tide = i as f32 / 90.;
                w.update(ground, [0.; 2], [0.; 2], 1. / 90.);
                if i > 90 {
                    ends = [ends[0].min(w.at[1]), ends[1].max(w.at[1])];
                    let sea = pool.at([w.at[0], w.at[2]], w.tide).unwrap();
                    assert!(w.at[1] > sea.height, "{w:?} is under water");
                    floated += usize::from(w.floats())
                }
            }
            (ends[1] - ends[0], (w.at[2] - from[2]).abs(), floated)
        };
        let deep = pool.area[0][1] + 3.;
        let (rides, went, floated) = ride(begin(deep), None);
        assert!(
            rides > pool.high && went < 4. && floated > 1000,
            "{rides} {went}"
        );
        // A tube has them float where they could stand.
        let (rides, _, floated) = ride(begin(pool.shore - 1.2 / pool.slope), Some(0.62));
        assert!(
            rides > pool.high * 0.8 && floated > 1000,
            "{rides} {floated}"
        );
        let (rides, went, floated) = ride(begin(pool.shore - 1.), None);
        assert!(rides < 0.05 && went < 0.5 && floated == 0, "{rides} {went}");
        // One wades in and gets out again.
        let mut w = begin(pool.shore);
        let mut go = |push: f32, seconds: usize| {
            for i in 0..90 * seconds {
                w.tide = i as f32 / 90.;
                w.update(ground, [0., push], [0.; 2], 1. / 90.)
            }
            w.at[2]
        };
        let there = go(-1., 40);
        assert!(there < pool.area[0][1] + 1., "{there}");
        assert!(go(1., 40) > pool.shore)
    }
    #[test]
    fn a_push_goes_where_the_head_looks() {
        let near = |a: [f32; 2], b: [f32; 2]| (a[0] - b[0]).hypot(a[1] - b[1]) < 1e-4;
        for pitch in [0., 1.2, -1.2] {
            let ahead = Pose::aimed([0.; 3], 0., pitch);
            assert!(near(push([0., 1.], ahead), [0., -1.]), "{pitch}");
            assert!(near(push([1., 0.], ahead), [1., 0.]));
            // As Pose::aimed turns.
            let turned = Pose::aimed([0.; 3], 0.8, pitch);
            let to = Pose(Pose::aimed([0.; 3], 0.8, 0.)).axis(2);
            assert!(near(push([0., 1.], turned), [-to[0], -to[2]]))
        }
        assert_eq!(push([0.1, 0.1], Pose::aimed([0.; 3], 0., 0.)), [0.; 2])
    }
}
