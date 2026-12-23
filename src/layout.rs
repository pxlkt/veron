//! Where windows stand. A window or a group of them stands anywhere in the
//! world, facing whichever way it was put, and stays there: nothing turns
//! or lines up by itself. The one rule kept is that windows never go
//! through or cover one another where they stand together.
use crate::{
    geom::{CENTER, M, Matrix, Pose, cross, dot},
    hold::{Hold, MIDDLE, Trail, User, middle},
    registry::Id,
};
use std::collections::BTreeMap;
pub const DEFAULT: [i32; 2] = [1440, 810];
/// A new window opens this far from the eyes, its middle this far below
/// their level, as an angle.
pub const HOME: f32 = 1.5;
pub const HOME_RISE: f32 = -0.17;
/// Every window keeps this much clear on either side and above. Between two
/// windows side by side that is room for the resize handle.
const GUTTER: f32 = 0.025;
/// What hangs under a window, its pill and the group's bar, ends this far
/// below it.
const BELOW: f32 = 0.135;
/// Room between one window of a group and the one above it, for its pill.
const PILL_ROOM: f32 = 0.115;
/// The bar hangs this far below the bottom of its group.
pub const BAR_GAP: f32 = 0.126;
/// The narrowest a window's pill and bar get, and so the room it takes.
const NARROWEST: f32 = 0.27;
/// One window passes in front of another only when it is at least this much
/// nearer. Closer than that they are taken to stand in each other's way.
const APART: f32 = 0.12;
/// A group's windows tilt toward the user by this much for every meter they
/// are from its middle, sideways and up and down, and by no more than this.
/// Facing the user outright would take half as much again.
const TILT: f32 = 0.42;
const MOST_TILT: f32 = 0.8;
/// Face me brings the windows round when none is within this angle of where
/// a new one would open.
const ASTRAY: f32 = 0.8;
/// How squarely a window has to face the user to be usable.
const EDGE_ON: f32 = 0.15;
/// A window is faced while the head points no farther past its edge than this,
/// as an angle: eyes wander about that far on their own.
const FACED: f32 = 0.3;
/// A window that opens this many seconds around another closing replaces it.
const GRACE: f32 = 4.;

