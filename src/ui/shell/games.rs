//! The launcher's Games tab: Steam's games as on a console. The chosen one's
//! picture fills the top with Play under it, over a row of posters, those last
//! played first. Below, every game's banner stands under the categories the
//! user has in Steam. All of it scrolls. The companion starts games and has Steam sync their saves
//! (services/steam.py); what it says is shown here, or as a notice when this
//! is not in view. A game's window opens in theater, in game mode.
use super::{
    launcher::{GRID, SIDE, Tab, WIDTH},
    services::{Phase, Progress, Trouble},
    *,
};

/// Everything scrolls through here.
const VIEW: Rect = [0., 43., WIDTH, GRID - 43.];
/// The places of what is on top, before any scrolling.
const HERO: Rect = [SIDE, 46., WIDTH - 2. * SIDE, 150.];
/// The logo's place, in the hero's bottom left corner.
const LOGO: Rect = [SIDE + 20., 88., 200., 94.];
const BAR: f32 = 206.;
const PLAY: Rect = [SIDE, BAR, 112., 36.];
/// Each figure beside Play has this much of the width. Four fit.
const STAT: f32 = 104.;
/// The covers' row: its top, a cover's size, and the chosen one's.
const ROW: f32 = 255.;
const COVER: [f32; 2] = [62., 93.];
const CHOSEN: [f32; 2] = [76., 114.];
const PITCH: f32 = COVER[0] + 10.;
const GROWTH: f32 = CHOSEN[0] - COVER[0];
/// The row has the last played of the installed games, this many at most.
const SUGGESTED: usize = 12;
/// The categories: the first one's top, a title's height, and the banners
/// under it, in Steam's own shape and this far apart.
const LIST: f32 = 382.;
const TITLE: f32 = 28.;
const ACROSS: usize = 4;
const GAP: f32 = 10.;
const BANNER: [f32; 2] = {
    let w = (HERO[2] - (ACROSS - 1) as f32 * GAP) / ACROSS as f32;
    [w, w * 215. / 460.]
};
const BETWEEN: f32 = 12.;
/// A game that is not installed shows this much of its banner.
const AWAY: f64 = 0.42;
const REST_OF_THEM: &str = "Uncategorized";
/// How far along it is scrolled, on the right.
const THUMB: [f32; 2] = [4., 48.];
/// Room around the row for the ring on the chosen cover.
const EDGE: f32 = 3.;
const SLIDE: f32 = 0.3;
const SCROLL: f32 = 0.35;
/// The stick moves along past this deflection, again after this long while
/// it is held, and from rest below `REST`.
const FLICK: f32 = 0.7;
const REST: f32 = 0.3;
const REPEAT: f32 = 0.28;
/// Theater waits this long for a game's next window.
const NEXT: f32 = 1.5;
/// A game that has been asked to quit gets this long before the user is told
/// that it is still there.
const QUIT: f32 = 10.;
/// Notices about games are numbered from here, clear of the other ones.
const FIRST_ID: u64 = 1 << 41;

