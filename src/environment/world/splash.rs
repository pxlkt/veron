//! What waves do not know of: how whoever is in a pool stirs its water. Rings go out
//! from them and come back from its walls, they leave a wake, and whoever comes down
//! hard throws drops, which make rings of their own where they land.
//!
//! It is one layer of cells that pull on those beside them, over the waves of
//! waves.rs, and lasts for as long as anything moves. Nobody sends any of it:
//! everyone sees where the others are, and works it out from that. The GPU has it as
//! one small picture, which src/splash.glsl reads. web/src/ui/splash.ts is the same.
use super::{Point, walk::Ground, waves::Pool};
use std::f32::consts::TAU;

/// Meters from one cell to the next. splash.glsl has it too, and the rest that says
/// what is where in the picture.
pub const CELL: f32 = 0.125;
/// Rows of the picture below the cells, for drops, each of which takes three pixels.
const DROP_ROWS: usize = 8;
const DROP_WIDE: usize = 3;
const DROPS: usize = 320;
/// Heights go this far up and down, and slopes too, in a byte.
const HIGHEST: f32 = 0.32;
const STEEPEST: f32 = 1.2;
/// The box that drops are within over the pool, and how fast and how large they are
/// at most.
const LOWEST: f32 = -1.;
const TALLEST: f32 = 4.;
const FASTEST: f32 = 8.;
const LARGEST: f32 = 0.05;
/// It goes on in steps of the same length however many frames there are, and of what
/// took longer than so many the rest is left out.
const STEP: f32 = 1. / 60.;
const MOST_STEPS: usize = 4;
/// How fast rings go, and what is left after a second of how fast the water rises
/// and of how high it is.
const RINGS: f32 = 1.75;
const TIRES: f32 = 0.75;
const SETTLES: f32 = 0.9;
/// How much of what is pushed aside rises beside it, and how deep a hole whoever hits
/// the water makes, for each meter a second. What was in it is round it.
const SHOVES: f32 = 0.3;
const DENTS: f32 = 0.2;
/// Water moved this fast is white, and how soon that is gone.
const WHITE: f32 = 0.45;
const CLEARS: f32 = 1.1;
/// Whoever hits the water faster than this throws drops, and this many for each
/// meter a second and each meter round them.
const HARD: f32 = 0.9;
const THROWS: f32 = 75.;
/// What is only this much faster than that is not heard.
const HEARD: f32 = 0.15;
const FALL: f32 = 9.8;
/// Nothing moves any more.
const STILL: f32 = 0.002;

