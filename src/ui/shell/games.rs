//! The launcher's Games tab: Steam's games as on a console, the last played
//! first. The chosen one's banner fills the top with Play under it, over a row
//! of covers. The companion starts games and has Steam sync their saves
//! (services/steam.py); what it says is shown here, or as a notice when this
//! is not in view. A game's window opens in theater, in game mode.
use super::{
    launcher::{GRID, SIDE, Tab, WIDTH},
    services::{Phase, Progress, Trouble},
    *,
};

const BANNER: Rect = [SIDE, 46., WIDTH - 2. * SIDE, 178.];
/// The logo's place, in the banner's bottom left corner.
const LOGO: Rect = [SIDE + 20., 106., 210., 104.];
const BAR: f32 = 236.;
const PLAY: Rect = [SIDE, BAR, 112., 36.];
/// Each figure beside Play has this much of the width. Four fit.
const STAT: f32 = 104.;
/// The covers' row: its top, a cover's size, and the chosen one's.
const ROW: f32 = 287.;
const COVER: [f32; 2] = [62., 93.];
const CHOSEN: [f32; 2] = [76., 114.];
const PITCH: f32 = COVER[0] + 10.;
const GROWTH: f32 = CHOSEN[0] - COVER[0];
/// Room around the row for the ring on the chosen cover.
const EDGE: f32 = 3.;
const SLIDE: f32 = 0.3;
/// The stick moves along past this deflection, again after this long while
/// it is held, and from rest below `REST`.
const FLICK: f32 = 0.7;
const REST: f32 = 0.3;
const REPEAT: f32 = 0.28;
/// Theater waits this long for a game's next window.
const NEXT: f32 = 1.5;
/// Notices about games are numbered from here, clear of the other ones.
const FIRST_ID: u64 = 1 << 41;