#[derive(Default)]
pub struct State {
    items: Vec<services::Game>,
    /// The categories, each with its games' places in `items`.
    shelves: Vec<(String, Vec<usize>)>,
    chosen: usize,
    /// The one chosen before, whose banner fades away as `turn` goes to 1.
    before: usize,
    turn: Tween,
    /// The row's position, in covers. It eases to `chosen` when that is one
    /// of them, and `lift` is then 1.
    slide: Tween,
    lift: Tween,
    /// When a held stick moves along next.
    next: Option<f32>,
    /// How far down it is scrolled, and the stick's push on that since the
    /// last frame.
    scroll: Tween,
    glide: crate::input::Glide,
    last: f32,
    /// How each game is doing.
    progress: BTreeMap<u32, Progress>,
    /// The game window last put on theater's screen, and when it closed if
    /// theater is still waiting for the game's next.
    screen: Option<Id>,
    gone: Option<f32>,
    /// The game asked to quit, and when.
    quitting: Option<(u32, f32)>,
}
impl State {
    /// Take a new list, with the same game still chosen.
    pub fn list(&mut self, items: Vec<services::Game>, categories: Vec<services::Category>) {
        let id = self.game().map(|g| g.id);
        self.items = items;
        let mut left: Vec<_> = (0..self.items.len()).collect();
        self.shelves.clear();
        for services::Category { name, games } in categories {
            let games: Vec<_> = games.iter().filter_map(|&id| self.find(id)).collect();
            left.retain(|i| !games.contains(i));
            if !games.is_empty() {
                self.shelves.push((name, games))
            }
        }
        if !left.is_empty() {
            let name = if self.shelves.is_empty() {
                "All games"
            } else {
                REST_OF_THEM
            };
            self.shelves.push((name.into(), left))
        }
        self.chosen = id.and_then(|id| self.find(id)).unwrap_or(0);
        self.before = self.chosen;
        let row = self.row();
        self.slide
            .snap(self.chosen.min(row.saturating_sub(1)) as f32);
        self.lift.snap(f32::from(u8::from(self.chosen < row)));
        self.scroll_to(self.scroll.target())
    }
    /// How many games the row has. They are the first ones.
    fn row(&self) -> usize {
        let installed = self.items.iter().take_while(|g| g.installed).count();
        installed.min(SUGGESTED)
    }
    pub fn find(&self, id: u32) -> Option<usize> {
        self.items.iter().position(|g| g.id == id)
    }
    fn game(&self) -> Option<&services::Game> {
        self.items.get(self.chosen)
    }
    fn progress(&self, id: u32) -> Progress {
        self.progress.get(&id).cloned().unwrap_or_default()
    }
    pub fn choose(&mut self, now: f32, i: usize) {
        if i >= self.items.len() || i == self.chosen {
            return;
        }
        self.before = self.chosen;
        self.chosen = i;
        self.turn.snap(0.);
        self.turn.set(now, 1., QUICK, Ease::Out);
        let listed = i < self.row();
        self.lift.toggle(now, listed, SLIDE, Ease::Out);
        if listed {
            self.slide.set(now, i as f32, SLIDE, Ease::Out)
        }
    }
    /// A press on a game: it is on top, and so is the view.
    pub fn pick(&mut self, now: f32, i: usize) {
        self.choose(now, i);
        self.scroll.set(now, 0., SCROLL, Ease::Out)
    }
    /// How far it is scrolled, in mockup pixels.
    pub fn scrolled(&self, now: f32) -> f32 {
        self.scroll.value(now)
    }
    pub fn scroll_to(&mut self, to: f32) {
        let most = (self.end() - VIEW[1] - VIEW[3]).max(0.);
        self.scroll.snap(to.clamp(0., most))
    }
    /// The categories, each with its top.
    fn shelves(&self) -> impl Iterator<Item = (f32, &str, &[usize])> {
        self.shelves.iter().scan(LIST, |y, (name, games)| {
            let top = *y;
            *y += shelf(games.len());
            Some((top, &**name, &**games))
        })
    }
    /// Where the last one ends.
    fn end(&self) -> f32 {
        let shelves = self.shelves.iter().map(|(_, games)| shelf(games.len()));
        LIST + shelves.sum::<f32>()
    }
    /// The stick: up and down scrolls, left and right goes along the row.
    pub fn stick(&mut self, now: f32, [x, y]: [f32; 2]) {
        let dt = (now - std::mem::replace(&mut self.last, now)).clamp(0., 0.1);
        if let Some(by) = self.glide.step(Some(0), y, dt) {
            self.scroll_to(self.scrolled(now) + by)
        }
        // Out of view the row stays as it is.
        let x = if self.scrolled(now) > ROW { 0. } else { x };
        if x.abs() < REST {
            self.next = None
        } else if x.abs() > FLICK && self.next.is_none_or(|at| now >= at) {
            self.next = Some(now + REPEAT);
            // From a game that is not in the row, back to where it was.
            let row = self.row();
            let to = if self.chosen < row {
                self.chosen as i32 + x.signum() as i32
            } else {
                self.slide.target() as i32
            };
            if (0..row as i32).contains(&to) {
                self.choose(now, to as usize)
            }
        }
    }
    /// A cover's place in the row, and how much of the chosen one it is.
    fn cover(&self, now: f32, i: usize) -> (Rect, f32) {
        let at = self.slide.value(now);
        let lift = self.lift.value(now);
        let left = |i: f32| i * PITCH + GROWTH * lift * (i - at).clamp(0., 1.);
        let room = HERO[2];
        let width = left(self.row() as f32) - (PITCH - COVER[0]);
        // The chosen one stays in the middle, short of the row's ends.
        let middle = at * PITCH + CHOSEN[0] / 2.;
        let scroll = (middle - room / 2.).clamp(0., (width - room).max(0.));
        let near = (1. - (i as f32 - at).abs()).max(0.) * lift;
        let [w, h] = [0, 1].map(|k| COVER[k] + (CHOSEN[k] - COVER[k]) * near);
        let y = ROW + (CHOSEN[1] - h) / 2.;
        ([SIDE + left(i as f32) - scroll, y, w, h], near)
    }
}
/// How much of the height a category with this many games takes.
fn shelf(games: usize) -> f32 {
    TITLE + games.div_ceil(ACROSS) as f32 * (BANNER[1] + GAP) - GAP + BETWEEN
}
/// Play the chosen game, or open it on the desktop if it is one of those. One
/// that is not here is installed in Steam.
pub fn play(s: &Shell) {
    let state = &s.launcher.games;
    if let Some(game) = state.game() {
        let trouble = state.progress(game.id).trouble;
        s.send(Request::Play {
            id: game.id,
            anyway: trouble == Trouble::Unsynced,
        })
    }
}
/// Launch an app that is one of Steam's games, in the Games tab, where its
/// progress shows. Returns whether it is one.
pub fn launch(s: &mut Shell, now: f32, app: &str) -> bool {
    let app = s.launcher.apps.iter().find(|a| a.id == app);
    let game = app.and_then(|a| a.game);
    let Some(i) = game.and_then(|id| s.launcher.games.find(id)) else {
        return false;
    };
    s.launcher.reset();
    s.launcher.turn_to(Tab::Games);
    s.launcher.games.pick(now, i);
    s.show(now, Some(Panel::Launcher));
    play(s);
    true
}
/// The companion's news of a game.
pub fn progress(s: &mut Shell, now: f32, progress: Progress) {
    let state = &mut s.launcher.games;
    state.progress.insert(progress.id, progress.clone());
    let seen = s.open == Some(Panel::Launcher) && s.launcher.tab == Tab::Games;
    if progress.trouble == Trouble::None || seen {
        return;
    }
    let notice = notice(s, progress.id, progress.note);
    s.notifications.push(notice, now, s.control.dnd)
}
fn notice(s: &Shell, id: u32, message: String) -> services::Notice {
    let game = s.launcher.games.items.iter().find(|g| g.id == id);
    services::Notice {
        id: FIRST_ID + id as u64,
        app: game.map(|g| g.name.clone()).unwrap_or_default(),
        icon: (s.launcher.apps.iter())
            .find(|a| a.game == Some(id))
            .map(|a| a.icon.clone())
            .unwrap_or_default(),
        message,
        ..Default::default()
    }
}
/// The game a window of this class belongs to. Proton, which every game that
/// opens in veron runs with, names its windows after the game.
pub fn owner(class: &str) -> Option<u32> {
    class.strip_prefix("steam_app_")?.parse().ok()
}
pub fn game_of(r: &Registry, id: Id) -> Option<u32> {
    owner(&chrome::label(r.windows.get(&id)?).0)
}
/// A game's windows are only ever on theater's screen, one at a time and in
/// game mode, whatever size or state they ask for. Out of theater they are
/// minimized.
pub fn show(r: &mut Registry, id: Id) {
    r.minimize(id, false);
    let state = &mut r.desktop.shell.launcher.games;
    (state.screen, state.gone, state.quitting) = (Some(id), None, None);
    let t = &r.desktop.shell.theater;
    if t.screen == Some(id) && t.active() {
        return r.command(Command::Focus(Some(id)));
    }
    theater::show(r, id);
    super::game::start(&mut r.desktop)
}
/// This window has traded places with the one on the screen. If it is a
/// game's, that game goes on in game mode.
pub fn seated(r: &mut Registry, id: Id) {
    if game_of(r, id).is_some() {
        let state = &mut r.desktop.shell.launcher.games;
        (state.screen, state.gone, state.quitting) = (Some(id), None, None);
        super::game::start(&mut r.desktop)
    }
}
/// A window has opened. A game's newest takes the screen: many open with a
/// small one before their own.
pub fn opened(r: &mut Registry, id: Id) {
    if game_of(r, id).is_some() {
        show(r, id)
    }
}
/// A window has closed. A game goes on in its next: many trade one window for
/// another as they start or change to borderless, and theater and the pad
/// wait a moment for it. Returns whether that is the game's business.
pub fn closed(r: &mut Registry, id: Id) -> bool {
    let (t, now) = (&r.desktop.shell.theater, r.desktop.now);
    let state = &mut r.desktop.shell.launcher.games;
    if state.screen != Some(id) || t.screen != Some(id) || !t.active() {
        return false;
    }
    state.gone = Some(now);
    let next = (r.windows.keys().rev().copied())
        .filter(|v| !r.windows[v].minimized)
        .find(|&v| game_of(r, v).is_some());
    if let Some(next) = next {
        show(r, next)
    }
    true
}
/// Empty the screen when a game's window is gone and no other has come.
pub fn update(r: &mut Registry) {
    let now = r.desktop.now;
    let gone = &mut r.desktop.shell.launcher.games.gone;
    if gone.is_some_and(|then| now - then > NEXT) {
        *gone = None;
        theater::emptied(r)
    }
    let state = &mut r.desktop.shell.launcher.games;
    if let Some((game, _)) = state.quitting.take_if(|(_, then)| now - *then > QUIT)
        && r.windows.keys().any(|&id| game_of(r, id) == Some(game))
    {
        let s = &mut r.desktop.shell;
        let notice = notice(s, game, "It didn’t close. It’s on your taskbar.".into());
        s.notifications.push(notice, now, s.control.dnd)
    }
}
/// The taskbar's icon for an app with these windows was pressed. A game
/// comes back on the screen, or turns to its next window there. Returns
/// whether they are a game's.
pub fn front(r: &mut Registry, ids: &[Id]) -> bool {
    let games: Vec<_> = (ids.iter().copied())
        .filter(|&id| game_of(r, id).is_some())
        .collect();
    let t = &r.desktop.shell.theater;
    let on = t.screen.filter(|_| t.active());
    let at = games.iter().position(|&id| Some(id) == on);
    let next = at.map_or(games.last(), |i| games.get((i + 1) % games.len()));
    match next {
        // Beside the screen, it trades places with what is on it.
        Some(&next) if on.is_some() && t.is_mini(next) => theater::swap(r, next),
        Some(&next) => show(r, next),
        None => {}
    }
    next.is_some()
}
/// The user leaves theater, which quits the game on the screen: its windows
/// are asked to close, as by their close buttons. One that stays, to ask
/// about saving or because it does not listen, is on the taskbar, and after
/// a while the user is told.
pub fn quit(r: &mut Registry) {
    let screen = r.desktop.shell.theater.screen;
    let Some(game) = screen.and_then(|id| game_of(r, id)) else {
        return;
    };
    r.desktop.shell.launcher.games.quitting = Some((game, r.desktop.now));
    let ids: Vec<_> = r.windows.keys().copied().collect();
    for id in ids {
        if game_of(r, id) == Some(game) {
            r.command(Command::Close(id))
        }
    }
}
/// Theater ends: put every game window away.
pub fn leave(r: &mut Registry) {
    r.desktop.shell.launcher.games.gone = None;
    let ids: Vec<_> = r.windows.keys().copied().collect();
    for id in ids {
        if game_of(r, id).is_some() {
            r.minimize(id, true)
        }
    }
}
/// What of `r` is in view, if any is.
fn seen([x, y, w, h]: Rect) -> Option<Rect> {
    let (top, bottom) = (y.max(VIEW[1]), (y + h).min(VIEW[1] + VIEW[3]));
    (bottom > top).then_some([x, top, w, bottom - top])
}
pub fn draw(c: &mut Canvas, state: &State, now: f32) {
    let Some(game) = state.game() else {
        c.label(
            [SIDE, 46., WIDTH - 2. * SIDE, GRID - 46.],
            "No Steam games",
            14.,
            Ink::Dim,
        );
        return;
    };
    let scrolled = state.scrolled(now);
    let down = |[x, y, w, h]: Rect| [x, y - scrolled, w, h];
    c.clip(Some(VIEW));
    if seen(down([SIDE, HERO[1], HERO[2], LIST - HERO[1]])).is_some() {
        top(c, state, game, now, &down)
    }
    c.clip(Some(VIEW));
    for (y, name, games) in state.shelves() {
        if seen(down([SIDE, y, HERO[2], shelf(games.len())])).is_none() {
            continue;
        }
        c.line(down([SIDE, y, HERO[2], TITLE - 6.]), name, 13., Ink::Bright);
        for (k, &i) in games.iter().enumerate() {
            let [w, h] = BANNER;
            let r = down([
                SIDE + (k % ACROSS) as f32 * (w + GAP),
                y + TITLE + (k / ACROSS) as f32 * (h + GAP),
                w,
                h,
            ]);
            if let Some(shown) = seen(r) {
                banner(c, r, &state.items[i]);
                c.hit(shown, 8., Btn::Game(i))
            }
        }
    }
    c.clip(None);
    let most = state.end() - VIEW[1] - VIEW[3];
    if most > 0. {
        let [w, h] = THUMB;
        let y = VIEW[1] + 3. + (VIEW[3] - 3. - h) * (scrolled / most).clamp(0., 1.);
        c.fill(
            [WIDTH - (SIDE + w) / 2., y, w, h],
            w / 2.,
            [1., 1., 1., 0.58],
        )
    }
}
/// A game as Steam's library has it in a row: its banner, or its logo on a
/// larger picture, or just its name.
fn banner(c: &mut Canvas, r: Rect, game: &services::Game) {
    let alpha = if game.installed { 1. } else { AWAY };
    c.fill(r, 8., GLASS);
    if c.art(r, 8., &game.banner, alpha) {
        return;
    }
    let [x, y, w, h] = r;
    c.cover(r, 8., &game.hero, [w * 1.5, h * 1.5], alpha);
    let within = [x + w * 0.14, y + h * 0.16, w * 0.72, h * 0.68];
    if !c.emblem(within, &game.logo, alpha) {
        let ink = if game.installed {
            Ink::Bright
        } else {
            Ink::Dim
        };
        c.label([x + 6., y, w - 12., h], &*game.name, 11., ink)
    }
}
/// The chosen game and the row of posters, moved by `down`.
fn top(
    c: &mut Canvas,
    state: &State,
    game: &services::Game,
    now: f32,
    down: &impl Fn(Rect) -> Rect,
) {
    // The picture of the one before stays beneath while the new one comes in.
    let hero = down(HERO);
    c.fill(hero, 16., GLASS);
    let turn = state.turn.value(now) as f64;
    let turn = if state.before == state.chosen {
        1.
    } else {
        turn
    };
    if let Some(before) = state.items.get(state.before).filter(|_| turn < 1.) {
        c.art(hero, 16., &before.hero, 1.);
    }
    c.art(hero, 16., &game.hero, turn);
    let logo = down(LOGO);
    if !c.logo(logo, &game.logo, turn) {
        let [x, y, w, h] = logo;
        c.line([x, y + h - 40., w * 2., 40.], &*game.name, 26., Ink::Bright)
    }
    let progress = state.progress(game.id);
    let label = match progress.phase {
        Phase::Idle if !game.installed => "Install",
        Phase::Idle if progress.trouble == Trouble::Unsynced => "Play anyway",
        Phase::Idle if game.outside => "Open",
        Phase::Idle => "Play",
        Phase::Syncing => "Syncing…",
        Phase::Starting if !game.installed => "Opening…",
        Phase::Starting => "Starting…",
        Phase::Running => "Playing",
        Phase::Saving => "Saving…",
    };
    let play = down(PLAY);
    if progress.phase == Phase::Idle {
        c.fill(play, BUTTON_RADIUS, WHITE);
        c.label(play, label, 13., Ink::Dark);
        if let Some(shown) = seen(play) {
            c.hit(shown, BUTTON_RADIUS, Btn::Play)
        }
    } else {
        c.fill(play, BUTTON_RADIUS, HI);
        c.label(play, label, 13., Ink::Dim)
    }
    let left = PLAY[0] + PLAY[2] + 20.;
    if progress.note.is_empty() {
        for (i, (label, value)) in game.stats.iter().enumerate() {
            let x = left + i as f32 * STAT;
            c.line(down([x, BAR, STAT - 8., 16.]), &**label, 11., Ink::Dim);
            c.line(
                down([x, BAR + 16., STAT - 8., 20.]),
                &**value,
                14.,
                Ink::Bright,
            )
        }
    } else {
        let width = WIDTH - SIDE - left;
        c.line(
            down([left, BAR, width, 36.]),
            &*progress.note,
            13.,
            Ink::Bright,
        )
    }
    let band = [
        SIDE - EDGE,
        ROW - EDGE,
        HERO[2] + 2. * EDGE,
        CHOSEN[1] + 2. * EDGE,
    ];
    let Some(band) = seen(down(band)) else { return };
    c.clip(Some(band));
    for (i, game) in state.items[..state.row()].iter().enumerate() {
        let (r, near) = state.cover(now, i);
        let r = down(r);
        let [x, y, w, h] = r;
        // What of it is in view.
        let (from, to) = (x.max(SIDE), (x + w).min(SIDE + HERO[2]));
        if to <= from {
            continue;
        }
        c.fill(r, 8., HI);
        if !c.cover(r, 8., &game.poster, CHOSEN, 1.) {
            c.label([x + 4., y, w - 8., h], &*game.name, 11., Ink::Dim)
        }
        if near > 0. {
            c.outline(r, 8., 2., [1., 1., 1., near as f64])
        }
        if let Some(shown) = seen([from, y, to - from, h]) {
            c.hit(shown, 8., Btn::Game(i))
        }
    }
}
#[cfg(test)]
impl State {
    pub fn chosen(&self) -> usize {
        self.chosen
    }
    pub fn id(&self, i: usize) -> u32 {
        self.items[i].id
    }
}
/// The games in the file `VERON_GAMES` names, one `games` event of the
/// companion's, with their pictures loaded; or else stand-ins without any.
#[cfg(test)]
pub fn sample() -> (Vec<services::Game>, Vec<services::Category>) {
    let Ok(path) = std::env::var("VERON_GAMES") else {
        return (stand_ins(11), vec![]);
    };
    let event = serde_json::from_slice(&std::fs::read(path).unwrap()).unwrap();
    let services::Message::Games { items, categories } = event else {
        panic!("not a games event")
    };
    for game in &items {
        for (path, [.., w, h]) in [
            (&game.hero, HERO),
            (&game.logo, LOGO),
            (&game.poster, [0., 0., CHOSEN[0], CHOSEN[1]]),
            (&game.banner, [0., 0., BANNER[0], BANNER[1]]),
            (&game.logo, [0., 0., BANNER[0] * 0.72, BANNER[1] * 0.68]),
            (&game.hero, [0., 0., BANNER[0] * 1.5, BANNER[1] * 1.5]),
        ] {
            if !path.is_empty() {
                crate::icons::wait(path, art_size([w, h]))
            }
        }
    }
    (items, categories)
}
/// Games without pictures. Every third one is Steam's to open.
#[cfg(test)]
pub fn stand_ins(count: u32) -> Vec<services::Game> {
    (0..count)
        .map(|id| services::Game {
            id,
            name: format!("Game {id}"),
            installed: true,
            outside: id % 3 == 2,
            stats: vec![("Last played".into(), "Today".into())],
            ..Default::default()
        })
        .collect()
}
#[cfg(test)]
mod tests {
    use super::*;
    fn shell() -> Shell {
        let mut s = Shell::default();
        s.launcher.games.list(stand_ins(11), vec![]);
        s
    }
    fn news(id: u32, phase: Phase, trouble: Trouble) -> Progress {
        Progress {
            id,
            phase,
            trouble,
            note: "Something".into(),
        }
    }
    #[test]
    fn the_stick_moves_along_the_row_and_the_choice_stays_with_its_game() {
        let mut s = shell();
        let state = &mut s.launcher.games;
        state.stick(0., [-1., 0.]);
        assert_eq!(state.chosen, 0, "stays at the first");
        state.stick(0.1, [0., 0.]);
        state.stick(0.2, [1., 0.]);
        state.stick(0.3, [1., 0.]);
        assert_eq!(state.chosen, 1);
        state.stick(0.5, [1., 0.]);
        assert_eq!(state.chosen, 2, "goes on while held");
        let mut later = stand_ins(11);
        later.rotate_left(1);
        state.list(later, vec![]);
        assert_eq!((state.chosen, state.items[1].id), (1, 2));
    }
    #[test]
    fn the_chosen_cover_is_whole_and_covers_never_meet() {
        let mut state = shell().launcher.games;
        for i in 0..11 {
            state.choose(i as f32, i);
            for now in [i as f32 + 0.05, i as f32 + 0.9] {
                let row: Vec<_> = (0..11).map(|i| state.cover(now, i).0).collect();
                for pair in row.windows(2) {
                    let gap = pair[1][0] - pair[0][0] - pair[0][2];
                    assert!((gap - 10.).abs() < 0.01, "{gap}");
                }
                if now > i as f32 + 0.5 {
                    let [x, _, w, _] = row[i];
                    assert_eq!(w, CHOSEN[0]);
                    assert!(x >= SIDE - 0.01 && x + w <= WIDTH - SIDE + 0.01, "{i}: {x}");
                }
            }
        }
    }
    /// Eleven installed games and nine that are not, some in categories.
    fn library() -> State {
        let mut items = stand_ins(20);
        for game in &mut items[11..] {
            game.installed = false
        }
        let category = |name: &str, games: &[u32]| services::Category {
            name: name.into(),
            games: games.to_vec(),
        };
        let mut state = State::default();
        let categories = vec![
            category("Next", &[2, 15, 99]),
            category("Gone", &[99]),
            category("Done", &[0, 1, 2, 3, 12]),
        ];
        state.list(items, categories);
        state
    }
    #[test]
    fn every_game_is_under_its_categories_or_in_the_rest() {
        let state = library();
        let shelves: Vec<_> = state.shelves().collect();
        let names: Vec<_> = shelves.iter().map(|s| s.1).collect();
        assert_eq!(names, ["Next", "Done", REST_OF_THEM]);
        assert_eq!(shelves[0].2, [2, 15]);
        assert_eq!(shelves[2].2.len(), 20 - 6);
        // One below the other: five games take two rows, two take one.
        let tall = |i: usize| shelves[i + 1].0 - shelves[i].0;
        assert!((tall(1) - tall(0) - BANNER[1] - GAP).abs() < 1e-3);
        assert_eq!(state.row(), 11);
    }
    #[test]
    fn the_stick_scrolls_down_to_the_end_and_a_banner_comes_out_on_top() {
        let mut state = library();
        let push = |state: &mut State, from: usize, y: f32| {
            for i in from..from + 360 {
                state.stick(i as f32 / 90., [0., y])
            }
            state.scrolled((from + 360) as f32 / 90.)
        };
        let end = push(&mut state, 0, 1.);
        assert!((state.end() - end - VIEW[1] - VIEW[3]).abs() < 1e-3);
        // Along the row nothing goes while it is out of view.
        state.stick(4., [1., 0.]);
        assert_eq!(state.chosen, 0);
        // The last game, which is not installed and so not in the row.
        state.pick(4.1, 19);
        assert_eq!((state.chosen, state.scrolled(5.)), (19, 0.));
        assert!((0..11).all(|i| state.cover(5., i).1 == 0.));
        state.stick(5., [0., 0.]);
        state.stick(5.1, [1., 0.]);
        assert_eq!(state.chosen, 0, "back in the row");
        assert_eq!(push(&mut state, 500, -1.), 0.)
    }
    #[test]
    fn nothing_out_of_view_is_pressed() {
        let mut state = library();
        for scrolled in [0., 140., 260., 400., 900.] {
            state.scroll_to(scrolled);
            let mut c = Canvas::new(WIDTH, GRID);
            draw(&mut c, &state, 1.);
            let spec = c.finish("launcher", [[0.; 4]; 3], 1.);
            assert!(!spec.regions.is_empty());
            for region in &spec.regions {
                let [_, y, _, h] = region.rect.map(|v| v * GRID);
                assert!(y >= VIEW[1] - 0.01 && y + h <= GRID + 0.01, "{y} {h}")
            }
        }
    }
    #[test]
    fn trouble_out_of_view_is_a_notice() {
        let mut s = shell();
        s.launcher.tab = Tab::Games;
        progress(&mut s, 0., news(3, Phase::Saving, Trouble::None));
        assert!(s.notifications.items().is_empty());
        progress(&mut s, 0., news(3, Phase::Idle, Trouble::Failed));
        assert_eq!(s.notifications.items()[0].app, "Game 3");
        s.show(0., Some(Panel::Launcher));
        progress(&mut s, 0., news(4, Phase::Idle, Trouble::Unsynced));
        assert_eq!(s.notifications.items().len(), 1);
    }
    #[test]
    fn a_games_own_entry_goes_through_the_games_tab() {
        let mut s = shell();
        s.launcher.apps = super::super::tests::apps(2);
        s.launcher.apps[1].game = Some(6);
        assert!(!launch(&mut s, 0., "0.desktop"));
        assert!(launch(&mut s, 0., "1.desktop"));
        assert_eq!((s.launcher.tab, s.launcher.games.chosen), (Tab::Games, 6));
        assert_eq!(s.open, Some(Panel::Launcher));
        assert_eq!(owner("steam_app_6"), Some(6));
        assert_eq!(owner("discord"), None);
    }
}
