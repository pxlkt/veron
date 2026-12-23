//! Everyone's steps, which are heard as what they walk on: from where they are seen,
//! so nobody sends any of it. They are as long as src/avatar/gait.rs has them.
//! web/src/ui/shell/steps.ts is the same in the browser.
use super::super::Desktop;
use super::{lobby, splash};
use crate::environment::walk::{Ground, STANDS};

/// Whoever goes slower than this only leans, in meters a second.
const LEANS: f32 = 0.35;
/// Nobody goes this fast: they are somewhere else all of a sudden.
const JUMPS: f32 = 12.;
/// How long legs are, as a share of what is known of how tall they are.
const LEGS: f32 = 0.85;
/// Whose eyes are this far above where they would stand is off the floor.
const OFF: f32 = 0.15;
/// A floor is wet from this deep on.
const WET: f32 = 0.04;
/// Of the kinds of floor in steps.ogg, the last is water.
const WATER: usize = 4;

/// Someone who walks.
#[derive(Clone, Copy)]
struct Walker {
    id: u32,
    at: [f32; 2],
    /// Meters a second, as of late.
    fast: f32,
    /// How much of a step they have done, and for how long they are off the floor.
    done: f32,
    off: f32,
}
/// Someone's foot came down.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Step {
    pub at: [f32; 3],
    /// Which floor of steps.ogg it is on.
    pub on: usize,
    /// From 0 to 1.
    pub hard: f32,
}
#[derive(Default)]
pub struct Steps {
    walkers: Vec<Walker>,
    /// How many there have been, and on what the last was.
    #[cfg(test)]
    pub taken: (usize, Option<usize>),
}
impl Steps {
    /// `who` is where the eyes of everyone who stands are, and how large they are.
    fn update(
        &mut self,
        ground: &Ground,
        tide: f32,
        who: &[(u32, [f32; 3], f32)],
        since: f32,
    ) -> Vec<Step> {
        if since <= 0. {
            return vec![];
        }
        let mut steps = vec![];
        let was = std::mem::take(&mut self.walkers);
        for &(id, [x, y, z], small) in who {
            let before = was.iter().find(|w| w.id == id);
            let mut w = before.copied().unwrap_or(Walker {
                id,
                at: [x, z],
                fast: 0.,
                done: 0.5,
                off: 0.,
            });
            let far = (x - w.at[0]).hypot(z - w.at[1]);
            w.at = [x, z];
            let floor = ground.floor([x, z]);
            let mut put = |hard: f32| {
                let deep = ground.sea([x, z], tide).map_or(0., |s| s.height - floor);
                steps.push(Step {
                    at: [x, floor, z],
                    on: if deep > WET {
                        WATER
                    } else {
                        ground.tread([x, z]) as usize
                    },
                    hard,
                })
            };
            if far > JUMPS * since {
                (w.fast, w.done, w.off) = (0., 0.5, 0.)
            } else if y - floor - STANDS * small > OFF {
                w.off += since
            } else if w.off > 0. {
                // Down again. A stair is no jump.
                if w.off > 0.2 {
                    put(1.)
                }
                (w.off, w.done) = (0., 0.)
            } else {
                w.fast += (far / since - w.fast) * (1. - (-since * 9.).exp());
                if w.fast > LEANS {
                    let legs = LEGS * small;
                    let long = (w.fast / (9.81 * legs).sqrt()).powf(0.6) * legs;
                    w.done += far / long;
                    if w.done >= 1. {
                        w.done = (w.done - 1.).min(0.5);
                        put((0.35 + 0.18 * w.fast).min(1.))
                    }
                } else {
                    // The next one begins at once.
                    w.done = 0.5
                }
            }
            self.walkers.push(w)
        }
        #[cfg(test)]
        if let Some(last) = steps.last() {
            self.taken = (self.taken.0 + steps.len(), Some(last.on))
        }
        steps
    }
}
pub fn update(d: &mut Desktop, since: f32) {
    let world = d.shell.theater.room().world;
    let Some((frame, world)) = lobby::frame(d).zip(world) else {
        d.shell.steps = Steps::default();
        return;
    };
    let who: Vec<_> = (splash::swimmers(d, frame).iter())
        .map(|s| (s.id, s.eyes, s.small))
        .collect();
    let tide = d.shell.theater.tide(d.now);
    let steps = (d.shell.steps).update(&world.plan().ground, tide, &who, since);
    for Step { at, on, hard } in steps {
        splash::hear(d, at, crate::ambience::Noise::Step(on), hard)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::environment::World;

    /// Someone walks along z for so many seconds.
    fn walk(world: World, x: f32, from: f32, speed: f32, up: f32) -> Vec<Step> {
        let ground = &world.plan().ground;
        let mut steps = Steps::default();
        let mut all = vec![];
        for i in 0..180 {
            let z = from + speed * i as f32 / 60.;
            let y = ground.floor([x, z]) + STANDS + up;
            all.extend(steps.update(ground, 0., &[(0, [x, y, z], 1.)], 1. / 60.))
        }
        all
    }
    #[test]
    fn whoever_walks_is_heard_on_what_they_walk_on() {
        let on = |world, x, z| {
            let steps = walk(world, x, z, 0.8, 0.);
            assert!((4..9).contains(&steps.len()), "{world:?} {}", steps.len());
            steps[0].on
        };
        // Carpet, boards and wood, and at the pool tiles and then water.
        assert_eq!(on(World::Cinema, 0., 1.), 2);
        assert_eq!(on(World::Penthouse, 0., 0.), 1);
        assert_eq!(on(World::Penthouse, 0., 5.), 0);
        assert_eq!(on(World::Lake, 0., 25.), 1);
        assert_eq!(on(World::Lake, 2.5, 38.), 0);
        assert_eq!(on(World::WavePool, 0., 9.5), 3);
        assert_eq!(on(World::WavePool, 20., 3.), 0);
        assert_eq!(on(World::WavePool, 0., -1.), 4)
    }
    #[test]
    fn who_stands_leans_or_floats_makes_no_steps() {
        assert!(walk(World::Cinema, 0., 1., 0., 0.).is_empty());
        assert!(walk(World::Cinema, 0., 1., 0.2, 0.).is_empty());
        assert!(walk(World::WavePool, 0., -9., 0.8, 0.5).is_empty());
        // Who runs takes longer steps, and more of them.
        let [slow, fast] = [1.7, 3.2].map(|v| walk(World::Cinema, 0., -4., v, 0.));
        assert!(fast.len() > slow.len() && fast.len() < 2 * slow.len());
        assert!(fast[1].hard > slow[1].hard)
    }
}
