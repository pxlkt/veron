//! Writes down what the shell draws in theater, for the browser client to
//! draw the same. Each case is a script the client plays as well, from a fresh
//! start; wherever it looks, everything drawn and decided is written down.
//! `bun run sync` in web/ runs it.
use super::*;
use crate::{
    environment::World,
    geom::pixels,
    lobby::{Status, wire::Member},
    registry::Event,
};
use canvas::{Align, Canvas, Item, Weight};
use serde::{Serialize, Serializer};
use serde_json::{Value, json};
use std::{
    cell::RefCell,
    collections::{BTreeSet, HashMap},
    path::PathBuf,
};
thread_local! {
    /// The last drawing of each surface.
    static DRAWN: RefCell<HashMap<String, Arc<Canvas>>> = Default::default();
}
pub fn keep(key: &str, drawing: &Arc<Canvas>) {
    DRAWN.with_borrow_mut(|d| d.insert(key.into(), drawing.clone()));
}
pub fn art<S: Serializer>(art: &Arc<crate::icons::Art>, s: S) -> Result<S::Ok, S::Error> {
    s.serialize_str(&art.path)
}
pub fn page<S: Serializer>(page: &Arc<talk::Page>, s: S) -> Result<S::Ok, S::Error> {
    page.told().serialize(s)
}
/// One step of a case.
#[derive(Clone, Serialize)]
enum Step {
    /// A frame at this many milliseconds.
    At(u32),
    Press(Btn),
    /// What the laser is on.
    Hover(Option<Btn>),
    /// The companion says something.
    Tell(Value),
    /// X.
    Menu,
    /// Where the user's head is.
    Head(Matrix),
    /// The stick, pushed right or left once.
    Turn(f32),
    /// The left stick, held right and up this far from here on.
    Walk([f32; 2]),
    /// The same, with the stick held down.
    Run([f32; 2]),
    /// Y, let go of at once, and A.
    Tap,
    Jump,
    /// Where the hands point.
    Point([Option<Matrix>; 2]),
    /// Both sticks, right and up, and whether the right trigger is held, for the
    /// drone.
    Fly([[f32; 2]; 2], bool),
    /// The right hand points there with its grip held, or not.
    Grip(Matrix, bool),
    /// We wear an avatar with this wardrobe.
    Wardrobe(Value),
    /// The stick, held up or down for this many steps of 20 ms.
    Stick(f32, u32),
    /// An app opens a window, whose ID is the next number.
    Open(&'static str, &'static str, [i32; 2]),
    Resize(Id, [i32; 2]),
    Shut(Id),
    /// An app asks to be fullscreen or no longer.
    Fullscreen(Id, bool),
    /// An app has what it asked to be shown.
    Live(u32),
    /// In a lobby as this member, or in none, and who is in it and where.
    Lobby(Option<u16>, &'static [(&'static str, usize)]),
    /// Where others in it have their heads, from their seats, and how loud who
    /// of them speaks.
    Others(&'static [(u16, Matrix)], &'static [(u16, f32)]),
    /// One of them has a camera out.
    Films(u16, Matrix),
    /// What one of them says, written down.
    Say(u16, &'static str),
    /// Their microphone is off.
    Mute(u16),
    /// Everything drawn and decided. `Some` is what its pictures are called.
    Look(Option<&'static str>),
}
use Step::*;

/// An app in this process that opens windows of any name and size.
mod app {
    use std::os::fd::{AsFd, FromRawFd};
    use wayland_client::{
        Connection, Dispatch, EventQueue, Proxy, QueueHandle, delegate_noop,
        globals::{GlobalListContents, registry_queue_init},
        protocol::{
            wl_buffer::WlBuffer, wl_compositor::WlCompositor, wl_registry::WlRegistry,
            wl_shm::WlShm, wl_shm_pool::WlShmPool, wl_surface::WlSurface,
        },
    };
    use wayland_protocols::xdg::shell::client::{
        xdg_surface::{self, XdgSurface},
        xdg_toplevel::XdgToplevel,
        xdg_wm_base::XdgWmBase,
    };
    pub struct App {
        connection: Connection,
        queue: EventQueue<State>,
        compositor: WlCompositor,
        shm: WlShm,
        base: XdgWmBase,
        windows: Vec<Option<(XdgToplevel, XdgSurface, WlSurface)>>,
    }
    struct State;
    impl App {
        pub fn over(stream: std::os::unix::net::UnixStream) -> anyhow::Result<Self> {
            let connection = Connection::from_socket(stream)?;
            let (globals, queue) = registry_queue_init::<State>(&connection)?;
            let handle = queue.handle();
            Ok(Self {
                compositor: globals.bind(&handle, 1..=4, ())?,
                shm: globals.bind(&handle, 1..=1, ())?,
                base: globals.bind(&handle, 1..=1, ())?,
                connection,
                queue,
                windows: vec![],
            })
        }
        pub fn open(&mut self, name: &str, title: &str, size: [i32; 2]) -> anyhow::Result<()> {
            let handle = self.queue.handle();
            let surface = self.compositor.create_surface(&handle, ());
            let shell = self.base.get_xdg_surface(&surface, &handle, ());
            let window = shell.get_toplevel(&handle, ());
            window.set_app_id(name.into());
            window.set_title(title.into());
            surface.commit();
            self.windows.push(Some((window, shell, surface)));
            self.connection.flush()?;
            // Its first configure has to be answered before it may draw.
            self.queue.blocking_dispatch(&mut State)?;
            self.resize(self.windows.len() - 1, size)
        }
        pub fn resize(&mut self, i: usize, [w, h]: [i32; 2]) -> anyhow::Result<()> {
            let handle = self.queue.handle();
            let (_, _, surface) = self.windows[i].as_ref().unwrap();
            let file = unsafe { libc::memfd_create(c"window".as_ptr(), 0) };
            anyhow::ensure!(file >= 0, "no memory for a window's picture");
            let file = unsafe { std::fs::File::from_raw_fd(file) };
            file.set_len((w * h * 4) as u64)?;
            let pool = self.shm.create_pool(file.as_fd(), w * h * 4, &handle, ());
            let format = wayland_client::protocol::wl_shm::Format::Argb8888;
            let buffer = pool.create_buffer(0, w, h, w * 4, format, &handle, ());
            surface.attach(Some(&buffer), 0, 0);
            surface.commit();
            Ok(self.connection.flush()?)
        }
        pub fn shut(&mut self, i: usize) -> anyhow::Result<()> {
            let (window, shell, surface) = self.windows[i].take().unwrap();
            window.destroy();
            shell.destroy();
            surface.destroy();
            Ok(self.connection.flush()?)
        }
    }
    impl Dispatch<WlRegistry, GlobalListContents> for State {
        fn event(
            _: &mut Self,
            _: &WlRegistry,
            _: <WlRegistry as Proxy>::Event,
            _: &GlobalListContents,
            _: &Connection,
            _: &QueueHandle<Self>,
        ) {
        }
    }
    impl Dispatch<XdgSurface, ()> for State {
        fn event(
            _: &mut Self,
            surface: &XdgSurface,
            event: xdg_surface::Event,
            _: &(),
            _: &Connection,
            _: &QueueHandle<Self>,
        ) {
            if let xdg_surface::Event::Configure { serial } = event {
                surface.ack_configure(serial)
            }
        }
    }
    delegate_noop!(State: WlCompositor);
    delegate_noop!(State: ignore WlShm);
    delegate_noop!(State: WlShmPool);
    delegate_noop!(State: ignore WlBuffer);
    delegate_noop!(State: ignore WlSurface);
    delegate_noop!(State: ignore XdgWmBase);
    delegate_noop!(State: ignore XdgToplevel);
}

/// What came of a case, for the client to compare with.
struct Export {
    dir: PathBuf,
    /// Every text drawn, and how Pango sets it.
    texts: BTreeSet<String>,
    /// What each surface looks like that is compared as a picture.
    pictures: Vec<Value>,
    icons: BTreeSet<String>,
}
fn command(c: Command) -> Value {
    match c {
        Command::Size(id, w, h) => json!({ "Size": [id, w, h] }),
        Command::Focus(id) => json!({ "Focus": id }),
        Command::Key(key, down, _) => json!({ "Key": [key, down] }),
        Command::Close(id) => json!({ "Close": id }),
        Command::Respond(id, mode, on) => json!({ "Respond": [id, format!("{mode:?}"), on] }),
        Command::Copy(_) => json!("Copy"),
        Command::Paste(_) => json!("Paste"),
    }
}
fn windows(r: &Registry) -> Value {
    (r.windows.iter())
        .map(|(id, w)| {
            json!({
                "id": id, "transform": w.transform, "scale": w.scale,
                "curve": w.curve, "opacity": w.opacity, "order": w.order,
            })
        })
        .collect()
}
/// Rays from the eyes at a few places on each surface, and what they meet.
fn touches(d: &Desktop, frame: &[Spec]) -> Vec<Value> {
    let eyes = d.layout.center;
    let mut out = vec![];
    for (i, spec) in frame.iter().enumerate() {
        for k in 0..6 {
            // Spread evenly, and some just past its edge.
            let at = |ratio: f32| (((i * 6 + k) as f32 + 0.5) * ratio).fract() * 1.1 - 0.55;
            let [w, h] = spec.size;
            let [x, y] = [at(0.754_877_7) * w, at(0.569_840_3) * h];
            let to = Pose(spec.pose).apply([x, y, 0.]);
            let way: [f32; 3] = std::array::from_fn(|i| to[i] - eyes[i]);
            let level = way[0].hypot(way[2]);
            let ray = Pose::aimed(eyes, way[0].atan2(-way[2]), way[1].atan2(level));
            let met = crate::ui::touch(frame, ray).map(|t| {
                let action = match t.action {
                    Some(Action::Shell(b)) => Some(b),
                    _ => None,
                };
                json!({ "key": t.spec.key, "distance": t.distance, "action": action })
            });
            out.push(json!({ "ray": ray, "met": met }))
        }
    }
    out
}
impl Export {
    fn look(&mut self, r: &mut Registry, name: Option<&str>) -> Result<Value> {
        // Where the stage has the windows, before theater has its say. The
        // client has no desktop to arrange.
        let open = std::mem::take(&mut r.desktop.shell.theater.open);
        r.arrange();
        let stage = windows(r);
        r.desktop.shell.theater.open = open;
        r.arrange();
        // Within one minute, or what the clocks say is not to be known.
        let (frame, seconds) = loop {
            let time = || std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH);
            let before = time()?.as_secs_f64();
            let frame = surfaces(r);
            if time()?.as_secs_f64().floor() == before.floor() {
                break (frame, before);
            }
        };
        let d = &r.desktop;
        let mut out = vec![];
        for spec in &frame {
            let drawing = DRAWN.with_borrow(|d| d[&spec.key].clone());
            for item in &drawing.items {
                self.note(item)
            }
            if let Some(name) = name {
                self.picture(name, spec, &drawing)?
            }
            let regions: Vec<_> = (spec.regions.iter())
                .map(|g| {
                    let Action::Shell(action) = g.action else {
                        unreachable!()
                    };
                    json!({ "rect": g.rect, "radius": g.radius, "action": action })
                })
                .collect();
            let (highlight, plain) = match spec.material {
                Material::Glass(highlight) => (highlight, false),
                _ => (None, true),
            };
            out.push(json!({
                "key": spec.key, "owner": spec.owner, "pose": spec.pose, "size": spec.size,
                "scale": spec.scale, "alpha": spec.alpha, "order": spec.order, "solid": spec.solid,
                "highlight": highlight, "plain": plain, "regions": regions, "items": drawing.items,
            }))
        }
        let cues: Vec<_> = (d.cues.iter())
            .map(|(cue, hand, at)| json!([cue.name(), hand, at]))
            .collect();
        let previews: Vec<_> = (share::previews(r).into_iter())
            .map(|(id, p, a)| json!([id, { "pose": p.pose, "size": p.size, "curve": p.curve }, a]))
            .collect();
        let s = &d.shell;
        let commands: Vec<_> = std::mem::take(&mut r.commands)
            .into_iter()
            .map(command)
            .collect();
        let value = json!({
            "seconds": seconds,
            "stage": stage,
            "windows": windows(r),
            "surfaces": out,
            "touches": touches(d, &frame),
            "world": s.theater.world(d.now, d.layout.stands()),
            "worn": crate::ui::shell::lobby::held(d),
            "splash": stirred(d),
            "steps": d.shell.steps.taken,
            "glowing": s.theater.glowing,
            "amount": s.theater.amount(d.now),
            "watching": s.theater.watching(),
            "environment": s.environment,
            "shade": s.shade,
            "frame": d.layout.frame(),
            "previews": previews,
            "cues": cues,
            "commands": commands,
        });
        r.desktop.cues.clear();
        Ok(value)
    }
    /// What the client needs to have to draw this.
    fn note(&mut self, item: &Item) {
        match item {
            Item::Text {
                rect,
                text,
                px,
                align,
                weight,
                ..
            } => {
                let text = json!([text, rect[2], rect[3], px, align, weight]);
                self.texts.insert(text.to_string());
            }
            Item::Icon(_, app, _) => {
                self.icons.insert(app.clone());
            }
            _ => {}
        }
    }
    fn picture(&mut self, name: &str, spec: &Spec, drawing: &Canvas) -> Result<()> {
        let size = pixels(spec.size);
        let file = format!("{}.rgba", self.pictures.len());
        std::fs::write(self.dir.join("pictures").join(&file), drawing.raster(size)?)?;
        self.pictures.push(json!({
            "name": name, "key": spec.key, "size": size, "file": file, "canvas": drawing.size,
            "items": drawing.items,
        }));
        Ok(())
    }
}
/// Whether Pango has the font, and not another in its place.
fn set_in(font: &str) -> Result<bool> {
    use pangocairo::{
        cairo::{Context, Format, ImageSurface},
        pango::prelude::*,
    };
    let c = Context::new(&ImageSurface::create(Format::ARgb32, 1, 1)?)?;
    let l = lay(&c, "", 1., 13., Align::Start, Weight::Medium);
    let found = (l.font_description()).and_then(|d| l.context().load_font(&d));
    Ok(found.is_some_and(|f| f.describe().family().is_some_and(|v| v == font)))
}
/// Where Pango puts each glyph of a line, from its place's top left corner, in
/// pixels, for a canvas at the scale the surfaces have.
fn set(line: &str) -> Result<Value> {
    use pangocairo::{
        cairo::{Context, Format, ImageSurface},
        pango::SCALE,
    };
    let v: Value = serde_json::from_str(line)?;
    let part = |i: usize| v[i].as_f64().unwrap_or_default();
    let align = match v[4].as_str() {
        Some("Start") => Align::Start,
        Some("End") => Align::End,
        _ => Align::Center,
    };
    let weight = match v[5].as_str() {
        Some("Light") => Weight::Light,
        Some("Bold") => Weight::Bold,
        _ => Weight::Medium,
    };
    let c = Context::new(&ImageSurface::create(Format::ARgb32, 1, 1)?)?;
    let scale = (UNIT * crate::geom::PIXELS_PER_METER) as f64;
    c.scale(scale, scale);
    let text = v[0].as_str().unwrap_or_default();
    let l = lay(&c, text, part(1), part(3) as f32, align, weight);
    let unit = |v: i32| v as f64 / SCALE as f64;
    let top = (part(2) - l.pixel_size().1 as f64) / 2.;
    let mut glyphs = vec![];
    let mut iter = l.iter();
    loop {
        if let Some(run) = iter.run_readonly() {
            let mut x = iter.run_extents().1.x();
            for glyph in run.glyph_string().glyph_info() {
                let shape = glyph.geometry();
                glyphs.push((unit(x + shape.x_offset()), glyph.glyph()));
                x += shape.width()
            }
        }
        if !iter.next_run() {
            break;
        }
    }
    let empty = pangocairo::pango::ffi::PANGO_GLYPH_EMPTY;
    glyphs.retain(|(_, glyph)| *glyph != empty);
    Ok(json!({
        "text": text, "width": part(1), "height": part(2), "px": part(3),
        "align": v[4], "weight": v[5],
        "baseline": top + unit(l.baseline()),
        "glyphs": glyphs.iter().map(|g| g.0).collect::<Vec<_>>(),
    }))
}
/// Play a case, and write down what comes of it.
fn play(export: &mut Export, name: &str, steps: Vec<Step>) -> Result<Value> {
    let mut app = crate::App::new(None::<fn(_) -> _>)?;
    let (ours, theirs) = std::os::unix::net::UnixStream::pair()?;
    let connection = Arc::new(crate::compositor::Connection::default());
    app.display.handle().insert_client(ours, connection)?;
    // It waits for answers, which take the display's turns to come.
    let mut client = {
        let opening = std::thread::spawn(move || app::App::over(theirs));
        while !opening.is_finished() {
            serve(&mut app)?;
        }
        opening.join().unwrap()?
    };
    app.server.registry.desktop.shell.lobby.browser = true;
    let mut looks = vec![];
    for step in &steps {
        let now = app.server.registry.desktop.now;
        match step.clone() {
            At(ms) => {
                let r = &mut app.server.registry;
                super::update(r, ms);
                // The client sets messages at once.
                while r.desktop.shell.activity.setting() {
                    std::thread::sleep(std::time::Duration::from_millis(1));
                    super::update(r, ms)
                }
                // It has no inbox but tells of who joins. What else is told of
                // depends on the machine.
                r.desktop.shell.notifications.only_ours()
            }
            Press(b) => click(&mut app.server.registry, b),
            Hover(b) => app.server.registry.desktop.highlights.hover = b.map(Lit::Shell),
            Tell(message) => {
                let message = serde_json::from_value(message)?;
                (app.server.registry.desktop.shell).told(now, message)
            }
            Menu | Turn(_) => {
                let mut sample = Sample::default();
                match step {
                    Turn(x) => sample.scroll[0] = *x,
                    _ => sample.buttons[crate::registry::Action::Taskbar as usize] = true,
                }
                let r = &mut app.server.registry;
                shortcuts(&Router::default(), r, &sample, [None; 2])
            }
            Head(head) => app.server.registry.desktop.shell.head = Some(head),
            Tap | Jump => {
                use crate::registry::Action;
                let button = match step {
                    Tap => Action::Face,
                    _ => Action::Voice,
                };
                let mut sample = Sample::default();
                let mut router = Router::default();
                let r = &mut app.server.registry;
                for held in [true, false] {
                    sample.buttons[button as usize] = held;
                    shortcuts(&router, r, &sample, [None; 2]);
                    router.buttons = sample.buttons
                }
            }
            Walk([right, up]) | Run([right, up]) => {
                let mut sample = Sample {
                    sticks: [[right, -up], [0.; 2]],
                    ..Default::default()
                };
                let run = crate::registry::Action::Run as usize;
                sample.buttons[run] = matches!(step, Run(_));
                theater::stride(&mut app.server.registry, sample, None);
            }
            Point(poses) => {
                let sample = Sample {
                    poses,
                    ..Default::default()
                };
                theater::stride(&mut app.server.registry, sample, None);
            }
            Fly(sticks, trigger) => {
                let mut sample = Sample {
                    sticks: sticks.map(|[right, up]| [right, -up]),
                    ..Default::default()
                };
                sample.clicks[1] = trigger;
                camera::fly(&mut app.server.registry.desktop, sample);
            }
            Grip(ray, grips) => {
                let r = &mut app.server.registry;
                r.desktop.frame = surfaces(r);
                let mut sample = Sample::default();
                (sample.poses[1], sample.grips[1]) = (Some(ray), grips);
                route(&Router::default(), r, &sample, [None; 2]);
            }
            Wardrobe(items) => {
                let closet = &mut app.server.registry.desktop.shell.dressing.closet;
                let mut fox = crate::avatar::tests::fox();
                fox.folder.wardrobe = serde_json::from_value(items)?;
                closet.avatars.push(Arc::new(fox));
                closet.choose(1)
            }
            Stick(y, count) => {
                for i in 1..=count {
                    let shell = &mut app.server.registry.desktop.shell;
                    shell.activity.stick(now + i as f32 * 0.02, y)
                }
            }
            Open(id, title, size) => {
                let count = app.server.registry.windows.len();
                let (id, title) = (id.to_string(), title.to_string());
                let opening = std::thread::spawn(move || {
                    client.open(&id, &title, size)?;
                    anyhow::Ok(client)
                });
                while !opening.is_finished() || app.server.registry.windows.len() == count {
                    serve(&mut app)?
                }
                client = opening.join().unwrap()?
            }
            Resize(id, size) => {
                client.resize(id as usize - 1, size)?;
                while {
                    let g = app.server.registry.windows[&id].geometry.size;
                    [g.w, g.h] != size
                } {
                    serve(&mut app)?
                }
            }
            Shut(id) => {
                client.shut(id as usize - 1)?;
                while app.server.registry.windows.contains_key(&id) {
                    serve(&mut app)?
                }
            }
            Lobby(own, seats) => {
                let link = &mut app.server.registry.desktop.shell.lobby.link;
                link.status = own.map_or(Status::Off, Status::Watching);
                link.members = (seats.iter().zip(0..))
                    .map(|(&(name, seat), id)| Member {
                        id,
                        name: name.into(),
                        seat,
                        muted: false,
                        item: None,
                        look: Default::default(),
                    })
                    .collect()
            }
            Others(heads, levels) => {
                let link = &mut app.server.registry.desktop.shell.lobby.link;
                link.pretend(heads, levels)
            }
            Films(id, at) => {
                let link = &mut app.server.registry.desktop.shell.lobby.link;
                let other = link.others.iter_mut().find(|o| o.id == id);
                other.unwrap().body.camera = Some(at)
            }
            Say(id, text) => {
                let link = &mut app.server.registry.desktop.shell.lobby.link;
                let text = text.into();
                link.said.push(crate::lobby::wire::Caption { id, text })
            }
            Mute(id) => {
                let link = &mut app.server.registry.desktop.shell.lobby.link;
                link.members[id as usize].muted = true
            }
            Fullscreen(id, on) => {
                (app.server.registry).emit(Event::Requested(id, Mode::Fullscreen, on))
            }
            Live(id) => {
                let told = crate::share::Told::Ready { node: 1, serial: 1 };
                share::told(&mut app.server.registry, id, [1; 2], told)
            }
            Look(name) => {
                // What an app does is not what the shell did.
                looks.push(export.look(&mut app.server.registry, name)?)
            }
        }
    }
    Ok(json!({ "name": name, "steps": steps, "looks": looks }))
}
/// Hear out the apps.
fn serve(app: &mut crate::App) -> Result<()> {
    app.events
        .dispatch(std::time::Duration::ZERO, &mut app.server)?;
    app.display.dispatch_clients(&mut app.server)?;
    app.server.refresh();
    app.display.flush_clients()?;
    std::thread::sleep(std::time::Duration::from_micros(200));
    Ok(())
}

