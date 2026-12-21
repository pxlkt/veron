//! Game mode's virtual Xbox pad: which Quest input drives which pad input,
//! how a knock of the two controllers is told apart from other motion, and
//! the game's rumble coming back. The Linux device is in `uinput`.
pub mod rumble;
pub mod tap;
pub mod uinput;
use anyhow::Result;

/// The virtual pad a game reads. `uinput::Device` is the real one.
pub trait Device {
    /// Show the game this state.
    fn send(&mut self, pad: &Pad) -> Result<()>;
    /// Serve the game's rumble requests and give each motor's strength at
    /// `now`, in seconds: left (strong) and right (weak), 0 to 1.
    fn rumble(&mut self, now: f32) -> Result<[f32; 2]>;
}

/// A controller input game mode reads, named by where it is on the Quest
/// controllers. Each is an action in the manifest's `/actions/game` set.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Quest {
    LeftStick,
    RightStick,
    LeftStickClick,
    RightStickClick,
    LeftTrigger,
    RightTrigger,
    LeftGrip,
    RightGrip,
    A,
    B,
    X,
    Y,
}
/// What sort of reading an input gives.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    /// Two axes, -1 to 1, up positive.
    Stick,
    /// One axis, 0 to 1.
    Trigger,
    Button,
}
impl Quest {
    pub const ALL: [Self; 12] = [
        Self::LeftStick,
        Self::RightStick,
        Self::LeftStickClick,
        Self::RightStickClick,
        Self::LeftTrigger,
        Self::RightTrigger,
        Self::LeftGrip,
        Self::RightGrip,
        Self::A,
        Self::B,
        Self::X,
        Self::Y,
    ];
    /// Its action's name in `/actions/game/in/`.
    pub fn action(self) -> &'static str {
        match self {
            Self::LeftStick => "left_stick",
            Self::RightStick => "right_stick",
            Self::LeftStickClick => "left_stick_click",
            Self::RightStickClick => "right_stick_click",
            Self::LeftTrigger => "left_trigger",
            Self::RightTrigger => "right_trigger",
            Self::LeftGrip => "left_grip",
            Self::RightGrip => "right_grip",
            Self::A => "a",
            Self::B => "b",
            Self::X => "x",
            Self::Y => "y",
        }
    }
    pub fn kind(self) -> Kind {
        match self {
            Self::LeftStick | Self::RightStick => Kind::Stick,
            Self::LeftTrigger | Self::RightTrigger => Kind::Trigger,
            _ => Kind::Button,
        }
    }
    /// 0 for the left controller, 1 for the right.
    pub fn hand(self) -> usize {
        match self {
            Self::LeftStick
            | Self::LeftStickClick
            | Self::LeftTrigger
            | Self::LeftGrip
            | Self::X
            | Self::Y => 0,
            _ => 1,
        }
    }
    /// The pad input in the same place on an Xbox controller.
    fn natural(self) -> Xbox {
        match self {
            Self::LeftStick => Xbox::LeftStick,
            Self::RightStick => Xbox::RightStick,
            Self::LeftStickClick => Xbox::L3,
            Self::RightStickClick => Xbox::R3,
            Self::LeftTrigger => Xbox::LT,
            Self::RightTrigger => Xbox::RT,
            Self::LeftGrip => Xbox::LB,
            Self::RightGrip => Xbox::RB,
            Self::A => Xbox::A,
            Self::B => Xbox::B,
            Self::X => Xbox::X,
            Self::Y => Xbox::Y,
        }
    }
}
/// An input on the virtual Xbox pad.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Xbox {
    A,
    B,
    X,
    Y,
    LB,
    RB,
    LT,
    RT,
    LeftStick,
    RightStick,
    L3,
    R3,
    View,
    Menu,
    DPad,
}
impl Xbox {
    pub const ALL: [Self; 15] = [
        Self::A,
        Self::B,
        Self::X,
        Self::Y,
        Self::LB,
        Self::RB,
        Self::LT,
        Self::RT,
        Self::LeftStick,
        Self::RightStick,
        Self::L3,
        Self::R3,
        Self::View,
        Self::Menu,
        Self::DPad,
    ];
    /// The D-pad reads like a stick whose axes snap to -1, 0 or 1.
    pub fn kind(self) -> Kind {
        match self {
            Self::LeftStick | Self::RightStick | Self::DPad => Kind::Stick,
            Self::LT | Self::RT => Kind::Trigger,
            _ => Kind::Button,
        }
    }
}
/// The two mappings a single knock switches between.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Layer {
    /// Everything where it is on an Xbox controller.
    #[default]
    Base,
    /// Y is View, B is Menu and the left stick is the D-pad.
    Alternate,
}
impl Layer {
    pub fn other(self) -> Self {
        match self {
            Self::Base => Self::Alternate,
            Self::Alternate => Self::Base,
        }
    }
}
/// The pad input a controller input drives in `layer`. The diagram draws
/// its lines from this too.
pub fn target(layer: Layer, q: Quest) -> Xbox {
    match (layer, q) {
        (Layer::Alternate, Quest::Y) => Xbox::View,
        (Layer::Alternate, Quest::B) => Xbox::Menu,
        (Layer::Alternate, Quest::LeftStick) => Xbox::DPad,
        _ => q.natural(),
    }
}
/// Past this a stick on the D-pad presses that direction, and a trigger
/// on a button presses it.
const PRESS: f32 = 0.5;
/// One reading per input: `[x, y]` for sticks, `[value, 0]` otherwise.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Readings<const N: usize>(pub [[f32; 2]; N]);
impl<const N: usize> Default for Readings<N> {
    fn default() -> Self {
        Self([[0.; 2]; N])
    }
}
/// The controllers' inputs this frame.
pub type Controls = Readings<{ Quest::ALL.len() }>;
/// What the virtual pad reports.
pub type Pad = Readings<{ Xbox::ALL.len() }>;
impl Controls {
    pub fn get(&self, q: Quest) -> [f32; 2] {
        self.0[q as usize]
    }
    pub fn set(&mut self, q: Quest, v: [f32; 2]) {
        self.0[q as usize] = v
    }
}
impl Pad {
    pub fn get(&self, x: Xbox) -> [f32; 2] {
        self.0[x as usize]
    }
    pub fn pressed(&self, x: Xbox) -> bool {
        self.get(x)[0] > PRESS
    }
}
/// The pad's state for these controls.
pub fn map(layer: Layer, controls: &Controls) -> Pad {
    let mut pad = Pad::default();
    for q in Quest::ALL {
        let to = target(layer, q);
        let [x, y] = controls.get(q);
        let value = match to {
            Xbox::DPad => [x, y].map(|v| if v.abs() > PRESS { v.signum() } else { 0. }),
            _ if to.kind() == Kind::Button => [f32::from(x.abs() > PRESS), 0.],
            _ => [x, y],
        };
        pad.0[to as usize] = value
    }
    pad
}
#[cfg(test)]
mod tests {
    use super::*;
    fn every_input_pressed() -> Controls {
        let mut c = Controls::default();
        for q in Quest::ALL {
            c.set(
                q,
                if q.kind() == Kind::Stick {
                    [0.3, -0.8]
                } else {
                    [1., 0.]
                },
            )
        }
        c
    }
    #[test]
    fn the_base_layer_is_the_obvious_mapping() {
        let routes: Vec<_> = Quest::ALL.map(|q| (q, target(Layer::Base, q))).into();
        use {Quest as Q, Xbox as X};
        assert_eq!(
            routes,
            [
                (Q::LeftStick, X::LeftStick),
                (Q::RightStick, X::RightStick),
                (Q::LeftStickClick, X::L3),
                (Q::RightStickClick, X::R3),
                (Q::LeftTrigger, X::LT),
                (Q::RightTrigger, X::RT),
                (Q::LeftGrip, X::LB),
                (Q::RightGrip, X::RB),
                (Q::A, X::A),
                (Q::B, X::B),
                (Q::X, X::X),
                (Q::Y, X::Y),
            ]
        );
        let pad = map(Layer::Base, &every_input_pressed());
        assert_eq!(pad.get(X::LeftStick), [0.3, -0.8]);
        assert!(pad.pressed(X::B) && pad.pressed(X::Y) && pad.pressed(X::LB));
        assert_eq!(pad.get(X::LT), [1., 0.]);
        // Nothing reaches the inputs a Quest controller does not have.
        for x in [X::View, X::Menu, X::DPad] {
            assert_eq!(pad.get(x), [0., 0.], "{x:?}")
        }
        // Every route joins inputs of the same sort.
        for q in Quest::ALL {
            assert_eq!(q.kind(), target(Layer::Base, q).kind(), "{q:?}")
        }
    }
    #[test]
    fn the_alternate_layer_moves_y_b_and_the_left_stick() {
        use {Quest as Q, Xbox as X};
        let moved: Vec<_> = Quest::ALL
            .into_iter()
            .filter(|&q| target(Layer::Alternate, q) != target(Layer::Base, q))
            .map(|q| (q, target(Layer::Alternate, q)))
            .collect();
        assert_eq!(
            moved,
            [(Q::LeftStick, X::DPad), (Q::B, X::Menu), (Q::Y, X::View)]
        );
        let pad = map(Layer::Alternate, &every_input_pressed());
        assert!(pad.pressed(X::View) && pad.pressed(X::Menu));
        assert!(!pad.pressed(X::Y) && !pad.pressed(X::B));
        assert_eq!(pad.get(X::LeftStick), [0., 0.]);
        // The stick snaps to the D-pad's directions: down, not sideways.
        assert_eq!(pad.get(X::DPad), [0., -1.]);
        // The stick's click is still L3.
        assert!(pad.pressed(X::L3));
        assert_eq!(Layer::Alternate.other(), Layer::Base);
    }
}