#[derive(Default)]
pub struct State {
    items: Vec<services::Game>,
    chosen: usize,
    /// The one chosen before, whose banner fades away as `turn` goes to 1.
    before: usize,
    turn: Tween,
    /// The row's position, in covers. It eases to `chosen`.
    slide: Tween,
    /// When a held stick moves along next.
    next: Option<f32>,
    /// How each game is doing.
    progress: BTreeMap<u32, Progress>,
    /// The game window last put on theater's screen, and when it closed if
    /// theater is still waiting for the game's next.
    screen: Option<Id>,
    gone: Option<f32>,
}
impl State {
    /// Take a new list, with the same game still chosen.
    pub fn list(&mut self, items: Vec<services::Game>) {
        let id = self.game().map(|g| g.id);
        self.items = items;
        self.chosen = id.and_then(|id| self.find(id)).unwrap_or(0);
        self.before = self.chosen;
        self.slide.snap(self.chosen as f32)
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
        self.slide.set(now, i as f32, SLIDE, Ease::Out)
    }
    /// The stick, left or right along the row.
    pub fn stick(&mut self, now: f32, x: f32) {
        if x.abs() < REST {
            self.next = None
        } else if x.abs() > FLICK && self.next.is_none_or(|at| now >= at) {
            self.next = Some(now + REPEAT);
            let to = self.chosen as i32 + x.signum() as i32;
            self.choose(now, to.max(0) as usize)
        }
    }
    /// A cover's place in the row, and how much of the chosen one it is.
    fn cover(&self, now: f32, i: usize) -> (Rect, f32) {
        let at = self.slide.value(now);
        let left = |i: f32| i * PITCH + GROWTH * (i - at).clamp(0., 1.);
        let room = BANNER[2];
        let width = left(self.items.len() as f32) - (PITCH - COVER[0]);
        // The chosen one stays in the middle, short of the row's ends.
        let middle = at * PITCH + CHOSEN[0] / 2.;
        let scroll = (middle - room / 2.).clamp(0., (width - room).max(0.));
        let near = (1. - (i as f32 - at).abs()).max(0.);
        let [w, h] = [0, 1].map(|k| COVER[k] + (CHOSEN[k] - COVER[k]) * near);
        let y = ROW + (CHOSEN[1] - h) / 2.;
        ([SIDE + left(i as f32) - scroll, y, w, h], near)
    }
}
/// Play the chosen game, or open it on the desktop if it is one of those.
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
    s.launcher.games.choose(now, i);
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
    let game = state.items.iter().find(|g| g.id == progress.id);
    let notice = services::Notice {
        id: FIRST_ID + progress.id as u64,
        app: game.map(|g| g.name.clone()).unwrap_or_default(),
        icon: (s.launcher.apps.iter())
            .find(|a| a.game == Some(progress.id))
            .map(|a| a.icon.clone())
            .unwrap_or_default(),
        message: progress.note,
        time: local_time("%H:%M"),
        ..Default::default()
    };
    s.notifications.push(notice, now, s.control.dnd)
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
    (state.screen, state.gone) = (Some(id), None);
    let t = &r.desktop.shell.theater;
    if t.screen == Some(id) && t.active() {
        return r.command(Command::Focus(Some(id)));
    }
    theater::show(r, id);
    super::game::start(&mut r.desktop)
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
/// End theater when a game's window is gone and no other has come.
pub fn update(r: &mut Registry) {
    let now = r.desktop.now;
    let gone = &mut r.desktop.shell.launcher.games.gone;
    if gone.is_some_and(|then| now - then > NEXT) {
        *gone = None;
        theater::exit(r)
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
    if let Some(&next) = next {
        show(r, next)
    }
    next.is_some()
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
pub fn draw(c: &mut Canvas, state: &State, now: f32) {
    let Some(game) = state.game() else {
        c.label(
            [SIDE, 46., WIDTH - 2. * SIDE, GRID - 46.],
            "No Steam games are installed",
            14.,
            Ink::Dim,
        );
        return;
    };
    // The banner of the one before stays beneath while the new one comes in.
    c.fill(BANNER, 16., GLASS);
    let turn = state.turn.value(now) as f64;
    let turn = if state.before == state.chosen {
        1.
    } else {
        turn
    };
    if let Some(before) = state.items.get(state.before).filter(|_| turn < 1.) {
        c.art(BANNER, 16., &before.hero, 1.);
    }
    c.art(BANNER, 16., &game.hero, turn);
    if !c.logo(LOGO, &game.logo, turn) {
        let [x, y, w, h] = LOGO;
        c.line([x, y + h - 40., w * 2., 40.], &*game.name, 26., Ink::Bright)
    }
    let progress = state.progress(game.id);
    let label = match progress.phase {
        Phase::Idle if progress.trouble == Trouble::Unsynced => "Play anyway",
        Phase::Idle if game.outside => "Open",
        Phase::Idle => "Play",
        Phase::Syncing => "Syncing…",
        Phase::Starting => "Starting…",
        Phase::Running => "Playing",
        Phase::Saving => "Saving…",
    };
    if progress.phase == Phase::Idle {
        c.primary(PLAY, label, Btn::Play)
    } else {
        c.fill(PLAY, BUTTON_RADIUS, HI);
        c.label(PLAY, label, 13., Ink::Dim)
    }
    let left = PLAY[0] + PLAY[2] + 20.;
    if progress.note.is_empty() {
        for (i, (label, value)) in game.stats.iter().enumerate() {
            let x = left + i as f32 * STAT;
            c.line([x, BAR, STAT - 8., 16.], &**label, 11., Ink::Dim);
            c.line([x, BAR + 16., STAT - 8., 20.], &**value, 14., Ink::Bright)
        }
    } else {
        let width = WIDTH - SIDE - left;
        c.line([left, BAR, width, 36.], &*progress.note, 13., Ink::Bright)
    }
    let band = [
        SIDE - EDGE,
        ROW - EDGE,
        BANNER[2] + 2. * EDGE,
        CHOSEN[1] + 2. * EDGE,
    ];
    c.clip(Some(band));
    for (i, game) in state.items.iter().enumerate() {
        let (r, near) = state.cover(now, i);
        let [x, y, w, h] = r;
        // What of it is in view.
        let (from, to) = (x.max(SIDE), (x + w).min(SIDE + BANNER[2]));
        if to <= from {
            continue;
        }
        c.fill(r, 8., HI);
        if !c.cover(r, 8., &game.poster, CHOSEN) {
            c.label([x + 4., y, w - 8., h], &*game.name, 11., Ink::Dim)
        }
        if near > 0. {
            c.outline(r, 8., 2., [1., 1., 1., near as f64])
        }
        c.hit([from, y, to - from, h], 8., Btn::Game(i))
    }
    c.clip(None)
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
pub fn sample() -> Vec<services::Game> {
    let Ok(path) = std::env::var("VERON_GAMES") else {
        return stand_ins(11);
    };
    let event = serde_json::from_slice(&std::fs::read(path).unwrap()).unwrap();
    let services::Message::Games { items } = event else {
        panic!("not a games event")
    };
    for game in &items {
        for (path, [.., w, h]) in [
            (&game.hero, BANNER),
            (&game.logo, LOGO),
            (&game.poster, [0., 0., CHOSEN[0], CHOSEN[1]]),
        ] {
            if !path.is_empty() {
                crate::icons::wait(path, art_size([w, h]))
            }
        }
    }
    items
}
/// Games without pictures. Every third one is Steam's to open.
#[cfg(test)]
pub fn stand_ins(count: u32) -> Vec<services::Game> {
    (0..count)
        .map(|id| services::Game {
            id,
            name: format!("Game {id}"),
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
        s.launcher.games.list(stand_ins(11));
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
        state.stick(0., -1.);
        assert_eq!(state.chosen, 0, "stays at the first");
        state.stick(0.1, 0.);
        state.stick(0.2, 1.);
        state.stick(0.3, 1.);
        assert_eq!(state.chosen, 1);
        state.stick(0.5, 1.);
        assert_eq!(state.chosen, 2, "goes on while held");
        let mut later = stand_ins(11);
        later.rotate_left(1);
        state.list(later);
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
