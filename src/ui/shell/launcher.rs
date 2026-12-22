//! Two tabs: a grid of every installed app, with search, and Steam's games
//! (`games`). No background: the surroundings dim instead. The grid's pages
//! stack top to bottom and slide up and down under the stick or a
//! trigger-drag; the page dots along the right side follow. The games scroll
//! under both.
use super::*;
const COLUMNS: usize = 5;
const PER_PAGE: usize = 20;
const ROWS: usize = PER_PAGE / COLUMNS;
/// The grid's width, and a margin either side of it that holds the page
/// dots on the right.
const GRID_WIDTH: f32 = COLUMNS as f32 * CELL[0];
pub const SIDE: f32 = 24.;
pub const WIDTH: f32 = GRID_WIDTH + 2. * SIDE;
/// A page of the grid is this tall, and pages slide by it.
const PAGE: f32 = ROWS as f32 * CELL[1];
/// The bottom of the grid, where the search keys start.
pub const GRID: f32 = TOP + PAGE + 8.;
/// Icons arrive one after another.
const STAGGER: f32 = 0.018;
const ARRIVE: f32 = 0.4;
const TILT: f32 = 8.;
/// Each app's cell, and the icon at its top.
const CELL: [f32; 2] = [110., 86.];
const CELL_HEIGHT: f32 = 77.;
const CELL_RADIUS: f32 = 16.;
const TOP: f32 = 52.;
pub const ICON: f32 = 50.;
/// The page dots: their size and spacing, in a column down the right side.
const DOT: f32 = 6.;
const DOT_PITCH: f32 = 13.;
/// A trigger-drag becomes a swipe once the laser has moved `ui::DRAG`,
/// and turns the page once it has gone this far of the page's height.
const SWIPE_TURN: f32 = 0.2;
/// Dragging past the first or last page gives way by this much at most.
const OVERDRAG: f32 = 0.25;
/// A page turn slides over this long.
const SLIDE: f32 = 0.38;
/// The stick turns a page past this deflection, and another each `REPEAT`
/// while it is held, and from rest below `REST`.
const FLICK: f32 = 0.7;
const REST: f32 = 0.3;
const REPEAT: f32 = 0.45;
#[derive(Default, Debug, Clone, Copy, PartialEq, Eq)]
#[cfg_attr(test, derive(serde::Serialize))]
pub enum Tab {
    #[default]
    Apps,
    Games,
}
#[derive(Default)]
pub struct State {
    pub tab: Tab,
    pub games: games::State,
    pub apps: Vec<services::App>,
    page: usize,
    /// The page position on show, in pages. It eases to `page`, and
    /// follows the hand directly while a swipe is held.
    slide: Tween,
    swipe: Option<Swipe>,
    /// When the stick turns the next page, while it is held.
    next: Option<f32>,
    pub query: String,
    /// The search field is focused and shows its own keys.
    pub search: bool,
}
/// A trigger held down on the grid.
#[derive(Clone, Copy)]
struct Swipe {
    hand: usize,
    /// The laser when it went down, how far along it met the launcher, and
    /// where, in mockup pixels down the launcher, and how far the games were
    /// scrolled.
    ray: Matrix,
    distance: f32,
    from: f32,
    scrolled: f32,
    /// What it went down on; a press that never moves clicks it.
    target: Option<Btn>,
    moved: bool,
}
impl State {
    fn matches(&self) -> Vec<(usize, &services::App)> {
        let query = self.query.to_lowercase();
        self.apps
            .iter()
            .enumerate()
            .filter(|(_, app)| app.name.to_lowercase().contains(&query))
            .collect()
    }
    /// The apps on page `n`, each with its index in the catalog.
    fn on(&self, n: usize) -> impl Iterator<Item = (usize, &services::App)> {
        (self.matches().into_iter())
            .skip(n * PER_PAGE)
            .take(PER_PAGE)
    }
    fn height(&self) -> f32 {
        if self.search {
            GRID + keyboard::SEARCH_HEIGHT
        } else {
            GRID
        }
    }
    fn pages(&self) -> usize {
        self.matches().len().div_ceil(PER_PAGE).max(1)
    }
    /// Slide to page `n`, kept within the pages there are.
    pub fn show(&mut self, now: f32, n: i32) {
        self.page = n.clamp(0, self.pages() as i32 - 1) as usize;
        self.slide.set(now, self.page as f32, SLIDE, Ease::Out)
    }
    pub fn turn(&mut self, now: f32, delta: i32) {
        self.show(now, self.page as i32 + delta)
    }
    pub fn reset(&mut self) {
        self.query.clear();
        self.page = 0;
        self.slide.snap(0.);
        self.swipe = None
    }
    pub fn turn_to(&mut self, tab: Tab) {
        self.tab = tab;
        self.search = false
    }
    pub fn edit(&mut self, key: Btn) {
        match key {
            Btn::Code(keyboard::BACKSPACE) => {
                self.query.pop();
            }
            Btn::Code(keyboard::SPACE) => self.query.push(' '),
            Btn::Key(ch) => self.query.push(ch),
            _ => {}
        }
        // New results start from their first page.
        self.page = 0;
        self.slide.snap(0.)
    }
    /// The page the stick asks for: down for the next, up for the previous.
    pub fn stick(&mut self, now: f32, y: f32) {
        if y.abs() < REST {
            self.next = None
        } else if y.abs() > FLICK && self.next.is_none_or(|at| now >= at) {
            self.next = Some(now + REPEAT);
            self.turn(now, y.signum() as i32)
        }
    }
    #[cfg(test)]
    pub fn page(&self) -> usize {
        self.page
    }
    /// The page position on show, between pages while they slide.
    #[cfg(test)]
    pub fn position(&self, now: f32) -> f32 {
        self.slide.value(now)
    }
    /// Whether the page is at rest where its icons can be picked.
    fn still(&self, now: f32) -> bool {
        self.swipe.is_none_or(|s| !s.moved)
            && (self.slide.value(now) - self.page as f32).abs() < 0.01
    }
}
/// The top left corner of the `i`th cell on a page.
fn cell(i: usize) -> [f32; 2] {
    [
        SIDE + (i % COLUMNS) as f32 * CELL[0],
        TOP + (i / COLUMNS) as f32 * CELL[1],
    ]
}
/// Where icons show: the grid's band, which the pages slide through.
const BAND: [f32; 4] = [0., TOP - 8., WIDTH, PAGE + 16.];
fn pose(d: &Desktop) -> Matrix {
    let height = d.shell.launcher.height();
    d.shell.above(d, Panel::Launcher, height, TILT)
}
/// Where page `n` sits down the launcher as the pages slide.
fn shift(state: &State, now: f32, n: usize) -> f32 {
    (n as f32 - state.slide.value(now)) * PAGE
}
/// Where an app's icon sits, if its page is on show.
pub fn home(d: &Desktop, app: usize) -> Option<Matrix> {
    let state = &d.shell.launcher;
    if state.tab != Tab::Apps {
        return None;
    }
    let at = state
        .matches()
        .iter()
        .position(|(index, _)| *index == app)?;
    let (n, i) = (at / PER_PAGE, at % PER_PAGE);
    let [x, y] = cell(i);
    let y = y + shift(state, d.now, n);
    if !(TOP - CELL[1]..TOP + PAGE).contains(&y) {
        return None;
    }
    let center = [x + CELL[0] / 2., y + ICON / 2.];
    Some(place(pose(d), [WIDTH, state.height()], center))
}
/// A trigger pressed on the launcher: on an app or a game, or around them.
/// Starts a swipe, which clicks what it is on if it never moves.
pub fn press(d: &mut Desktop, hand: usize, ray: Matrix, target: Option<Btn>) -> bool {
    let state = &d.shell.launcher;
    let pose = pose(d);
    let Some([_, y]) = point(pose, [WIDTH, state.height()], ray) else {
        return false;
    };
    let Some((distance, _)) = Pose(ray).ray_plane(pose) else {
        return false;
    };
    if y > GRID {
        return false;
    }
    d.shell.launcher.swipe = Some(Swipe {
        hand,
        ray,
        distance,
        from: y,
        scrolled: d.shell.launcher.games.scrolled(d.now),
        target,
        moved: false,
    });
    true
}
/// A held swipe follows its laser, then settles on a page or clicks.
/// Returns whether one is held, which takes the pointer from the rest.
pub fn swipe(r: &mut Registry, sample: &Sample) -> bool {
    let d = &mut r.desktop;
    let now = d.now;
    let Some(mut swipe) = d.shell.launcher.swipe else {
        return false;
    };
    let size = [WIDTH, d.shell.launcher.height()];
    let ray = sample.poses[swipe.hand];
    let y = ray.and_then(|ray| point(pose(d), size, ray));
    let state = &mut d.shell.launcher;
    // The pages follow the laser one to one.
    let dy = y.map_or(0., |[_, y]| y - swipe.from);
    swipe.moved |=
        ray.is_some_and(|ray| crate::ui::moved(swipe.ray, ray, swipe.distance) >= crate::ui::DRAG);
    let last = (state.pages() - 1) as f32;
    let dragged = state.page as f32 - dy / PAGE;
    let games = state.tab == Tab::Games;
    if swipe.moved && games {
        state.games.scroll_to(swipe.scrolled - dy)
    } else if swipe.moved {
        state.slide.snap(dragged.clamp(-OVERDRAG, last + OVERDRAG))
    }
    if sample.buttons[0] {
        state.swipe = Some(swipe);
        return true;
    }
    state.swipe = None;
    if swipe.moved && games {
        // The games stay where they were let go.
    } else if swipe.moved {
        let turn = if dy.abs() > PAGE * SWIPE_TURN {
            -dy.signum() as i32
        } else {
            0
        };
        state.turn(now, turn)
    } else if let Some(b) = swipe.target {
        click(r, b)
    }
    true
}
pub fn draw(d: &Desktop, a: f32) -> Spec {
    let s = &d.shell;
    let state = &s.launcher;
    let height = state.height();
    let mut c = Canvas::new(WIDTH, height);
    let tabs = [SIDE, 0., 140., 36.];
    c.fill(tabs, BUTTON_RADIUS, GLASS);
    for (i, (tab, label)) in [(Tab::Apps, "Apps"), (Tab::Games, "Games")]
        .into_iter()
        .enumerate()
    {
        let r = [SIDE + 4. + i as f32 * 67., 4., 65., 28.];
        if state.tab == tab {
            c.fill(r, 9., [1., 1., 1., 0.16])
        }
        c.text(r, label, 13.);
        c.hit(r, 9., Btn::Launcher(tab))
    }
    // To join friends there need not be anything on yet.
    let [x, w] = [SIDE + GRID_WIDTH - 148., 148.];
    let together = [x, 0., w, 36.];
    c.fill(together, BUTTON_RADIUS, GLASS);
    c.glyph(Glyph::Group, [x + 12., 0., 20., 36.], 20., Ink::Bright);
    c.line(
        [x + 40., 0., w - 44., 36.],
        "Watch together",
        13.,
        Ink::Bright,
    );
    c.hit(together, BUTTON_RADIUS, Btn::Open(Panel::Lobby));
    if state.tab == Tab::Games {
        games::draw(&mut c, &state.games, d.now);
        return c.finish(Panel::Launcher.key(), pose(d), a);
    }
    let search = [SIDE + 155., 0., 240., 36.];
    c.fill(search, BUTTON_RADIUS, if state.search { HI } else { GLASS });
    if state.query.is_empty() {
        c.glyph(Glyph::Search, [SIDE + 167., 0., 20., 36.], 20., Ink::Dim);
        c.line([SIDE + 193., 0., 185., 36.], "Search", 13., Ink::Dim)
    } else {
        c.line(
            [SIDE + 170., 0., 208., 36.],
            &*state.query,
            13.,
            Ink::Bright,
        )
    }
    c.hit(search, BUTTON_RADIUS, Btn::Search);
    let opened = s.motion(Panel::Launcher).elapsed(d.now);
    let still = state.still(d.now);
    // The pages in view: the one on show and, while sliding, its neighbour.
    let at = state.slide.value(d.now);
    c.clip(Some(BAND));
    for n in (at.floor().max(0.) as usize)..=(at.ceil().max(0.) as usize) {
        let dy = shift(state, d.now, n);
        for (i, (index, app)) in state.on(n).enumerate() {
            let t = Ease::Out.at((opened - i as f32 * STAGGER) / ARRIVE);
            let [x, top] = cell(i);
            let y = top + dy + 14. * (1. - t);
            if y <= BAND[1] - CELL[1] || y >= BAND[1] + BAND[3] {
                continue;
            }
            // An icon in the hand has left its place.
            if s.pins.lifted() != Some(&app.id) {
                let inset = (CELL[0] - ICON) / 2.;
                c.icon([x + inset, y, ICON, ICON], &app.icon, t as f64)
            }
            c.text([x + 4., y + 54., 102., 20.], &*app.name, 12.);
            if t > 0.3 && still {
                c.hit([x, y, CELL[0], CELL_HEIGHT], CELL_RADIUS, Btn::App(index))
            }
        }
    }
    c.clip(None);
    // Page dots down the right side. The bright one slides with the pages,
    // and each dot turns to its page.
    let pages = state.pages();
    let first = TOP + PAGE / 2. - (pages as f32 * DOT_PITCH - (DOT_PITCH - DOT)) / 2.;
    let dot = |page: f32| {
        [
            WIDTH - SIDE / 2. - DOT / 2.,
            first + page * DOT_PITCH,
            DOT,
            DOT,
        ]
    };
    for i in 0..pages {
        c.fill(dot(i as f32), DOT / 2., [1., 1., 1., 0.58]);
        let [x, y, ..] = dot(i as f32);
        let reach = DOT_PITCH / 2.;
        c.hit(
            [
                x + DOT / 2. - reach,
                y + DOT / 2. - reach,
                DOT_PITCH,
                DOT_PITCH,
            ],
            reach,
            Btn::Page(i as i32),
        )
    }
    let on = at.clamp(0., (pages - 1) as f32);
    c.fill(dot(on), DOT / 2., [1., 1., 1., 0.94]);
    if state.search {
        keyboard::search(&mut c, [SIDE, GRID])
    }
    // It fades back while an icon is carried, so the taskbar is clear.
    let clear = 1. - (1. - pins::FADE_BACK) * s.pins.holding.value(d.now);
    c.finish(Panel::Launcher.key(), pose(d), a * clear)
}
#[cfg(test)]
mod tests {
    use super::*;
    fn launcher(apps: usize) -> State {
        State {
            apps: (0..apps)
                .map(|i| services::App {
                    id: format!("{i}.desktop"),
                    name: format!("App {i}"),
                    ..Default::default()
                })
                .collect(),
            ..Default::default()
        }
    }
    #[test]
    fn the_stick_turns_pages_and_they_slide() {
        let mut s = launcher(45);
        assert_eq!(s.pages(), 3);
        s.stick(0., 0.9);
        s.stick(0.1, 1.);
        assert_eq!(s.page, 1);
        // Halfway through the slide the dots and pages are between pages.
        let mid = s.slide.value(0.1);
        assert!(mid > 0. && mid < 1.);
        assert_eq!(s.slide.value(1.), 1.);
        s.stick(1., 0.1);
        s.stick(1.1, 0.9);
        s.stick(1.2, 0.);
        s.stick(1.3, 0.9);
        assert_eq!(s.page, 2, "stays on the last page");
        s.stick(1.4, 0.);
        s.stick(1.5, -0.8);
        assert_eq!(s.page, 1);
        // Held, it goes on.
        s.stick(1.6, -0.8);
        assert_eq!(s.page, 1);
        s.stick(2., -0.8);
        assert_eq!(s.page, 0);
        // Search results start over on their first page.
        s.edit(Btn::Key('4'));
        assert_eq!((s.page, s.pages()), (0, 1));
    }
}
