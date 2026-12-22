//! avatar.json, which says what everything in an avatar's folder is.
//! docs/AVATARS.md explains it to whoever makes one; web/src/avatar/folder.ts
//! reads it in the browser. It may come from strangers, so all it says is
//! checked.
use super::turn::Point;
use anyhow::{Result, ensure};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

pub const FORMAT: u32 = 1;
pub const FILE: &str = "avatar.json";
/// The most a file of it takes, and all of them.
pub const LARGEST: u64 = 24 << 20;
const THINGS: usize = 256;

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Folder {
    pub format: u32,
    pub name: String,
    /// The body, which is always there.
    pub model: String,
    /// Between the eyes of whoever wears it, in the model at rest.
    pub eyes: Point,
    pub skeleton: Skeleton,
    pub looks: BTreeMap<String, Look>,
    #[serde(default)]
    pub face: Face,
    #[serde(default)]
    pub springs: Vec<Spring>,
    /// What the body is like to bump into.
    #[serde(default)]
    pub shape: Vec<Capsule>,
    #[serde(default)]
    pub wardrobe: Vec<Item>,
}
/// Which bone is which. Only the head has to be there.
#[derive(Clone, Debug, Default, Deserialize, Serialize)]
#[serde(default, deny_unknown_fields)]
pub struct Skeleton {
    pub hips: Option<String>,
    pub spine: Vec<String>,
    pub chest: Option<String>,
    pub neck: Option<String>,
    pub head: String,
    pub jaw: Option<String>,
    /// Left, then right.
    pub eyes: Vec<String>,
    pub left: Limbs,
    pub right: Limbs,
    pub tail: Vec<String>,
    pub ears: Vec<Vec<String>>,
}
#[derive(Clone, Debug, Default, Deserialize, Serialize)]
#[serde(default, deny_unknown_fields)]
pub struct Limbs {
    pub shoulder: Option<String>,
    pub upper_arm: Option<String>,
    pub lower_arm: Option<String>,
    pub hand: Option<String>,
    pub fingers: Fingers,
    pub upper_leg: Option<String>,
    pub lower_leg: Option<String>,
    pub foot: Option<String>,
    pub toes: Option<String>,
}
#[derive(Clone, Debug, Default, Deserialize, Serialize)]
#[serde(default, deny_unknown_fields)]
pub struct Fingers {
    pub thumb: Vec<String>,
    pub index: Vec<String>,
    pub middle: Vec<String>,
    pub ring: Vec<String>,
    pub little: Vec<String>,
}
impl Fingers {
    pub fn each(&self) -> [&[String]; 5] {
        [
            &self.thumb,
            &self.index,
            &self.middle,
            &self.ring,
            &self.little,
        ]
        .map(|v| &v[..])
    }
}
/// How a material looks.
#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Look {
    pub picture: Option<String>,
    /// Over the picture, or on its own. As it is written on a screen.
    #[serde(default = "white")]
    pub color: Point,
    #[serde(default)]
    pub look: Style,
    /// 1 hides what is behind it. Below that it is see-through.
    #[serde(default = "one")]
    pub solid: f32,
    /// Whether the picture has holes in it, where it is see-through.
    #[serde(default)]
    pub holes: bool,
    /// Whether it is seen from its back too, as strands of hair and cloth are.
    #[serde(default)]
    pub thin: bool,
}
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Style {
    /// Lit softly all round.
    #[default]
    Plain,
    /// Light and shadow with an edge between them.
    Toon,
    /// Light of its own.
    Glow,
    /// Brighter toward its edges, as short fur is.
    Fuzzy,
    /// The room in it, as metal and glass have.
    Shiny,
}
fn white() -> Point {
    [1.; 3]
}
fn one() -> f32 {
    1.
}
/// Morphs by how much, and bones by how far they turn round x, y and z, in
/// degrees.
#[derive(Clone, Debug, Default, Deserialize, Serialize)]
#[serde(default, deny_unknown_fields)]
pub struct Change {
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    pub morphs: BTreeMap<String, f32>,
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    pub turns: BTreeMap<String, Point>,
}
#[derive(Clone, Debug, Default, Deserialize, Serialize)]
#[serde(default, deny_unknown_fields)]
pub struct Face {
    pub mouth: Mouth,
    pub blink: Blink,
    pub expressions: Vec<Expression>,
}
/// The mouth's shapes at their most. A voice mixes them.
#[derive(Clone, Debug, Default, Deserialize, Serialize)]
#[serde(default, deny_unknown_fields)]
pub struct Mouth {
    /// As in "ah".
    pub open: Change,
    /// As in "ee".
    pub wide: Change,
    /// As in "oo".
    pub round: Change,
}
#[derive(Clone, Debug, Default, Deserialize, Serialize)]
#[serde(default, deny_unknown_fields)]
pub struct Blink {
    pub left: Change,
    pub right: Change,
}
#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Expression {
    pub id: String,
    pub name: String,
    #[serde(default)]
    pub morphs: BTreeMap<String, f32>,
    #[serde(default)]
    pub turns: BTreeMap<String, Point>,
    /// What stays still while it is worn.
    #[serde(default)]
    pub covers: Vec<Cover>,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Cover {
    Mouth,
    Blink,
}
/// A chain of bones that swings.
#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Spring {
    #[serde(default)]
    pub name: String,
    pub bones: Vec<String>,
    /// How far the last bone goes on, in meters.
    pub end: f32,
    /// 0 is limp, 1 hardly gives.
    pub stiffness: f32,
    /// 0 swings on and on, 1 comes straight to rest.
    pub drag: f32,
    /// 0 keeps its shape, 1 hangs straight down.
    #[serde(default)]
    pub gravity: f32,
    /// How thick it is, or how thick at its root and its tip.
    pub radius: Thick,
    /// How far each bone turns at most, in degrees.
    pub limit: f32,
    /// Bones that it turns with, and how much, as a skirt does with the legs.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub follows: BTreeMap<String, f32>,
}
#[derive(Clone, Copy, Debug, Deserialize, Serialize)]
#[serde(untagged)]
pub enum Thick {
    Even(f32),
    Tapers([f32; 2]),
}
impl Thick {
    pub fn at(self, along: f32) -> f32 {
        match self {
            Self::Even(r) => r,
            Self::Tapers([a, b]) => a + (b - a) * along,
        }
    }
}
/// Round the line from one point to another, both in the model at rest.
#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Capsule {
    pub bone: String,
    pub from: Point,
    pub to: Point,
    pub radius: f32,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Deserialize, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Sort {
    /// Of both of these there is always one on, if there are any.
    Color,
    Hair,
    Clothes,
    Accessory,
    /// Something about the body itself.
    Toggle,
}
#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Item {
    pub id: String,
    pub name: String,
    pub kind: Sort,
    /// What a color looks like in the list, which has no picture of it.
    pub swatch: Option<Point>,
    /// The outfit it belongs to, by its name. It has a list of its own.
    pub outfit: Option<String>,
    /// Worn until they choose otherwise.
    #[serde(default)]
    pub on: bool,
    /// Of the items with the same slot, only one is on.
    pub slot: Option<String>,
    pub model: Option<String>,
    /// Its own materials, and others of the body.
    #[serde(default)]
    pub looks: BTreeMap<String, Look>,
    #[serde(default)]
    pub morphs: BTreeMap<String, f32>,
    #[serde(default)]
    pub springs: Vec<Spring>,
    /// What hair bumps into besides the body.
    #[serde(default)]
    pub shape: Vec<Capsule>,
    /// By the body's materials, pictures that are black where it hides them.
    #[serde(default)]
    pub hides: BTreeMap<String, String>,
    /// Items that are not seen while it is on, as a watch under a sleeve.
    #[serde(default)]
    pub covers: Vec<String>,
    #[serde(default)]
    pub grip: Grip,
}
/// How far fingers are curled round something, whatever theirs do: from the
/// thumb on, each from 0 to 1.
#[derive(Clone, Debug, Default, Deserialize, Serialize)]
#[serde(default, deny_unknown_fields)]
pub struct Grip {
    pub left: Option<[f32; 5]>,
    pub right: Option<[f32; 5]>,
}
impl Item {
    /// Items that share this take each other's place.
    pub fn place(&self) -> Option<&str> {
        match self.kind {
            Sort::Color => Some("color"),
            Sort::Hair => Some("hair"),
            _ => self.slot.as_deref(),
        }
    }
    /// Whether it is clothing of this outfit.
    pub fn of(&self, outfit: &str) -> bool {
        self.kind == Sort::Clothes && self.outfit.as_deref() == Some(outfit)
    }
}
/// A file right inside the folder: nothing else is an avatar's to name.
pub fn is_file(name: &str) -> bool {
    let fine = |c: char| c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | '_' | ' ');
    (1..=64).contains(&name.len()) && !name.starts_with('.') && name.chars().all(fine)
}
fn finite(v: &[f32], most: f32) -> bool {
    v.iter().all(|v| v.is_finite() && v.abs() <= most)
}
impl Folder {
    pub fn read(bytes: &[u8]) -> Result<Self> {
        let folder: Self = serde_json::from_slice(bytes)?;
        folder.check()?;
        Ok(folder)
    }
    fn check(&self) -> Result<()> {
        ensure!(
            self.format == FORMAT,
            "format is {}, not {FORMAT}",
            self.format
        );
        ensure!(!self.name.trim().is_empty(), "it has no name");
        ensure!(finite(&self.eyes, 10.), "eyes are out of reach");
        ensure!(
            (0.05..4.).contains(&self.eyes[1]),
            "eyes are {} m up",
            self.eyes[1]
        );
        ensure!(self.skeleton.eyes.len() <= 2, "it has more than two eyes");
        ensure!(self.shape.len() <= THINGS, "shape has too much in it");
        ensure!(self.wardrobe.len() <= THINGS, "wardrobe has too much in it");
        ensure!(
            self.face.expressions.len() <= THINGS,
            "too many expressions"
        );
        for c in self
            .shape
            .iter()
            .chain(self.wardrobe.iter().flat_map(|i| &i.shape))
        {
            let sound = finite(&c.from, 10.) && finite(&c.to, 10.) && c.radius > 0.;
            ensure!(sound && finite(&[c.radius], 2.), "shape round {:?}", c.bone)
        }
        let mut ids = std::collections::BTreeSet::new();
        for i in &self.wardrobe {
            ensure!(is_file(&i.id), "{:?} is no id", i.id);
            ensure!(
                ids.insert(&i.id),
                "two things in the wardrobe are {:?}",
                i.id
            );
            let mut curls = i.grip.left.iter().chain(&i.grip.right).flatten();
            ensure!(
                curls.all(|v| (0. ..=1.).contains(v)),
                "the grip of {:?} goes from 0 to 1",
                i.id
            );
            ensure!(
                i.outfit.as_ref().is_none_or(|o| !o.trim().is_empty()),
                "the outfit of {:?} has no name",
                i.id
            );
            ensure!(
                i.kind != Sort::Color || i.swatch.is_some(),
                "the color {:?} needs a swatch",
                i.id
            )
        }
        for e in &self.face.expressions {
            ensure!(is_file(&e.id), "{:?} is no id", e.id)
        }
        let springs = self.wardrobe.iter().flat_map(|i| &i.springs);
        for s in self.springs.iter().chain(springs) {
            let shares = [s.stiffness, s.drag, s.gravity];
            ensure!(!s.bones.is_empty(), "spring {:?} has no bones", s.name);
            ensure!(
                shares.iter().all(|v| (0. ..=1.).contains(v)),
                "stiffness, drag and gravity of spring {:?} go from 0 to 1",
                s.name
            );
            ensure!(
                (0. ..=180.).contains(&s.limit),
                "limit of spring {:?}",
                s.name
            );
            let all = s.follows.values().sum::<f32>();
            ensure!(
                s.follows.values().all(|v| *v >= 0.) && all <= 1.001,
                "what spring {:?} follows is more than 1",
                s.name
            );
            let sizes = [s.end, s.radius.at(0.), s.radius.at(1.)];
            ensure!(
                sizes.iter().all(|v| (0. ..=2.).contains(v)),
                "size of spring {:?}",
                s.name
            );
            ensure!(s.end > 0., "spring {:?} needs an end", s.name)
        }
        for file in self.files() {
            ensure!(is_file(file), "{file:?} is not a file in the folder")
        }
        Ok(())
    }
    /// Every file it names, each once.
    pub fn files(&self) -> Vec<&str> {
        self.named(&self.wardrobe.iter().collect::<Vec<_>>())
    }
    /// The body's files and those of these items.
    fn named<'a>(&'a self, items: &[&'a Item]) -> Vec<&'a str> {
        let looks = items.iter().flat_map(|i| i.looks.values());
        let mut files: Vec<_> = [&self.model]
            .into_iter()
            .chain(items.iter().filter_map(|i| i.model.as_ref()))
            .chain(items.iter().flat_map(|i| i.hides.values()))
            .chain((self.looks.values().chain(looks)).filter_map(|l| l.picture.as_ref()))
            .map(|v| &**v)
            .collect();
        files.sort();
        files.dedup();
        files
    }
    /// The files that someone who has this on needs.
    pub fn needs(&self, worn: &[String]) -> Vec<&str> {
        let on = |i: &&Item| worn.contains(&i.id);
        let mut files = self.named(&self.wardrobe.iter().filter(on).collect::<Vec<_>>());
        files.push(FILE);
        files
    }
    /// The items of `worn` that are to be seen, as nothing covers them.
    pub fn seen(&self, worn: &[String]) -> Vec<&Item> {
        let on = |i: &&Item| worn.contains(&i.id);
        let items: Vec<_> = self.wardrobe.iter().filter(on).collect();
        let covered = |i: &&Item| items.iter().any(|o| o.covers.contains(&i.id));
        items.iter().copied().filter(|i| !covered(i)).collect()
    }
    /// Its outfits, in the order they are first named.
    pub fn outfits(&self) -> Vec<&str> {
        let mut names: Vec<&str> = vec![];
        for name in self.wardrobe.iter().filter_map(|i| i.outfit.as_deref()) {
            if !names.contains(&name) {
                names.push(name)
            }
        }
        names
    }
    /// How many clothes of this outfit are on.
    pub fn count(&self, worn: &[String], outfit: &str) -> usize {
        let on = |i: &&Item| i.of(outfit) && worn.contains(&i.id);
        self.wardrobe.iter().filter(on).count()
    }
    /// Take all clothes off, then put on those of this outfit, if any. The
    /// rest stays as it is.
    pub fn change(&self, worn: &[String], outfit: Option<&str>) -> Vec<String> {
        let is = |id: &String, f: &dyn Fn(&Item) -> bool| {
            self.wardrobe.iter().any(|i| i.id == *id && f(i))
        };
        let mut out: Vec<_> = (worn.iter())
            .filter(|id| !is(id, &|i| i.kind == Sort::Clothes))
            .cloned()
            .collect();
        let wanted = self
            .wardrobe
            .iter()
            .filter(|i| outfit.is_some_and(|o| i.of(o)));
        out.extend(wanted.map(|i| i.id.clone()));
        self.settle(out)
    }
    /// Take the clothes of this outfit off.
    pub fn without(&self, worn: &[String], outfit: &str) -> Vec<String> {
        let of = |id: &String| self.wardrobe.iter().any(|i| i.id == *id && i.of(outfit));
        self.settle(worn.iter().filter(|id| !of(id)).cloned().collect())
    }
    /// What is on at first.
    pub fn outfit(&self) -> Vec<String> {
        self.settle(
            (self.wardrobe.iter())
                .filter(|i| i.on)
                .map(|i| i.id.clone())
                .collect(),
        )
    }
    /// What of `worn` there is, with one of each place, and a color and hair.
    pub fn settle(&self, worn: Vec<String>) -> Vec<String> {
        let mut taken = std::collections::BTreeSet::new();
        let mut on: Vec<_> = (self.wardrobe.iter())
            .filter(|i| worn.contains(&i.id))
            .filter(|i| i.place().is_none_or(|p| taken.insert(p)))
            .collect();
        for (place, kind) in [("color", Sort::Color), ("hair", Sort::Hair)] {
            if !taken.contains(place) {
                on.extend(self.wardrobe.iter().find(|i| i.kind == kind))
            }
        }
        on.into_iter().map(|i| i.id.clone()).collect()
    }
    /// Put this on, or take it off.
    pub fn toggle(&self, worn: &[String], id: &str) -> Vec<String> {
        let Some(item) = self.wardrobe.iter().find(|i| i.id == id) else {
            return worn.to_vec();
        };
        let on = worn.iter().any(|w| w == id);
        let apart = |w: &&String| {
            let other = self.wardrobe.iter().find(|i| i.id == **w);
            **w != id && !other.is_some_and(|o| o.place().is_some() && o.place() == item.place())
        };
        let mut out: Vec<_> = worn.iter().filter(apart).cloned().collect();
        if !on {
            out.push(id.into())
        }
        self.settle(out)
    }
}