/// Something in the water, as a post that stands from `at` up.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Dip {
    /// Whose it is, and which part of them.
    pub id: u32,
    pub at: Point,
    pub wide: f32,
    pub high: f32,
}
#[derive(Clone, Copy)]
struct Was {
    dip: Dip,
    /// How much of it was under water.
    deep: f32,
    /// It may throw drops again at this time, and be heard to only go along at that.
    rests: f32,
    quiet: f32,
}
#[derive(Clone, Copy)]
struct Drop {
    at: Point,
    goes: Point,
    size: f32,
    /// How long it has been there.
    age: f32,
}
/// Something hit the water: where and how hard, from 0 to 1.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Hit {
    pub at: Point,
    pub hard: f32,
}
pub struct Splash {
    size: [usize; 2],
    from: [f32; 2],
    /// How high each cell is over the waves, how fast it rises, and how white it is.
    high: Vec<f32>,
    rises: Vec<f32>,
    white: Vec<f32>,
    /// For each row, how much a cell is pulled by those beside it.
    pulls: Vec<f32>,
    drops: Vec<Drop>,
    was: Vec<Was>,
    left: f32,
    time: f32,
    seed: u32,
    /// Whether anything moves.
    moves: bool,
    /// Goes up whenever the picture is another.
    pub revision: u64,
    /// What there is to hear since it was last asked.
    pub hits: Vec<Hit>,
}
impl Splash {
    pub fn new(pool: &Pool) -> Self {
        let [a, b] = pool.area;
        let size = [0, 1].map(|i| ((b[i] - a[i]) / CELL).round() as usize);
        let pulls = (0..size[1]).map(|j| {
            let z = a[1] + (j as f32 + 0.5) * CELL;
            let deep = (pool.slope * (pool.shore - z)).clamp(0., pool.deep);
            // Slower where it is shallow, and none gets up the dry beach.
            (FALL * deep).min(RINGS * RINGS) / (CELL * CELL)
        });
        let cells = size[0] * size[1];
        Self {
            size,
            from: a,
            high: vec![0.; cells],
            rises: vec![0.; cells],
            white: vec![0.; cells],
            pulls: pulls.collect(),
            drops: vec![],
            was: vec![],
            left: 0.,
            time: 0.,
            seed: 1,
            moves: false,
            revision: 0,
            hits: vec![],
        }
    }
    /// From 0 to 1, the same ones in the browser.
    fn chance(&mut self) -> f32 {
        let mut s = self.seed;
        s ^= s << 13;
        s ^= s >> 17;
        s ^= s << 5;
        self.seed = s;
        (s >> 8) as f32 / (1 << 24) as f32
    }
    /// How much higher the water is at `[x, z]` than its waves have it.
    pub fn at(&self, [x, z]: [f32; 2]) -> f32 {
        let [wide, long] = self.size;
        let (u, v) = (
            (x - self.from[0]) / CELL - 0.5,
            (z - self.from[1]) / CELL - 0.5,
        );
        if !self.moves || u < -0.5 || v < -0.5 || u > wide as f32 || v > long as f32 {
            return 0.;
        }
        let (u, v) = (
            u.clamp(0., wide as f32 - 1.001),
            v.clamp(0., long as f32 - 1.001),
        );
        let (i, j) = (u as usize, v as usize);
        let (s, t) = (u - i as f32, v - j as f32);
        let h = |i: usize, j: usize| self.high[j * wide + i];
        (h(i, j) * (1. - s) + h(i + 1, j) * s) * (1. - t)
            + (h(i, j + 1) * (1. - s) + h(i + 1, j + 1) * s) * t
    }
    /// The cells round `at`, by how much each has of something `wide` there.
    fn round(&self, [x, z]: [f32; 2], wide: f32, mut each: impl FnMut(usize, f32)) {
        let wide = wide.max(CELL);
        let reach = 2. * wide;
        let (u, v) = ((x - self.from[0]) / CELL, (z - self.from[1]) / CELL);
        let cells = |mid: f32, most: usize| {
            let low = (mid - reach / CELL).floor().max(0.) as usize;
            let high = (mid + reach / CELL).ceil().clamp(0., most as f32) as usize;
            low..high
        };
        for j in cells(v, self.size[1]) {
            for i in cells(u, self.size[0]) {
                let (dx, dz) = ((i as f32 + 0.5 - u) * CELL, (j as f32 + 0.5 - v) * CELL);
                let much = (-(dx * dx + dz * dz) / (wide * wide)).exp();
                each(j * self.size[0] + i, much)
            }
        }
    }
    /// Push as much water up round there as something takes of its place.
    fn shove(&mut self, at: [f32; 2], wide: f32, much: f32) {
        if much == 0. {
            return;
        }
        let mut cells = vec![];
        self.round(at, wide, |i, k| cells.push((i, k)));
        for (i, k) in cells {
            self.high[i] = (self.high[i] + much * k).clamp(-0.3, 0.3)
        }
        self.moves = true
    }
    fn dent(&mut self, at: [f32; 2], wide: f32, deep: f32) {
        let mut cells = vec![];
        self.round(at, wide, |i, k| cells.push((i, k)));
        for (i, k) in cells {
            // `k` is e to the power of this.
            let far = -k.ln();
            self.high[i] = (self.high[i] + deep * (far - 1.) * k).clamp(-0.3, 0.3)
        }
        self.moves = true
    }
    fn foam(&mut self, at: [f32; 2], wide: f32, much: f32) {
        let mut cells = vec![];
        self.round(at, wide, |i, k| cells.push((i, k)));
        for (i, k) in cells {
            self.white[i] = (self.white[i] + much * k).min(1.2)
        }
        self.moves = true
    }
    /// Go on for `since` seconds, with all that is in the water now. `tide` is the time
    /// that its waves go by.
    pub fn update(&mut self, ground: &Ground, tide: f32, dips: &[Dip], since: f32) {
        if ground.pool.is_none() || since <= 0. {
            return;
        }
        let since = since.min(0.1);
        self.time += since;
        self.stir(ground, tide, dips, since);
        if !self.moves {
            return;
        }
        self.left += since;
        // Rounding, which the browser has another of, takes no step more or less.
        let steps = ((self.left / STEP + 1e-3) as usize).min(MOST_STEPS);
        self.left = (self.left - steps as f32 * STEP).min(STEP);
        for _ in 0..steps {
            self.spread()
        }
        self.fly(ground, tide, since);
        self.revision += 1;
        let most = |v: &[f32]| v.iter().fold(0f32, |a, v| a.max(v.abs()));
        if self.drops.is_empty()
            && most(&self.high) < STILL
            && most(&self.rises) < 5. * STILL
            && most(&self.white) < 0.02
        {
            self.high.fill(0.);
            self.rises.fill(0.);
            self.white.fill(0.);
            self.moves = false
        }
    }
    fn stir(&mut self, ground: &Ground, tide: f32, dips: &[Dip], since: f32) {
        let mut now = Vec::with_capacity(dips.len());
        for &dip in dips {
            let [x, y, z] = dip.at;
            let sea = ground.sea([x, z], tide).map(|s| s.height);
            let deep = sea.map_or(0., |s| (s - y).clamp(0., dip.high));
            let before = self.was.iter().find(|w| w.dip.id == dip.id).copied();
            let moved = before.map(|w| {
                let [a, b, c] = w.dip.at;
                [x - a, y - b, z - c].map(|v| v / since)
            });
            let mut next = Was {
                dip,
                deep,
                rests: before.map_or(0., |w| w.rests),
                quiet: before.map_or(0., |w| w.quiet),
            };
            // Who is somewhere else all of a sudden did not go there.
            if let (Some(before), Some([dx, dy, dz])) = (before, moved)
                && dx.hypot(dy).hypot(dz) < 12.
            {
                let [a, _, c] = before.dip.at;
                self.shove([a, c], dip.wide, -before.deep.min(0.6) * SHOVES);
                self.shove([x, z], dip.wide, deep.min(0.6) * SHOVES);
                // How fast it goes in, or along just below the surface.
                let within = deep > 0. && before.deep < dip.high.min(0.5);
                let sinks = (deep - before.deep) / since;
                let skims = if deep > 0. && deep < 0.9 * dip.high {
                    dx.hypot(dz) * 0.8
                } else {
                    0.
                };
                let hard = sinks.max(skims).max(-0.6 * sinks) - HARD;
                if (within || sinks < 0. && deep < 0.4)
                    && hard > 0.
                    && self.time + 1e-3 >= next.rests
                {
                    let level = sea.unwrap_or(y);
                    self.throw([x, level, z], [dx, dz], dip.wide, hard);
                    next.rests = self.time + 0.12;
                    // A wake is one long sound, not many.
                    let falls = sinks.abs() > skims;
                    if hard > HEARD && (falls || self.time >= next.quiet) {
                        self.hit([x, level, z], dip.wide, hard);
                        next.quiet = self.time + 0.7
                    }
                }
            }
            now.push(next)
        }
        self.was = now
    }
    fn hit(&mut self, at: Point, wide: f32, hard: f32) {
        if self.hits.len() < 8 {
            let much = hard.min(4.) * wide.clamp(0.08, 0.5) / 0.5;
            self.hits.push(Hit {
                at,
                hard: much.clamp(0.05, 1.),
            })
        }
    }
    /// Drops and white water.
    fn throw(&mut self, at: Point, along: [f32; 2], wide: f32, hard: f32) {
        let hard = hard.min(4.);
        let count = (THROWS * hard * wide.max(0.1).sqrt()) as usize;
        for _ in 0..count.min(DROPS - self.drops.len().min(DROPS)) {
            let (s, c) = (TAU * self.chance()).sin_cos();
            let [a, b, k] = [self.chance(), self.chance(), self.chance()];
            // A crown: what goes up highest goes out least.
            let out = (0.3 + 0.7 * a) * (0.5 + 0.42 * hard) * (1.2 - 0.7 * b);
            let up = (0.8 + 1.0 * hard) * (0.3 + 0.7 * b);
            let from = wide * (0.8 + 0.3 * k);
            let goes = [
                (s * out + 0.45 * along[0]).clamp(-5., 5.),
                up.min(5.),
                (c * out + 0.45 * along[1]).clamp(-5., 5.),
            ];
            // Most are small.
            let size = 0.007 + 0.026 * k * k * k;
            self.drops.push(Drop {
                at: [at[0] + s * from, at[1] + 0.01, at[2] + c * from],
                goes,
                size,
                age: 0.,
            })
        }
        let deep = DENTS * hard.min(3.) * (wide / 0.42).sqrt();
        self.dent([at[0], at[2]], 1.2 * wide + 0.12, deep);
        self.foam([at[0], at[2]], 1.9 * wide.max(0.1), 0.55 * hard.min(2.));
        self.moves = true
    }
    /// One step of the layer. Beyond an edge it is as high as beside it, so that rings
    /// come back.
    fn spread(&mut self) {
        let [wide, long] = self.size;
        let tires = TIRES.powf(STEP);
        let settles = SETTLES.powf(STEP);
        let clears = (-STEP / CLEARS).exp();
        for j in 0..long {
            let pulls = self.pulls[j] * STEP;
            let row = j * wide;
            let (up, down) = (
                if j > 0 { row - wide } else { row },
                if j + 1 < long { row + wide } else { row },
            );
            let high = &self.high;
            let [here, before, after] = [row, up, down].map(|r| &high[r..r + wide]);
            let rises = &mut self.rises[row..row + wide];
            if pulls <= 0. {
                rises.fill(0.);
                continue;
            }
            for i in 0..wide {
                let left = here[i.saturating_sub(1)];
                let right = here[(i + 1).min(wide - 1)];
                let bends = left + right + before[i] + after[i] - 4. * here[i];
                rises[i] = (rises[i] + pulls * bends) * tires
            }
        }
        for j in 0..long {
            let row = j * wide;
            // The beach takes what gets there.
            let keeps = if self.pulls[j] > 0. { settles } else { 0.8 };
            let cells = self.high[row..row + wide]
                .iter_mut()
                .zip(&self.rises[row..row + wide])
                .zip(&mut self.white[row..row + wide]);
            for ((high, &rises), white) in cells {
                *high = (*high + rises * STEP) * keeps;
                let fast = (rises.abs() - WHITE).max(0.);
                *white = (*white * clears + 1.5 * fast * STEP).min(1.2)
            }
        }
    }
    fn fly(&mut self, ground: &Ground, tide: f32, since: f32) {
        let mut landed = vec![];
        let [a, b] = ground.pool.as_ref().map_or([[0.; 2]; 2], |p| p.area);
        self.drops.retain_mut(|d| {
            d.age += since;
            d.goes[1] -= FALL * since;
            let slows = (-0.35 * since).exp();
            d.goes = d.goes.map(|v| v * slows);
            d.at = std::array::from_fn(|i| d.at[i] + d.goes[i] * since);
            let [x, y, z] = d.at;
            if x < a[0] || x > b[0] || z < a[1] || z > b[1] || d.age > 3. {
                return false;
            }
            if d.goes[1] > 0. {
                return true;
            }
            let sea = ground.sea([x, z], tide);
            if let Some(sea) = sea
                && y <= sea.height
            {
                landed.push(([x, z], d.size))
            }
            y > sea.map_or(ground.floor([x, z]), |s| s.height)
        });
        for (at, size) in landed {
            self.shove(at, CELL, -0.6 * size);
            self.foam(at, CELL, 9. * size)
        }
    }
    /// How large its picture is.
    pub fn picture_size(&self) -> [u32; 2] {
        [self.size[0] as u32, (self.size[1] + DROP_ROWS) as u32]
    }
    pub fn drops(&self) -> u32 {
        self.drops.len() as u32
    }
    /// All of it for the GPU: for each cell how high it is, how steep along x and z and
    /// how white, and then the drops.
    pub fn picture(&self) -> Vec<u8> {
        let [wide, long] = self.size;
        let mut out = vec![0; wide * (long + DROP_ROWS) * 4];
        // To the nearest: what is all but still is still.
        let byte = |v: f32| (v.clamp(-1., 1.) * 127. + 128.5) as u8;
        for j in 0..long {
            let row = |j: usize| &self.high[j * wide..(j + 1) * wide];
            let (here, before, after) =
                (row(j), row(j.saturating_sub(1)), row((j + 1).min(long - 1)));
            for i in 0..wide {
                let left = here[i.saturating_sub(1)];
                let right = here[(i + 1).min(wide - 1)];
                let k = j * wide + i;
                let steep = 1. / (2. * CELL * STEEPEST);
                out[k * 4..k * 4 + 4].copy_from_slice(&[
                    byte(here[i] / HIGHEST),
                    byte((right - left) * steep),
                    byte((after[i] - before[i]) * steep),
                    (self.white[k].min(1.) * 255.) as u8,
                ])
            }
        }
        let across = wide / DROP_WIDE;
        let whole = |v: f32| ((v.clamp(0., 1.) * 65535.) as u16).to_be_bytes();
        let far = [wide as f32 * CELL, long as f32 * CELL];
        for (i, d) in self.drops.iter().take(across * DROP_ROWS).enumerate() {
            let at = ((long + i / across) * wide + i % across * DROP_WIDE) * 4;
            let [a, b] = whole((d.at[0] - self.from[0]) / far[0]);
            let [c, e] = whole((d.at[2] - self.from[1]) / far[1]);
            let [f, g] = whole((d.at[1] - LOWEST) / (TALLEST - LOWEST));
            let [vx, vy, vz] = d.goes.map(|v| byte(v / FASTEST));
            let size = (d.size / LARGEST * 255.) as u8;
            out[at..at + 12].copy_from_slice(&[a, b, c, e, f, g, size, 255, vx, vy, vz, 255])
        }
        out
    }
}

