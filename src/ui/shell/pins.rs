//! What the taskbar holds: the user's pinned apps in their order, then open
//! apps that are not pinned. Icons ease between slots, and a grip carries
//! one to pin, reorder or unpin it.
use super::*;
use std::path::PathBuf;

/// A carried icon grows by this much and floats this far off its surface.
const LIFT: f32 = 0.15;
const RAISE: f32 = 0.012;
/// What is left of the launcher while an icon is carried.
pub const FADE_BACK: f32 = 0.3;
/// An unpinned icon shrinks to this as it fades.
const SHRINK: f32 = 0.5;
/// The carried icon's drawing: the icon, with room for its shadow.
const TILE: f32 = 70.;
const DRAWN: Rect = [10., 6., 50., 50.];
/// Its shadow: this many soft layers, each this much wider, falling this
/// far below it.
const SHADOW: (i32, f32, f32, f64) = (7, 1.2, 5., 0.05);

/// One icon on the taskbar.
#[derive(Clone, Debug, PartialEq)]
pub struct Entry {
    /// The app's `.desktop` ID, or a name for a window of no known app.
    pub key: String,
    pub icon: String,
    /// `key` is a `.desktop` ID, so it can be launched and pinned.
    pub app: bool,
    /// Its open windows.
    pub windows: Vec<Id>,
    pub pinned: bool,
}
/// Pinned apps that are installed, in order, then open apps that are not
/// pinned. `windows` pairs each window with its app ID or X11 class.
pub fn resolve(ids: &[String], apps: &[services::App], windows: &[(Id, String)]) -> Vec<Entry> {
    let pinned: Vec<_> = ids
        .iter()
        .filter_map(|id| apps.iter().find(|a| a.id == *id))
        .collect();
    let mut out: Vec<_> = pinned
        .iter()
        .map(|app| Entry {
            key: app.id.clone(),
            icon: app.icon.clone(),
            app: true,
            windows: (windows.iter())
                .filter(|w| app.owns(&w.1))
                .map(|w| w.0)
                .collect(),
            pinned: true,
        })
        .collect();
    for (id, class) in windows {
        if pinned.iter().any(|a| a.owns(class)) {
            continue;
        }
        let app = apps.iter().find(|a| a.owns(class));
        let key = app.map_or_else(|| format!("window:{class}"), |a| a.id.clone());
        if let Some(e) = out.iter_mut().find(|e| e.key == key) {
            e.windows.push(*id)
        } else {
            out.push(Entry {
                key,
                icon: app.map_or_else(|| class.clone(), |a| a.icon.clone()),
                app: app.is_some(),
                windows: vec![*id],
                pinned: false,
            })
        }
    }
    out
}
/// An icon's place on the strip, in pixels from its start.
pub struct Slot {
    pub key: String,
    pub icon: String,
    pub x: Tween,
    pub show: Tween,
}
enum End {
    /// Back to where it was lifted from.
    Home,
    /// Into its slot on the taskbar.
    Slot,
    /// Unpinned: it shrinks and fades where it is.
    Gone,
}
struct Release {
    at: Tween,
    from: Matrix,
    size: f32,
    end: End,
}
/// An icon in the hand, or on its way to rest after being let go.
pub struct Carry {
    key: String,
    icon: String,
    hand: usize,
    from_bar: bool,
    /// Where it was lifted from, and its size there in mockup pixels.
    home: Matrix,
    size: f32,
    /// How far along the laser it floats.
    reach: f32,
    pose: Matrix,
    /// The taskbar point it last hovered.
    bar: Matrix,
    /// The slot it would land in.
    over: Option<usize>,
    lift: Tween,
    on_bar: Tween,
    release: Option<Release>,
}
#[derive(Default)]
pub struct Pins {
    /// The saved list. It keeps IDs whose app is not installed.
    ids: Vec<String>,
    path: Option<PathBuf>,
    pub entries: Vec<Entry>,
    pub slots: Vec<Slot>,
    /// Width of the icon strip.
    pub span: Tween,
    carry: Option<Carry>,
    /// 1 while an icon is in the hand.
    pub holding: Tween,
}
/// `~/.config/veron/pinned.json`, or its place under `XDG_CONFIG_HOME`.
pub fn path() -> Option<PathBuf> {
    let var = |name| std::env::var_os(name).filter(|v| !v.is_empty());
    let config = var("XDG_CONFIG_HOME")
        .map(PathBuf::from)
        .or_else(|| Some(PathBuf::from(var("HOME")?).join(".config")))?;
    Some(config.join("veron/pinned.json"))
}
impl Pins {
    /// A missing or invalid file means nothing is pinned.
    pub fn load(path: PathBuf) -> Self {
        let read =
            || -> Result<Vec<String>> { Ok(serde_json::from_slice(&std::fs::read(&path)?)?) };
        let mut ids = read().unwrap_or_else(|e| {
            eprintln!("pinned apps: nothing pinned ({}: {e})", path.display());
            vec![]
        });
        let mut seen = std::collections::HashSet::new();
        ids.retain(|id| seen.insert(id.clone()));
        Self {
            ids,
            path: Some(path),
            ..Default::default()
        }
    }
    fn save(&self) {
        let Some(path) = &self.path else { return };
        let write = || -> Result<()> {
            if let Some(dir) = path.parent() {
                std::fs::create_dir_all(dir)?
            }
            // Written aside and renamed, so a crash never leaves half a list.
            let aside = path.with_extension("json.new");
            std::fs::write(&aside, serde_json::to_vec_pretty(&self.ids)?)?;
            Ok(std::fs::rename(aside, path)?)
        };
        if let Err(e) = write() {
            eprintln!("pinned apps: {}: {e}", path.display())
        }
    }
    fn change(&mut self, edit: impl FnOnce(&mut Vec<String>)) {
        let before = self.ids.clone();
        edit(&mut self.ids);
        if self.ids != before {
            self.save()
        }
    }
    /// Pinned icons on show, without `key`.
    fn others<'a>(&'a self, key: &'a str) -> impl Iterator<Item = &'a Entry> {
        self.entries
            .iter()
            .filter(move |e| e.pinned && e.key != key)
    }
    /// Pin `key` before the `index`th other pinned icon on show.
    pub fn place(&mut self, key: &str, index: usize) {
        let next = self.others(key).nth(index).map(|e| e.key.clone());
        self.change(|ids| {
            ids.retain(|id| id != key);
            let at = next.and_then(|next| ids.iter().position(|id| *id == next));
            ids.insert(at.unwrap_or(ids.len()), key.into())
        })
    }
    pub fn unpin(&mut self, key: &str) {
        self.change(|ids| ids.retain(|id| id != key))
    }
    fn held(&self) -> Option<&Carry> {
        self.carry.as_ref().filter(|c| c.release.is_none())
    }
    /// The launcher icon that is out of its place.
    pub fn lifted(&self) -> Option<&str> {
        let c = self.carry.as_ref().filter(|c| !c.from_bar)?;
        Some(&c.key)
    }
    /// Give every icon its slot and ease towards it. A held icon leaves its
    /// slot, and the slot it hovers stays open.
    pub fn refresh(&mut self, now: f32, apps: &[services::App], windows: &[(Id, String)]) {
        if self
            .carry
            .as_ref()
            .is_some_and(|c| c.release.as_ref().is_some_and(|r| r.at.settled(now)))
        {
            self.carry = None
        }
        self.entries = resolve(&self.ids, apps, windows);
        let (lifted, gap) = match self.carry.as_ref().filter(|c| c.release.is_none()) {
            Some(c) => (Some(c.key.as_str()), c.over),
            None => (None, None),
        };
        let mut count = 0;
        for e in &self.entries {
            if Some(e.key.as_str()) == lifted {
                continue;
            }
            count += usize::from(gap == Some(count));
            let x = count as f32 * taskbar::PITCH;
            match self.slots.iter_mut().find(|s| s.key == e.key) {
                Some(slot) => slot.x.set(now, x, QUICK, Ease::Out),
                None => self.slots.push(Slot {
                    key: e.key.clone(),
                    icon: e.icon.clone(),
                    x: Tween::at(x),
                    show: Default::default(),
                }),
            }
            count += 1
        }
        count += usize::from(gap == Some(count));
        for slot in &mut self.slots {
            let key = Some(slot.key.as_str());
            let live = key != lifted && self.entries.iter().any(|e| Some(e.key.as_str()) == key);
            slot.show.toggle(now, live, QUICK, Ease::Out)
        }
        self.slots
            .retain(|s| s.show.target() > 0. || s.show.value(now) > 0.);
        self.span
            .set(now, count as f32 * taskbar::PITCH, QUICK, Ease::Out);
        self.holding.toggle(now, lifted.is_some(), QUICK, Ease::Out)
    }
}
fn blend(a: Matrix, b: Matrix, t: f32) -> Matrix {
    std::array::from_fn(|i| std::array::from_fn(|j| a[i][j] + (b[i][j] - a[i][j]) * t))
}
/// A grip on an app icon, in the launcher or on the taskbar, lifts it out.
/// Returns whether `b` was such an icon.
pub fn lift(d: &mut Desktop, b: Btn, hand: usize, ray: Matrix) -> bool {
    let s = &d.shell;
    let found = match b {
        Btn::App(i) => s.launcher.apps.get(i).and_then(|app| {
            let home = launcher::home(d, i)?;
            Some((&app.id, &app.icon, home, launcher::ICON, false))
        }),
        Btn::Entry(i) => s.pins.entries.get(i).filter(|e| e.app).and_then(|e| {
            Some((
                &e.key,
                &e.icon,
                taskbar::slot(d, &e.key)?,
                taskbar::ICON,
                true,
            ))
        }),
        _ => None,
    };
    let Some((key, icon, home, size, from_bar)) = found else {
        return false;
    };
    let reach = (0..3)
        .map(|i| (home[i][3] - ray[i][3]).powi(2))
        .sum::<f32>()
        .sqrt();
    let mut lift = Tween::default();
    lift.toggle(d.now, true, QUICK, Ease::Spring);
    let carry = Carry {
        key: key.clone(),
        icon: icon.clone(),
        hand,
        from_bar,
        home,
        size,
        reach,
        pose: home,
        bar: home,
        over: None,
        lift,
        on_bar: Tween::at(if from_bar { 1. } else { 0. }),
        release: None,
    };
    d.shell.pins.carry = Some(carry);
    d.cues.push((Cue::Pickup, hand, home));
    true
}
/// A held icon follows its laser until the grip lets go. Returns whether
/// one is held, which takes the pointer from everything else.
pub fn carry(d: &mut Desktop, sample: &Sample) -> bool {
    let now = d.now;
    let pins = &d.shell.pins;
    let Some(c) = pins.held() else { return false };
    let (hand, strip) = (
        c.hand,
        pins.entries.iter().filter(|e| e.key != c.key).count(),
    );
    let pinned = pins.others(&c.key).count();
    let aim = sample.poses[hand].map(|ray| (ray, taskbar::over(d, ray, strip + 1)));
    let c = d.shell.pins.carry.as_mut().expect("held");
    if let Some((ray, bar)) = aim {
        // The gap opens among the pinned icons, never past them.
        c.over = bar.map(|(slot, _)| slot.min(pinned));
        c.on_bar.toggle(now, bar.is_some(), QUICK, Ease::Out);
        if let Some((_, point)) = bar {
            c.bar = point
        }
        let mut free = c.home;
        for (row, ray) in free.iter_mut().zip(ray) {
            row[3] = ray[3] - ray[2] * c.reach
        }
        c.pose = blend(free, c.bar, c.on_bar.value(now))
    }
    if !sample.grips[hand] {
        release(d)
    }
    true
}
fn release(d: &mut Desktop) {
    let now = d.now;
    let pins = &mut d.shell.pins;
    let Some(mut c) = pins.carry.take() else {
        return;
    };
    let was_pinned = pins.ids.contains(&c.key);
    let end = match c.over {
        Some(slot) => {
            pins.place(&c.key, slot);
            d.cues.push((Cue::Place, c.hand, c.pose));
            End::Slot
        }
        None if !c.from_bar => End::Home,
        None if was_pinned => {
            pins.unpin(&c.key);
            End::Gone
        }
        // An open app that was never pinned goes back to its slot.
        None => End::Slot,
    };
    let mut at = Tween::default();
    at.toggle(now, true, QUICK, Ease::Out);
    c.release = Some(Release {
        at,
        from: c.pose,
        size: c.scale(now),
        end,
    });
    pins.carry = Some(c)
}
impl Carry {
    /// Its size in mockup pixels while held.
    fn scale(&self, now: f32) -> f32 {
        let size = self.size + (taskbar::ICON - self.size) * self.on_bar.value(now);
        size * (1. + LIFT * self.lift.value(now))
    }
}
/// The icon in the air.
pub fn draw(d: &Desktop) -> Option<Spec> {
    let c = d.shell.pins.carry.as_ref()?;
    let (pose, size, alpha) = match &c.release {
        None => (c.pose, c.scale(d.now), 1.),
        Some(r) => {
            let t = r.at.value(d.now);
            let fly =
                |to: Matrix, size: f32| (blend(r.from, to, t), r.size + (size - r.size) * t, 1.);
            let slot = || taskbar::slot(d, &c.key);
            match r.end {
                End::Home => fly(c.home, c.size),
                End::Slot if let Some(to) = slot() => fly(to, taskbar::ICON),
                End::Slot | End::Gone => (r.from, r.size * (1. - (1. - SHRINK) * t), 1. - t),
            }
        }
    };
    let mut canvas = Canvas::new(TILE, TILE);
    let [x, y, w, h] = DRAWN;
    let (layers, spread, drop, ink) = SHADOW;
    for i in 0..layers {
        let grow = i as f32 * spread;
        let shadow = [x - grow, y + drop - grow, w + grow * 2., h + grow * 2.];
        canvas.fill(shadow, 12. + grow, [0., 0., 0., ink])
    }
    canvas.icon(DRAWN, &c.icon, 1.);
    let mut spec = canvas.finish("carried", Pose(pose).translate_local(0., 0., RAISE), alpha);
    // No glass under it: the shadow must darken, not blur.
    spec.material = Material::Plain;
    spec.size = spec.size.map(|v| v * size / w);
    Some(spec)
}
#[cfg(test)]
mod tests {
    use super::*;
    fn app(id: &str) -> services::App {
        services::App {
            id: format!("{id}.desktop"),
            name: id.into(),
            icon: id.into(),
            ..Default::default()
        }
    }
    fn keys(pins: &Pins) -> Vec<&str> {
        pins.entries.iter().map(|e| e.key.as_str()).collect()
    }
    fn file(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("veron-pins-{}-{name}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        dir.join("veron/pinned.json")
    }
    #[test]
    fn the_list_survives_a_restart() {
        let path = file("restart");
        let apps = [app("a"), app("b"), app("c")];
        // No file yet: nothing pinned, and nothing written until a pin.
        let mut pins = Pins::load(path.clone());
        pins.refresh(0., &apps, &[]);
        assert!(pins.entries.is_empty() && !path.exists());
        pins.place("a.desktop", 0);
        pins.refresh(0., &apps, &[]);
        pins.place("b.desktop", 0);
        pins.refresh(0., &apps, &[]);
        pins.place("c.desktop", 9);
        let mut pins = Pins::load(path.clone());
        pins.refresh(0., &apps, &[]);
        assert_eq!(keys(&pins), ["b.desktop", "a.desktop", "c.desktop"]);
        // An app that is gone is skipped, yet stays in the file, in place.
        pins.refresh(0., &[app("a"), app("c")], &[]);
        assert_eq!(keys(&pins), ["a.desktop", "c.desktop"]);
        pins.place("c.desktop", 0);
        pins.unpin("a.desktop");
        let saved: Vec<String> = serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap();
        assert_eq!(saved, ["b.desktop", "c.desktop"]);
        std::fs::remove_dir_all(path.parent().unwrap().parent().unwrap()).unwrap()
    }
    #[test]
    fn a_broken_file_means_nothing_pinned() {
        let path = file("broken");
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        for text in ["", "{\"pinned\": 3}", "[1, 2]", "[\"a.desktop\""] {
            std::fs::write(&path, text).unwrap();
            assert!(Pins::load(path.clone()).ids.is_empty(), "{text}")
        }
        std::fs::write(&path, "[\"a.desktop\", \"a.desktop\"]").unwrap();
        assert_eq!(Pins::load(path.clone()).ids, ["a.desktop"]);
        std::fs::remove_dir_all(path.parent().unwrap().parent().unwrap()).unwrap()
    }
    #[test]
    fn open_apps_follow_the_pinned_ones() {
        let apps = [app("org.kde.dolphin"), app("helium"), app("discord")];
        let ids = ["helium.desktop".to_owned()];
        let windows = [
            (4, "discord".to_owned()),
            (5, "Helium".to_owned()),
            (6, "dolphin".to_owned()),
            (7, "discord".to_owned()),
            (8, "xterm".to_owned()),
        ];
        let entries = resolve(&ids, &apps, &windows);
        let seen: Vec<_> = entries
            .iter()
            .map(|e| (e.key.as_str(), e.windows.first().copied(), e.pinned, e.app))
            .collect();
        assert_eq!(
            seen,
            [
                ("helium.desktop", Some(5), true, true),
                ("discord.desktop", Some(4), false, true),
                ("org.kde.dolphin.desktop", Some(6), false, true),
                ("window:xterm", Some(8), false, false),
            ]
        )
    }
    #[test]
    fn icons_ease_apart_for_a_gap() {
        let apps = [app("a"), app("b"), app("c")];
        let mut pins = Pins {
            ids: vec!["a.desktop".into(), "b.desktop".into()],
            ..Default::default()
        };
        pins.refresh(0., &apps, &[]);
        pins.refresh(1., &apps, &[]);
        let x = |pins: &Pins, key: &str, now| {
            let slot = pins.slots.iter().find(|s| s.key == key).unwrap();
            slot.x.value(now) / taskbar::PITCH
        };
        assert_eq!(
            (x(&pins, "a.desktop", 1.), x(&pins, "b.desktop", 1.)),
            (0., 1.)
        );
        assert_eq!(pins.span.value(1.), 2. * taskbar::PITCH);
        // Something new hovers between them.
        let mut d = Desktop::default();
        d.shell.launcher.apps = apps.to_vec();
        d.shell.pins = pins;
        d.shell.pins.carry = Some(Carry {
            key: "c.desktop".into(),
            icon: "c".into(),
            hand: 0,
            from_bar: false,
            home: Default::default(),
            size: launcher::ICON,
            reach: 1.,
            pose: Default::default(),
            bar: Default::default(),
            over: Some(1),
            lift: Default::default(),
            on_bar: Default::default(),
            release: None,
        });
        let pins = &mut d.shell.pins;
        pins.refresh(1., &apps, &[]);
        let half = x(pins, "b.desktop", 1.1);
        assert!(half > 1. && half < 2., "{half}");
        assert_eq!(
            (x(pins, "a.desktop", 2.), x(pins, "b.desktop", 2.)),
            (0., 2.)
        );
        assert_eq!(pins.span.value(2.), 3. * taskbar::PITCH);
        // Let go there: it is pinned in the gap, and the icon flies in.
        d.now = 2.;
        release(&mut d);
        assert_eq!(d.cues.pop().unwrap().0, Cue::Place);
        let pins = &mut d.shell.pins;
        assert_eq!(pins.ids, ["a.desktop", "c.desktop", "b.desktop"]);
        pins.refresh(2., &apps, &[]);
        assert_eq!(x(pins, "c.desktop", 2.), 1.);
        assert!(pins.carry.is_some());
        pins.refresh(3., &apps, &[]);
        assert!(pins.carry.is_none())
    }
}
