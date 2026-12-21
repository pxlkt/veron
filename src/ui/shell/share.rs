//! Showing windows to other apps, such as to a call in Discord. An app in
//! veron that asks for a window is offered veron's, on a panel above the
//! taskbar with each one's live picture. One that asks for a screen can have
//! the user's whole view, of which there is one, so they only say yes or no.
//! What is shown is told of on the now bar, with a button that stops it.
//!
//! services/sharing.py speaks to the apps, and src/share.rs has the pictures.
use super::{services::App, *};
use crate::share::Told;
use serde::{Deserialize, Serialize};
/// The picture of a window, and the card round it.
const PICTURE: [f32; 2] = [208., 130.];
const EDGE: f32 = 6.;
const LABEL: f32 = 30.;
const CARD: [f32; 2] = [PICTURE[0] + 2. * EDGE, PICTURE[1] + EDGE + LABEL];
const RADIUS: f32 = 14.;
const GAP: f32 = 8.;
const HEADER: f32 = 50.;
const PAD: f32 = 14.;
/// More windows than fit in this many columns and rows make for smaller cards.
const COLUMNS: usize = 4;
const ROWS: usize = 3;
/// The size of the panel that only asks.
const QUESTION: [f32; 2] = [420., 122.];
const TILT: f32 = 10.;
/// The pictures stand this far in front of the panel, in meters.
const FRONT: f32 = 0.004;

