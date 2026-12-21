//! Apps already open on the desktop. A single-instance app launched from
//! veron only pokes the copy running on the host desktop, so nothing
//! appears here. When a launch shows no window in time and the app runs
//! outside veron, a notification offers Move here, which quits the desktop
//! copy cleanly and launches the app in veron. Nothing on the host is ever
//! touched without that press.
use super::{services::Notice, *};
use crate::host::{self, Elsewhere};
use std::{
    sync::mpsc::{Receiver, Sender, channel},
    time::Duration,
};

/// A launch with no window after this long is looked for on the desktop.
const WAIT: f32 = 4.;
/// How long the desktop copy has to quit after SIGTERM.
const PATIENCE: Duration = Duration::from_secs(10);
/// Notices from veron itself are numbered from here, clear of the
/// desktop's own notification IDs, which are 32-bit.
const FIRST_ID: u64 = 1 << 40;

/// Steam's own entry. SteamVR belongs to it, and has gone down along with
/// it: veron and its apps stay, but the user sees them through SteamVR.
const STEAM: &str = "steam.desktop";
/// What closing the desktop copy does, for the notice that offers it.
fn price(app: &str) -> &'static str {
    match app {
        STEAM => "SteamVR may close along with it.\nStart it again to come back here",
        _ => "Closes it on your desktop",
    }
}
/// What a background search or move found.
enum Found {
    /// The app is running outside veron, or not at all.
    Search(String, Option<Elsewhere>),
    /// After Move here: the desktop copy is gone, or these refused to quit.
    Moved(String, Result<(), Vec<host::Instance>>),
}
struct Launch {
    app: String,
    at: f32,
}
pub struct Watch {
    launches: Vec<Launch>,
    /// The notice shown for each app, by .desktop ID.
    notices: Vec<(String, u64)>,
    next: u64,
    found: Receiver<Found>,
    tell: Sender<Found>,
    /// veron's own process: what descends from it is already inside.
    me: u32,
    patience: Duration,
}
impl Default for Watch {
    fn default() -> Self {
        let (tell, found) = channel();
        Self {
            launches: vec![],
            notices: vec![],
            next: FIRST_ID,
            found,
            tell,
            me: std::process::id(),
            patience: PATIENCE,
        }
    }
}
impl Watch {
    fn notice_id(&mut self, app: &str) -> u64 {
        if let Some((_, id)) = self.notices.iter().find(|(a, _)| a == app) {
            return *id;
        }
        let id = self.next;
        self.next += 1;
        self.notices.push((app.into(), id));
        id
    }
    /// The launches still waiting for a window.
    #[cfg(test)]
    pub fn watching(&self) -> Vec<&str> {
        self.launches.iter().map(|l| l.app.as_str()).collect()
    }
    fn app_of(&self, id: u64) -> Option<&str> {
        let (app, _) = self.notices.iter().find(|(_, n)| *n == id)?;
        Some(app)
    }
}
fn names(app: &services::App) -> Vec<String> {
    host::names(&app.id, &app.exec, &app.wm_class)
}
/// Launch an app and watch for its window.
pub fn launch(s: &mut Shell, now: f32, app: &str) {
    s.send(Request::Launch(app.into()));
    let w = &mut s.elsewhere;
    w.launches.retain(|l| l.app != app);
    w.launches.push(Launch {
        app: app.into(),
        at: now,
    })
}
/// Look in the background, so reading the process table never holds a frame.
fn search(w: &Watch, app: &services::App) {
    let (tell, names, me, id) = (w.tell.clone(), names(app), w.me, app.id.clone());
    std::thread::spawn(move || {
        let found = host::find(&host::table(), &names, me);
        let _ = tell.send(Found::Search(id, found));
    });
}
/// Move here was pressed on a notice.
pub fn act(s: &mut Shell, now: f32, notice: u64) {
    let Some(app) = s.elsewhere.app_of(notice).map(str::to_owned) else {
        return;
    };
    let Some(entry) = s.launcher.apps.iter().find(|a| a.id == app) else {
        return;
    };
    let name = entry.name.clone();
    let w = &s.elsewhere;
    let (tell, names, me, patience) = (w.tell.clone(), names(entry), w.me, w.patience);
    // Look again: the notice may be old, and the copy may have moved on.
    std::thread::spawn(move || {
        let moved = match host::find(&host::table(), &names, me) {
            Some(e) if e.hosts_us => Err(vec![]),
            Some(e) => match host::quit(&e.main, patience) {
                left if left.is_empty() => Ok(()),
                left => Err(left),
            },
            None => Ok(()),
        };
        let _ = tell.send(Found::Moved(app, moved));
    });
    let mut notice = notice_for(s, &name, notice);
    notice.message = format!("Moving {name} here");
    notice.note = "Waiting for it to close on your desktop".into();
    s.notifications.replace(notice, now)
}
fn notice_for(s: &Shell, name: &str, id: u64) -> Notice {
    let app = s.elsewhere.app_of(id).unwrap_or_default();
    let icon = (s.launcher.apps.iter())
        .find(|a| a.id == app)
        .map_or_else(|| app.into(), |a| a.icon.clone());
    Notice {
        id,
        app: name.into(),
        icon,
        time: local_time("%H:%M"),
        ..Default::default()
    }
}
/// Retire launches whose window came, and act on what the searches found.
/// `open` holds each window's app ID or X11 class.
pub fn update(s: &mut Shell, now: f32, open: &[(Id, String)]) {
    let apps = &s.launcher.apps;
    let shown = |app: &str| {
        let app = apps.iter().find(|a| a.id == app);
        app.is_some_and(|a| open.iter().any(|(_, class)| a.owns(class)))
    };
    let w = &mut s.elsewhere;
    w.launches.retain(|l| !shown(&l.app));
    let (late, waiting) = std::mem::take(&mut w.launches)
        .into_iter()
        .partition(|l| now - l.at >= WAIT);
    w.launches = waiting;
    for l in late {
        if let Some(app) = apps.iter().find(|a| a.id == l.app) {
            search(w, app)
        }
    }
    let found: Vec<_> = s.elsewhere.found.try_iter().collect();
    let mut relaunch = vec![];
    for found in found {
        match found {
            Found::Search(app, Some(e)) => {
                // Its window may have come while the search ran.
                if shown(&app) {
                    continue;
                }
                let Some(name) = apps.iter().find(|a| a.id == app).map(|a| a.name.clone()) else {
                    continue;
                };
                let id = s.elsewhere.notice_id(&app);
                let mut notice = notice_for(s, &name, id);
                notice.message = format!("{name} is open on your desktop");
                if e.hosts_us {
                    notice.note = "veron runs inside it, so it stays there".into()
                } else {
                    notice.note = price(&app).into();
                    notice.action = Some(Btn::MoveHere(id))
                }
                let silent = s.control.dnd || s.open.is_some();
                s.notifications.push(notice, now, silent)
            }
            Found::Search(_, None) => {}
            Found::Moved(app, Ok(())) => {
                if let Some(name) = apps.iter().find(|a| a.id == app).map(|a| a.name.clone()) {
                    let id = s.elsewhere.notice_id(&app);
                    let mut notice = notice_for(s, &name, id);
                    notice.message = format!("{name} moved here");
                    s.notifications.replace(notice, now)
                }
                relaunch.push(app)
            }
            Found::Moved(app, Err(_)) => {
                let Some(name) = apps.iter().find(|a| a.id == app).map(|a| a.name.clone()) else {
                    continue;
                };
                let id = s.elsewhere.notice_id(&app);
                let mut notice = notice_for(s, &name, id);
                notice.message = format!("{name} didn't close on your desktop");
                notice.note = "Close it there, or try again".into();
                notice.action = Some(Btn::MoveHere(id));
                let silent = s.control.dnd;
                s.notifications.push(notice, now, silent)
            }
        }
    }
    for app in relaunch {
        launch(s, now, &app)
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    use crate::host::tests::DESKTOP;
    use std::process::{Child, Command};
    fn stand_in(name: &str, stubborn: bool) -> Child {
        let trap = if stubborn { "trap '' TERM; " } else { "" };
        let child = Command::new("sh")
            .arg("-c")
            .arg(format!("{trap}exec -a {name} sleep 30"))
            .env(DESKTOP.0, DESKTOP.1)
            .spawn()
            .unwrap();
        let deadline = std::time::Instant::now() + Duration::from_secs(5);
        // Seen from no veron at all, so it counts as outside.
        while host::find(&host::table(), &[name.into()], u32::MAX).is_none() {
            assert!(std::time::Instant::now() < deadline);
            std::thread::sleep(Duration::from_millis(10))
        }
        child
    }
    /// Frames until `done`, for up to five seconds of real time.
    fn until(r: &mut Registry, time: &mut u32, done: impl Fn(&Registry) -> bool) {
        for _ in 0..250 {
            *time += 20;
            super::super::update(r, *time);
            if done(r) {
                return;
            }
            std::thread::sleep(Duration::from_millis(20))
        }
        panic!("timed out")
    }
    fn notice(r: &Registry) -> Option<Notice> {
        r.desktop.shell.notifications.items().first().cloned()
    }
    fn run(stubborn: bool) {
        let tag = format!("veron-move-{}-{stubborn}", std::process::id());
        let mut veron = Command::new("sleep").arg("30").spawn().unwrap();
        let mut app = stand_in(&tag, stubborn);
        let mut r = Registry::default();
        let s = &mut r.desktop.shell;
        s.elsewhere.me = veron.id();
        s.elsewhere.patience = Duration::from_millis(400);
        s.launcher.apps = vec![services::App {
            id: format!("{tag}.desktop"),
            name: "Stand-in".into(),
            exec: tag.clone(),
            ..Default::default()
        }];
        click(&mut r, Btn::App(0));
        super::super::update(&mut r, 1000);
        assert!(notice(&r).is_none(), "waits for the window first");
        let mut time = 4100;
        until(&mut r, &mut time, |r| notice(r).is_some());
        let shown = notice(&r).unwrap();
        assert_eq!(shown.message, "Stand-in is open on your desktop");
        assert_eq!(shown.note, "Closes it on your desktop");
        let Some(Btn::MoveHere(id)) = shown.action else {
            panic!("no Move here")
        };
        // Nothing happens to the desktop copy without the press.
        for _ in 0..10 {
            time += 100;
            super::super::update(&mut r, time);
        }
        assert!(app.try_wait().unwrap().is_none());
        click(&mut r, Btn::MoveHere(id));
        assert_eq!(notice(&r).unwrap().message, "Moving Stand-in here");
        if stubborn {
            until(&mut r, &mut time, |r| {
                notice(r).unwrap().message.contains("didn't close")
            });
            assert!(notice(&r).unwrap().action.is_some(), "can try again");
            assert!(app.try_wait().unwrap().is_none(), "never killed");
            app.kill().unwrap();
        } else {
            // It quit, and the app is launched here.
            until(&mut r, &mut time, |r| {
                notice(r).unwrap().message == "Stand-in moved here"
            });
            assert!(notice(&r).unwrap().action.is_none());
            assert!(app.try_wait().unwrap().is_some());
            assert_eq!(r.desktop.shell.elsewhere.launches.len(), 1);
        }
        app.wait().unwrap();
        veron.kill().unwrap();
        veron.wait().unwrap();
    }
    #[test]
    fn move_here_quits_the_desktop_copy_and_launches_here() {
        run(false)
    }
    #[test]
    fn moving_steam_says_what_becomes_of_the_view() {
        assert!(price("steam.desktop").contains("SteamVR may close"));
        assert_eq!(price("discord.desktop"), "Closes it on your desktop")
    }
    #[test]
    fn move_here_says_so_when_the_desktop_copy_will_not_quit() {
        run(true)
    }
    #[test]
    fn a_window_in_time_means_no_notice() {
        let mut r = Registry::default();
        let s = &mut r.desktop.shell;
        s.launcher.apps = vec![services::App {
            id: "chat.desktop".into(),
            name: "Chat".into(),
            ..Default::default()
        }];
        launch(s, 0., "chat.desktop");
        update(s, 1., &[(1, "chat".into())]);
        assert!(s.elsewhere.launches.is_empty());
    }
}