/// Steps that bring window 1 into theater, seen on the way.
fn enter(app: &'static str, title: &'static str) -> Vec<Step> {
    vec![
        At(0),
        Head(HEAD),
        Open(app, title, [1920, 1080]),
        At(16),
        At(1000),
        Fullscreen(1, true),
        At(1010),
        At(1200),
        Look(None),
        At(1500),
        Look(Some("prompt")),
        Press(Btn::Answer(1, true)),
        At(1510),
        Look(None),
        At(2300),
        Look(None),
        At(3000),
        Look(None),
        At(4000),
        Look(None),
    ]
}
/// And its menu, with this panel open.
fn menu(at: u32, panel: Option<Panel>) -> Vec<Step> {
    let mut steps = vec![Menu, At(at + 10), At(at + 200), Look(None), At(at + 800)];
    if let Some(p) = panel {
        steps.extend([
            Press(Btn::Open(p)),
            At(at + 810),
            At(at + 1000),
            Look(None),
            At(at + 2000),
        ])
    }
    steps
}
/// Someone at the center point, a little lower and to the side.
const HEAD: Matrix = [[1., 0., 0., 0.06], [0., 1., 0., 1.31], [0., 0., 1., 0.05]];
/// Others of a lobby, and the same a moment later.
const ASIDE: [(u16, Matrix); 2] = [(0, HERE), (2, HERE)];
const TURNED: [(u16, Matrix); 2] = [(0, THERE), (2, HERE)];
const HERE: Matrix = [[1., 0., 0., 0.05], [0., 1., 0., -0.1], [0., 0., 1., 0.]];
const THERE: Matrix = [[0.8, 0., -0.6, 0.1], [0., 1., 0., 0.], [0.6, 0., 0.8, -0.1]];
const LONG: &str = "Look at that one, it has the same lamp as the room we were in before, \
    and I would like to know who made it, because the light on the wall behind the chair is \
    just as it was there, down to the little stripes that nobody ever talks about.";