/// What an app can be shown.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum What {
    /// Everything, as the user sees it.
    View,
    Window(Id),
}
impl What {
    fn there(self, r: &Registry) -> bool {
        match self {
            Self::View => true,
            Self::Window(id) => r.windows.contains_key(&id),
        }
    }
    /// The app whose icon it has, if any, and what to call it.
    pub fn label(self, r: &Registry) -> (Option<String>, String) {
        let window = match self {
            Self::View => None,
            Self::Window(id) => r.windows.get(&id),
        };
        match window.map(name_of) {
            Some((app, title)) => (Some(app), title),
            None => (None, "Entire view".into()),
        }
    }
}
/// A window's app, and what to call it.
fn name_of(w: &crate::registry::Window) -> (String, String) {
    let (app, title) = chrome::label(w);
    let title = if title.is_empty() { &app } else { &title }.to_string();
    (app, title)
}
/// An app wants to be shown something.
#[derive(Debug, Clone, Deserialize)]
pub struct Ask {
    pub id: u32,
    pid: u32,
    /// What it was shown before and may be again without asking.
    what: Option<What>,
    /// What it asks for: a screen, a window, or either.
    view: bool,
    windows: bool,
}
#[derive(Debug, Clone)]
pub struct Share {
    pub id: u32,
    pub what: What,
    /// The app that is shown it.
    pub to: String,
    /// The app has it.
    live: bool,
}
/// What the user is asked: who wants something, and what they may have.
#[derive(Default)]
struct Offer {
    to: String,
    view: bool,
    windows: bool,
}
#[derive(Default)]
pub struct State {
    /// Those still to be answered. The panel is for the first.
    asks: Vec<Ask>,
    /// The panel is for this one.
    offered: Option<u32>,
    /// What the panel shows, on its way out too.
    panel: Offer,
    /// Its panel is to be seen, if only on its way out.
    seen: bool,
    pub shares: Vec<Share>,
}
impl State {
    pub fn ask(&mut self, ask: Ask) {
        self.over(ask.id);
        self.asks.push(ask)
    }
    /// The app wants nothing more.
    pub fn over(&mut self, id: u32) {
        self.asks.retain(|a| a.id != id);
        self.shares.retain(|s| s.id != id)
    }
    /// Whether the window's picture is needed even where nobody sees it.
    pub fn wants(&self, id: Id) -> bool {
        self.seen && self.panel.windows || self.shares.iter().any(|s| s.what == What::Window(id))
    }
    /// What apps are shown right now.
    pub fn shown(&self) -> impl Iterator<Item = &Share> {
        self.shares.iter().filter(|s| s.live)
    }
}
/// The name an app goes by.
fn name(apps: &[App], id: &str) -> Option<String> {
    let app = apps.iter().find(|a| a.owns(id));
    app.map(|a| a.name.clone())
}
/// What to call the process that asks: the app of its window, or itself.
fn asker(r: &Registry, pid: u32) -> String {
    let apps = &r.desktop.shell.launcher.apps;
    let window = r.windows.values().find(|w| w.pid == Some(pid));
    let id = match window {
        Some(w) => chrome::label(w).0,
        None => std::fs::read_to_string(format!("/proc/{pid}/comm")).unwrap_or_default(),
    };
    let id = id.trim();
    let own = || (!id.is_empty()).then(|| id.to_string());
    name(apps, id).or_else(own).unwrap_or("an app".into())
}
/// Ask the user, take back what is left unanswered, and end what shows a
/// window that is gone.
pub fn update(r: &mut Registry) {
    let now = r.desktop.now;
    // What an app was shown before it is shown again.
    let again = (r.desktop.shell.share.asks.iter())
        .find_map(|a| Some((a.id, a.what.filter(|w| w.there(r))?)));
    if let Some((id, what)) = again {
        begin(r, id, what)
    }
    let gone: Vec<_> = (r.desktop.shell.share.shares.iter())
        .filter(|s| !s.what.there(r))
        .map(|s| s.id)
        .collect();
    let first = r.desktop.shell.share.asks.first().cloned();
    let offer = first.as_ref().map(|ask| Offer {
        to: asker(r, ask.pid),
        view: ask.view,
        windows: ask.windows || !ask.view,
    });
    let s = &mut r.desktop.shell;
    for id in gone {
        stop(s, id)
    }
    let first = first.map(|a| a.id);
    if s.share.offered.is_some() && s.share.offered == first && s.open != Some(Panel::Share) {
        // Put away without picking.
        let id = s.share.asks.remove(0).id;
        s.share.offered = None;
        s.send(Request::Unshared(id))
    } else if s.share.offered != first {
        s.share.offered = first;
        if let Some(offer) = offer {
            s.share.panel = offer;
            // The panel stands above the taskbar, in theater too.
            s.theater.menu |= s.theater.active();
            s.show(now, Some(Panel::Share));
            let d = &r.desktop;
            let at = (d.shell).anchor(d, taskbar::TOP, taskbar::DEPTH, TILT);
            r.desktop.cues.push((Cue::Open, 1, at))
        } else if s.open == Some(Panel::Share) {
            s.show(now, None)
        }
    }
    let s = &mut r.desktop.shell;
    s.share.seen = s.progress(now, Panel::Share) > 0.
}
fn begin(r: &mut Registry, id: u32, what: What) {
    let asks = &mut r.desktop.shell.share.asks;
    let Some(i) = asks.iter().position(|a| a.id == id) else {
        return;
    };
    let to = asks.remove(i).pid;
    let to = asker(r, to);
    r.desktop.shell.share.shares.push(Share {
        id,
        what,
        to,
        live: false,
    })
}
/// The user has picked this.
pub fn pick(r: &mut Registry, what: What) {
    if let Some(id) = r.desktop.shell.share.offered
        && what.there(r)
    {
        begin(r, id, what)
    }
}
/// The app is shown it no longer.
pub fn stop(s: &mut Shell, id: u32) {
    s.share.over(id);
    s.send(Request::Unshared(id))
}
/// What a stream says of itself.
pub fn told(r: &mut Registry, id: u32, size: [u32; 2], told: Told) {
    let s = &mut r.desktop.shell;
    let Some(share) = s.share.shares.iter_mut().find(|s| s.id == id) else {
        return;
    };
    match told {
        Told::Ready { node, serial } => {
            share.live = true;
            let what = share.what;
            s.send(Request::Shared {
                id,
                node,
                serial,
                size,
                what,
            })
        }
        Told::Ended => stop(s, id),
    }
}
/// The windows to pick from: theater's screen, then those in sight, then
/// those that are minimized.
fn offered(r: &Registry) -> Vec<Id> {
    let screen = r.desktop.shell.theater.screen;
    let mut ids: Vec<_> = (r.windows.iter())
        .map(|(&id, w)| (screen != Some(id), w.minimized, id))
        .collect();
    ids.sort();
    ids.into_iter().map(|v| v.2).collect()
}
/// How the cards stand on the panel.
struct Grid {
    columns: usize,
    /// How large everything on a card is.
    scale: f32,
    /// The panel's size, and where the cards begin.
    size: [f32; 2],
    left: f32,
}
impl Grid {
    fn of(count: usize) -> Self {
        let count = count.max(1);
        let mut columns = count.min(COLUMNS);
        // As many more to a row as it takes, all smaller.
        while columns >= COLUMNS && count.div_ceil(columns) > ROWS * columns / COLUMNS {
            columns += 1
        }
        let rows = count.div_ceil(columns);
        let across = |n: usize, card: f32| n as f32 * (card + GAP) - GAP;
        let scale = (across(COLUMNS, CARD[0]) / across(columns, CARD[0])).min(1.);
        let width = across(columns, CARD[0]) * scale;
        // A single window still leaves room for the title.
        let room = width.max(across(2, CARD[0]));
        Self {
            columns,
            scale,
            size: [
                room + 2. * PAD,
                HEADER + across(rows, CARD[1]) * scale + PAD,
            ],
            left: PAD + (room - width) / 2.,
        }
    }
    fn card(&self, i: usize) -> Rect {
        let at = |n: usize, card: f32| n as f32 * (card + GAP) * self.scale;
        [
            self.left + at(i % self.columns, CARD[0]),
            HEADER + at(i / self.columns, CARD[1]),
            CARD[0] * self.scale,
            CARD[1] * self.scale,
        ]
    }
    fn pose(&self, d: &Desktop) -> Matrix {
        d.shell.above(d, Panel::Share, self.size[1], TILT)
    }
}
/// Whether the app may have the whole view. There is nothing to pick.
fn draw_question(d: &Desktop, a: f32) -> Spec {
    let [w, h] = QUESTION;
    let mut c = Canvas::new(w, h);
    c.fill([0., 0., w, h], 22., GLASS);
    c.glyph(Glyph::View, [PAD + 4., 14., 36., 36.], 30., Ink::Bright);
    let text = format!("Share your entire view with {}?", d.shell.share.panel.to);
    let line = [PAD + 52., 14., w - 2. * PAD - 56., 36.];
    c.line(line, text, 15., Ink::Bright);
    let (y, wide) = (h - PAD - 38., (w - 2. * PAD - GAP) / 2.);
    c.button([PAD, y, wide, 38.], "Cancel", Btn::Decline);
    let share = [PAD + wide + GAP, y, wide, 38.];
    c.primary(share, "Share", Btn::Pick(What::View));
    let pose = d.shell.above(d, Panel::Share, h, TILT);
    c.finish(Panel::Share.key(), pose, a)
}
pub fn draw(r: &Registry, a: f32) -> Spec {
    let d = &r.desktop;
    let offer = &d.shell.share.panel;
    if !offer.windows {
        return draw_question(d, a);
    }
    let all = offered(r);
    let grid = Grid::of(all.len());
    let [w, h] = grid.size;
    let mut c = Canvas::new(w, h);
    c.fill([0., 0., w, h], 22., GLASS);
    let title = format!("Share a window with {}", offer.to);
    c.glyph(Glyph::Screen, [PAD + 2., 9., 32., 32.], 24., Ink::Bright);
    let view = if offer.view { 104. } else { 0. };
    c.line(
        [PAD + 42., 8., w - 172. - view, 34.],
        title,
        15.,
        Ink::Bright,
    );
    c.button([w - PAD - 76., 9., 76., 32.], "Cancel", Btn::Decline);
    if offer.view {
        let r = [w - PAD - 76. - view, 9., view - GAP, 32.];
        c.button(r, "Entire view", Btn::Pick(What::View))
    }
    if all.is_empty() {
        c.text(grid.card(0), "No windows are open", 13.)
    }
    for (i, id) in all.into_iter().enumerate() {
        let k = grid.scale;
        let [x, y, w, h] = grid.card(i);
        c.fill([x, y, w, h], RADIUS * k, HI);
        c.hit([x, y, w, h], RADIUS * k, Btn::Pick(What::Window(id)));
        let (app, title) = name_of(&r.windows[&id]);
        // Until there is a picture.
        let [px, py, pw, ph] = picture([x, y, w, h], k);
        let line = y + h - (LABEL + 1.) * k;
        let small = [x + 9. * k, line + 6. * k, 18. * k, 18. * k];
        let icon = 44. * k;
        let middle = [px + (pw - icon) / 2., py + (ph - icon) / 2., icon, icon];
        c.icon(middle, &app, 1.);
        c.icon(small, &app, 1.);
        let text = [x + 33. * k, line, w - 42. * k, 30. * k];
        c.line(text, title, 12. * k.max(0.8), Ink::Bright)
    }
    c.finish(Panel::Share.key(), grid.pose(d), a)
}
/// Where on a card the window's picture goes.
fn picture([x, y, ..]: Rect, scale: f32) -> Rect {
    let edge = EDGE * scale;
    [x + edge, y + edge, PICTURE[0] * scale, PICTURE[1] * scale]
}
/// The windows' live pictures on their cards.
pub fn previews(r: &Registry) -> Vec<(Id, Placement, f32)> {
    let d = &r.desktop;
    let a = d.shell.progress(d.now, Panel::Share);
    if a <= 0. || !d.shell.share.panel.windows {
        return vec![];
    }
    let all = offered(r);
    let grid = Grid::of(all.len());
    let pose = grid.pose(d);
    (all.into_iter().enumerate())
        .map(|(i, id)| {
            let w = &r.windows[&id];
            let [x, y, width, height] = picture(grid.card(i), grid.scale);
            let of = |v: i32| v.max(1) as f32;
            let (gw, gh) = (of(w.geometry.size.w), of(w.geometry.size.h));
            let (bw, bh) = (of(w.bounds.size.w), of(w.bounds.size.h));
            // The window fits the card. Its shadow may reach past it.
            let fit = (width / gw).min(height / gh);
            let off = w.bounds.loc - w.geometry.loc;
            let middle = [
                x + width / 2. + (off.x as f32 + (bw - gw) / 2.) * fit,
                y + height / 2. + (off.y as f32 + (bh - gh) / 2.) * fit,
            ];
            let at = Pose(place(pose, grid.size, middle)).translate_local(0., 0., FRONT);
            let size = [bw, bh].map(|v| v * fit * UNIT);
            (id, Placement::flat(at, size), a.clamp(0., 1.))
        })
        .collect()
}
#[cfg(test)]
mod tests {
    use super::*;
    fn ask(id: u32) -> Ask {
        serde_json::from_value(
            serde_json::json!({"id": id, "pid": 0, "what": null, "view": false, "windows": true}),
        )
        .unwrap()
    }
    #[test]
    fn many_windows_fit_on_smaller_cards() {
        for count in 1..60 {
            let grid = Grid::of(count);
            let [w, h] = grid.size;
            assert!(
                w <= 4. * (CARD[0] + GAP) + 2. * PAD && h < 640.,
                "{count}: {w} {h}"
            );
            for i in 0..count {
                let [x, y, cw, ch] = grid.card(i);
                assert!(x >= PAD - 0.01 && y >= HEADER && x + cw < w && y + ch < h)
            }
        }
        assert_eq!((Grid::of(12).scale, Grid::of(12).columns), (1., 4));
        assert!(Grid::of(13).scale < 1.);
    }
    #[test]
    fn the_panel_asks_for_one_app_at_a_time() {
        let mut r = Registry::default();
        let s = |r: &Registry| (r.desktop.shell.open, r.desktop.shell.share.asks.len());
        r.desktop.shell.share.ask(ask(1));
        r.desktop.shell.share.ask(ask(2));
        update(&mut r);
        assert_eq!(s(&r), (Some(Panel::Share), 2));
        // Cancel answers the first, and the panel is for the second.
        click(&mut r, Btn::Decline);
        update(&mut r);
        update(&mut r);
        assert_eq!(s(&r), (Some(Panel::Share), 1));
        // An app that gives up takes the panel along.
        r.desktop.shell.share.over(2);
        update(&mut r);
        assert_eq!(s(&r), (None, 0));
        // Another panel in its place is an answer, too.
        r.desktop.shell.share.ask(ask(3));
        update(&mut r);
        click(&mut r, Btn::Open(Panel::Launcher));
        update(&mut r);
        assert_eq!(s(&r), (Some(Panel::Launcher), 0))
    }
    #[test]
    fn an_app_that_wants_a_screen_is_only_let_or_not() {
        let mut r = Registry::default();
        let picks = |r: &Registry| -> Vec<What> {
            let regions = draw(r, 1.).regions.into_iter();
            let action = regions.filter_map(|g| match g.action {
                Action::Shell(Btn::Pick(what)) => Some(what),
                _ => None,
            });
            action.collect()
        };
        for (view, windows, offered) in [
            (false, true, vec![]),
            (true, true, vec![What::View]),
            (true, false, vec![What::View]),
        ] {
            r.desktop.shell.share.ask(Ask {
                view,
                windows,
                ..ask(1)
            });
            update(&mut r);
            assert_eq!(picks(&r), offered);
            assert_eq!(draw(&r, 1.).size[1] < 0.2, !windows);
            click(&mut r, Btn::Decline);
            update(&mut r);
            assert!(r.desktop.shell.share.shares.is_empty())
        }
        r.desktop.shell.share.ask(Ask {
            view: true,
            windows: false,
            ..ask(1)
        });
        update(&mut r);
        click(&mut r, Btn::Pick(What::View));
        assert_eq!(r.desktop.shell.share.shares[0].what, What::View);
        // It stays the same panel until it is gone.
        update(&mut r);
        assert_eq!(picks(&r), [What::View])
    }
    #[test]
    fn in_theater_the_taskbar_comes_with_it() {
        let mut r = Registry::default();
        r.desktop.shell.theater.begin(0., 1);
        assert!(r.desktop.shell.theater.watching());
        r.desktop.shell.share.ask(ask(1));
        update(&mut r);
        assert!(!r.desktop.shell.theater.watching())
    }
}
