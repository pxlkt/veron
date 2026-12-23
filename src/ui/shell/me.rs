//! We ourselves, as we see ourselves in a room: our avatar without its head,
//! whose hands are where ours are. We look out of its eyes, so it is as large
//! in the room as others see it. web/src/ui/shell/me.ts is the same in the browser.
use super::*;
use crate::{
    avatar::{
        dressed::{Dressing, Which},
        figure::{Build, Figure, Now},
        rig::small,
    },
    lobby::wire::Body,
    scene::Person,
};

#[derive(Default)]
pub struct State {
    dressing: Dressing,
    /// Where our eyes are from our seat's, while there is a room.
    eyes: Option<Matrix>,
}
impl State {
    /// Our own hands are seen, and so stand for the controllers.
    pub fn handed(&self) -> bool {
        let figure = self.dressing.figure().filter(|_| self.eyes.is_some());
        figure.is_some_and(|f| f.rig.arms.iter().any(Option::is_some))
    }
}
/// The avatar whose eyes we look out of: the one we have on, and until that is
/// there as much as is known of it.
pub fn measure(d: &mut Desktop) {
    let s = &mut d.shell;
    let build = match s.me.dressing.figure() {
        Some(figure) => figure.build(),
        None => Build {
            small: small(s.dressing.closet.avatar().folder.eyes),
            sits: None,
        },
    };
    s.theater.grow(build)
}
pub fn update(d: &mut Desktop, body: &Body, since: f32) {
    let eyes = lobby::frame(d).and_then(|_| lobby::eyes(d));
    let s = &mut d.shell;
    if !s.theater.open {
        s.me = State::default();
        return;
    }
    let me = &mut s.me;
    me.eyes = eyes;
    let closet = &s.dressing.closet;
    me.dressing.own = true;
    me.dressing.wear(
        s.gpu.as_ref(),
        &Which::Known(closet.avatar().clone()),
        &closet.worn(),
        0,
    );
    let Some((head, stance)) = body
        .head
        .filter(|_| eyes.is_some())
        .zip(s.theater.stance(s.theater.seat(), body))
    else {
        return;
    };
    let now = Now {
        head,
        hands: body.hands,
        curls: body.curls,
        holds: body.holds,
        stance,
        ring: s.theater.ring(s.theater.item()),
        mouth: [0.; 3],
        expression: None,
    };
    me.dressing.step(&now, since)
}
/// From how `figure` is to whoever it is, whose eyes are at `eyes`.
pub fn put(figure: &Figure, eyes: Matrix) -> Matrix {
    let (to, from) = (Pose(eyes).origin(), Pose(figure.eyes()).origin());
    std::array::from_fn(|i| {
        let mut row = Pose::IDENTITY[i];
        row[3] = to[i] - from[i];
        row
    })
}
/// All that we see of ourselves.
pub fn person(d: &Desktop) -> Option<Person> {
    let me = &d.shell.me;
    let (eyes, figure) = me.eyes.zip(me.dressing.figure())?;
    Some(Person {
        worn: me.dressing.seen.clone(),
        pose: Pose(lobby::own(d)).then(put(figure, eyes)),
    })
}
