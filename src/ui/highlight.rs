//! Hover and press lighting. Whatever the pointer is over fades up, a press
//! flashes brighter, and the surface that owns the target draws the light in
//! the target's own shape. A target that only shows itself when wanted, like
//! a window's resize handle, also fades in while a laser is near it, and one
//! that is held down stays pressed until it is let go.
use super::anim::{Ease, QUICK, Tween};
use crate::{chrome::Control, registry::Id, ui::shell::Btn};

/// How far a hovered target brightens toward white.
const HOVER: f32 = 0.09;
pub const HOVER_FADE: f32 = 0.2;
/// The extra flash of a press, fading out over `PRESS_FADE`.
const PRESS: f32 = 0.16;
const PRESS_FADE: f32 = 0.24;
/// How much brighter a held target stays, eased in and out over `HOLD_FADE`.
const HOLD: f32 = 0.2;
const HOLD_FADE: f32 = 0.12;

/// Something that lights up under the pointer.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Lit {
    Shell(Btn),
    Chrome(Id, Control),
}
/// A lit region on a glass surface, for the glass shader.
#[derive(Clone, Copy, Debug, PartialEq)]
#[cfg_attr(test, derive(serde::Serialize))]
pub struct Highlight {
    /// Left, top, width and height in surface UV.
    pub rect: [f32; 4],
    /// Corner radius as a fraction of the surface's height.
    pub radius: f32,
    /// How far it brightens toward white.
    pub amount: f32,
}
/// One target's fades.
struct Light {
    lit: Lit,
    near: Tween,
    hover: Tween,
    held: Tween,
}
#[derive(Default)]
pub struct Highlights {
    /// What the pointer is over this frame. Routing sets it.
    pub hover: Option<Lit>,
    /// What a laser is close to this frame, for targets that only show
    /// when wanted. Routing sets it.
    pub near: Vec<Lit>,
    /// What is held down this frame. Routing sets it.
    pub held: Option<Lit>,
    lights: Vec<Light>,
    pressed: Option<(Lit, f32)>,
}
impl Highlights {
    /// Ease every target toward lit or unlit, shown or hidden, held or let go.
    pub fn update(&mut self, now: f32) {
        let wanted = (self.hover.iter().chain(&self.near).chain(&self.held)).copied();
        for lit in wanted.collect::<Vec<_>>() {
            if !self.lights.iter().any(|l| l.lit == lit) {
                self.lights.push(Light {
                    lit,
                    near: Tween::default(),
                    hover: Tween::default(),
                    held: Tween::default(),
                })
            }
        }
        for l in &mut self.lights {
            let (hover, held) = (Some(l.lit) == self.hover, Some(l.lit) == self.held);
            let near = hover || held || self.near.contains(&l.lit);
            l.near.toggle(now, near, QUICK, Ease::Out);
            l.hover.toggle(now, hover, HOVER_FADE, Ease::Out);
            l.held.toggle(now, held, HOLD_FADE, Ease::Out)
        }
        self.lights.retain(|l| {
            [l.near, l.hover, l.held]
                .iter()
                .any(|t| t.target() > 0. || t.value(now) > 0.)
        })
    }
    pub fn press(&mut self, lit: Lit, now: f32) {
        self.pressed = Some((lit, now))
    }
    /// When `lit` was last pressed.
    pub fn pressed_at(&self, lit: Lit) -> Option<f32> {
        self.pressed.filter(|(v, _)| *v == lit).map(|(_, at)| at)
    }
    fn light(&self, lit: Lit) -> Option<&Light> {
        self.lights.iter().find(|l| l.lit == lit)
    }
    /// How far `lit` brightens now: its hover fade, a fading press flash
    /// and, while it is held, a steady glow.
    pub fn amount(&self, lit: Lit, now: f32) -> f32 {
        let Some(l) = self.light(lit) else {
            return 0.;
        };
        let press = self.pressed_at(lit).map_or(0., |at| {
            PRESS * (1. - Ease::Out.at((now - at) / PRESS_FADE))
        });
        l.hover.value(now) * HOVER + l.held.value(now) * HOLD + press
    }
    /// How far `lit` has faded in, from 0 hidden to 1 shown: it shows while
    /// a laser is near it, on it or holding it.
    pub fn shown(&self, lit: Lit, now: f32) -> f32 {
        self.light(lit).map_or(0., |l| l.near.value(now))
    }
    /// How far `lit` is pressed in, from 0 let go to 1 held.
    pub fn held(&self, lit: Lit, now: f32) -> f32 {
        self.light(lit).map_or(0., |l| l.held.value(now))
    }
    /// Every target that is lit at all, brightest first.
    pub fn lit(&self, now: f32) -> impl Iterator<Item = (Lit, f32)> + '_ {
        let mut out: Vec<_> = (self.lights.iter())
            .map(|l| (l.lit, self.amount(l.lit, now)))
            .filter(|(_, a)| *a > 0.)
            .collect();
        out.sort_by(|a, b| b.1.total_cmp(&a.1));
        out.into_iter()
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn hover_fades_and_a_press_flashes() {
        let mut h = Highlights::default();
        let b = Lit::Shell(Btn::Voice);
        h.hover = Some(b);
        h.update(0.);
        assert_eq!(h.amount(b, 0.), 0.);
        h.update(1.);
        assert_eq!(h.amount(b, 1.), HOVER);
        h.press(b, 1.);
        assert!(h.amount(b, 1.05) > HOVER);
        assert_eq!(h.amount(b, 2.), HOVER);
        h.hover = None;
        h.update(2.);
        h.update(3.);
        assert_eq!(h.amount(b, 3.), 0.);
        assert_eq!(h.lit(3.).count(), 0);
    }
    #[test]
    fn near_shows_and_held_presses_until_let_go() {
        let mut h = Highlights::default();
        let t = Lit::Chrome(1, Control::Resize);
        assert_eq!(h.shown(t, 0.), 0.);
        h.near.push(t);
        h.update(0.);
        h.update(1.);
        assert_eq!((h.shown(t, 1.), h.amount(t, 1.)), (1., 0.));
        // Holding keeps it shown and lit, even with the laser elsewhere.
        h.near.clear();
        h.held = Some(t);
        h.update(1.);
        let pressing = h.held(t, 1.05);
        assert!(pressing > 0. && pressing < 1.);
        h.update(2.);
        assert_eq!((h.shown(t, 2.), h.held(t, 2.)), (1., 1.));
        assert_eq!(h.amount(t, 2.), HOLD);
        h.held = None;
        h.update(2.);
        h.update(3.);
        assert_eq!(
            (h.shown(t, 3.), h.held(t, 3.), h.amount(t, 3.)),
            (0., 0., 0.)
        );
        assert!(h.lights.is_empty());
    }
}