#[cfg(test)]
pub mod tests {
    use super::*;
    use crate::environment::World;

    /// Someone jumps in at `[x, z]`, and it is so many seconds later.
    pub fn plunge([x, z]: [f32; 2], tide: f32, seconds: f32) -> Splash {
        let ground = &World::WavePool.plan().ground;
        let mut splash = Splash::new(ground.pool.as_ref().unwrap());
        let frames = (seconds * 60.).round() as i32;
        for i in -30..=frames {
            let t = i as f32 / 60.;
            // Down from the edge until the water has them.
            let y = if t < 0. {
                -3.5 * t
            } else {
                -0.9 * (1. - (-4. * t).exp())
            };
            let dip = Dip {
                id: 0,
                at: [x, y, z],
                wide: 0.24,
                high: 1.6,
            };
            splash.update(ground, tide + t - seconds, &[dip], 1. / 60.)
        }
        splash
    }
    #[test]
    fn a_plunge_throws_drops_and_rings_come_back_from_the_walls() {
        let splash = plunge([0., -8.], 0., 0.12);
        assert!(splash.drops() > 20 && !splash.hits.is_empty());
        assert!(splash.at([4., -8.]) == 0.);
        // After a while they have got to a wall, and there are no drops any more.
        let mut splash = plunge([0., -8.], 0., 4.4);
        assert_eq!(splash.drops(), 0);
        assert!((-70..-60).any(|x| splash.at([x as f32 * 0.1, -8.]).abs() > 0.001));
        // It all comes to rest, and costs nothing from then on.
        let ground = &World::WavePool.plan().ground;
        for i in 0..60 * 30 {
            splash.update(ground, i as f32 / 60., &[], 1. / 60.)
        }
        let done = splash.revision;
        assert!(!splash.moves && splash.high.iter().all(|h| *h == 0.));
        splash.update(ground, 0., &[], 1. / 60.);
        assert_eq!(splash.revision, done)
    }
    #[test]
    fn whoever_the_waves_carry_hardly_stirs_them() {
        let ground = &World::WavePool.plan().ground;
        let mut splash = Splash::new(ground.pool.as_ref().unwrap());
        for i in 0..60 * 20 {
            let tide = i as f32 / 60.;
            let sea = ground.sea([1., -7.], tide).unwrap().height;
            let dip = Dip {
                id: 3,
                at: [1., sea - 0.9, -7.],
                wide: 0.24,
                high: 1.6,
            };
            splash.update(ground, tide, &[dip], 1. / 60.)
        }
        assert!(splash.hits.is_empty() && splash.drops() == 0);
        assert!(splash.high.iter().all(|h| h.abs() < 0.01))
    }
    #[test]
    fn a_wake_is_steep_but_never_wild() {
        let ground = &World::WavePool.plan().ground;
        let mut splash = Splash::new(ground.pool.as_ref().unwrap());
        let mut most = 0f32;
        for i in 0..60 * 12 {
            let t = i as f32 / 60.;
            // To and fro, as fast as one gets.
            let x = 5. * (t * 0.6).sin();
            let dip = Dip {
                id: 1,
                at: [x, -1.2, -7.],
                wide: 0.24,
                high: 1.6,
            };
            splash.update(ground, 0., &[dip], 1. / 60.);
            most = splash.high.iter().fold(most, |a, h| a.max(h.abs()))
        }
        assert!((0.03..0.29).contains(&most), "{most}")
    }
}
