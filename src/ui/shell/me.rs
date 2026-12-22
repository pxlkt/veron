//! We ourselves, as we see ourselves in a room: our avatar without its head,
//! whose hands are where ours are. It is as large as we are, however small the
//! avatar is to others. web/src/ui/shell/me.ts is the same in the browser.
use super::*;
use crate::{
    avatar::{
        dressed::{Dressing, Which},
        figure::{Figure, Now},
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
pub fn update(d: &mut Desktop, body: &Body, since: f32) {
    let there = lobby::frame(d).is_some();
    let s = &mut d.shell;
    if !s.theater.open {
        s.me = State::default();
        return;
    }
    let me = &mut s.me;
    me.eyes = body.head.filter(|_| there);
    let closet = &s.dressing.closet;
    me.dressing.own = true;
    me.dressing.wear(
        s.gpu.as_ref(),
        &Which::Known(closet.avatar().clone()),
        &closet.worn(),
        0,
    );
    let Some((head, stance)) = me.eyes.zip(s.theater.stance(s.theater.seat(), body)) else {
        return;
    };
    let now = Now {
        head,
        hands: body.hands,
        curls: body.curls,
        holds: body.holds,
        stance,
        mouth: [0.; 3],
        expression: None,
    };
    me.dressing.step(&now, since)
}
/// From how `figure` is to whoever it is, whose eyes are at `eyes`.
pub fn sized(figure: &Figure, eyes: Matrix) -> Matrix {
    let k = 1. / figure.small();
    let (to, from) = (Pose(eyes).origin(), Pose(figure.eyes()).origin());
    std::array::from_fn(|i| {
        let mut row = [0.; 4];
        (row[i], row[3]) = (k, to[i] - from[i] * k);
        row
    })
}
/// All that we see of ourselves.
pub fn person(d: &Desktop) -> Option<Person> {
    let me = &d.shell.me;
    let (eyes, figure) = me.eyes.zip(me.dressing.figure())?;
    Some(Person {
        worn: me.dressing.seen.clone(),
        pose: Pose(lobby::own(d)).then(sized(figure, eyes)),
    })
}
