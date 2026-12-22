//! An avatar as it is dressed now: the bones of its body and of all that is
//! worn, as one skeleton, and what avatar.json says of them by their number.
use super::{
    folder::{Change, Cover, Folder, Item, Limbs, Look, Spring, Thick},
    hold::{self, Closed},
    model::{Bone, Model},
    turn::{Point, Turn, about, add, back, frame, length, nearest, sub, then, turn, unit},
};
use crate::geom::cross;
use anyhow::{Context, Result, ensure};
use std::{
    collections::{BTreeMap, HashMap},
    sync::Arc,
};

pub struct Rig {
    pub bones: Vec<Bone>,
    /// The body, then what is worn.
    pub models: Vec<Worn>,
    pub eyes: Point,
    /// How far the body goes on over its eyes.
    pub top: f32,
    pub head: usize,
    /// Which bones are the head and what goes with it.
    pub crown: Vec<bool>,
    /// The same for all of them above the waist, arms and all.
    pub near: Vec<bool>,
    /// From the hips up to the neck, those of them there are.
    pub trunk: Vec<usize>,
    pub hips: Option<usize>,
    pub chest: usize,
    pub sight: Vec<usize>,
    pub arms: [Option<Arm>; 2],
    pub legs: [Option<Leg>; 2],
    pub tail: Vec<usize>,
    pub chains: Vec<Chain>,
    pub capsules: Vec<Round>,
    pub face: Face,
    /// How thick they are to sit on, and to lie on.
    pub seat: f32,
    pub back: f32,
    /// How far the top of a thigh is from its middle.
    pub thigh: f32,
    /// How the fingers of each hand hold something they have on.
    pub grips: [Option<Grip>; 2],
}
#[derive(Clone, Copy, Debug)]
pub enum Grip {
    /// Curled like this, whatever the fingers do.
    Still([f32; 5]),
    /// They close round it this far, and no further.
    Round(Closed),
}
/// People's eyes are about this high. Someone in a smaller body reaches less
/// far with it.
pub const TALL: f32 = crate::environment::walk::STANDS;
/// How large someone is whose eyes are this high, for one as tall as people
/// are: mostly smaller.
pub fn small(eyes: Point) -> f32 {
    (eyes[1] / TALL).clamp(0.2, 2.5)
}
/// A hand that is closed like this has something in it, which it puts away for
/// a controller. A glove is only on it.
pub fn full(grip: &[f32; 5]) -> bool {
    grip.iter().any(|v| *v > 0.)
}
pub struct Worn {
    pub model: Arc<Model>,
    /// Its bones' places in the rig.
    pub bones: Vec<usize>,
    /// How each of its parts looks.
    pub looks: Vec<Look>,
    /// What its morphs are while nothing else happens.
    pub morphs: Vec<f32>,
    /// Whether it is in the left hand, and in the right.
    pub held: [bool; 2],
    /// How far it is from where it was made, to lie in the palm.
    pub moved: Point,
}
pub struct Arm {
    pub shoulder: Option<usize>,
    pub upper: usize,
    pub lower: usize,
    pub hand: usize,
    /// Bones from the root to the tip, and what each curls round.
    pub fingers: [Vec<(usize, Point)>; 5],
    /// The hand at rest: y along it, x out of the palm.
    pub palm: Turn,
    /// How far it goes along it to where the fingers begin, and out of it to
    /// where a controller's handle is.
    pub reach: [f32; 2],
    /// How far they close round that.
    pub closed: Closed,
}
pub struct Leg {
    pub upper: usize,
    pub lower: usize,
    pub foot: usize,
}
pub struct Chain {
    pub links: Vec<Link>,
    pub stiffness: f32,
    pub drag: f32,
    pub gravity: f32,
    pub limit: f32,
    /// Bones it turns with, and how much. What does is cloth round them, and
    /// they push it this way: never aside, or it would fall between two legs.
    pub follows: Vec<(usize, f32)>,
    pub out: Option<Point>,
}
pub struct Link {
    pub bone: usize,
    /// From the bone to the next, at rest.
    pub reach: Point,
    /// How near to each capsule its end comes: no nearer than it is at rest,
    /// so that nothing is pushed away from where it was made to be, unless the
    /// capsule is firm.
    pub clear: Vec<f32>,
    /// How thick what hangs on it is.
    pub thick: f32,
}
pub struct Round {
    pub bone: usize,
    pub from: Point,
    pub to: Point,
    pub radius: f32,
    /// It pushes away what is in it at rest too.
    pub firm: bool,
}
#[derive(Clone, Default)]
pub struct Shift {
    /// By model and morph.
    pub morphs: Vec<(usize, usize, f32)>,
    pub turns: Vec<(usize, Turn)>,
}
#[derive(Default)]
pub struct Face {
    /// Open, wide and round.
    pub mouth: [Shift; 3],
    pub blink: [Shift; 2],
    /// By id, with whether each leaves the mouth and the blinking alone.
    pub expressions: BTreeMap<String, (Shift, [bool; 2])>,
}
struct Names(HashMap<String, usize>);
impl Names {
    fn get(&self, name: &str) -> Result<usize> {
        let bone = self.0.get(name).copied();
        bone.with_context(|| format!("there is no bone {name:?}"))
    }
    fn maybe(&self, name: &Option<String>) -> Result<Option<usize>> {
        name.as_ref().map(|n| self.get(n)).transpose()
    }
    fn all(&self, names: &[String]) -> Result<Vec<usize>> {
        names.iter().map(|n| self.get(n)).collect()
    }
}
/// How wide a body is to sit on that does not say.
const SEAT: f32 = 0.09;

