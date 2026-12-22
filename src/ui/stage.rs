//! Presentation of windows. The layout decides where a window belongs; the
//! stage eases it there and brings it in and out, so nothing pops.
use super::anim::{Ease, Glide, QUICK, Tween};
use crate::{
    chrome::PILL_GAP,
    geom::{Matrix, Pose},
    layout::{Layout, Tile},
    registry::{Id, Window},
};
use std::collections::BTreeMap;

/// Scale of a window that has collapsed into its pill.
const COLLAPSED: f32 = 0.3;
const RISE: f32 = 0.75;
const EXPAND: f32 = 0.45;
const COLLAPSE: f32 = 0.35;
/// The pill and bar of a new window follow once it has risen.
const CHROME_DELAY: f32 = 0.55;
const CHROME_FADE: f32 = 0.3;
/// Minimizing: the window collapses into its pill, which then flies into
/// its taskbar icon. Restoring plays it backward.
pub const MINIMIZE: f32 = 0.8;

/// A held window that has to hop this far, over another in its way, eases.
const HOP: f32 = 0.2;

struct Actor {
    /// Where it stands in the world's frame.
    at: Glide,
    presence: Tween,
    /// 0 in place, 1 collapsed into its pill, 2 the pill gone into the
    /// taskbar: minimized.
    away: Tween,
    /// Its tile when it was last in the layout, for the way to the taskbar.
    last: Option<Tile>,
    base: Matrix,
    /// The layout has given it a spot before.
    placed: bool,
    born: f32,
}
#[derive(Default)]
pub struct Stage {
    actors: BTreeMap<Id, Actor>,
    /// Layout tiles at their eased positions. Chrome draws from these.
    pub tiles: Vec<Tile>,
    /// Pills on their way between a window's spot and its taskbar icon,
    /// with how far along, 0 to 1.
    pub flights: Vec<(Tile, f32)>,
}
impl Stage {
    /// `floating` windows are shown but placed by their owner, not the layout.
    pub fn arrange(
        &mut self,
        l: &Layout,
        windows: &mut BTreeMap<Id, Window>,
        floating: &[Id],
        now: f32,
    ) {
        self.actors.retain(|id, _| windows.contains_key(id));
        let mut tiles = l.tiles();
        let mut flying = vec![];
        self.flights.clear();
        for (&id, w) in windows.iter_mut() {
            let mut tile = tiles.iter_mut().find(|t| t.id == id);
            let a = self.actors.entry(id).or_insert_with(|| Actor {
                at: Glide::at_rest(w.transform),
                presence: Tween::default(),
                away: Tween::default(),
                last: None,
                base: w.transform,
                placed: false,
                born: now,
            });
            a.away.set(
                now,
                if w.minimized { 2. } else { 0. },
                MINIMIZE,
                Ease::InOut,
            );
            let away = a.away.value(now);
            if let Some(t) = &mut tile {
                // A window new to the layout rises into its spot, also when
                // it was on show elsewhere, like one opened in theater.
                let arriving = !a.placed;
                if arriving {
                    a.presence.snap(0.);
                    a.placed = true
                }
                // Nothing to ease while the window cannot be seen: a window
                // coming back from the taskbar lands where it now goes.
                let unseen = arriving || a.presence.value(now) <= 0. || away >= 1.;
                // A held group is where the hand has it.
                let from = a.at.target();
                let far: f32 = (0..3).map(|i| (t.at[i][3] - from[i][3]).powi(2)).sum();
                if unseen {
                    a.at.snap(t.at)
                } else if t.held && far < HOP * HOP {
                    a.at.follow(t.at)
                } else {
                    a.at.set(now, t.at, QUICK, Ease::Out)
                }
                let bar = t.bar.map(|bar| Pose(bar).within(t.at));
                t.at = a.at.at(now);
                t.bar = bar.map(|bar| Pose(t.at).then(bar));
                a.base = l.room(t.at);
                a.last = Some(**t);
                // Its pill is still on the way down from the taskbar.
                if away > 1. {
                    flying.push(id);
                    self.flights.push((**t, away - 1.))
                }
            } else if w.minimized
                && let Some(t) = a.last
            {
                // Out of the layout, it leaves from where it stood.
                self.flights.push((t, (away - 1.).clamp(0., 1.)))
            }
            // A minimized window stays on show to collapse into its pill.
            let shown = tile.is_some() || floating.contains(&id) || w.minimized;
            let (duration, curve) = match (shown, a.born == now) {
                (true, true) => (RISE, Ease::Spring),
                (true, false) => (EXPAND, Ease::Spring),
                (false, _) => (COLLAPSE, Ease::Out),
            };
            a.presence.toggle(now, shown, duration, curve);
            let p = a.presence.value(now) * (1. - away.clamp(0., 1.));
            w.opacity = p.clamp(0., 1.);
            w.scale = 1. - (1. - COLLAPSED) * (1. - p);
            w.curve = 0.;
            w.order = crate::geom::ZOrder::Window;
            // Collapse into the pill, which sits just below the window.
            let drop = w.geometry.size.h as f32 * crate::geom::M / 2. + PILL_GAP;
            w.transform = Pose(a.base).translate_local(0., -drop * (1. - p), 0.)
        }
        tiles.retain(|t| !flying.contains(&t.id));
        self.tiles = tiles
    }
    /// Opacity of a window's pill, bar and handle.
    pub fn chrome(&self, id: Id, now: f32) -> f32 {
        self.actors.get(&id).map_or(1., |a| {
            Ease::Out.at((now - a.born - CHROME_DELAY) / CHROME_FADE)
        })
    }
}
