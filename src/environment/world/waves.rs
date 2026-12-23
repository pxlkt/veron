//! Water that comes in waves. They are made at the far wall and run up a
//! slope to the shore, slower, steeper and closer together the shallower it is.
//! It is all worked out from the time, so everyone in a lobby is lifted by the
//! same wave. src/waves.glsl draws it and web/src/ui/waves.ts has it too: all
//! three have to be the same.
use super::walk::Area;
use crate::vulkan::Vertex;
use std::f32::consts::{PI, TAU};

/// Water between walls, whose still surface is at 0. The shore is toward +z.
#[derive(Clone, serde::Deserialize)]
#[cfg_attr(test, derive(serde::Serialize))]
#[serde(deny_unknown_fields)]
pub struct Pool {
    pub area: Area,
    /// Where the bottom meets the still water, how much it falls for each meter
    /// away from there, and how deep it is at most.
    pub shore: f32,
    pub slope: f32,
    pub deep: f32,
    /// How high the highest get above still water where it is deep, how many
    /// seconds there are from one to the next, and from the highest of them to
    /// the next such.
    pub high: f32,
    pub every: f32,
    pub sets: f32,
}
const G: f32 = 9.8;
/// Water that never quite runs out at the shore, so that waves get there.
const FILM: f32 = 0.12;
/// The water at one place.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Sea {
    pub height: f32,
    /// How fast it goes toward the shore.
    pub flow: f32,
}
impl Pool {
    /// A flat net over it, for the shader to lift, from its far end on. So a
    /// wave is drawn over those behind it.
    pub fn net(&self) -> (Vec<Vertex>, Vec<u32>) {
        const MESH: f32 = 0.16;
        let [a, b] = self.area;
        let [cols, rows] = [0, 1].map(|i| ((b[i] - a[i]) / MESH).ceil() as u32);
        let at = |i: usize, k: u32, n: u32| a[i] + (b[i] - a[i]) * k as f32 / n as f32;
        let all = (0..=rows).flat_map(|j| (0..=cols).map(move |i| (i, j)));
        let vertices = all.map(|(i, j)| [at(0, i, cols), 0., at(1, j, rows), 0., 1., 0., 0., 0.]);
        let cells = (0..rows).flat_map(|j| (0..cols).map(move |i| j * (cols + 1) + i));
        let below = cols + 1;
        let indices = cells.flat_map(|k| [k, k + 1, k + below, k + below, k + 1, k + below + 1]);
        (vertices.collect(), indices.collect())
    }
    /// The water at `[x, z]`, if there is any. `tide` is the time.
    pub fn at(&self, [x, z]: [f32; 2], tide: f32) -> Option<Sea> {
        let [a, b] = self.area;
        if x < a[0] || x > b[0] || z < a[1] || z > b[1] {
            return None;
        }
        let from = self.shore - z;
        let d = (self.slope * from).clamp(0., self.deep) + FILM;
        // How long a wave takes from here to the shore.
        let reach = self.deep / self.slope;
        let run = 2. / (self.slope * G.sqrt());
        let left = if from < 0. {
            from / (G * FILM).sqrt()
        } else {
            run * (d.sqrt() - FILM.sqrt()) + (from - reach).max(0.) / (G * d).sqrt()
        };
        let phase = TAU * (tide + left) / self.every;
        let set = 0.55 + 0.45 * (TAU * (tide + left) / self.sets).cos();
        let t = ((d - 0.2) / 1.).clamp(0., 1.);
        let steep = 1. - t * t * (3. - 2. * t);
        // It breaks where it is too shallow for it.
        let high = self.high * set * ((self.deep + FILM) / d).sqrt().sqrt();
        let most = 0.4 * d;
        let high = high / (1. + (high / most).powi(2)).sqrt();
        let across = 1. + 0.25 * (3. * PI * (x - a[0]) / (b[0] - a[0])).cos();
        let shape = phase.cos() * across
            + 0.22 * steep * (2. * phase).sin()
            + (0.1 + 0.15 * steep) * (2. * phase).cos();
        let height = high * shape;
        Some(Sea {
            height,
            flow: 0.8 * height * (G / d).sqrt(),
        })
    }
}
/// The time that waves go by, which is the same for everyone. It starts again
/// each hour, which is as long as many whole sets are.
pub fn tide() -> f32 {
    let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH);
    (now.unwrap_or_default().as_millis() % 3_600_000) as f32 / 1000.
}

#[cfg(test)]
mod tests {
    use crate::environment::World;

    fn pools() -> impl Iterator<Item = &'static super::super::Plan> {
        World::ALL
            .into_iter()
            .map(|w| w.plan())
            .filter(|p| p.ground.pool.is_some())
    }
    #[test]
    fn a_pools_floor_is_as_deep_as_its_waves_take_it_for() {
        for plan in pools() {
            let pool = plan.ground.pool.as_ref().unwrap();
            let [a, b] = pool.area;
            for i in 0..=100 {
                let z = a[1] + (b[1] - a[1]) * i as f32 / 100.;
                let deep = (pool.slope * (pool.shore - z)).min(pool.deep);
                let floor = plan.ground.floor([(a[0] + b[0]) / 2., z]);
                assert!((floor + deep).abs() < 0.01, "{z}: {floor} {deep}")
            }
            assert_eq!(3600. % pool.sets, 0.);
            assert_eq!(3600. % pool.every, 0.)
        }
    }
    #[test]
    fn waves_run_ashore_and_stay_in_the_pool() {
        for plan in pools() {
            let pool = plan.ground.pool.as_ref().unwrap();
            let [a, b] = pool.area;
            let x = (a[0] + b[0]) / 2.;
            let all = |z: f32| {
                (0..4000).map(move |i| {
                    pool.at([x, z], i as f32 * pool.sets / 4000.)
                        .unwrap()
                        .height
                })
            };
            let deep = all(a[1] + 1.).fold(0., f32::max);
            assert!((0.8..1.5).contains(&(deep / pool.high)), "{deep}");
            // Where the water gets to, it does not get out.
            assert!(all(b[1] - 0.1).fold(f32::MIN, f32::max) < plan.ground.floor([x, b[1] - 0.1]));
            // A crest is nearer the shore a moment later.
            let crest = |t: f32| {
                let at = |i: usize| a[1] + 2. + i as f32 * 0.02;
                (0..500).map(at).max_by(|&p, &q| {
                    let h = |z| pool.at([x, z], t).unwrap().height;
                    h(p).total_cmp(&h(q))
                })
            };
            let t = (0..100).map(|i| i as f32 * 0.1).find(|&t| {
                let z = crest(t).unwrap() - a[1];
                (3.0..6.0).contains(&z)
            });
            let t = t.unwrap();
            assert!(crest(t + 0.2) > crest(t));
            assert_eq!(pool.at([a[0] - 0.1, 0.], 0.), None)
        }
    }
}