impl Rig {
    /// `models` has the body's and that of each thing worn.
    pub fn new(
        folder: &Folder,
        models: &HashMap<String, Arc<Model>>,
        worn: &[String],
    ) -> Result<Self> {
        let get = |name: &str| {
            let model = models.get(name).cloned();
            model.with_context(|| format!("{name} is not there"))
        };
        let items: Vec<&Item> = folder.seen(worn);
        let mut rig: Vec<Bone> = vec![];
        let mut names = Names(HashMap::new());
        let mut bodies = vec![];
        // What is worn can change how the body's own materials look.
        let changed: BTreeMap<_, _> = items.iter().flat_map(|i| &i.looks).collect();
        let body = (&folder.model, &folder.looks, [false; 2]);
        let files = [body].into_iter().chain(items.iter().filter_map(|i| {
            let held = [&i.grip.left, &i.grip.right];
            let held = held.map(|g| g.as_ref().is_some_and(full));
            Some((i.model.as_ref()?, &i.looks, held))
        }));
        for (file, looks, held) in files {
            let model = get(file)?;
            let mut bones = vec![];
            for b in &model.bones {
                let there = names.0.get(&b.name).copied();
                bones.push(there.unwrap_or_else(|| {
                    names.0.insert(b.name.clone(), rig.len());
                    rig.push(Bone {
                        above: b.above.map(|a| bones[a]),
                        ..b.clone()
                    });
                    rig.len() - 1
                }))
            }
            let look = |material: &String| {
                let own = looks.get(material).or(folder.looks.get(material));
                let look = changed.get(material).copied().or(own);
                look.cloned()
                    .with_context(|| format!("looks says nothing of {material:?} in {file}"))
            };
            let looks = model.parts.iter().map(|p| look(&p.material));
            bodies.push(Worn {
                looks: looks.collect::<Result<_>>().context("looks")?,
                morphs: vec![0.; model.morphs.len()],
                bones,
                model,
                held,
                moved: [0.; 3],
            })
        }
        ensure!(
            rig.len() <= super::model::BONES,
            "too many bones, dressed like this"
        );
        for (name, by) in items.iter().flat_map(|i| &i.morphs) {
            for b in &mut bodies {
                for (i, _) in b.model.morphs.iter().enumerate().filter(|v| v.1 == name) {
                    b.morphs[i] = *by
                }
            }
        }

        let s = &folder.skeleton;
        let head = names.get(&s.head).context("skeleton")?;
        let hips = names.maybe(&s.hips)?;
        let mut trunk: Vec<_> = hips.into_iter().collect();
        trunk.extend(names.all(&s.spine)?);
        let chest = names.maybe(&s.chest)?;
        trunk.extend(chest);
        let chest = chest.or(trunk.last().copied()).unwrap_or(head);
        trunk.extend(names.maybe(&s.neck)?);
        // The body's are only near to what it is. Those of what is worn are
        // there to be firm.
        let own = folder.shape.iter().map(|c| (c, false));
        let others = items.iter().flat_map(|i| &i.shape).map(|c| (c, true));
        let capsules: Vec<_> = (own.chain(others))
            .map(|(c, firm)| {
                Ok(Round {
                    bone: names.get(&c.bone)?,
                    from: c.from,
                    to: c.to,
                    radius: c.radius,
                    firm,
                })
            })
            .collect::<Result<_>>()
            .context("shape")?;
        let round = |b: usize| capsules.iter().find(|c| c.bone == b);
        // Its underside, below where the bone is, and its back.
        let [seat, back] = [1, 2].map(|i| {
            hips.and_then(round).map_or(SEAT, |c| {
                rig[c.bone].at[i] - (c.from[i].min(c.to[i]) - c.radius)
            })
        });
        let thigh = s
            .left
            .upper_leg
            .as_ref()
            .and_then(|b| round(names.get(b).ok()?));
        let thigh = thigh.map_or(seat * 0.5, |c| c.radius);
        let springs = folder
            .springs
            .iter()
            .chain(items.iter().flat_map(|i| &i.springs));
        let sides = [&s.left, &s.right];
        let [left, right] = sides.map(|l| arm(l, &rig, &names));
        let mut arms = [left?, right?];
        let mut grips = [0, 1].map(|h| {
            let mut all = items.iter().rev().map(|i| [i.grip.left, i.grip.right][h]);
            all.find_map(|g| g).map(Grip::Still)
        });
        for (h, arm) in arms.iter_mut().enumerate() {
            if let Some(arm) = arm {
                let grip = holds(arm, h, small(folder.eyes), &rig, &mut bodies);
                grips[h] = grip.map(Grip::Round).or(grips[h])
            }
        }
        let mut chains: Vec<Chain> = vec![];
        for s in springs {
            let chain = chain(s, &rig, &names, &capsules, &arms)
                .with_context(|| format!("spring {:?}", s.name))?;
            // Things worn over each other can hang from the same bones.
            let shares = |c: &Chain| c.links[0].bone == chain.links[0].bone;
            if !chains.iter().any(shares) {
                chains.push(chain)
            }
        }
        let shift = |c: &Change| shift(&c.morphs, &c.turns, &bodies, &names).context("face");
        let f = &folder.face;
        let expressions = f.expressions.iter().map(|e| {
            let what = shift(&Change {
                morphs: e.morphs.clone(),
                turns: e.turns.clone(),
            });
            let free = [Cover::Mouth, Cover::Blink].map(|c| !e.covers.contains(&c));
            Ok((e.id.clone(), (what?, free)))
        });
        let face = Face {
            mouth: [
                shift(&f.mouth.open)?,
                shift(&f.mouth.wide)?,
                shift(&f.mouth.round)?,
            ],
            blink: [shift(&f.blink.left)?, shift(&f.blink.right)?],
            expressions: expressions.collect::<Result<_>>()?,
        };
        let [left, right] = sides.map(|l| leg(l, &names));
        let corners = bodies[0].model.parts.iter().flat_map(|p| &p.corners);
        let top = corners.fold(folder.eyes[1], |top, c| top.max(c[1])) - folder.eyes[1];
        let below = |roots: &[usize]| {
            let mut all = vec![false; rig.len()];
            for (i, b) in rig.iter().enumerate() {
                all[i] = roots.contains(&i) || b.above.is_some_and(|above| all[above])
            }
            all
        };
        let crown = below(&[head]);
        let near = match trunk.get(1) {
            Some(&waist) => below(&[waist]),
            None => {
                let arms = arms.iter().flatten();
                below(
                    &arms
                        .map(|a| a.shoulder.unwrap_or(a.upper))
                        .collect::<Vec<_>>(),
                )
            }
        };
        Ok(Self {
            crown,
            near,
            eyes: folder.eyes,
            top,
            legs: [left?, right?],
            tail: names.all(&s.tail)?,
            sight: names.all(&s.eyes)?,
            bones: rig,
            models: bodies,
            head,
            trunk,
            hips,
            chest,
            arms,
            chains,
            capsules,
            face,
            seat,
            back,
            thigh,
            grips,
        })
    }
    pub fn at(&self, bone: usize) -> Point {
        self.bones[bone].at
    }
    /// From one bone to another, at rest.
    pub fn way(&self, from: usize, to: usize) -> Point {
        sub(self.at(to), self.at(from))
    }
}
/// How a hand holds a controller, and how far its fingers close round what is
/// worn in it, which goes to its palm.
fn holds(
    arm: &mut Arm,
    hand: usize,
    small: f32,
    bones: &[Bone],
    models: &mut [Worn],
) -> Option<Closed> {
    let [body, worn @ ..] = models else {
        return None;
    };
    let (body, own) = (&body.model, &body.bones);
    let at = bones[arm.hand].at;
    let fingers = arm.fingers.iter().flatten().map(|f| f.0);
    let mut has = vec![false; bones.len()];
    fingers.chain([arm.hand]).for_each(|b| has[b] = true);
    let mut skin = hold::surface(body, |b| has[own[b]]);
    skin.iter_mut().for_each(|p| p.0 = own[p.0]);
    let of = |b: usize| skin.iter().filter(move |p| p.0 == b).map(|p| p.1);
    let palm: Vec<_> = of(arm.hand).collect();
    let fingers = (arm.fingers.each_ref()).map(|f| hold::joints(f, bones, &skin));
    let thing = hold::surface(&hold::CONTROLLERS, |b| b == hand);
    let placed = |arm: &Arm| -> Vec<Point> {
        let (wrist, turned) = hold::wrist(arm, hand, 1., small);
        let from = |p: &Point| turn(back(turned), sub(*p, wrist).map(|v| v * small));
        thing.iter().map(|(_, p)| add(at, from(p), 1.)).collect()
    };
    arm.reach[1] = hold::lift(arm, bones, &palm, &placed(arm)).unwrap_or(0.);
    arm.closed = hold::closed(&fingers, &placed(arm));

    let worn = worn.iter_mut().rev().find(|w| w.held[hand])?;
    let thing = hold::surface(&worn.model, |_| true);
    let mut thing: Vec<_> = thing.into_iter().map(|p| p.1).collect();
    if !worn.held[1 - hand]
        && let Some(by) = hold::lift(arm, bones, &palm, &thing).filter(|by| by.abs() < hold::MOVES)
    {
        worn.moved = turn(arm.palm, [by, 0., 0.]);
        for p in &mut thing {
            *p = add(*p, worn.moved, 1.)
        }
    }
    Some(hold::closed(&fingers, &thing))
}
fn leg(l: &Limbs, names: &Names) -> Result<Option<Leg>> {
    let bones = [&l.upper_leg, &l.lower_leg, &l.foot].map(|n| names.maybe(n));
    let [upper, lower, foot] = bones;
    Ok(match (upper?, lower?, foot?) {
        (Some(upper), Some(lower), Some(foot)) => Some(Leg { upper, lower, foot }),
        _ => None,
    })
}
fn arm(l: &Limbs, rig: &[Bone], names: &Names) -> Result<Option<Arm>> {
    let bones = [&l.upper_arm, &l.lower_arm, &l.hand].map(|n| names.maybe(n));
    let [upper, lower, hand] = bones;
    let (Some(upper), Some(lower), Some(hand)) = (upper?, lower?, hand?) else {
        return Ok(None);
    };
    let at = |b: usize| rig[b].at;
    let mut fingers: [Vec<usize>; 5] = Default::default();
    for (to, from) in fingers.iter_mut().zip(l.fingers.each()) {
        *to = names.all(from)?
    }
    let root = |i: usize| fingers[i].first().map(|&b| at(b));
    let long = (1..5).filter_map(root).collect::<Vec<_>>();
    let along = match long.len() {
        0 => sub(at(hand), at(lower)),
        n => {
            let middle = long.iter().fold([0.; 3], |a, b| add(a, *b, 1. / n as f32));
            sub(middle, at(hand))
        }
    };
    // One without fingers holds things with the end of its arm.
    let far = if long.is_empty() { 0. } else { length(along) };
    let along = unit(along);
    // The palm faces down, unless a thumb or the row of fingers says more.
    // Arms at rest are to the sides, so x says which hand it is.
    let side = if along[0] >= 0. { 1. } else { -1. };
    let across = match (long.first(), long.last()) {
        (Some(a), Some(b)) if long.len() > 1 => sub(*a, *b),
        _ => [0., 0., 1.],
    };
    let palm = unit(cross(along, across).map(|v| v * side));
    let curled = |i: usize, bones: &[usize]| -> Vec<(usize, Point)> {
        let way = |k: usize| match bones.get(k + 1) {
            Some(&next) => unit(sub(at(next), at(bones[k]))),
            None if k > 0 => unit(sub(at(bones[k]), at(bones[k - 1]))),
            None => along,
        };
        // A thumb goes across the palm.
        let toward = if i == 0 {
            unit(add(palm, across, -6.))
        } else {
            palm
        };
        let axis = |k| unit(cross(way(k), toward));
        (0..bones.len()).map(|k| (bones[k], axis(k))).collect()
    };
    let mut i = 0..;
    Ok(Some(Arm {
        reach: [far, 0.],
        closed: hold::SHUT,
        shoulder: names.maybe(&l.shoulder)?,
        upper,
        lower,
        hand,
        fingers: fingers.map(|bones| curled(i.next().unwrap(), &bones)),
        palm: frame(along, palm),
    }))
}
fn chain(
    s: &Spring,
    rig: &[Bone],
    names: &Names,
    capsules: &[Round],
    arms: &[Option<Arm>; 2],
) -> Result<Chain> {
    let bones = names.all(&s.bones)?;
    let follows = s.follows.iter().map(|(n, &by)| Ok((names.get(n)?, by)));
    let follows: Vec<_> = follows.collect::<Result<_>>()?;
    // Hands lie on a skirt, and do not push it aside.
    let passes = |b: usize| {
        let mut arms = arms.iter().flatten();
        !follows.is_empty() && arms.any(|a| [a.upper, a.lower, a.hand].contains(&b))
    };
    for pair in bones.windows(2) {
        let mut above = rig[pair[1]].above;
        while above.is_some_and(|a| a != pair[0]) {
            above = rig[above.unwrap()].above
        }
        ensure!(
            above.is_some(),
            "{:?} is not above {:?}",
            rig[pair[0]].name,
            rig[pair[1]].name
        )
    }
    ensure!(rig[bones[0]].above.is_some(), "it hangs from nothing");
    let last = bones.len() - 1;
    let reach = |i: usize| -> Point {
        if i < last {
            return sub(rig[bones[i + 1]].at, rig[bones[i]].at);
        }
        let above = if i > 0 {
            bones[i - 1]
        } else {
            rig[bones[0]].above.unwrap()
        };
        unit(sub(rig[bones[i]].at, rig[above].at)).map(|v| v * s.end)
    };
    let thick = |i: usize| match s.radius {
        Thick::Even(r) => r,
        t => t.at((i + 1) as f32 / bones.len() as f32),
    };
    let links = (0..bones.len()).map(|i| {
        let tip = add(rig[bones[i]].at, reach(i), 1.);
        let clear = capsules.iter().map(|c| {
            let apart = length(sub(tip, nearest(tip, c.from, c.to)));
            let whole = c.radius + thick(i);
            if passes(c.bone) {
                0.
            } else if c.firm {
                whole
            } else {
                whole.min(apart * 0.98)
            }
        });
        ensure!(length(reach(i)) > 1e-4, "two of its bones are in one place");
        Ok(Link {
            bone: bones[i],
            reach: reach(i),
            clear: clear.collect(),
            thick: thick(i),
        })
    });
    Ok(Chain {
        links: links.collect::<Result<_>>()?,
        stiffness: s.stiffness,
        drag: s.drag,
        gravity: s.gravity,
        limit: s.limit.to_radians(),
        out: (!follows.is_empty()).then(|| {
            let above = rig[bones[0]].above.unwrap_or(bones[0]);
            let [x, _, z] = sub(rig[bones[0]].at, rig[above].at);
            unit([x, 0., z])
        }),
        follows,
    })
}
fn shift(
    morphs: &BTreeMap<String, f32>,
    turns: &BTreeMap<String, Point>,
    bodies: &[Worn],
    names: &Names,
) -> Result<Shift> {
    let mut out = Shift::default();
    for (name, &by) in morphs {
        let before = out.morphs.len();
        for (m, body) in bodies.iter().enumerate() {
            let all = body.model.morphs.iter().enumerate();
            out.morphs
                .extend(all.filter(|v| v.1 == name).map(|v| (m, v.0, by)))
        }
        ensure!(out.morphs.len() > before, "there is no morph {name:?}")
    }
    for (name, by) in turns {
        let [x, y, z] = by.map(f32::to_radians);
        let turn = then(
            about([0., 0., 1.], z),
            then(about([0., 1., 0.], y), about([1., 0., 0.], x)),
        );
        out.turns.push((names.get(name)?, turn))
    }
    Ok(out)
}