const FILM: [&str; 2] = ["film", "Sprite Fright"];
fn player(id: u32, more: Value) -> Value {
    let mut player = json!({
        "id": id, "playing": true, "app": "Music", "icon": "file:thumbnails/Orrery.png",
        "title": "A long song title that goes on", "artist": "Somebody", "position": 65,
        "length": 240,
    });
    for (key, value) in more.as_object().unwrap() {
        player[key] = value.clone()
    }
    player
}
fn media(items: &[Value]) -> Step {
    Tell(json!({ "event": "media", "items": items }))
}
fn call(people: usize, more: Value) -> Step {
    let people: Vec<_> = (0..people)
        .map(|i| {
            json!({
                "name": (["Ada", "Bo", "Cy", "Dee", "Eli", "Flo"][i % 6]),
                "speaking": i == 1, "muted": i == 2,
                "picture": if i == 0 { "thumbnails/Penthouse.png" } else { "" },
            })
        })
        .collect();
    let mut call = json!({ "event": "call", "state": "live", "name": "General", "people": people });
    for (key, value) in more.as_object().unwrap() {
        call[key] = value.clone()
    }
    Tell(call)
}
fn threads(all: &[(&str, &str)]) -> Step {
    let items: Vec<_> = (all.iter())
        .map(|(title, status)| json!({ "id": title, "title": title, "status": status }))
        .collect();
    Tell(json!({ "event": "threads", "state": "live", "items": items }))
}
/// How they stir the water, at a few places round them, and whether drops fly.
fn stirred(d: &Desktop) -> Option<(bool, [f32; 5])> {
    let (splash, walk) = (d.shell.splash.as_ref()?, d.shell.theater.walk()?);
    let [x, _, z] = walk.at;
    let at = |i: usize| splash.at([x + 0.4 * i as f32, z + 0.2 * i as f32]);
    Some((splash.drops() > 0, std::array::from_fn(at)))
}
fn cases() -> Vec<(&'static str, Vec<Step>)> {
    use crate::ui::shell::{
        activity::Part,
        services::{CallAction, MediaAction},
        share::What,
        theater::{Scene, Side, Tab, TimeOfDay},
    };
    let mut cases = vec![];
    let theater = || {
        let mut steps = enter(FILM[0], FILM[1]);
        steps.extend(menu(4000, Some(Panel::Theater)));
        steps
    };
    // Each room and each of its seats.
    for (i, (name, world)) in [
        ("cinema", World::Cinema),
        ("penthouse", World::Penthouse),
        ("lake", World::Lake),
        ("wave-pool", World::WavePool),
    ]
    .into_iter()
    .enumerate()
    {
        let mut steps = theater();
        steps.extend([
            Press(Btn::Scene(Scene::Room(world))),
            At(6010),
            At(6300),
            Look(None),
            At(7000),
            Look(Some(name)),
            Press(Btn::Side(Side::Seats)),
            At(7001),
            Look(Some(
                [
                    "cinema-seats",
                    "penthouse-seats",
                    "lake-seats",
                    "pool-seats",
                ][i],
            )),
        ]);
        let mut time = 7010;
        let seats = world.plan().seats.len();
        for seat in (0..seats).chain([world.plan().home]) {
            steps.extend([
                Press(Btn::Seat(seat)),
                At(time + 90),
                Look(None),
                At(time + 1000),
                Look(None),
            ]);
            time += 1000
        }
        if world.has_daylight() {
            steps.push(Press(Btn::Side(Side::Scenes)));
            for (time_of_day, name) in [
                (TimeOfDay::Day, "day"),
                (TimeOfDay::Night, "night"),
                (TimeOfDay::Sunset, "sunset"),
            ] {
                steps.extend([
                    Press(Btn::TimeOfDay(time_of_day)),
                    At(time + 700),
                    Look(None),
                    At(time + 2000),
                    Look((world == World::Penthouse).then_some(name)),
                ]);
                time += 2000
            }
        }
        cases.push((name, steps))
    }
    // The switches, halfway and there, on the ticket and on the tiles.
    let mut steps = theater();
    let mut time = 6000;
    let mut press = |steps: &mut Vec<Step>, b, name| {
        steps.extend([
            Hover(Some(b)),
            At(time + 16),
            At(time + 100),
            Look(None),
            Press(b),
            At(time + 150),
            Look(name),
            At(time + 1200),
            Look(None),
            Hover(None),
            At(time + 1210),
            At(time + 1300),
            Look(None),
            At(time + 2000),
        ]);
        time += 2000
    };
    for (i, b) in [Btn::Lights, Btn::Glow, Btn::Lights, Btn::Glow]
        .into_iter()
        .enumerate()
    {
        press(&mut steps, b, (i == 0).then_some("switching"))
    }
    press(&mut steps, Btn::Tab(Tab::Ambient), Some("ambient"));
    for e in Environment::ALL {
        let name = (e == Environment::Black).then_some("tiles");
        press(&mut steps, Btn::Scene(Scene::Ambient(e)), name)
    }
    for b in [
        Btn::Lights,
        Btn::Glow,
        Btn::Volume(1),
        Btn::Volume(-4),
        Btn::Volume(-9),
        Btn::Volume(1),
    ] {
        press(&mut steps, b, None)
    }
    press(&mut steps, Btn::Side(Side::Seats), Some("screen"));
    press(&mut steps, Btn::Curve, None);
    for step in [1, 1, 1, 1, 1, 1, -1, -1, -1, -1, -1, -1, -1, -1, -1] {
        press(&mut steps, Btn::Size(step), None)
    }
    for b in [
        Btn::Curve,
        Btn::Side(Side::Scenes),
        Btn::Tab(Tab::Rooms),
        Btn::Scene(Scene::Room(World::Penthouse)),
        Btn::Open(Panel::Theater),
    ] {
        press(&mut steps, b, None)
    }
    cases.push(("switches", steps));
    // Walking in each room, up its steps and against its walls, and back into
    // the seat.
    let mut steps = theater();
    steps.push(Head(Pose::aimed([0.1, 1.3, 0.2], 0.4, 0.3)));
    let mut time = 7000;
    for world in World::ALL {
        steps.extend([Press(Btn::Scene(Scene::Room(world))), At(time)]);
        time += 1000;
        steps.push(At(time));
        for (push, frames) in [
            ([0.3, 0.8], 60),
            ([1., 0.], 90),
            ([0.05, 0.], 5),
            ([-0.7, -0.7], 200),
        ] {
            steps.push(Walk(push));
            for _ in 0..frames {
                time += 20;
                steps.push(At(time))
            }
            steps.push(Look(None))
        }
        steps.push(Walk([0.; 2]));
        if world == World::Cinema {
            steps.extend([
                Press(Btn::Side(Side::Seats)),
                At(time + 20),
                Look(Some("stood")),
                Press(Btn::Side(Side::Scenes)),
            ])
        }
        steps.extend([
            Press(Btn::Seat(world.plan().home)),
            At(time + 100),
            Look(None),
            At(time + 600),
            Look(None),
        ]);
        time += 1000
    }
    cases.push(("walks", steps));
    // Up and down with Y, jumping and running with the menu away, and the menu
    // where they look then.
    let mut steps = theater();
    steps.push(Head(Pose::aimed([0.1, 0.8, 0.2], 0.4, 0.1)));
    let mut time = 7000;
    let go = |steps: &mut Vec<Step>, time: &mut u32, frames| {
        for _ in 0..frames {
            *time += 20;
            steps.push(At(*time))
        }
        steps.push(Look(None))
    };
    for world in World::ALL {
        steps.extend([Press(Btn::Scene(Scene::Room(world))), At(time), Menu]);
        go(&mut steps, &mut time, 60);
        steps.push(Tap);
        go(&mut steps, &mut time, 60);
        steps.extend([Head(Pose::aimed([0.2, 1.1, 0.1], 1.2, 0.)), Tap]);
        go(&mut steps, &mut time, 3);
        go(&mut steps, &mut time, 40);
        steps.push(Tap);
        go(&mut steps, &mut time, 60);
        steps.push(Jump);
        go(&mut steps, &mut time, 10);
        steps.extend([Run([0.1, 1.]), Jump]);
        go(&mut steps, &mut time, 60);
        steps.push(Run([-1., -0.2]));
        go(&mut steps, &mut time, 150);
        steps.extend([Walk([0.; 2]), Tap]);
        go(&mut steps, &mut time, 40);
        steps.push(Menu);
        go(&mut steps, &mut time, 30);
        steps.push(Press(Btn::Seat(world.plan().home)));
        go(&mut steps, &mut time, 30);
    }
    steps.push(Look(Some("called")));
    cases.push(("leaps", steps));
    // Off the deck by the lake, looking up, until they are back in their seat.
    let mut steps = theater();
    let mut time = 7000;
    steps.extend([
        Head(Pose::aimed([0.1, 1.1, 0.2], 0.4, 0.5)),
        Press(Btn::Scene(Scene::Room(World::Lake))),
        At(time),
        Menu,
    ]);
    go(&mut steps, &mut time, 60);
    // They hold the stick all the while, which walks them nowhere once they
    // are back.
    for name in ["on-deck", "falling", "word", "lying", "waking", "back"] {
        for _ in 0..50 {
            steps.push(Run([0., 1.]));
            go(&mut steps, &mut time, 1)
        }
        steps.push(Look(Some(name)))
    }
    cases.push(("falls", steps));
    // Out of the living room onto the deck, where the film goes too, and back
    // to bed.
    let mut steps = theater();
    steps.extend([
        Press(Btn::Scene(Scene::Room(World::Penthouse))),
        Press(Btn::Side(Side::Seats)),
        At(6500),
        Press(Btn::Seat(4)),
        At(7500),
    ]);
    let mut time = 7500;
    for (name, push, frames) in [
        ("getting-up", [1., 0.], 25),
        ("walking", [1., 0.], 105),
        ("carried", [0., -1.], 70),
        ("outside", [1., 0.], 100),
    ] {
        steps.push(Walk(push));
        for _ in 0..frames {
            time += 20;
            steps.push(At(time));
        }
        steps.push(Look(Some(name)))
    }
    steps.extend([
        Walk([0.; 2]),
        Press(Btn::Seat(7)),
        At(time + 100),
        Look(None),
        At(time + 1000),
        Look(Some("in-bed")),
        // Whoever sits down looking elsewhere has all of it ahead there.
        Head(Pose::aimed([0.1, 1.1, 0.2], 0.9, -0.4)),
        Press(Btn::Seat(5)),
        At(time + 1100),
        Look(None),
        At(time + 1160),
        At(time + 1200),
        Look(None),
        At(time + 2000),
        Look(Some("turned")),
    ]);
    cases.push(("carries", steps));
    // The cabin is on the plan as well, beside the deck, and has its own film.
    let mut steps = theater();
    steps.extend([
        Press(Btn::Scene(Scene::Room(World::Lake))),
        Press(Btn::Side(Side::Seats)),
        At(6500),
        Look(Some("stillwater-seats")),
        Press(Btn::Seat(9)),
        At(6700),
        At(7600),
        Look(Some("cabin-sofa")),
        Press(Btn::Seat(12)),
        At(7800),
        At(8600),
        Look(Some("cabin-stool")),
    ]);
    cases.push(("cabin", steps));
    // Chairs that hands point at, seated with the menu out and stood up.
    let mut steps = theater();
    let mut time = 6000;
    for (world, name) in [
        (World::Cinema, "chairs"),
        (World::Penthouse, "penthouse-chairs"),
        (World::Lake, "lake-chairs"),
        (World::WavePool, "pool-chairs"),
    ] {
        steps.extend([
            Press(Btn::Scene(Scene::Room(world))),
            At(time + 10),
            At(time + 1000),
        ]);
        time += 1000;
        for walks in [false, true] {
            if walks {
                steps.push(Walk([0., -1.]));
                for _ in 0..40 {
                    // They are up between two of these, not right at one.
                    time += 21;
                    steps.push(At(time))
                }
            }
            for i in 0..10 {
                let turn = i as f32 * std::f32::consts::TAU / 10.;
                let hand = |x: f32, turn, down| Some(Pose::aimed([x, 1.1, 0.], turn, down));
                time += 20;
                steps.extend([
                    Point([hand(-0.2, turn + 0.4, -0.5), hand(0.25, turn, -0.25)]),
                    At(time),
                    Look((i == 5 && !walks).then_some(name)),
                ])
            }
        }
        steps.push(Point([None; 2]))
    }
    cases.push(("chairs", steps));
    // A tube from its pile by the pool, out onto the water with it, and back.
    let mut steps = theater();
    let mut time = 8000;
    steps.extend([
        Head(Pose::aimed([0.1, 1.1, 0.2], 0., 0.)),
        Press(Btn::Scene(Scene::Room(World::WavePool))),
        At(6500),
        Press(Btn::Seat(0)),
        At(7500),
        Menu,
        At(time),
    ]);
    let hand = |down| Some(Pose::aimed([0.1, 1.0, 0.1], -1.4, down));
    let points = |steps: &mut Vec<Step>, name| {
        steps.extend([Point([None, hand(-0.3)]), Look(name), Point([None; 2])])
    };
    let go = |steps: &mut Vec<Step>, time: &mut u32, push, frames| {
        steps.push(Walk(push));
        for _ in 0..frames {
            *time += 20;
            steps.push(At(*time))
        }
        steps.push(Look(None))
    };
    go(&mut steps, &mut time, [-1., 0.], 125);
    points(&mut steps, Some("tubes"));
    steps.extend([Tap, Look(None)]);
    points(&mut steps, Some("tube-on"));
    go(&mut steps, &mut time, [1., 0.], 120);
    for _ in 0..6 {
        go(&mut steps, &mut time, [0., 1.], 60)
    }
    for _ in 0..6 {
        go(&mut steps, &mut time, [0.; 2], 60)
    }
    // Without it they sink a little. Then they kick, and come down with a splash.
    steps.push(Press(Btn::Item(0)));
    go(&mut steps, &mut time, [0.; 2], 60);
    steps.push(Jump);
    for _ in 0..12 {
        go(&mut steps, &mut time, [0.; 2], 5)
    }
    steps.extend([
        Press(Btn::Item(0)),
        Press(Btn::Seat(3)),
        At(time + 100),
        Look(None),
        At(time + 1000),
        Look(None),
    ]);
    cases.push(("tubes", steps));
    // Turning, being faced, and leaving.
    let (s, c) = 60f32.to_radians().sin_cos();
    let mut steps = theater();
    steps.extend([
        Turn(1.),
        At(6040),
        At(6080),
        At(6120),
        Look(None),
        Turn(0.7),
        At(6160),
        At(6200),
        Look(None),
        Turn(0.),
        At(6240),
        Look(None),
        At(6500),
        Look(None),
        Head([[0.8, 0., 0.6, 0.3], [0., 1., 0., 1.4], [-0.6, 0., 0.8, 0.1]]),
        Press(Btn::Recenter),
        At(6700),
        Look(None),
        At(7200),
        Look(None),
        Head([[1., 0., 0., 0.3], [0., c, -s, 0.6], [0., s, c, 0.1]]),
        Press(Btn::Recenter),
        At(7400),
        Look(None),
        At(8000),
        Look(None),
        Press(Btn::Scene(Scene::Room(World::Penthouse))),
        Press(Btn::Seat(7)),
        At(8100),
        Look(None),
        At(9000),
        Look(None),
        Press(Btn::Exit),
        At(9100),
        Look(None),
        At(9700),
        Look(None),
        At(11000),
        Look(None),
        Fullscreen(1, true),
        At(11100),
        At(12000),
        Hover(Some(Btn::Answer(1, false))),
        At(12010),
        At(12500),
        Look(None),
        Press(Btn::Answer(1, false)),
        At(12600),
        Look(None),
        At(13000),
        Look(None),
    ]);
    cases.push(("away", steps));
    // What plays: on the screen, and beside it.
    let screen = |more: Value| {
        let mut base = json!({ "screen": true, "seeks": true, "volume": true, "length": 5400 });
        for (key, value) in more.as_object().unwrap() {
            base[key] = value.clone()
        }
        player(1, base)
    };
    let mut steps = enter(FILM[0], "");
    steps.extend(menu(4000, None));
    steps.extend([
        Look(Some("screen-pill")),
        media(&[screen(json!({}))]),
        At(5000),
        Look(Some("film")),
        Tell(json!({ "event": "cinema", "active": true })),
        media(&[screen(json!({ "playing": false, "position": 4000 }))]),
        At(5100),
        Look(Some("cinema")),
        Tell(json!({ "event": "cinema", "unavailable": "Install swh-plugins" })),
        media(&[
            screen(json!({ "volume": false })),
            player(
                2,
                json!({ "skips": true, "art": "thumbnails/Penthouse.png", "volume": true }),
            ),
            player(
                3,
                json!({ "artist": "", "title": "", "length": 0, "icon": "no-such-icon" }),
            ),
        ]),
        At(5200),
        Look(None),
        At(6000),
        Look(Some("players")),
        Hover(Some(Btn::Media(2, MediaAction::Toggle))),
        At(6010),
        At(6100),
        Look(None),
        At(6500),
        Look(None),
        Press(Btn::Activity(Part::Player(2))),
        At(6510),
        At(6600),
        Look(None),
        At(7300),
        Look(Some("player")),
        Press(Btn::Activity(Part::Player(3))),
        At(7310),
        At(7400),
        Look(None),
        At(8000),
        Look(Some("no-art")),
        media(&[screen(json!({}))]),
        At(8010),
        At(8100),
        Look(None),
        At(9000),
        Look(None),
        media(&[
            player(
                4,
                json!({ "title": "Ünïcödé — 日本語 🎵 and more", "art": "/nowhere.png" }),
            ),
            player(
                5,
                json!({ "position": 3600, "length": 7325, "seeks": true }),
            ),
            player(6, json!({})),
            player(7, json!({})),
            player(8, json!({})),
        ]),
        At(9010),
        At(9900),
        Look(Some("many")),
        Press(Btn::Activity(Part::Player(5))),
        At(9910),
        At(10900),
        Look(None),
        Press(Btn::Decline),
        At(10910),
        At(11000),
        Look(None),
    ]);
    cases.push(("players", steps));
    // A call, its people and its panel.
    let mut steps = enter(FILM[0], FILM[1]);
    steps.extend(menu(4000, None));
    let mut time = 5000;
    for (people, more, name) in [
        (1, json!({ "name": "" }), None),
        (4, json!({}), Some("call")),
        (5, json!({ "muted": true }), None),
        (
            9,
            json!({ "deafened": true, "name": "A channel with quite a name" }),
            Some("crowd"),
        ),
    ] {
        let b = Btn::Call(CallAction::Mute);
        steps.extend([
            call(people, more),
            At(time + 10),
            At(time + 100),
            Look(None),
            At(time + 900),
            Look(name),
            Press(Btn::Activity(Part::Call)),
            Hover(Some(b)),
            At(time + 910),
            At(time + 1000),
            Look(None),
            At(time + 1900),
            Look(name),
            Press(Btn::Activity(Part::Call)),
            Hover(None),
            At(time + 1910),
            At(time + 2900),
        ]);
        time += 3000
    }
    steps.extend([
        Press(Btn::Activity(Part::Call)),
        At(time + 500),
        Tell(json!({ "event": "call", "state": "" })),
        At(time + 510),
        At(time + 600),
        Look(None),
        At(time + 1500),
        Look(None),
    ]);
    cases.push(("call", steps));
    // Threads, and one of them read.
    let mut steps = enter(FILM[0], FILM[1]);
    steps.extend(menu(4000, None));
    let thread = |id: &str, items: Value, since: Option<f64>| {
        Tell(json!({ "event": "thread", "id": id, "items": items, "since": since }))
    };
    let sample: Vec<_> = (talk::tests::sample().iter())
        .map(|m| json!({ "mine": m.mine, "text": m.text }))
        .collect();
    let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH);
    let since = now.unwrap().as_secs_f64() - 7391.5;
    steps.extend([
        threads(&[
            ("Pick a color for the bar", "input"),
            ("Penthouse bedroom", "working"),
            ("A thread with a title that does not fit", "done"),
        ]),
        At(5000),
        At(5100),
        Look(None),
        At(6000),
        Look(Some("threads")),
        Press(Btn::Activity(Part::Thread(1))),
        At(6010),
        At(6100),
        Look(None),
        At(7000),
        Look(Some("loading")),
        thread("Penthouse bedroom", json!(sample), Some(since)),
        At(7010),
        Look(Some("thread")),
        Stick(-1., 40),
        At(7900),
        Look(None),
        Stick(-1., 200),
        At(12000),
        Look(Some("top")),
        Stick(1., 60),
        At(13300),
        Look(None),
        Press(Btn::Activity(Part::Thread(0))),
        At(13310),
        thread(
            "Pick a color for the bar",
            json!([
                { "mine": true, "text": "1. a\n   1. b\n      1. c\n\n   text\n\nand `code` in a line that is long enough to wrap around" },
                { "mine": false, "text": "- [ ] a\n- [x] b\n\n***bold*** ~~gone~~ [x](https://a.b) <b>x</b>\n\n---\n\n### Three\n\n    indented" },
            ]),
            None,
        ),
        At(13400),
        At(14000),
        Look(Some("other")),
        threads(&[
            ("a", "approval"),
            ("b", "failed"),
            ("c", "preparing"),
            ("d", "waiting"),
            ("e", "woke"),
        ]),
        At(14010),
        At(15000),
        Look(None),
        Press(Btn::Decline),
        At(15010),
        At(16000),
        Look(Some("statuses")),
        call(3, json!({})),
        media(&[player(2, json!({})), player(3, json!({})), player(4, json!({}))]),
        At(16010),
        At(17000),
        Look(Some("everything")),
    ]);
    cases.push(("threads", steps));
    // Windows opened beside the screen, traded with it, and shown to others.
    let ask = |id: u32, view: bool, windows: bool| {
        Tell(json!({
            "event": "share", "id": id, "pid": 0, "what": null, "view": view, "windows": windows,
        }))
    };
    let mut steps = enter(FILM[0], FILM[1]);
    steps.extend(menu(4000, None));
    steps.extend([
        Open(
            "chat",
            "A chat with a title far too long for its pill",
            [1200, 800],
        ),
        At(5000),
        At(5400),
        Look(None),
        At(6000),
        Look(Some("mini")),
        Open("notes", "Notes", [800, 900]),
        At(6010),
        At(7000),
        Resize(2, [1024, 640]),
        Resize(3, [1024, 640]),
        Hover(Some(Btn::Swap(2))),
        At(7010),
        At(7500),
        Look(Some("minis")),
        Press(Btn::Swap(2)),
        At(7600),
        Look(None),
        At(7800),
        Look(None),
        At(8500),
        Look(None),
        // One of them goes into its icon and comes back.
        Press(Btn::Minimize(3)),
        At(8510),
        At(8800),
        Look(None),
        At(9100),
        Look(None),
        At(9400),
        Look(None),
        Press(Btn::Entry(0)),
        At(9600),
        Look(None),
        At(10400),
        Look(None),
        Press(Btn::Close(3)),
        Shut(3),
        At(10510),
        At(10700),
        Look(None),
        At(11500),
        Look(None),
        Hover(None),
        ask(7, false, true),
        At(11510),
        At(11700),
        Look(None),
        At(12500),
        Look(Some("share")),
        Press(Btn::Pick(What::Window(1))),
        Live(7),
        At(12510),
        At(13500),
        Look(Some("shared")),
        ask(8, true, true),
        At(13510),
        At(14500),
        Look(Some("share-or-view")),
        Press(Btn::Decline),
        ask(9, true, false),
        At(14510),
        At(14520),
        At(15500),
        Look(Some("question")),
        Press(Btn::Pick(What::View)),
        Live(9),
        At(15510),
        At(16500),
        Look(None),
        Press(Btn::Unshare(7)),
        At(16510),
        At(16600),
        Look(None),
        At(17500),
        Look(None),
        Menu,
        At(17510),
        At(17600),
        Look(None),
        At(18500),
        Look(None),
        Menu,
        At(18510),
        At(19500),
        Shut(2),
        At(19510),
        At(20000),
        Look(None),
        At(21500),
        Look(None),
    ]);
    cases.push(("windows", steps));
    // Someone else's lobby, whose host decides about the room.
    // We are the second, and stay where we are.
    const MANY: &[(&str, usize)] = &{
        let mut all = [("a", 0); 12];
        all[1].1 = 17;
        all
    };
    const FOUR: &[(&str, usize)] = &[
        ("Pxl", 18),
        ("Fox", 17),
        ("Someone with a long name", 3),
        ("Ada", 5),
    ];
    let three = &FOUR[..3];
    let mut steps = theater();
    steps.extend([
        Hover(Some(Btn::Lobby(lobby::Act::Type(lobby::Field::Code)))),
        At(6100),
        At(6300),
        Look(Some("lobby-join")),
        Hover(None),
        Lobby(Some(1), three),
        At(6310),
        At(6400),
        Look(None),
        At(6500),
        Look(None),
        At(7500),
        Look(Some("lobby-guest")),
        Others(&ASIDE, &[]),
        At(7600),
        Look(None),
        Others(&TURNED, &[(0, 0.7), (2, 0.4)]),
        Films(2, THERE),
        Say(0, "Look at that one"),
        At(7640),
        Look(None),
        At(7800),
        Look(None),
        Say(0, LONG),
        At(8600),
        Look(Some("lobby-speaking")),
        Others(&TURNED, &[]),
        Mute(0),
        At(8650),
        Look(None),
        At(8700),
        At(8750),
        At(8900),
        Look(Some("lobby-muted")),
        Press(Btn::Lobby(lobby::Act::Who(2))),
        Hover(Some(Btn::Lobby(lobby::Act::Volume(-1)))),
        At(8902),
        Look(Some("lobby-person")),
        Hover(None),
        Press(Btn::Lobby(lobby::Act::Volume(1))),
        Press(Btn::Lobby(lobby::Act::Volume(1))),
        At(8904),
        Look(None),
        Press(Btn::Lobby(lobby::Act::Quiet)),
        At(8906),
        Look(Some("lobby-quiet")),
        Press(Btn::Volume(-3)),
        Press(Btn::Lobby(lobby::Act::Everyone)),
        At(8908),
        Look(Some("lobby-unheard")),
        // Together they stay in a room.
        Press(Btn::Scene(Scene::Ambient(Environment::Black))),
        At(8910),
        At(10400),
        Look(Some("lobby-indoors")),
        Lobby(Some(1), MANY),
        Others(&TURNED, &[]),
        At(10410),
        Look(None),
        // Leaving theater leaves them, so it asks.
        Press(Btn::Exit),
        At(10411),
        At(10500),
        Look(None),
        At(11200),
        Hover(Some(Btn::Lobby(lobby::Act::Exit))),
        At(11300),
        Look(Some("lobby-leave")),
        Hover(None),
        Press(Btn::Lobby(lobby::Act::Stay)),
        At(11310),
        At(11400),
        Look(None),
        At(12400),
        // Some go, and others come.
        Lobby(Some(1), three),
        Others(&TURNED, &[]),
        At(12410),
        Look(None),
        Lobby(Some(1), FOUR),
        Others(&TURNED, &[]),
        At(12420),
        At(12600),
        Look(None),
        At(13400),
        Look(Some("lobby-joined")),
        At(16950),
        At(17100),
        Look(None),
        At(17500),
        Look(None),
        Lobby(None, &[]),
        At(17520),
        At(17700),
        Look(None),
        At(18500),
        Look(None),
    ]);
    cases.push(("lobby", steps));
    // Our camera, in the hand and out of it.
    let hold = |yaw, rise| Pose::aimed(Pose(HEAD).origin(), yaw, rise);
    let press = |act| Press(Btn::Camera(act));
    let mut steps = theater();
    steps.extend([
        press(camera::Act::Toggle),
        At(6010),
        At(6100),
        Look(None),
        At(7000),
        Look(Some("camera")),
        Hover(Some(Btn::Camera(camera::Act::Take))),
        At(7100),
        Look(None),
        press(camera::Act::Take),
        At(7110),
        At(7200),
        Look(Some("camera-taken")),
        Hover(Some(Btn::Camera(camera::Act::Close))),
        press(camera::Act::Flip),
        press(camera::Act::Zoom(1)),
        press(camera::Act::Timer),
        At(7700),
        Look(Some("camera-counts")),
        At(9900),
        Look(None),
        Hover(None),
        press(camera::Act::Timer),
        press(camera::Act::Zoom(-1)),
        press(camera::Act::Zoom(-1)),
        press(camera::Act::Zoom(-1)),
        Grip(hold(0., 0.), true),
        At(9910),
        Look(None),
    ]);
    for i in 1..=12 {
        steps.push(Grip(hold(i as f32 * 0.05, i as f32 * 0.03), true));
        steps.push(At(9910 + i * 20));
    }
    steps.extend([
        Look(None),
        Grip(hold(0.6, 0.36), false),
        At(10160),
        At(10300),
        Look(None),
        press(camera::Act::Drone),
        At(11000),
        Look(Some("camera-drone")),
    ]);
    for i in 1..=20 {
        steps.push(Fly([[0.4, 1.], [-0.7, 0.6]], i > 12));
        steps.push(At(11000 + i * 20));
    }
    steps.extend([
        Look(None),
        Walk([0., 1.]),
        At(11500),
        Look(None),
        press(camera::Act::Flip),
        Hover(Some(Btn::Camera(camera::Act::Land))),
        press(camera::Act::Drone),
        At(11600),
        Look(Some("camera-left")),
        Hover(None),
        // Its panel has the lasers.
        Menu,
        Press(Btn::Open(Panel::Theater)),
        At(11610),
        At(12600),
        Look(Some("camera-behind")),
        Press(Btn::Open(Panel::Theater)),
        press(camera::Act::Land),
        At(12610),
        Look(None),
        press(camera::Act::Close),
        At(12700),
        Look(None),
        At(13400),
        Look(None),
    ]);
    cases.push(("camera", steps));
    // The taskbar and what stands over it, in the hand.
    const LOW: f32 = -0.47;
    let mut steps = theater();
    steps.extend([Grip(hold(0., LOW), true), At(6010), Look(None)]);
    for i in 1..=30 {
        let far = i as f32 * 0.03;
        steps.push(Grip(hold(far, LOW + far * -0.3), true));
        steps.push(At(6010 + i * 20));
        if i % 10 == 0 {
            steps.push(Look(None))
        }
    }
    steps.extend([
        Grip(hold(0.9, LOW - 0.27), false),
        At(6650),
        Look(None),
        At(7500),
        Look(None),
        Press(Btn::Recenter),
        At(7510),
        At(7700),
        Look(None),
        At(9000),
        Look(None),
    ]);
    cases.push(("held", steps));
    // What we wear.
    let mut steps = theater();
    let dress = |act| Press(Btn::Dress(act));
    steps.extend([
        Press(Btn::Open(Panel::Dressing)),
        At(6010),
        At(6200),
        Look(None),
        At(7000),
        Look(Some("dressing-room")),
        dress(dressing::Act::Avatar(0)),
        Hover(Some(Btn::Dress(dressing::Act::Avatar(0)))),
        At(7010),
        At(7300),
        Look(Some("dressing-room-lit")),
        Hover(None),
        Wardrobe(json!([
            { "id": "hat", "name": "Hat", "kind": "accessory" },
            { "id": "shirt", "name": "Shirt", "kind": "clothes", "outfit": "Suit", "on": true },
            { "id": "tie", "name": "Tie", "kind": "clothes", "outfit": "Suit" },
            { "id": "sleeves", "name": "Rolled sleeves", "kind": "toggle", "outfit": "Suit" },
            { "id": "coat", "name": "Coat", "kind": "clothes", "outfit": "Rain" },
            { "id": "scarf", "name": "Scarf", "kind": "clothes" },
        ])),
        At(7305),
        Look(Some("dressing-room-outfits")),
        dress(dressing::Act::Outfit(0)),
        At(7306),
        Look(Some("dressing-room-outfit")),
        dress(dressing::Act::Wear),
        dress(dressing::Act::Item(3)),
        Hover(Some(Btn::Dress(dressing::Act::Strip))),
        At(7307),
        Look(Some("dressing-room-worn")),
        Hover(None),
        dress(dressing::Act::Strip),
        At(7308),
        Look(None),
        dress(dressing::Act::Item(2)),
        dress(dressing::Act::Back),
        At(7309),
        Look(None),
        Press(Btn::Open(Panel::Theater)),
        At(7310),
        At(7500),
        Look(None),
        At(8500),
        Look(None),
    ]);
    cases.push(("dressing", steps));
    // Windows of the desktop pulled down beside the screen, and back again.
    let mut steps = vec![At(0), Open("chat", "Chat", [1000, 700]), At(16), At(900)];
    steps.extend([
        Open(FILM[0], FILM[1], [1600, 900]),
        At(1000),
        At(2000),
        Fullscreen(2, true),
        At(2010),
        At(2500),
        Look(None),
        Press(Btn::Answer(2, true)),
        At(2510),
        At(5000),
        Menu,
        At(5010),
        At(6000),
        Look(Some("icons")),
        Press(Btn::Entry(0)),
        At(6100),
        Look(None),
        At(6300),
        Look(None),
        At(7000),
        Look(None),
        Press(Btn::Exit),
        At(7100),
        Look(None),
        At(8000),
        Look(None),
        At(9500),
        Look(None),
    ]);
    cases.push(("pulled", steps));
    cases
}
#[test]
#[ignore = "Vulkan"]
fn export_web() -> Result<()> {
    // `bun run sync` says where to. Without, it is only played.
    let kept = std::env::var_os("VERON_WEB_UI").map(PathBuf::from);
    let dir = (kept.clone())
        .unwrap_or_else(|| std::env::temp_dir().join(format!("veron-web-{}", std::process::id())));
    for part in ["", "cases", "pictures", "icons", "previews"] {
        std::fs::create_dir_all(dir.join(part))?
    }
    crate::icons::register_font();
    assert!(
        set_in(FONT)?,
        "{FONT} is not installed, and another font would be measured"
    );
    let art = "thumbnails/Penthouse.png";
    for size in [30., 84., 28.] {
        crate::icons::wait(art, art_size([size; 2]))
    }
    let save = |name: &str, value: &Value| {
        std::fs::write(dir.join(name), serde_json::to_vec(value)?).map_err(anyhow::Error::from)
    };
    let mut export = Export {
        dir: dir.clone(),
        texts: Default::default(),
        pictures: vec![],
        icons: Default::default(),
    };
    let mut names = vec![];
    for (name, steps) in cases() {
        save(
            &format!("cases/{name}.json"),
            &play(&mut export, name, steps)?,
        )?;
        names.push(name)
    }
    let texts = (export.texts.iter())
        .map(|t| set(t))
        .collect::<Result<_>>()?;
    let glyphs: serde_json::Map<_, _> = (Glyph::ALL.iter())
        .map(|g| (format!("{g:?}"), g.svg().into()))
        .collect();
    let png = |file: PathBuf, bytes: &[u8]| std::fs::write(file, bytes);
    for e in Environment::ALL {
        if let Some(picture) = e.thumbnail() {
            png(dir.join(format!("previews/{}.png", e.name())), picture)?
        }
    }
    for room in World::ALL {
        png(
            dir.join(format!("previews/{}.png", room.name())),
            room.thumbnail(),
        )?
    }
    let mut icons = serde_json::Map::new();
    for (i, app) in export.icons.iter().enumerate() {
        let Some(icon) = crate::icons::icon(app) else {
            continue;
        };
        let size = [icon.width(), icon.height()];
        let file = format!("icons/{i}.rgba");
        let mut pixels = vec![];
        icon.with_data(|data| pixels.extend_from_slice(data))?;
        std::fs::write(dir.join(&file), pixels)?;
        icons.insert(app.clone(), json!({ "file": file, "size": size }));
    }
    let measured: Vec<_> = talk::MEASURED.lock().unwrap().drain(..).collect();
    save("glyphs.json", &Value::Object(glyphs))?;
    save("texts.json", &Value::Array(texts))?;
    save("pictures.json", &json!(export.pictures))?;
    save("measured.json", &json!(measured))?;
    save(
        "index.json",
        &json!({
            "cases": names, "icons": icons, "art": [art],
            "twelve": clock_time().contains('M'),
            "environments": Environment::ALL.map(|e| json!({
                "key": e, "name": e.name(), "picture": e.thumbnail().is_some(),
            })),
        }),
    )?;
    if kept.is_none() {
        std::fs::remove_dir_all(dir)?
    }
    Ok(())
}