/// Windows that move together: columns side by side, each a stack of cells
/// from the bottom row up. A cell may be empty, under a window that joined
/// beside one in the row above.
#[derive(Clone, Debug)]
struct Group {
    /// The middle of the group, in the world's frame.
    at: Matrix,
    /// From left to right.
    cols: Vec<Vec<Option<Id>>>,
}
impl Group {
    fn solo(at: Matrix, id: Id) -> Self {
        Self {
            at,
            cols: vec![vec![Some(id)]],
        }
    }
    fn cells(&self) -> impl Iterator<Item = (usize, usize, Id)> + '_ {
        self.cols.iter().enumerate().flat_map(|(c, col)| {
            col.iter()
                .enumerate()
                .filter_map(move |(i, v)| Some((c, i, (*v)?)))
        })
    }
    fn find(&self, id: Id) -> Option<(usize, usize)> {
        self.cells().find(|v| v.2 == id).map(|v| (v.0, v.1))
    }
    fn has(&self, id: Id) -> bool {
        self.find(id).is_some()
    }
    fn get(&self, c: usize, i: usize) -> Option<Id> {
        self.cols.get(c)?.get(i).copied().flatten()
    }
    /// How many rows it spans.
    fn height(&self) -> usize {
        self.cols.iter().map(Vec::len).max().unwrap_or(0)
    }
    fn is_empty(&self) -> bool {
        self.cells().next().is_none()
    }
    /// Drop empty cells at the top of columns, and columns and rows with
    /// nothing in them.
    fn tidy(&mut self) {
        for col in &mut self.cols {
            while col.last() == Some(&None) {
                col.pop();
            }
        }
        self.cols.retain(|c| !c.is_empty());
        for i in (0..self.height()).rev() {
            if (0..self.cols.len()).all(|c| self.get(c, i).is_none()) {
                for col in &mut self.cols {
                    if i < col.len() {
                        col.remove(i);
                    }
                }
            }
        }
    }
}
/// A group none of whose windows is in front of the user turns its middle to
/// them instead, wholly once the nearest is this far round.
const ASIDE: f32 = 0.9;
/// How a group's windows stand round its middle.
struct Shape {
    /// Where each column stands in its row, and each row, from the lowest up.
    columns: Vec<Matrix>,
    rows: Vec<Matrix>,
    /// Column, row, window, and where it stands from the group's middle.
    cells: Vec<(usize, usize, Id, Matrix)>,
    /// Where the group's bar hangs.
    bar: Matrix,
}
impl Shape {
    /// The part of the group `u` columns from its left and `v` rows up from
    /// its lowest, between whole ones too.
    fn part(&self, u: f32, v: f32) -> Matrix {
        let between = |of: &[Matrix], at: f32| {
            let i = (at as usize).min(of.len() - 1);
            let next = of.get(i + 1).unwrap_or(&of[i]);
            Pose(of[i]).blend(*next, at - i as f32)
        };
        Pose(between(&self.rows, v)).then(between(&self.columns, u))
    }
    /// How far the middles of its outermost windows are from `held`: left and
    /// right, down and up.
    fn reach(&self, held: [f32; 3]) -> [[f32; 2]; 2] {
        let ends = |of: &[Matrix], i: usize| {
            let far = |at: &Matrix| at[i][3] - held[i];
            [(-far(&of[0])).max(0.), far(&of[of.len() - 1]).max(0.)]
        };
        [ends(&self.columns, 0), ends(&self.rows, 1)]
    }
    /// How the group turns to the user. Its windows lean in less than facing
    /// them all would take, so only one part of it faces the user squarely:
    /// what they have in front of them, which goes over from one window to
    /// the next as the group is moved along. With all of it off to a side,
    /// that is its middle.
    fn turn(&self, hold: &Hold, held: [f32; 3], user: User) -> Matrix {
        let last = [self.columns.len(), self.rows.len()].map(|n| (n - 1) as f32);
        if last == [0.; 2] {
            return middle(hold, held, user);
        }
        // Along the ground the way the user looks, and to the right of it.
        let high = dot(hold.gaze, user.up);
        let ahead: [f32; 3] = std::array::from_fn(|i| hold.gaze[i] - high * user.up[i]);
        let right = cross(ahead, user.up);
        // How far round and up from there a part of it is, when that part
        // faces the user, and how level the way there is.
        let seen = |[u, v]: [f32; 2]| -> ([f32; 2], f32) {
            let part = self.part(u, v);
            let at = hold.under(hold.facing(held, user.up, part), held);
            let to = Pose(Pose(at).then(part)).origin();
            let way = std::array::from_fn(|i| to[i] - hold.eyes[i]);
            let far = dot(way, way).sqrt().max(1e-3);
            let rise = (dot(way, user.up) / far).clamp(-1., 1.).asin();
            let round = dot(way, right).atan2(dot(way, ahead));
            ([round, rise - high.clamp(-1., 1.).asin()], rise.cos())
        };
        let mut front = last.map(|n| n / 2.);
        for _ in 0..2 {
            for k in 0..2 {
                let (mut from, mut to) = (0., last[k]);
                for _ in 0..12 {
                    front[k] = (from + to) / 2.;
                    if seen(front).0[k] < 0. {
                        from = front[k]
                    } else {
                        to = front[k]
                    }
                }
            }
        }
        // Looking straight up or down, no way round is ahead.
        let ([round, over], level) = seen(front);
        let level = level.min(dot(ahead, ahead).sqrt());
        let smooth = |t: f32| {
            let t = t.clamp(0., 1.);
            t * t * (3. - 2. * t)
        };
        let aside = smooth(round.hypot(over) / ASIDE).max(1. - smooth(level / 0.4));
        let part = Pose(self.part(front[0], front[1])).blend(MIDDLE, aside);
        hold.facing(held, user.up, part)
    }
}
/// Flat pieces hinged end to end into a shallow bowl. Each has the room
/// kept before it, its length and its tilt; for each, how far along and how
/// far forward its middle comes from the middle of the whole, and how far
/// forward the farthest end of all does.
fn bowl(pieces: &[(f32, f32, f32)]) -> (Vec<[f32; 2]>, f32) {
    let middle = pieces.iter().map(|p| p.0 + p.1).sum::<f32>() / 2.;
    let (mut run, mut at, mut origin) = (0., [0f32; 2], [0f32; 2]);
    let (mut out, mut ends) = (vec![], vec![0f32]);
    for &(room, length, tilt) in pieces {
        let (s, c) = tilt.sin_cos();
        let along = |d: f32| [at[0] + d * c, at[1] + d * s];
        let whole = room + length;
        if (run..=run + whole).contains(&middle) {
            origin = along(middle - run)
        }
        out.push(along(room + length / 2.));
        at = along(whole);
        ends.push(at[1]);
        run += whole
    }
    for p in &mut out {
        *p = [p[0] - origin[0], p[1] - origin[1]]
    }
    let forward = ends.into_iter().fold(f32::MIN, f32::max) - origin[1];
    (out, forward.max(0.))
}
/// How far a piece leans whose middle is `off` from the group's.
fn lean(off: f32) -> f32 {
    (off * TILT).clamp(-MOST_TILT, MOST_TILT)
}
/// The room a window takes up, chrome included: a thin box.
#[derive(Clone, Copy)]
struct Slab {
    at: Matrix,
    half: [f32; 3],
}
impl Slab {
    /// Every way in which two boxes can be told apart, as `(way, room)`:
    /// they are clear of each other when their middles are at least `room`
    /// apart along any one `way`.
    fn ways(a: &Self, b: &Self) -> impl Iterator<Item = ([f32; 3], f32)> {
        let axes = [a, b].map(|s| [0, 1, 2].map(|i| Pose(s.at).axis(i)));
        let half = [a.half, b.half];
        let crossed = (0..9).filter_map(move |i| {
            let v = cross(axes[0][i / 3], axes[1][i % 3]);
            let length = dot(v, v).sqrt();
            // Parallel edges are told apart by the faces.
            (length > 1e-3).then(|| v.map(|x| x / length))
        });
        axes.into_iter().flatten().chain(crossed).map(move |way| {
            let room = (0..2)
                .flat_map(|k| (0..3).map(move |i| (k, i)))
                .map(|(k, i)| dot(way, axes[k][i]).abs() * half[k][i])
                .sum();
            (way, room)
        })
    }
    fn gap(a: &Self, b: &Self) -> [f32; 3] {
        std::array::from_fn(|i| a.at[i][3] - b.at[i][3])
    }
    fn meets(&self, other: &Self) -> bool {
        let gap = Self::gap(self, other);
        Self::ways(self, other).all(|(way, room)| dot(way, gap).abs() < room - SLACK)
    }
    /// The corners of its face.
    fn corners(&self) -> [[f32; 3]; 4] {
        let [x, y, _] = self.half;
        [[-x, -y, 0.], [x, -y, 0.], [x, y, 0.], [-x, y, 0.]].map(|p| Pose(self.at).apply(p))
    }
    /// Whether one covers part of the other as seen from the middle of the
    /// world.
    fn covers(&self, other: &Self) -> bool {
        let (a, b) = (self.corners(), other.corners());
        // Seen from a point, two convex outlines are apart when some edge
        // of one has all of the other on its far side.
        let apart = |a: &[[f32; 3]; 4], b: &[[f32; 3]; 4]| {
            (0..4).any(|i| {
                let edge = cross(a[i], a[(i + 1) % 4]);
                let inside = dot(edge, a[(i + 2) % 4]).signum();
                b.iter().all(|&p| dot(edge, p) * inside <= SLACK)
            })
        };
        !apart(&a, &b) && !apart(&b, &a)
    }
}
/// Rounding forgiven when telling whether two things touch.
const SLACK: f32 = 1e-4;
/// The slides of a box within a plane that make it meet another: a convex
/// patch of that plane, by its corners.
fn patch(held: &Slab, other: &Slab, plane: [[f32; 3]; 2]) -> Option<Vec<[f32; 2]>> {
    const WIDE: f32 = 100.;
    let gap = Slab::gap(held, other);
    let mut out = vec![[-WIDE, -WIDE], [WIDE, -WIDE], [WIDE, WIDE], [-WIDE, WIDE]];
    for (way, room) in Slab::ways(held, other) {
        let (off, slope) = (dot(way, gap), plane.map(|v| dot(way, v)));
        for side in [1., -1.] {
            // Keep where `side * (off + slope · p) < room`.
            let over = |p: [f32; 2]| side * (off + slope[0] * p[0] + slope[1] * p[1]) - room;
            let from = std::mem::take(&mut out);
            for (i, &p) in from.iter().enumerate() {
                let q = from[(i + 1) % from.len()];
                let (a, b) = (over(p), over(q));
                if a < 0. {
                    out.push(p)
                }
                if (a < 0.) != (b < 0.) {
                    let t = a / (a - b);
                    out.push([p[0] + t * (q[0] - p[0]), p[1] + t * (q[1] - p[1])])
                }
            }
            if out.len() < 3 {
                return None;
            }
        }
    }
    Some(out)
}
/// The shortest slide that leaves every patch.
fn way_out(patches: &[Vec<[f32; 2]>]) -> [f32; 2] {
    // The patches wind counterclockwise, as the square they are cut from.
    let edges: Vec<Vec<([f32; 2], [f32; 2])>> = patches
        .iter()
        .map(|p| {
            (0..p.len())
                .map(|i| (p[i], p[(i + 1) % p.len()]))
                .filter(|(a, b)| (a[0] - b[0]).hypot(a[1] - b[1]) > 1e-6)
                .collect::<Vec<_>>()
        })
        .filter(|edges| edges.len() > 2)
        .collect();
    let free = |p: [f32; 2]| {
        edges.iter().all(|patch| {
            patch.iter().any(|&(a, b)| {
                let along = [b[0] - a[0], b[1] - a[1]];
                let inside = along[0] * (p[1] - a[1]) - along[1] * (p[0] - a[0]);
                inside / along[0].hypot(along[1]) < SLACK
            })
        })
    };
    if free([0.; 2]) {
        return [0.; 2];
    }
    // The nearest way out is straight across one patch's edge, or at a
    // corner where the edges of two meet.
    let mut ways = vec![];
    for (i, patch) in edges.iter().enumerate() {
        for &(a, b) in patch {
            let along = [b[0] - a[0], b[1] - a[1]];
            let length = along[0] * along[0] + along[1] * along[1];
            let t = (-(a[0] * along[0] + a[1] * along[1]) / length).clamp(0., 1.);
            ways.push([a[0] + t * along[0], a[1] + t * along[1]]);
            for &(c, d) in edges[i + 1..].iter().flatten() {
                let other = [d[0] - c[0], d[1] - c[1]];
                let turn = along[0] * other[1] - along[1] * other[0];
                if turn.abs() < 1e-9 {
                    continue;
                }
                let gap = [c[0] - a[0], c[1] - a[1]];
                let t = (gap[0] * other[1] - gap[1] * other[0]) / turn;
                let u = (gap[0] * along[1] - gap[1] * along[0]) / turn;
                if (0. ..=1.).contains(&t) && (0. ..=1.).contains(&u) {
                    ways.push([a[0] + t * along[0], a[1] + t * along[1]])
                }
            }
        }
    }
    ways.sort_by(|a, b| a[0].hypot(a[1]).total_cmp(&b[0].hypot(b[1])));
    ways.into_iter().find(|p| free(*p)).unwrap_or([0.; 2])
}
/// Where `at` comes to when slid by `slide` in its own plane.
fn slid(at: Matrix, slide: [f32; 2]) -> Matrix {
    Pose(at).translate_local(slide[0], slide[1], 0.)
}
#[derive(Clone, Copy, Debug)]
pub struct Tile {
    pub id: Id,
    /// Where the window stands in the world's frame.
    pub at: Matrix,
    /// The group's bar, when it hangs under this window.
    pub bar: Option<Matrix>,
    pub held: bool,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Side {
    Above,
    Below,
    Left,
    Right,
}
/// Where a dragged window can join a group: beside this window.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct Zone(pub Id, pub Side);
#[derive(Debug, Clone, Copy)]
pub enum Drag {
    /// A window held by its pill, on its own. The hold has the window.
    Pill {
        id: Id,
        hold: Hold,
        /// Where the window would be shown, in the room.
        trail: Trail,
        /// Where the pill is shown, in the room.
        floating: Matrix,
        hover: Option<Zone>,
    },
    /// The group this window is in, held by its bar or a window of it.
    Bar {
        id: Id,
        hold: Hold,
        trail: Trail,
        /// Where it stands in the room: where the hand has it, or as near
        /// to there as the other windows let it.
        at: Matrix,
    },
    /// The resize handle held: where the laser met the window's plane and
    /// the window's size then, and the size the handle asks for now, which
    /// the window's outline previews.
    Resize {
        id: Id,
        plane: Matrix,
        start: [f64; 2],
        size: [i32; 2],
        want: [i32; 2],
    },
}
impl Drag {
    pub fn id(self) -> Id {
        match self {
            Self::Pill { id, .. } | Self::Bar { id, .. } | Self::Resize { id, .. } => id,
        }
    }
}
/// The world leaning back for lying down: turned by `tilt` about the level
/// axis through the center point that faces `azimuth`.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Lean {
    pub azimuth: f32,
    pub tilt: f32,
}
/// The bearing of a head's gaze and how far up it looks. `None` when it gives
/// no bearing.
pub fn gaze(head: Matrix) -> Option<[f32; 2]> {
    let h = Pose(head);
    let (forward, up) = (h.axis(2).map(|v| -v), h.axis(1));
    let pitch = forward[1].clamp(-1., 1.).asin();
    // Looking straight up, the gaze has no bearing but the top of the head
    // does. Together they give one at any pitch.
    let (s, c) = pitch.sin_cos();
    let level = [0, 2].map(|i| forward[i] * c - up[i] * s);
    (level[0].hypot(level[1]) >= 0.1).then(|| [level[0].atan2(-level[1]), pitch])
}
/// Where the world stands. `Facing::toward` stands it to face a head.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Facing {
    pub center: [f32; 3],
    pub heading: f32,
    pub lean: Lean,
}
impl Facing {
    /// Where the world stands to face `head`. A gaze that is level or down,
    /// as it is from a seat looking at a window or the taskbar, stands it
    /// upright with eye level at the head's height. A gaze that looks up
    /// leans it back, until for someone lying back the place windows open
    /// in is straight ahead of the eyes and faces them, with the taskbar's
    /// home a little below: the head rests where it is and sees the world
    /// as a seated one does. `None` when the head gives no bearing.
    pub fn toward(head: Matrix) -> Option<Self> {
        let [azimuth, pitch] = gaze(head)?;
        let t = ((pitch - LEAN[0]) / (LEAN[1] - LEAN[0])).clamp(0., 1.);
        Some(Self {
            center: Pose(head).origin(),
            heading: azimuth,
            lean: Lean {
                azimuth,
                tilt: (pitch - HOME_RISE) * t * t * (3. - 2. * t),
            },
        })
    }
    /// The world's frame when it stands like this.
    pub fn frame(&self) -> Matrix {
        if self.lean.tilt == 0. {
            return self.upright();
        }
        let (s, c) = self.lean.azimuth.sin_cos();
        Pose(self.upright()).about(self.center, [c, 0., s], self.lean.tilt)
    }
    /// The same if it did not lean.
    pub fn upright(&self) -> Matrix {
        let (s, c) = self.heading.sin_cos();
        let [x, y, z] = self.center;
        [[c, 0., -s, x], [0., 1., 0., y], [s, 0., c, z]]
    }
}
/// A gaze this far above level begins to lean the world back, and one this
/// far up, as from a pillow, has the place windows open in straight ahead.
/// Between, the lean eases in, so facing the user never jumps with a small
/// change of gaze.
const LEAN: [f32; 2] = [0.2, 0.4];
pub struct Layout {
    groups: Vec<Group>,
    /// Minimized windows: where each stood, and beside which window of its
    /// group, to go back to.
    hidden: BTreeMap<Id, (Matrix, Option<Zone>)>,
    sizes: BTreeMap<Id, [i32; 2]>,
    /// Where the user's eyes are meant to be: the world turns and leans
    /// about it.
    pub center: [f32; 3],
    /// The way the world faces. The stick and facing the user change it.
    pub heading: f32,
    pub lean: Lean,
    pub drag: Option<Drag>,
    /// Groups just let go of, by a window of each: where they are shown on
    /// the last bit of the way to where they stand, in the world's frame.
    settling: Vec<(Id, Trail)>,
    /// Windows that have just opened in the group of one the user faced, which
    /// one, and for how many seconds yet they take its place if it closes.
    newcomers: Vec<(Id, Id, f32)>,
    /// Where a window has just closed, as in `hidden`, and for how many seconds
    /// yet the next to open goes there.
    vacant: Option<(Matrix, Option<Zone>, f32)>,
    /// Where the user's head really is in the room, once that is known.
    pub head: Option<Matrix>,
}
impl Default for Layout {
    fn default() -> Self {
        Self {
            groups: vec![],
            hidden: BTreeMap::new(),
            sizes: BTreeMap::new(),
            center: CENTER,
            heading: 0.,
            lean: Lean::default(),
            drag: None,
            settling: vec![],
            newcomers: vec![],
            vacant: None,
            head: None,
        }
    }
}
/// A place `depth` from the eyes in the world's frame, at bearing `yaw` and
/// `rise` up from level, facing them.
pub fn around(yaw: f32, rise: f32, depth: f32) -> Matrix {
    let ((s, c), (sr, cr)) = (yaw.sin_cos(), rise.sin_cos());
    Pose::aimed([s * cr * depth, sr * depth, -c * cr * depth], yaw, rise)
}
/// The bearing and rise of a place in the world's frame.
fn bearing(at: Matrix) -> [f32; 2] {
    let [x, y, z] = Pose(at).origin();
    [x.atan2(-z), y.atan2(x.hypot(z))]
}
/// How far apart two directions are.
fn between(a: [f32; 2], b: [f32; 2]) -> f32 {
    let way = |[yaw, rise]: [f32; 2]| Pose(around(yaw, rise, 1.)).origin();
    dot(way(a), way(b)).clamp(-1., 1.).acos()
}
impl Layout {
    pub fn size(&self, id: Id) -> [f32; 2] {
        self.sizes[&id].map(|v| v as f32 * M)
    }
    /// The client size the layout was arranged for, in logical pixels.
    pub fn logical_size(&self, id: Id) -> Option<[i32; 2]> {
        self.sizes.get(&id).copied()
    }
    /// Turn the world round someone's head: they see it go past, and are
    /// where they were in it.
    pub fn turn(&mut self, by: f32, [x, _, z]: [f32; 3]) {
        let (s, c) = by.sin_cos();
        let [a, y, b] = self.center;
        let (a, b) = (a - x, b - z);
        self.center = [x + a * c - b * s, y, z + a * s + b * c];
        self.heading = crate::geom::wrap(self.heading + by)
    }
    /// The world's frame: the center point, facing the heading, leaning.
    /// The windows and the taskbar are fixed in it.
    pub fn frame(&self) -> Matrix {
        self.stands().frame()
    }
    /// The same without the lean. Environments, rooms and whoever is in them
    /// stand in it: the ground stays level however anyone lies.
    pub fn ground(&self) -> Matrix {
        self.stands().upright()
    }
    pub fn stands(&self) -> Facing {
        Facing {
            center: self.center,
            heading: self.heading,
            lean: self.lean,
        }
    }
    /// Where a place in the world's frame is in the room.
    pub fn room(&self, at: Matrix) -> Matrix {
        Pose(self.frame()).then(at)
    }
    /// How a group's windows stand. A row is a run of windows hinged at
    /// their side edges, so each neighbour farther out leans in and none
    /// turns into another. The rows are hinged above one another the same
    /// way, a little farther apart where their ends come forward, so that
    /// the ends of one never dip into the next.
    fn shape(&self, g: &Group) -> Shape {
        let sizes: Vec<_> = (g.cells().map(|(c, i, id)| (c, i, self.size(id)))).collect();
        let most = |sizes: &mut dyn Iterator<Item = f32>| sizes.fold(0., f32::max);
        let widths: Vec<f32> = (0..g.cols.len())
            .map(|k| {
                let column = sizes.iter().filter(|(c, ..)| *c == k);
                most(&mut column.map(|(.., s)| s[0].max(NARROWEST) + 2. * GUTTER))
            })
            .collect();
        let heights: Vec<f32> = (0..g.height())
            .map(|k| {
                let row = sizes.iter().filter(|(_, i, _)| *i == k);
                most(&mut row.map(|(.., s)| s[1]))
            })
            .collect();
        // How far each piece leans, by how far its middle is from the
        // middle of the whole laid flat.
        let leans = |pieces: &[(f32, f32)]| -> Vec<f32> {
            let middle = pieces.iter().map(|p| p.0 + p.1).sum::<f32>() / 2.;
            let mut run = 0.;
            (pieces.iter())
                .map(|(room, length)| {
                    let off = run + room + length / 2. - middle;
                    run += room + length;
                    lean(off)
                })
                .collect()
        };
        let across: Vec<_> = widths.iter().map(|w| (0., *w)).collect();
        let turns = leans(&across);
        let (columns, forward) = bowl(
            &(across.iter().zip(&turns))
                .map(|(p, t)| (p.0, p.1, *t))
                .collect::<Vec<_>>(),
        );
        let up: Vec<_> = (heights.iter().enumerate())
            .map(|(i, h)| (if i > 0 { PILL_ROOM } else { 0. }, *h))
            .collect();
        let tips = leans(&up);
        let (rows, _) = bowl(
            &(up.iter().enumerate())
                .map(|(i, p)| {
                    let hinge = if i > 0 { tips[i] - tips[i - 1] } else { 0. };
                    (p.0 + 2. * forward * (hinge / 2.).tan(), p.1, tips[i])
                })
                .collect::<Vec<_>>(),
        );
        // A row's own frame: its middle, tipped by its lean.
        let row = |i: usize| -> Matrix {
            let (s, c) = tips[i].sin_cos();
            [
                [1., 0., 0., 0.],
                [0., c, -s, rows[i][0]],
                [0., s, c, rows[i][1]],
            ]
        };
        let rows: Vec<_> = (0..heights.len()).map(row).collect();
        let columns: Vec<Matrix> = (turns.iter().zip(&columns))
            .map(|(turn, [x, z])| {
                let (s, c) = turn.sin_cos();
                [[c, 0., -s, *x], [0., 1., 0., 0.], [s, 0., c, *z]]
            })
            .collect();
        let cells = (g.cells())
            .map(|(c, i, id)| (c, i, id, Pose(rows[i]).then(columns[c])))
            .collect();
        let bar = Pose(rows[0]).translate_local(0., -heights[0] / 2. - BAR_GAP, 0.);
        Shape {
            columns,
            rows,
            cells,
            bar,
        }
    }
    /// The boxes a group takes up where it stands.
    fn slabs(&self, g: &Group) -> Vec<Slab> {
        let shape = self.shape(g);
        let mut out: Vec<_> = (shape.cells.iter())
            .map(|&(_, _, id, at)| {
                let [w, h] = self.size(id);
                Slab {
                    at: Pose(Pose(g.at).then(at)).translate_local(0., (GUTTER - BELOW) / 2., 0.),
                    half: [
                        w.max(NARROWEST) / 2. + GUTTER,
                        (h + GUTTER + BELOW) / 2.,
                        APART / 2.,
                    ],
                }
            })
            .collect();
        if g.cols.len() > 1 {
            out.push(Slab {
                at: Pose(g.at).then(shape.bar),
                half: [NARROWEST / 2., BELOW - BAR_GAP, APART / 2.],
            })
        }
        out
    }
    /// Move `after`, a changed `before`, so that the windows of `keep` stay
    /// as they stood: the first of them the way it faced, and all of them
    /// where they were, on average.
    fn hold_still(&self, before: &Group, after: &mut Group, keep: &[Id]) {
        let (was, is) = (self.shape(before), self.shape(after));
        let place = |g: &Group, s: &Shape, id: Id| {
            let cell = s.cells.iter().find(|v| v.2 == id)?;
            Some(Pose(g.at).then(cell.3))
        };
        let first = |g: &Group, s: &Shape| keep.iter().find_map(|&id| place(g, s, id));
        if let (Some(a), Some(b)) = (first(before, &was), first(after, &is)) {
            // The group as the window sees it, put where the window was.
            after.at = Pose(Pose(a).then(Pose(after.at).within(b))).squared()
        }
        let moved: Vec<_> = (keep.iter())
            .filter_map(|&id| Some((place(before, &was, id)?, place(after, &is, id)?)))
            .map(|(a, b)| (Pose(a).origin(), Pose(b).origin()))
            .collect();
        if moved.is_empty() {
            return;
        }
        for i in 0..3 {
            let sum: f32 = moved.iter().map(|(a, b)| a[i] - b[i]).sum();
            after.at[i][3] += sum / moved.len() as f32
        }
    }
    /// The boxes of every group but `g`, which may have changed since it
    /// last took its place.
    fn others(&self, g: &Group) -> Vec<Slab> {
        (self.groups.iter())
            .filter(|o| !g.cells().any(|v| o.has(v.2)))
            .flat_map(|o| self.slabs(o))
            .collect()
    }
    /// The nearest place to where `g` stands that is clear of every group
    /// but its own, sliding in its own plane: it goes nearer or farther
    /// only when the hand takes it there.
    fn cleared(&self, g: &Group) -> Matrix {
        let plane = [0, 1].map(|i| Pose(g.at).axis(i));
        let others = self.others(g);
        let patches: Vec<_> = (self.slabs(g).iter())
            .flat_map(|held| others.iter().filter_map(move |o| patch(held, o, plane)))
            .collect();
        slid(g.at, way_out(&patches))
    }
    /// Where a group opens: in front of the user, facing them, or as near
    /// to there as it can be seen whole and leaves the others in view.
    fn opening(&self, g: &Group) -> Matrix {
        const FINE: f32 = 0.035;
        // Rather to the right than to the left, rather to the side than
        // above, and level with the front rather than a little off it.
        let cost = |yaw: f32, rise: f32| {
            let up = (rise - HOME_RISE).abs();
            yaw.hypot(1.7 * up) + 0.3 * up + if yaw < 0. { 1e-3 } else { 0. }
        };
        let user = self.user();
        let faced = |yaw: f32, rise: f32, depth: f32| {
            let at = self.room(around(yaw, rise, depth));
            Pose(Pose(at).facing(user.eyes, user.up)).within(self.frame())
        };
        let others = self.others(g);
        for depth in [HOME, 1.6 * HOME, 2.4 * HOME] {
            let free = |[yaw, rise]: [f32; 2]| {
                let at = faced(yaw, rise, depth);
                let slabs = self.slabs(&Group { at, ..g.clone() });
                (slabs.iter()).all(|a| !others.iter().any(|b| a.meets(b) || a.covers(b)))
            };
            let mut spots: Vec<[f32; 2]> = (-10..=34)
                .flat_map(|j| {
                    (-88..=88).map(move |i| [i as f32 * FINE, HOME_RISE + j as f32 * FINE])
                })
                .collect();
            spots.sort_by(|a, b| cost(a[0], a[1]).total_cmp(&cost(b[0], b[1])));
            let Some(spot) = spots.into_iter().find(|s| free(*s)) else {
                continue;
            };
            // Close up toward the front from there.
            let toward = |t: f32| {
                [
                    spot[0] * (1. - t),
                    HOME_RISE + (spot[1] - HOME_RISE) * (1. - t),
                ]
            };
            let (mut near, mut far) = (0., 1.);
            if !free(toward(1.)) {
                for _ in 0..8 {
                    let t = (near + far) / 2.;
                    if free(toward(t)) { near = t } else { far = t }
                }
            } else {
                near = 1.
            }
            let [yaw, rise] = toward(near);
            return faced(yaw, rise, depth);
        }
        // Surrounded: in front all the same, clear of what stands there.
        self.cleared(&Group {
            at: faced(0., HOME_RISE, HOME),
            ..g.clone()
        })
    }
    pub fn set_size(&mut self, id: Id, size: [i32; 2]) {
        match self.sizes.insert(id, size) {
            Some(old) if old == size => {}
            Some(_) => {
                // A window grows about its middle, and its group makes way
                // for the others where it now reaches them.
                if let Some(i) = self.groups.iter().position(|g| g.has(id)) {
                    self.groups[i].at = self.cleared(&self.groups[i])
                }
            }
            None => self.enter(id),
        }
    }
    /// A window opens: where one has just closed, or else in the group the user
    /// faces, or else on its own.
    fn enter(&mut self, id: Id) {
        if let Some((at, beside, _)) = self.vacant.take() {
            if !beside.is_some_and(|zone| self.join(zone, id)) {
                self.stand(id, at)
            }
            return;
        }
        if let Some(to) = self.faced()
            && let Some(zone) = self.room_beside(to, id)
            && self.join(zone, id)
        {
            self.newcomers.push((id, to, GRACE));
            return;
        }
        let mut g = Group::solo(around(0., HOME_RISE, HOME), id);
        g.at = self.opening(&g);
        self.groups.push(g)
    }
    /// The window the user faces, once it is known where their head is.
    fn faced(&self) -> Option<Id> {
        let head = Pose(Pose(self.head?).within(self.frame()));
        let (eyes, gaze) = (head.origin(), head.axis(2).map(|v| -v));
        let off = |t: &Tile| {
            let at = Pose(t.at);
            let to: [f32; 3] = std::array::from_fn(|i| t.at[i][3] - eyes[i]);
            let far = dot(to, to).sqrt();
            // Its back is no use to them.
            if -dot(to, at.axis(2)) < EDGE_ON * far {
                return None;
            }
            // The point of it nearest to where they look, as far away as it is.
            let [w, h] = self.size(t.id);
            let look: [f32; 3] = std::array::from_fn(|i| gaze[i] * far - to[i]);
            let near = at.apply([
                dot(look, at.axis(0)).clamp(-w / 2., w / 2.),
                dot(look, at.axis(1)).clamp(-h / 2., h / 2.),
                0.,
            ]);
            let way: [f32; 3] = std::array::from_fn(|i| near[i] - eyes[i]);
            let off = (dot(way, gaze) / dot(way, way).sqrt())
                .clamp(-1., 1.)
                .acos();
            (off < FACED).then_some((off, far, t.id))
        };
        (self.tiles().iter().filter_map(off))
            .min_by(|a, b| a.0.total_cmp(&b.0).then(a.1.total_cmp(&b.1)))
            .map(|v| v.2)
    }
    /// The nearest place to window `to` in its group where `id` fits without
    /// moving any other: rather to its right than to its left, and rather to
    /// the side than above. Beneath the lowest row is the taskbar.
    fn room_beside(&self, to: Id, id: Id) -> Option<Zone> {
        let g = self.groups.iter().find(|g| g.has(to))?;
        let place = |g: &Group, id: Id| {
            let shape = self.shape(g);
            let cell = shape.cells.iter().find(|v| v.2 == id)?;
            Some(Pose(g.at).then(cell.3))
        };
        let from = Pose(place(g, to)?);
        let others = self.others(g);
        let mut best: Option<(f32, Zone)> = None;
        for (_, row, target) in g.cells() {
            for side in [Side::Right, Side::Left, Side::Above, Side::Below] {
                if side == Side::Below && row == 0 {
                    continue;
                }
                let zone = Zone(target, side);
                let Some(n) = self.joined(g, zone, id) else {
                    continue;
                };
                let slabs = self.slabs(&n);
                if slabs.iter().any(|a| others.iter().any(|b| a.meets(b))) {
                    continue;
                }
                let Some(at) = place(&n, id) else { continue };
                let gap: [f32; 3] = std::array::from_fn(|i| at[i][3] - from.0[i][3]);
                let (x, y) = (dot(gap, from.axis(0)), dot(gap, from.axis(1)));
                let cost = x.hypot(2. * y) + if x < 0. { 1e-2 } else { 0. };
                if best.is_none_or(|b| cost < b.0) {
                    best = Some((cost, zone))
                }
            }
        }
        best.map(|b| b.1)
    }
    /// Put `g` in the place of group `i`, clear of the others. A hold on
    /// the group goes over to it.
    fn regroup(&mut self, i: usize, mut g: Group) {
        g.at = self.cleared(&g);
        let (user, shape) = (self.user(), self.shape(&g));
        if let Some(Drag::Bar {
            id,
            hold,
            trail,
            at,
        }) = &mut self.drag
            && g.has(*id)
        {
            let by = Pose(g.at).within(self.groups[i].at);
            hold.pass(by, user, |h: &Hold, held, user| shape.turn(h, held, user));
            hold.reach = shape.reach(hold.arm());
            trail.pass(by);
            *at = Pose(*at).then(by)
        }
        if let Some((_, trail)) = self.settling.iter_mut().find(|s| g.has(s.0)) {
            trail.pass(Pose(g.at).within(self.groups[i].at))
        }
        self.groups[i] = g
    }
    /// Take a window out of its group. The windows above it in its column
    /// come down into its place and the rest close up round the gap.
    fn detach(&mut self, id: Id) {
        let Some(n) = self.groups.iter().position(|g| g.has(id)) else {
            return;
        };
        let mut g = self.groups[n].clone();
        self.settling.retain(|s| !g.has(s.0));
        let (c, i) = g.find(id).unwrap();
        g.cols[c].remove(i);
        g.tidy();
        if g.is_empty() {
            self.groups.remove(n);
            return;
        }
        let keep: Vec<Id> = g.cells().map(|v| v.2).collect();
        self.hold_still(&self.groups[n], &mut g, &keep);
        self.regroup(n, g)
    }
    /// Take a minimized window out of the world, freeing its space; its
    /// group closes up round the gap.
    pub fn hide(&mut self, id: Id) {
        if self.hidden.contains_key(&id) || !self.sizes.contains_key(&id) {
            return;
        }
        let spot = self.spot(id);
        self.detach(id);
        if self.drag.is_some_and(|d| d.id() == id) {
            self.drag = None
        }
        let spot = spot.unwrap_or((around(0., HOME_RISE, HOME), None));
        self.hidden.insert(id, spot);
    }
    /// Where a window stands, and what beside: the window under it, over it,
    /// or next to it in its row.
    fn spot(&self, id: Id) -> Option<(Matrix, Option<Zone>)> {
        let at = self.tiles().into_iter().find(|t| t.id == id)?.at;
        let beside = self.groups.iter().find(|g| g.has(id)).and_then(|g| {
            let (c, i) = g.find(id)?;
            let near = [
                (i.checked_sub(1).and_then(|i| g.get(c, i)), Side::Above),
                (g.get(c, i + 1), Side::Below),
                (c.checked_sub(1).and_then(|c| g.get(c, i)), Side::Right),
                (g.get(c + 1, i), Side::Left),
            ];
            near.into_iter()
                .find_map(|(id, side)| Some(Zone(id?, side)))
        });
        Some((at, beside))
    }
    /// Bring a minimized window back where it was: beside the same window
    /// if there is still a gap there, otherwise where it stood, or as near
    /// to there as the others let it.
    pub fn show(&mut self, id: Id) {
        let Some((at, beside)) = self.hidden.remove(&id) else {
            return;
        };
        if !beside.is_some_and(|zone| self.join(zone, id)) {
            self.stand(id, at)
        }
    }
    /// Stand a window on its own at `at`, or as near to there as it can.
    fn stand(&mut self, id: Id, at: Matrix) {
        let mut g = Group::solo(at, id);
        g.at = self.cleared(&g);
        self.groups.push(g)
    }
    fn join(&mut self, zone: Zone, id: Id) -> bool {
        let Some(i) = self.groups.iter().position(|g| g.has(zone.0)) else {
            return false;
        };
        let Some(g) = self.joined(&self.groups[i], zone, id) else {
            return false;
        };
        self.regroup(i, g);
        true
    }
    pub fn remove(&mut self, id: Id) {
        self.hidden.remove(&id);
        if !self.replace(id) {
            if let Some((at, beside)) = self.spot(id) {
                self.vacant = Some((at, beside, GRACE))
            }
            self.detach(id)
        }
        self.newcomers.retain(|n| n.0 != id && n.1 != id);
        self.sizes.remove(&id);
        if self.drag.is_some_and(|d| d.id() == id) {
            self.drag = None
        }
    }
    /// Put the window that has just opened beside this one in its place, if one
    /// has and is still in its group.
    fn replace(&mut self, id: Id) -> bool {
        let Some(new) = self.newcomers.iter().find(|n| n.1 == id).map(|n| n.0) else {
            return false;
        };
        let Some(n) = (self.groups.iter()).position(|g| g.has(id) && g.has(new)) else {
            return false;
        };
        // The group as it was without the new one.
        self.detach(new);
        let mut g = self.groups[n].clone();
        let (c, i) = g.find(id).unwrap();
        let middle = |l: &Self, g: &Group, id: Id| {
            let shape = l.shape(g);
            let cell = shape.cells.iter().find(|v| v.2 == id).unwrap();
            Pose(g.at).then(cell.3)
        };
        let was = middle(self, &g, id);
        g.cols[c][i] = Some(new);
        let is = middle(self, &g, new);
        g.at = Pose(Pose(was).then(Pose(g.at).within(is))).squared();
        // Nor is it in its own way.
        self.groups[n].cols = g.cols.clone();
        self.regroup(n, g);
        true
    }
    pub fn tiles(&self) -> Vec<Tile> {
        let mut out = vec![];
        for g in &self.groups {
            // A held group stands where the hand has it in the room, also
            // while the world turns under it.
            let held = match self.drag {
                Some(Drag::Bar { id, at, .. }) if g.has(id) => Some(at),
                _ => None,
            };
            let at = match held {
                Some(at) => Pose(at).within(self.frame()),
                None => self.shown(g),
            };
            let shape = self.shape(g);
            // The bar goes with the bottom window nearest the middle.
            let bar = (shape.cells.iter())
                .filter(|v| v.1 == 0)
                .min_by(|a, b| a.3[0][3].abs().total_cmp(&b.3[0][3].abs()))
                .map(|v| v.2);
            for &(_, _, id, cell) in &shape.cells {
                out.push(Tile {
                    id,
                    at: Pose(at).then(cell),
                    bar: (bar == Some(id)).then(|| Pose(at).then(shape.bar)),
                    held: held.is_some(),
                })
            }
        }
        out
    }
    /// The group `g` would make with `id` joined at `zone`, the window
    /// there staying where it stands.
    fn joined(&self, g: &Group, Zone(target, side): Zone, id: Id) -> Option<Group> {
        let (c, i) = g.find(target)?;
        let mut n = g.clone();
        match side {
            Side::Above => {
                if g.get(c, i + 1).is_some() {
                    return None;
                }
                let col = &mut n.cols[c];
                col.resize(col.len().max(i + 2), None);
                col[i + 1] = Some(id)
            }
            Side::Below if i == 0 => {
                for col in &mut n.cols {
                    col.insert(0, None)
                }
                n.cols[c][0] = Some(id)
            }
            Side::Below => {
                if g.get(c, i - 1).is_some() {
                    return None;
                }
                n.cols[c][i - 1] = Some(id)
            }
            // Beside the outermost window of a row. Inner gaps are the
            // spots above and below their neighbors.
            Side::Left | Side::Right => {
                let right = side == Side::Right;
                if c != if right { g.cols.len() - 1 } else { 0 } {
                    return None;
                }
                let mut col = vec![None; i + 1];
                col[i] = Some(id);
                n.cols.insert(if right { c + 1 } else { 0 }, col)
            }
        }
        self.hold_still(g, &mut n, &[target]);
        Some(n)
    }
    /// Where the pill held in a drag can join a group, and where it would
    /// stand there, in the world's frame.
    pub fn zones(&self) -> Vec<(Zone, Matrix)> {
        let Some(Drag::Pill { id, .. }) = self.drag else {
            return vec![];
        };
        let mut out = vec![];
        for g in &self.groups {
            for (_, _, target) in g.cells() {
                for side in [Side::Above, Side::Below, Side::Left, Side::Right] {
                    let zone = Zone(target, side);
                    if let Some(n) = self.joined(g, zone, id) {
                        let shape = self.shape(&n);
                        let cell = shape.cells.iter().find(|v| v.2 == id).unwrap();
                        out.push((zone, Pose(n.at).then(cell.3)))
                    }
                }
            }
        }
        out
    }
    /// Where a group is shown: where it stands, or on its way there.
    fn shown(&self, g: &Group) -> Matrix {
        let settling = self.settling.iter().find(|s| g.has(s.0));
        settling.map_or(g.at, |s| s.1.at)
    }
    /// What was just let go of comes to where it stands, `dt` seconds on.
    pub fn settle(&mut self, dt: f32) {
        self.newcomers.retain_mut(|n| {
            n.2 -= dt;
            n.2 > 0.
        });
        if let Some(v) = &mut self.vacant {
            v.2 -= dt
        }
        self.vacant = self.vacant.filter(|v| v.2 > 0.);
        let groups = &self.groups;
        self.settling.retain_mut(|(id, trail)| {
            let Some(g) = groups.iter().find(|g| g.has(*id)) else {
                return false;
            };
            let at = trail.step(g.at, dt);
            let off = |i: usize| (at[i][3] - g.at[i][3]).abs();
            (0..3).any(|i| off(i) > 1e-4) || Pose(at).turn_to(g.at).1 > 1e-3
        })
    }
    /// Where `g`, let go of at `at` in the room, comes to stand: facing the
    /// user squarely and clear of the others. Sliding clear takes it round
    /// them, so it is turned once more from there.
    fn squared(&self, g: &Group, hold: &mut Hold, mut at: Matrix) -> Matrix {
        let (frame, user, shape) = (self.frame(), self.user(), self.shape(g));
        let turn = |h: &Hold, held, user| shape.turn(h, held, user);
        let mut g = g.clone();
        for _ in 0..12 {
            let faced = hold.squared(Pose(at).apply(hold.arm()), user, turn);
            g.at = Pose(faced).within(frame);
            let clear = self.cleared(&g);
            let slid = (0..3).any(|i| (clear[i][3] - g.at[i][3]).abs() > 1e-5);
            g.at = clear;
            at = self.room(clear);
            if !slid {
                break;
            }
        }
        g.at
    }
    /// Take hold of a window by its pill, or of its whole group (`bar`),
    /// where `ray` meets it, `length` along.
    pub fn pickup(&mut self, id: Id, bar: bool, ray: Matrix, length: f32) {
        let Some(tile) = self.tiles().into_iter().find(|t| t.id == id) else {
            return;
        };
        let Some(i) = self.groups.iter().position(|g| g.has(id)) else {
            return;
        };
        // Put somewhere by hand, it stays there.
        self.newcomers.retain(|n| n.0 != id && n.1 != id);
        // It is taken as it is seen, also on its way to where it stands.
        self.groups[i].at = self.shown(&self.groups[i]);
        self.settling.retain(|s| !self.groups[i].has(s.0));
        self.drag = Some(if bar {
            let g = &self.groups[i];
            let at = self.room(g.at);
            let shape = self.shape(g);
            let turn = |h: &Hold, held, user| shape.turn(h, held, user);
            let mut hold = Hold::take(at, ray, length, self.user(), turn);
            hold.reach = shape.reach(hold.arm());
            Drag::Bar {
                id,
                hold,
                trail: Trail::from(at),
                at,
            }
        } else {
            self.detach(id);
            let hold = Hold::take(self.room(tile.at), ray, length, self.user(), middle);
            Drag::Pill {
                id,
                hold,
                trail: Trail::from(hold.pose),
                floating: self.pill(id, hold.pose),
                hover: None,
            }
        })
    }
    /// Where the pill of a window at `at` hangs.
    fn pill(&self, id: Id, at: Matrix) -> Matrix {
        let below = self.size(id)[1] / 2. + crate::chrome::PILL_GAP;
        Pose(at).translate_local(0., -below, 0.)
    }
    /// Who what is held is turned to.
    pub fn user(&self) -> User {
        let frame = self.frame();
        let head = Pose(
            self.head
                .unwrap_or(Pose(frame).then(around(0., HOME_RISE, 0.))),
        );
        User {
            eyes: head.origin(),
            gaze: head.axis(2).map(|v| -v),
            up: Pose(frame).axis(1),
        }
    }
    /// The hand moves what it holds: along `ray`, `push` meters away. A
    /// pill may be over a zone, with how far along the ray that is. What is
    /// shown trails behind, `dt` seconds after the last time.
    pub fn motion(&mut self, ray: Matrix, push: f32, dt: f32, hover: Option<(Zone, f32)>) {
        let Some(mut drag) = self.drag else { return };
        let user = self.user();
        match &mut drag {
            Drag::Bar {
                id,
                hold,
                trail,
                at,
            } => {
                let frame = self.frame();
                if let Some(i) = self.groups.iter().position(|g| g.has(*id)) {
                    let shape = self.shape(&self.groups[i]);
                    let turn = |h: &Hold, held, user| shape.turn(h, held, user);
                    let shown = trail.step(hold.follow(ray, push, user, turn), dt);
                    let wish = Pose(shown).within(frame);
                    let g = Group {
                        at: wish,
                        ..self.groups[i].clone()
                    };
                    self.groups[i].at = self.cleared(&g);
                    *at = self.room(self.groups[i].at)
                }
            }
            Drag::Pill {
                id,
                hold,
                trail,
                floating,
                hover: over,
            } => {
                let mut to = hold.follow(ray, push, user, middle);
                *over = hover.map(|h| h.0);
                // Over a zone the pill comes to the front of it.
                if let Some((_, length)) = hover {
                    let tip = Pose(ray).translate_local(0., 0., 0.04 - length);
                    let pill = self.pill(*id, to);
                    for i in 0..3 {
                        to[i][3] += tip[i][3] - pill[i][3]
                    }
                }
                *floating = self.pill(*id, trail.step(to, dt))
            }
            Drag::Resize { .. } => {}
        }
        self.drag = Some(drag)
    }
    /// Let go of what is held. It comes to face the user from where it is.
    pub fn release(&mut self) {
        let frame = self.frame();
        match self.drag.take() {
            Some(Drag::Pill {
                id,
                mut hold,
                trail,
                hover,
                ..
            }) => {
                if !hover.is_some_and(|zone| self.join(zone, id)) {
                    let mut g = Group::solo(Pose(trail.at).within(frame), id);
                    let from = g.at;
                    g.at = self.squared(&g, &mut hold, trail.at);
                    self.groups.push(g);
                    self.settling.push((id, Trail::from(from)))
                }
            }
            Some(Drag::Bar {
                id, mut hold, at, ..
            }) => {
                if let Some(i) = self.groups.iter().position(|g| g.has(id)) {
                    self.groups[i].at = self.squared(&self.groups[i], &mut hold, at);
                    let from = Pose(at).within(frame);
                    self.settling.push((id, Trail::from(from)))
                }
            }
            _ => {}
        }
    }
    /// Bring the windows in front of the user, who has just been faced.
    /// They keep the arrangement they are in, and when one of them already
    /// is in front they stay as they are. Otherwise all of them turn about
    /// the user together until the nearest is there. A group whose back is
    /// to the user, where nothing can take hold of it, opens again.
    pub fn gather(&mut self) {
        let home = [0., HOME_RISE];
        let Some((off, [yaw, rise])) = (self.groups.iter())
            .map(|g| bearing(g.at))
            .map(|b| (between(b, home), b))
            .min_by(|a, b| a.0.total_cmp(&b.0))
        else {
            return;
        };
        if off > ASTRAY {
            let tip = if (rise - home[1]).abs() > ASTRAY / 2. {
                home[1] - rise
            } else {
                0.
            };
            let turn = |at: Matrix| {
                let level = Pose(at).about([0.; 3], [0., 1., 0.], yaw);
                Pose(level).about([0.; 3], [1., 0., 0.], tip)
            };
            for g in &mut self.groups {
                g.at = turn(g.at)
            }
            for (at, _) in self.hidden.values_mut() {
                *at = turn(*at)
            }
        }
        for i in 0..self.groups.len() {
            let at = Pose(self.groups[i].at);
            let (out, face) = (at.origin(), at.axis(2));
            if -dot(out, face) < EDGE_ON * dot(out, out).sqrt() {
                self.groups[i].at = self.opening(&self.groups[i])
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::geom::wrap;
    /// Time enough for what is held to catch up with the hand.
    const LONG: f32 = 9.;
    use std::f32::consts::PI;
    /// Let go of what is held, and until it stands.
    fn let_go(l: &mut Layout) {
        l.release();
        l.settle(LONG)
    }
    fn near(a: [f32; 3], b: [f32; 3]) -> bool {
        (0..3).all(|i| (a[i] - b[i]).abs() < 1e-4)
    }
    fn apart(a: Matrix, b: Matrix) -> f32 {
        (0..3)
            .map(|i| (a[i][3] - b[i][3]).powi(2))
            .sum::<f32>()
            .sqrt()
    }
    fn tile(l: &Layout, id: Id) -> Tile {
        l.tiles().into_iter().find(|t| t.id == id).unwrap()
    }
    /// A hand at the middle of the world pointing at a point in its frame.
    fn aim(l: &Layout, to: [f32; 3]) -> Matrix {
        let length = dot(to, to).sqrt();
        l.room(Pose::aimed(
            [0.; 3],
            to[0].atan2(-to[2]),
            (to[1] / length).asin(),
        ))
    }
    /// Take hold of a window in its middle, and where that is.
    fn pick(l: &mut Layout, id: Id, bar: bool) -> [f32; 3] {
        let at = Pose(tile(l, id).at).origin();
        l.pickup(id, bar, aim(l, at), dot(at, at).sqrt());
        at
    }
    /// Carry a window, or its group, so that its middle comes to `to`, a
    /// point in the plane it slides over.
    fn carry(l: &mut Layout, id: Id, bar: bool, to: [f32; 3]) {
        pick(l, id, bar);
        l.motion(aim(l, to), 0., LONG, None);
        let_go(l)
    }
    fn join(l: &mut Layout, id: Id, zone: Zone) {
        if l.logical_size(id).is_none() {
            l.set_size(id, DEFAULT)
        }
        pick(l, id, false);
        assert!(l.zones().iter().any(|z| z.0 == zone), "{zone:?}");
        l.motion(aim(l, [0., 0., -1.]), 0., LONG, Some((zone, 1.)));
        let_go(l);
    }
    fn group(l: &Layout, id: Id) -> usize {
        l.groups.iter().position(|g| g.has(id)).unwrap()
    }
    /// What a window comes to: itself, its pill and its group's bar.
    fn sheets(l: &Layout, t: &Tile) -> Vec<(Matrix, [f32; 2])> {
        let mut out = vec![
            (t.at, l.size(t.id)),
            (
                l.pill(t.id, t.at),
                crate::chrome::pill_size(l.size(t.id)[0]),
            ),
        ];
        out.extend(t.bar.map(|bar| (bar, [0.29, 0.012])));
        out
    }
    /// Whether two flat sheets share a point: an edge of one goes through
    /// the other or, in one plane, they overlap.
    fn meet(a: (Matrix, [f32; 2]), b: (Matrix, [f32; 2])) -> bool {
        let pierces = |(a, [w, h]): (Matrix, [f32; 2]), (b, [bw, bh]): (Matrix, [f32; 2])| {
            // The corners of `b` as `a` sees them.
            let m = Pose(b).within(a);
            let corners = [(-1., -1.), (1., -1.), (1., 1.), (-1., 1.)]
                .map(|(x, y)| Pose(m).apply([x * bw / 2., y * bh / 2., 0.]));
            if corners.iter().all(|c| c[2].abs() < 1e-4) {
                let span = |i: usize| {
                    let v = corners.map(|c| c[i]);
                    (
                        v.into_iter().fold(f32::MAX, f32::min),
                        v.into_iter().fold(f32::MIN, f32::max),
                    )
                };
                let ((l, r), (d, u)) = (span(0), span(1));
                return l < w / 2. - 1e-4
                    && r > -w / 2. + 1e-4
                    && d < h / 2. - 1e-4
                    && u > -h / 2. + 1e-4;
            }
            (0..4).any(|i| {
                let (p, q) = (corners[i], corners[(i + 1) % 4]);
                if (p[2] > 0.) == (q[2] > 0.) {
                    return false;
                }
                let t = p[2] / (p[2] - q[2]);
                let at = [0, 1].map(|k| p[k] + t * (q[k] - p[k]));
                at[0].abs() < w / 2. && at[1].abs() < h / 2.
            })
        };
        pierces(a, b) || pierces(b, a)
    }
    /// Nothing goes through anything else, in a group or out of it, and no
    /// two groups stand in each other's way.
    fn clear(l: &Layout) {
        let tiles = l.tiles();
        for (i, a) in tiles.iter().enumerate() {
            for b in &tiles[..i] {
                for x in sheets(l, a) {
                    for y in sheets(l, b) {
                        assert!(!meet(x, y), "{} meets {}: {a:?} {b:?}", a.id, b.id);
                    }
                }
            }
        }
        for (i, a) in l.groups.iter().enumerate() {
            for b in &l.groups[..i] {
                for x in l.slabs(a) {
                    for y in l.slabs(b) {
                        assert!(
                            !x.meets(&y),
                            "{:?} is in the way of {:?}",
                            a.cells().next(),
                            b.cells().next()
                        );
                    }
                }
            }
        }
    }
    #[test]
    fn windows_open_in_front_then_to_the_sides_then_above_and_face_the_user() {
        let mut l = Layout::default();
        for id in 1..=6 {
            l.set_size(id, DEFAULT);
            clear(&l)
        }
        let spot = |id| bearing(tile(&l, id).at);
        let (first, home) = (tile(&l, 1).at, around(0., HOME_RISE, HOME));
        assert!(apart(first, home) < 1e-6 && Pose(first).turn_to(home).1 < 1e-3);
        assert!(
            spot(2)[0] > 0.7,
            "{:?}",
            (1..=6).map(spot).collect::<Vec<_>>()
        );
        assert!((spot(2)[1] - HOME_RISE).abs() < 1e-4);
        assert!(spot(3)[0] < -0.7 && (spot(3)[1] - HOME_RISE).abs() < 1e-4);
        // Mirror images, no looser than they need to be: a hand's width.
        assert!((spot(2)[0] + spot(3)[0]).abs() < 0.01, "{:?}", spot(2));
        let edge = |id, x: f32| Pose(tile(&l, id).at).apply([x, -0.3375, 0.]);
        let (a, b) = (edge(1, 0.6), edge(2, -0.6));
        let gap: f32 = (0..3).map(|i| (a[i] - b[i]).powi(2)).sum();
        assert!(gap.sqrt() < 0.13, "{}", gap.sqrt());
        assert!(spot(4)[0].abs() < 0.1 && spot(4)[1] > 0.3);
        for t in l.tiles() {
            let (at, z) = (Pose(t.at).origin(), Pose(t.at).axis(2));
            let out = dot(at, at).sqrt();
            assert!((out - HOME).abs() < 1e-4 && (dot(at, z) + out).abs() < 1e-4);
            assert!(t.bar.is_some());
        }
        // Nothing hides anything else from the user.
        let slabs: Vec<_> = l.groups.iter().flat_map(|g| l.slabs(g)).collect();
        for (i, a) in slabs.iter().enumerate() {
            assert!(slabs[..i].iter().all(|b| !a.covers(b)))
        }
        // The front is taken again once it is free.
        l.remove(1);
        l.set_size(9, DEFAULT);
        assert!(spot_of(&l, 9)[0].abs() < 1e-4);
        clear(&l)
    }
    fn spot_of(l: &Layout, id: Id) -> [f32; 2] {
        bearing(tile(l, id).at)
    }
    #[test]
    fn a_full_world_still_takes_windows_farther_out() {
        let mut l = Layout::default();
        for id in 1..=40 {
            l.set_size(id, DEFAULT)
        }
        assert_eq!(l.tiles().len(), 40);
        clear(&l);
        assert!((l.tiles().iter()).any(|t| apart(t.at, [[0.; 4]; 3]) > 1.5 * HOME));
    }
    #[test]
    fn a_window_goes_anywhere_and_faces_the_user_from_there() {
        let mut l = Layout {
            center: [0.4, 1.2, -0.3],
            heading: 0.8,
            ..Default::default()
        };
        l.set_size(1, DEFAULT);
        let was = tile(&l, 1).at;
        let from = pick(&mut l, 1, true);
        // A little to the side it slides, and hardly turns.
        l.motion(
            aim(&l, Pose(around(0.1, HOME_RISE, 1.)).origin()),
            0.,
            LONG,
            None,
        );
        let at = tile(&l, 1).at;
        assert!(Pose(at).turn_to(was).1 < 0.03);
        let way: [f32; 3] = std::array::from_fn(|i| at[i][3] - from[i]);
        assert!(dot(way, Pose(was).axis(2)).abs() < 2e-3, "left its plane");
        // To either side, behind, overhead and down low.
        for (yaw, rise) in [(1.5, 0.), (-0.9, 0.2), (3., 0.), (0.8, 1.2), (0., -1.)] {
            l.motion(
                aim(&l, Pose(around(yaw, rise, 1.)).origin()),
                0.,
                LONG,
                None,
            );
            let at = tile(&l, 1).at;
            assert!(Pose(at).turn_to(Pose(at).facing([0.; 3], [0., 1., 0.])).1 < 0.14);
            // Under the laser, no farther than sliding takes it.
            let [y, r] = bearing(at);
            assert!(wrap(y - yaw).abs() < 1e-2 && (r - rise).abs() < 1e-2);
            assert!((1.4..1.8).contains(&apart(at, [[0.; 4]; 3])))
        }
        // Pushed and pulled, anywhere from in the hand to across the room.
        let ray = aim(&l, from);
        l.motion(ray, 5., LONG, None);
        assert!(apart(tile(&l, 1).at, was) > 4.9);
        l.motion(ray, -20., LONG, None);
        let at = tile(&l, 1).at;
        assert!(apart(at, [[0.; 4]; 3]) < 0.25);
        let_go(&mut l);
        // And it stays there: nothing lines it up with anything.
        assert!(near(Pose(tile(&l, 1).at).origin(), Pose(at).origin()));
        assert!(near(Pose(tile(&l, 1).at).axis(2), Pose(at).axis(2)))
    }
    #[test]
    fn groups_put_round_the_user_each_face_them() {
        let mut l = Layout::default();
        for id in 1..=6 {
            l.set_size(id, DEFAULT)
        }
        join(&mut l, 2, Zone(1, Side::Right));
        join(&mut l, 4, Zone(3, Side::Right));
        join(&mut l, 6, Zone(5, Side::Right));
        // The real eyes, a little off the middle of the world.
        let eyes = [0.1, CENTER[1] - 0.1, 0.1];
        l.head = Some(Pose::aimed(eyes, 0., 0.));
        for (id, yaw) in [(1, 0.), (3, 1.9), (5, -1.9)] {
            pick(&mut l, id, true);
            for step in 1..=20 {
                let now = l.room(tile(&l, id).at);
                let to = yaw * step as f32 / 20.;
                l.motion(Pose::aimed(eyes, to, HOME_RISE), 0., LONG, None);
                let by = apart(now, l.room(tile(&l, id).at));
                assert!(step < 3 || by < 1.8, "{id} {step} {by}")
            }
            let_go(&mut l)
        }
        for g in &l.groups {
            let at = l.room(g.at);
            let off = Pose(at).turn_to(Pose(at).facing(eyes, [0., 1., 0.])).1;
            assert!(off < 0.5, "{off}")
        }
        // The two at the sides face each other, not the same way.
        let face = |id| Pose(l.groups.iter().find(|g| g.has(id)).unwrap().at).axis(2);
        assert!(dot(face(3), face(5)) < 0.);
        clear(&l)
    }
    /// How far a window is from facing the user, as an angle.
    fn askew(l: &Layout, id: Id) -> f32 {
        let (at, user) = (l.room(tile(l, id).at), l.user());
        Pose(at).turn_to(Pose(at).facing(user.eyes, user.up)).1
    }
    #[test]
    fn whichever_window_of_a_group_is_in_front_faces_the_user() {
        // Wherever they lie and look, whatever way the world faces.
        for look in [0f32, 0.9, -2.5] {
            for count in [2, 3] {
                let mut l = Layout::default();
                for id in 1..=count {
                    l.set_size(id, DEFAULT)
                }
                let eyes = [0.3, CENTER[1] - 0.2, 0.4];
                let head = Pose::aimed(eyes, look, 0.);
                l.head = Some(head);
                // The first one in front of them, the others to its right.
                l.groups[0].at = Pose(Pose(head).translate_local(0., -0.2, -1.5)).within(l.frame());
                l.groups[0].at = Pose(l.groups[0].at).facing(
                    Pose(Pose(eyes_at(eyes)).within(l.frame())).origin(),
                    [0., 1., 0.],
                );
                let first = tile(&l, 1).at;
                for id in 2..=count {
                    join(&mut l, id, Zone(id - 1, Side::Right))
                }
                // Joining leaves the one there as it was.
                assert!(apart(tile(&l, 1).at, first) < 1e-3);
                assert!(Pose(tile(&l, 1).at).turn_to(first).1 < 1e-3);
                // Take the group by any of them and slide it along: each in
                // turn comes to the front, straight.
                let there = l.groups[0].at;
                for by in 1..=count {
                    l.groups[0].at = there;
                    let to = Pose(l.room(tile(&l, by).at)).origin();
                    let way: [f32; 3] = std::array::from_fn(|i| to[i] - eyes[i]);
                    let far = dot(way, way).sqrt();
                    let ray = |yaw| Pose::aimed(eyes, yaw, (way[1] / far).asin());
                    let start = way[0].atan2(-way[2]);
                    l.pickup(by, true, ray(start), far);
                    let mut last = tile(&l, by).at;
                    let mut best = vec![(9f32, 9f32); count as usize];
                    for step in 0..=300 {
                        l.motion(ray(start - step as f32 * 0.01), 0., LONG, None);
                        let at = tile(&l, by).at;
                        let turned = Pose(last).turn_to(at).1;
                        assert!(turned < 0.03, "a step at {step}: {turned}");
                        last = at;
                        for id in 1..=count {
                            let at = Pose(l.room(tile(&l, id).at)).within(head);
                            let off = at[0][3].atan2(-at[2][3]).abs();
                            let best = &mut best[id as usize - 1];
                            if off < best.0 {
                                *best = (off, askew(&l, id))
                            }
                        }
                    }
                    let_go(&mut l);
                    for (id, (off, askew)) in best.into_iter().enumerate() {
                        assert!(off < 0.02 && askew < 0.2, "{id} by {by}: {askew}")
                    }
                }
            }
        }
    }
    #[test]
    fn what_is_let_go_of_looks_at_the_user() {
        // Lying a little off the middle of the world, looking ahead.
        let eyes = [0.12, CENTER[1] - 0.1, 0.1];
        let mut l = Layout {
            head: Some(Pose::aimed(eyes, 0., 0.)),
            ..Default::default()
        };
        l.set_size(1, DEFAULT);
        assert!(askew(&l, 1) < 1e-3, "as it opens: {}", askew(&l, 1));
        for by in [0., 0.02, 0.1, -0.3, 0.9] {
            for bar in [false, true] {
                let to = tile(&l, 1).at;
                let to = Pose(to).about([0.; 3], [0., 1., 0.], by);
                pick(&mut l, 1, bar);
                l.motion(aim(&l, Pose(to).origin()), -0.2, LONG, None);
                let_go(&mut l);
                assert!(askew(&l, 1) < 1e-3, "{by}: {}", askew(&l, 1));
                l.groups[0].at = around(0.2, -0.1, HOME)
            }
        }
        // Of a group, the part before the user does.
        l.set_size(2, DEFAULT);
        join(&mut l, 2, Zone(1, Side::Right));
        let look = |l: &mut Layout, id| {
            let to = Pose(l.room(tile(l, id).at)).origin();
            let way: [f32; 3] = std::array::from_fn(|i| to[i] - eyes[i]);
            let rise = way[1].atan2(way[0].hypot(way[2]));
            l.head = Some(Pose::aimed(eyes, way[0].atan2(-way[2]), rise))
        };
        for id in [1, 2, 1] {
            for _ in 0..4 {
                look(&mut l, id);
                pick(&mut l, id, true);
                let_go(&mut l)
            }
            assert!(askew(&l, id) < 1e-3, "{id}: {}", askew(&l, id))
        }
        // It gets there smoothly, from where the hand left it.
        pick(&mut l, 2, false);
        l.motion(aim(&l, [0.5, 0.6, -1.4]), 0., LONG, None);
        let Some(Drag::Pill { trail, .. }) = l.drag else {
            panic!()
        };
        l.release();
        let mut last = l.room(tile(&l, 2).at);
        assert!(apart(last, trail.at) < 1e-4);
        for _ in 0..60 {
            l.settle(1. / 90.);
            let at = l.room(tile(&l, 2).at);
            assert!(Pose(last).turn_to(at).1 < 0.05);
            last = at
        }
        assert!(l.settling.is_empty() && askew(&l, 2) < 2e-3)
    }
    #[test]
    fn a_held_group_does_not_sway_with_the_head() {
        let mut l = Layout::default();
        for id in 1..=2 {
            l.set_size(id, DEFAULT)
        }
        join(&mut l, 2, Zone(1, Side::Right));
        let look = |yaw: f32| Some(Pose::aimed(CENTER, yaw, 0.));
        l.head = look(0.);
        let ray = {
            let at = l.room(tile(&l, 1).at);
            aim(&l, Pose(Pose(at).within(l.frame())).origin())
        };
        l.pickup(1, true, ray, 1.5);
        l.motion(ray, 0., LONG, None);
        let still = tile(&l, 1).at;
        for step in 0..60 {
            l.head = look(0.07 * (step as f32 * 0.4).sin());
            l.motion(ray, 0., LONG, None);
            assert!(Pose(tile(&l, 1).at).turn_to(still).1 < 1e-3)
        }
        // Put aside while looking there, or while looking ahead of it, it
        // turns to have another part in front.
        let away = Pose(ray).about(CENTER, [0., 1., 0.], 0.5);
        let mut put = |yaw: f32| {
            l.head = look(yaw);
            for _ in 0..9 {
                l.motion(away, 0., LONG, None)
            }
            tile(&l, 1).at
        };
        let by = Pose(put(-0.5)).turn_to(put(0.2)).1;
        assert!(by > 0.1, "{by}")
    }
    fn eyes_at(eyes: [f32; 3]) -> Matrix {
        std::array::from_fn(|i| {
            let mut row = [0.; 4];
            (row[i], row[3]) = (1., eyes[i]);
            row
        })
    }
    #[test]
    fn a_window_in_the_way_is_slid_past_not_through_and_passed_in_front_of() {
        let mut l = Layout::default();
        l.set_size(1, DEFAULT);
        l.set_size(2, DEFAULT);
        let one = tile(&l, 1).at;
        // Stand 2 in the plane of 1, well to the right of it.
        l.groups[1].at = Pose(one).translate_local(2.5, 0., 0.);
        let from = pick(&mut l, 2, true);
        let mut last = tile(&l, 2).at;
        for i in 0..=100 {
            let mut to = from;
            to[0] -= 2.4 * i as f32 / 100.;
            l.motion(aim(&l, to), 0., LONG, None);
            clear(&l);
            let at = tile(&l, 2).at;
            // It is not brought nearer to get past.
            let seen = Pose(at).within(one);
            assert!(seen[2][3].abs() < 0.3, "{seen:?}");
            if i < 60 {
                assert!(apart(at, last) < 0.05, "hopped at {i}")
            }
            last = at
        }
        // Wanted almost on top of 1, it stands beside or above it instead.
        let seen = Pose(last).within(one);
        assert!(seen[0][3].abs() > 1.2 || seen[1][3].abs() > 0.8, "{seen:?}");
        let_go(&mut l);
        assert_eq!(tile(&l, 1).at, one, "what is not held stays put");
        // A hand's breadth nearer, it goes in front.
        pick(&mut l, 2, true);
        let hold = aim(&l, Pose(tile(&l, 2).at).origin());
        l.motion(hold, -0.6, LONG, None);
        let to = Pose(one).translate_local(0.1, 0., 0.3);
        l.motion(aim(&l, Pose(to).origin()), 0., LONG, None);
        let_go(&mut l);
        let seen = Pose(tile(&l, 2).at).within(one);
        assert!(
            seen[0][3].abs() < 0.3 && seen[1][3].abs() < 0.3 && seen[2][3] > APART,
            "{seen:?}"
        );
        clear(&l)
    }
    /// The side edge of a window, at its middle.
    fn side(l: &Layout, id: Id, right: bool) -> Matrix {
        let x = l.size(id)[0] / 2.;
        Pose(tile(l, id).at).translate_local(if right { x } else { -x }, 0., 0.)
    }
    #[test]
    fn a_group_hinges_gently_toward_the_user_at_its_shared_edges() {
        let mut l = Layout::default();
        l.set_size(1, DEFAULT);
        join(&mut l, 2, Zone(1, Side::Right));
        // The two lean in by the same little, about the edge they share.
        let turn = |l: &Layout, a, b| {
            let m = Pose(tile(l, b).at).within(tile(l, a).at);
            m[0][2].atan2(m[2][2])
        };
        let pair = -turn(&l, 1, 2);
        assert!((25. ..36.).contains(&pair.to_degrees()), "{pair}");
        join(&mut l, 3, Zone(1, Side::Left));
        clear(&l);
        // Three: the middle one faces out squarely, the others lean in.
        let at = l.groups[0].at;
        let middle = Pose(tile(&l, 1).at).within(at);
        assert!(near(Pose(middle).origin(), [0.; 3]) && middle[2][2] > 0.99999);
        let (right, left) = (turn(&l, 1, 2), turn(&l, 1, 3));
        assert!((right + left).abs() < 1e-4 && right < 0. && left > 0.);
        let lean = left.to_degrees();
        assert!((25. ..36.).contains(&lean), "{lean}");
        // Facing the user outright would take more.
        assert!(lean < 0.85 * (1.25f32 / HOME).atan().to_degrees());
        // Their edges meet, a gutter either side of the hinge, and come no
        // nearer the farther down or up them one looks.
        for (a, b) in [(3, 1), (1, 2)] {
            let (a, b) = (side(&l, a, true), side(&l, b, false));
            for y in [-0.33, 0., 0.33] {
                let gap = apart(
                    Pose(a).translate_local(0., y, 0.),
                    Pose(b).translate_local(0., y, 0.),
                );
                assert!(gap > 1.9 * GUTTER && gap <= 2. * GUTTER + 1e-4, "{gap}");
            }
        }
        // One above another tips down toward the user, more than the lower
        // one tips up, and stands clear of it with its pill.
        l.set_size(4, DEFAULT);
        join(&mut l, 5, Zone(4, Side::Above));
        let tip = |id| {
            let m = Pose(tile(&l, id).at).within(l.groups[group(&l, id)].at);
            m[1][2].atan2(m[2][2]).to_degrees()
        };
        assert!((6. ..18.).contains(&tip(4)) && (tip(4) + tip(5)).abs() < 1.);
        assert_eq!(l.tiles().iter().filter(|t| t.bar.is_some()).count(), 2);
        clear(&l)
    }
    /// Windows of every size, opened, joined every way, carried about at
    /// every depth, resized, minimized and closed: whatever the desktop
    /// comes to, no window, pill or bar goes through another.
    #[test]
    fn nothing_meets_however_windows_are_joined_and_carried() {
        let mut seed = 0x2545_f491u32;
        let mut next = |n: u32| {
            seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            (seed >> 8) % n
        };
        const SIZES: [[i32; 2]; 5] = [
            [1440, 810],
            [900, 1200],
            [400, 300],
            [1920, 1080],
            [640, 480],
        ];
        let mut largest = 0;
        for round in 0..40 {
            let mut l = Layout::default();
            let count = 2 + next(9) as Id;
            for id in 1..=count {
                l.set_size(id, SIZES[next(5) as usize]);
                clear(&l)
            }
            for _ in 0..40 {
                let id = 1 + next(count as u32) as Id;
                match next(8) {
                    0 => l.set_size(id, SIZES[next(5) as usize]),
                    1 => {
                        l.hide(id);
                        clear(&l);
                        l.show(id)
                    }
                    2 if round % 2 == 0 => l.gather(),
                    n => {
                        pick(&mut l, id, n == 3);
                        let zones = l.zones();
                        let hover = (!zones.is_empty() && next(4) > 0)
                            .then(|| (zones[next(zones.len() as u32) as usize].0, 1.));
                        let (yaw, rise) =
                            (next(628) as f32 / 100. - PI, next(200) as f32 / 100. - 1.);
                        let push = next(200) as f32 / 100. - 1.;
                        l.motion(
                            aim(&l, Pose(around(yaw, rise, 1.)).origin()),
                            push,
                            LONG,
                            hover,
                        );
                        clear(&l);
                        let_go(&mut l);
                    }
                }
                assert_eq!(l.tiles().len(), count as usize);
                clear(&l);
                let sizes = l.groups.iter().map(|g| g.cells().count());
                largest = largest.max(sizes.max().unwrap())
            }
        }
        assert!(largest > 5, "groups of up to {largest}");
    }
    #[test]
    fn a_window_joins_beside_another_which_stays_where_it_is() {
        let mut l = Layout::default();
        l.set_size(1, DEFAULT);
        let first = Pose(tile(&l, 1).at).origin();
        l.set_size(2, DEFAULT);
        pick(&mut l, 2, false);
        assert!(l.tiles().iter().all(|t| t.id != 2), "held by its pill");
        let zones = l.zones();
        assert_eq!(zones.len(), 4, "every side of the one window");
        let zone = Zone(1, Side::Right);
        let at = zones.iter().find(|z| z.0 == zone).unwrap().1;
        // The pill comes to the front of the zone it is over.
        let ray = aim(&l, Pose(at).origin());
        l.motion(ray, 0., LONG, Some((zone, 1.2)));
        let Some(Drag::Pill { floating, .. }) = l.drag else {
            panic!()
        };
        assert!((apart(floating, ray) - 1.16).abs() < 1e-4);
        let_go(&mut l);
        // It lands where its zone stood.
        assert!(apart(tile(&l, 2).at, at) < 1e-4);
        assert!(near(Pose(tile(&l, 1).at).origin(), first));
        assert_eq!(group(&l, 1), group(&l, 2));
        assert_eq!(l.tiles().iter().filter(|t| t.bar.is_some()).count(), 1);
        clear(&l);
        // The two are carried as one piece.
        let (a, b) = (tile(&l, 1).at, tile(&l, 2).at);
        let mut to = Pose(a).origin();
        to[0] -= 0.8;
        carry(&mut l, 1, true, to);
        let (c, d) = (tile(&l, 1).at, tile(&l, 2).at);
        assert!(apart(a, c) > 0.5);
        let (was, is) = (Pose(b).within(a), Pose(d).within(c));
        assert!((0..3).all(|i| (0..4).all(|k| (was[i][k] - is[i][k]).abs() < 1e-4)));
        clear(&l);
    }
    #[test]
    fn groups_grow_every_way_and_fill_their_gaps() {
        let mut l = Layout::default();
        l.set_size(1, DEFAULT);
        join(&mut l, 2, Zone(1, Side::Above));
        // Beside the upper one, with nothing under it yet, then under it.
        join(&mut l, 3, Zone(2, Side::Right));
        assert_eq!(l.groups[group(&l, 1)].cols.len(), 2);
        join(&mut l, 4, Zone(3, Side::Below));
        // Below the bottom row, and as wide as one likes.
        join(&mut l, 5, Zone(1, Side::Below));
        join(&mut l, 6, Zone(4, Side::Right));
        join(&mut l, 7, Zone(6, Side::Right));
        let g = &l.groups[0];
        assert_eq!((l.groups.len(), g.cols.len(), g.height()), (1, 4, 3));
        let under = |a, b| {
            let m = Pose(tile(&l, a).at).within(tile(&l, b).at);
            m[1][3] < -0.7 && m[0][3].abs() < 0.2
        };
        assert!(under(1, 2) && under(4, 3) && under(5, 1));
        clear(&l);
        // One bar for all of them, under the bottom row.
        let bars: Vec<_> = l.tiles().into_iter().filter(|t| t.bar.is_some()).collect();
        assert!(bars.len() == 1 && bars[0].id == 5);
    }
    #[test]
    fn a_group_closes_up_round_a_window_that_leaves() {
        let mut l = Layout::default();
        l.set_size(1, DEFAULT);
        join(&mut l, 2, Zone(1, Side::Right));
        join(&mut l, 3, Zone(1, Side::Above));
        let middle = |l: &Layout| {
            let (a, b) = (tile(l, 2).at, tile(l, 3).at);
            std::array::from_fn(|i| (a[i][3] + b[i][3]) / 2.)
        };
        let was = middle(&l);
        l.remove(1);
        // 3 comes down beside 2, about where the two of them stood.
        assert_eq!((group(&l, 3), l.groups[0].height()), (group(&l, 2), 1));
        assert!(near(middle(&l), was));
        clear(&l);
        // Picking one up leaves the other alone where it stands.
        let left = Pose(tile(&l, 3).at).origin();
        pick(&mut l, 2, false);
        assert!(near(Pose(tile(&l, 3).at).origin(), left));
        let_go(&mut l);
        assert_eq!(l.groups.len(), 2);
        clear(&l);
    }
    #[test]
    fn a_minimized_window_comes_back_beside_its_neighbor_or_where_it_was() {
        let mut l = Layout::default();
        l.set_size(1, DEFAULT);
        join(&mut l, 2, Zone(1, Side::Right));
        join(&mut l, 3, Zone(2, Side::Above));
        let three = tile(&l, 3).at;
        l.hide(3);
        assert!(l.tiles().iter().all(|t| t.id != 3));
        assert_eq!(l.groups[0].height(), 1);
        l.show(3);
        assert!(apart(tile(&l, 3).at, three) < 0.05);
        assert_eq!(group(&l, 3), group(&l, 1));
        // On its own it comes back to the spot it was carried to.
        l.set_size(4, DEFAULT);
        let mut to = Pose(tile(&l, 4).at).origin();
        to[1] += 0.4;
        carry(&mut l, 4, true, to);
        let four = tile(&l, 4).at;
        l.hide(4);
        l.show(4);
        assert_eq!(tile(&l, 4).at, four);
        // Taken meanwhile, it stands as near to there as it can.
        l.hide(4);
        l.sizes.insert(5, DEFAULT);
        l.stand(5, four);
        l.show(4);
        assert!(apart(tile(&l, 4).at, four) < 1.5);
        clear(&l);
        // Gone for good, it is forgotten.
        l.hide(4);
        l.remove(4);
        l.show(4);
        assert!(l.tiles().iter().all(|t| t.id != 4));
    }
    #[test]
    fn what_is_held_outlives_its_neighbors_but_not_itself() {
        let mut l = Layout::default();
        l.set_size(1, DEFAULT);
        join(&mut l, 2, Zone(1, Side::Right));
        pick(&mut l, 1, true);
        // Its neighbour closes: the hand still has it by the same point.
        let ray = aim(&l, Pose(tile(&l, 1).at).origin());
        l.remove(2);
        let before = tile(&l, 1).at;
        l.motion(ray, 0., LONG, None);
        assert!(apart(tile(&l, 1).at, before) < 1e-4);
        l.remove(1);
        assert!(l.drag.is_none() && l.groups.is_empty());
        // The window a pill was about to join closes: it stands alone.
        l.set_size(1, DEFAULT);
        l.set_size(2, DEFAULT);
        pick(&mut l, 2, false);
        l.motion(
            aim(&l, [0., 0., -1.]),
            0.,
            LONG,
            Some((Zone(1, Side::Above), 1.)),
        );
        l.remove(1);
        let_go(&mut l);
        assert!(tile(&l, 2).bar.is_some());
    }
    /// A head at `at` looking along `azimuth`, pitched up by `pitch`.
    fn head(at: [f32; 3], azimuth: f32, pitch: f32) -> Matrix {
        let ((sa, ca), (sp, cp)) = (azimuth.sin_cos(), pitch.sin_cos());
        let x = [ca, 0., sa];
        let z = [-sa * cp, -sp, ca * cp];
        let y = cross(z, x);
        std::array::from_fn(|i| [x[i], y[i], z[i], at[i]])
    }
    fn face(l: &mut Layout, head: Matrix) {
        let to = Facing::toward(head).unwrap();
        (l.center, l.heading, l.lean) = (to.center, to.heading, to.lean);
        l.gather()
    }
    #[test]
    fn lying_back_the_place_windows_open_in_is_straight_ahead() {
        let at = [0.4, 0.9, -0.2];
        // From a pillow, propped a little or a lot, and flat on the back.
        for (azimuth, pitch) in [(0., 0.45), (0.7, 0.8), (-2.4, 1.3), (3., 1.55)] {
            let head = head(at, azimuth, pitch);
            let mut l = Layout::default();
            l.set_size(1, DEFAULT);
            face(&mut l, head);
            // The window is in front of the eyes, facing them, level with
            // the head: the neck holds nothing up to look at it.
            let window = Pose(l.room(tile(&l, 1).at));
            let gaze = Pose(head).axis(2).map(|v| -v);
            assert!(near(
                window.origin(),
                std::array::from_fn(|i| at[i] + HOME * gaze[i])
            ));
            assert!(near(window.axis(2), Pose(head).axis(2)));
            assert!(near(window.axis(0), Pose(head).axis(0)));
            // The world leans with it, about the head.
            assert!((l.lean.tilt - pitch + HOME_RISE).abs() < 1e-5);
            assert!(near(Pose(l.frame()).origin(), at));
        }
    }
    #[test]
    fn a_level_or_lowered_gaze_stands_upright_and_the_lean_eases_in() {
        // From a seat: level, a little up, down at the windows, and down at
        // the taskbar.
        for pitch in [0., 0.15, -0.27, -0.7, -1.2] {
            let to = Facing::toward(head([0., 1.6, 0.], 0.9, pitch)).unwrap();
            assert_eq!(to.lean.tilt, 0., "{pitch}");
            assert!((to.heading - 0.9).abs() < 1e-5);
            assert_eq!(to.center, [0., 1.6, 0.]);
        }
        // Looking up, it leans back more the higher the gaze, with no jump.
        let tilt = |pitch: f32| Facing::toward(head([0.; 3], 0., pitch)).unwrap().lean.tilt;
        let mut last = 0.;
        for i in 0..=150 {
            let now = tilt(i as f32 / 100.);
            assert!(now >= last && now - last < 0.05, "{i}: {last} to {now}");
            last = now
        }
        let up = Facing::toward(head([0., 0.4, 0.], -1.1, PI / 2.)).unwrap();
        assert!(up.lean.tilt > PI / 2.);
        assert!((up.heading + 1.1).abs() < 1e-3);
    }
    #[test]
    fn facing_the_user_keeps_the_arrangement_and_never_leaves_nothing_in_front() {
        let mut l = Layout::default();
        for id in 1..=3 {
            l.set_size(id, DEFAULT)
        }
        let mut to = Pose(tile(&l, 2).at).origin();
        to[1] += 0.3;
        carry(&mut l, 2, true, to);
        // With a window in front, everything stays as it was put.
        let was = l.tiles();
        face(&mut l, head([1., 1.5, 2.], 0.6, 0.));
        for (a, b) in was.iter().zip(l.tiles()) {
            assert_eq!(a.at, b.at)
        }
        // All of them far to the left: they come round as one piece until
        // the nearest is in front.
        let turn = |m: Matrix| Pose(m).about([0.; 3], [0., 1., 0.], 2.2);
        for g in &mut l.groups {
            g.at = turn(g.at)
        }
        let was = l.tiles();
        l.gather();
        let is = l.tiles();
        let nearest = (is.iter())
            .map(|t| bearing(t.at)[0].abs())
            .fold(f32::MAX, f32::min);
        assert!(nearest < 1e-3);
        for i in 0..3 {
            let (a, b) = (
                apart(was[i].at, was[(i + 1) % 3].at),
                apart(is[i].at, is[(i + 1) % 3].at),
            );
            assert!((a - b).abs() < 1e-3)
        }
        clear(&l);
        // One left with its back to the user, out of reach, opens again.
        l.groups[2].at = Pose(around(2.5, 0., 2.)).about([0.; 3], [0., 1., 0.], 0.);
        let back = Pose(l.groups[2].at);
        l.groups[2].at = Pose(back.0).about(back.origin(), [0., 1., 0.], PI);
        l.gather();
        let at = Pose(l.groups[2].at);
        assert!(dot(at.origin(), at.axis(2)) < 0.);
        clear(&l)
    }
    #[test]
    fn the_world_turns_under_what_is_held() {
        let mut l = Layout::default();
        l.set_size(1, DEFAULT);
        l.set_size(2, DEFAULT);
        pick(&mut l, 1, true);
        let ray = aim(&l, Pose(tile(&l, 1).at).origin());
        let (held, other) = (l.room(tile(&l, 1).at), l.room(tile(&l, 2).at));
        // A snap turn to the right: the rest swings left past the user, and
        // the held window stays in the hand, still facing them.
        l.heading -= 1.2;
        assert!(apart(l.room(tile(&l, 1).at), held) < 1e-4);
        l.motion(ray, 0., LONG, None);
        let_go(&mut l);
        assert!(apart(l.room(tile(&l, 1).at), held) < 1.);
        assert!(apart(l.room(tile(&l, 2).at), other) > 1.);
        // Turned back, it is to the side, facing the user from there.
        l.heading += 1.2;
        let at = Pose(tile(&l, 1).at);
        assert!((wrap(bearing(at.0)[0] - 1.2)).abs() < 0.5);
        let out = dot(at.origin(), at.origin()).sqrt();
        assert!(-dot(at.origin(), at.axis(2)) / out > 0.8);
        clear(&l)
    }
    #[test]
    fn who_turns_stays_where_they_were_in_it() {
        let mut l = Layout::default();
        (l.center, l.heading) = ([0.3, 1.1, -0.4], 2.9);
        let head = Pose::aimed([0.7, 1.2, 0.5], 0.3, 0.1);
        let was = Pose(head).within(l.frame());
        for _ in 0..10 {
            l.turn(0.1, Pose(head).origin())
        }
        let now = Pose(head).within(l.frame());
        for i in 0..3 {
            assert!((was[i][3] - now[i][3]).abs() < 1e-4)
        }
        assert!((l.heading - crate::geom::wrap(3.9)).abs() < 1e-4)
    }
    /// With the user's head at the middle of the world, looking at `to`.
    fn look(l: &mut Layout, to: [f32; 3]) {
        l.head = Some(aim(l, to))
    }
    #[test]
    fn a_window_opens_in_the_group_the_user_faces() {
        let mut l = Layout::default();
        l.set_size(1, DEFAULT);
        let first = tile(&l, 1).at;
        look(&mut l, Pose(first).origin());
        l.set_size(2, DEFAULT);
        // To its right, and the first has not moved.
        assert_eq!(l.groups.len(), 1);
        assert_eq!(l.groups[0].cols, [[Some(1)], [Some(2)]]);
        assert!(apart(tile(&l, 1).at, first) < 1e-4);
        // Beside the outermost one that is faced, or above one in between.
        let at = Pose(tile(&l, 1).at).origin();
        look(&mut l, at);
        l.set_size(3, DEFAULT);
        assert_eq!(l.groups[0].cols[0], [Some(3)]);
        let at = Pose(tile(&l, 1).at).origin();
        look(&mut l, at);
        l.set_size(4, DEFAULT);
        assert_eq!(l.groups[0].cols[1], [Some(1), Some(4)]);
        // Facing none of them, it is on its own.
        look(&mut l, [0., 0., 1.]);
        l.set_size(5, DEFAULT);
        assert_eq!(l.groups.len(), 2);
    }
    #[test]
    fn a_window_that_closes_gives_its_place_to_the_one_that_opened_for_it() {
        for first in [true, false] {
            let mut l = Layout::default();
            l.set_size(1, [600, 500]);
            let was = tile(&l, 1).at;
            look(&mut l, Pose(was).origin());
            if first {
                l.set_size(2, DEFAULT);
                l.remove(1)
            } else {
                l.remove(1);
                l.set_size(2, DEFAULT)
            }
            assert_eq!(l.groups.len(), 1);
            let off = apart(tile(&l, 2).at, was);
            assert!(off < 1e-4, "{first} {off}");
            // In a group too, where the other stays.
            l.set_size(3, DEFAULT);
            l.settle(LONG);
            let (two, three) = (tile(&l, 2).at, tile(&l, 3).at);
            look(&mut l, Pose(three).origin());
            if first {
                l.set_size(4, DEFAULT);
                l.remove(3)
            } else {
                l.remove(3);
                l.set_size(4, DEFAULT)
            }
            assert_eq!(l.groups[0].cols, [[Some(2)], [Some(4)]]);
            assert!(apart(tile(&l, 2).at, two) < 1e-3, "{first}");
            assert!(apart(tile(&l, 4).at, three) < 1e-3, "{first}")
        }
    }
    #[test]
    fn the_faced_window_is_replaced_wherever_the_new_one_opened() {
        let mut l = Layout::default();
        // The middle one is narrow, and there is more room at the ends.
        for (id, size) in [(1, [300, 900]), (2, [300, 900]), (3, [300, 900])] {
            l.set_size(id, size);
            let at = Pose(tile(&l, 1).at).origin();
            look(&mut l, at)
        }
        l.settle(LONG);
        let (c, i) = l.groups[0].find(1).unwrap();
        let was = tile(&l, 1).at;
        l.set_size(4, [300, 900]);
        l.remove(1);
        assert_eq!(l.groups[0].get(c, i), Some(4));
        assert!(apart(tile(&l, 4).at, was) < 1e-3)
    }
    #[test]
    fn later_a_window_that_closes_leaves_the_others_where_they_are() {
        let mut l = Layout::default();
        l.set_size(1, DEFAULT);
        let at = Pose(tile(&l, 1).at).origin();
        look(&mut l, at);
        l.set_size(2, DEFAULT);
        l.settle(LONG);
        let two = tile(&l, 2).at;
        l.remove(1);
        assert!(apart(tile(&l, 2).at, two) < 1e-3);
        l.settle(LONG);
        assert!(l.vacant.is_none());
    }
}
