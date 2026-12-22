use smithay::{
    backend::renderer::utils::{Buffer, CommitCounter, RendererSurfaceStateUserData},
    desktop::{
        PopupManager, Window as ShellWindow, WindowSurfaceType, utils::under_from_surface_tree,
    },
    reexports::wayland_server::protocol::wl_surface::WlSurface,
    utils::{Logical, Point, Rectangle, Transform},
    wayland::compositor::{TraversalAction, with_surface_tree_upward},
};
use std::collections::{BTreeMap, VecDeque};

pub type Id = u64;
pub use crate::geom::Matrix;
use crate::geom::{M, PIXELS_PER_METER, Pose, SCALE};
#[derive(Debug, Clone, Copy)]
pub enum Mode {
    Fullscreen,
    Maximized,
}
#[derive(Debug, Clone, Copy)]
pub enum Action {
    /// Either trigger: a left click. A quick grip tap right-clicks.
    Click,
    Voice,
    Radial,
    Taskbar,
    Grab,
    Face,
    /// The left stick, pressed.
    Run,
}
impl Action {
    pub const ALL: [Self; 7] = [
        Self::Click,
        Self::Voice,
        Self::Radial,
        Self::Taskbar,
        Self::Grab,
        Self::Face,
        Self::Run,
    ];
}
#[derive(Debug)]
#[allow(dead_code)] // Protocol events for desktop consumers.
pub enum Event {
    Mapped(Id, [i32; 2]),
    Unmapped(Id),
    Resized(Id, [i32; 2]),
    Requested(Id, Mode, bool),
    Hit(usize, Option<(Id, [f64; 2])>),
    Button(Action, bool),
}

pub enum Command {
    Size(Id, i32, i32),
    Focus(Option<Id>),
    /// Linux evdev key number, pressed state and monotonic milliseconds.
    Key(u16, bool, u32),
    Close(Id),
    /// Put the window in the state or out of it. Size is independent.
    Respond(Id, Mode, bool),
    /// veron puts this on the clipboard, for its windows and the host.
    Copy(crate::clipboard::Contents),
    /// veron wants the text on the clipboard.
    Paste(std::sync::mpsc::Sender<String>),
}
pub struct Layer {
    pub surface: WlSurface,
    pub buffer: Buffer,
    pub commit: CommitCounter,
    pub rect: Rectangle<i32, Logical>,
    pub src: Rectangle<f64, Logical>,
    pub transform: Transform,
}
impl PartialEq for Layer {
    fn eq(&self, o: &Self) -> bool {
        self.surface == o.surface
            && self.commit == o.commit
            && self.rect == o.rect
            && self.src == o.src
            && self.transform == o.transform
            && *self.buffer == *o.buffer
    }
}
fn tree(root: &WlSurface, origin: Point<i32, Logical>, layers: &mut Vec<Layer>) {
    with_surface_tree_upward(
        root,
        origin,
        |_s, states, p| {
            states
                .data_map
                .get::<RendererSurfaceStateUserData>()
                .and_then(|d| d.lock().unwrap().view())
                .map_or(TraversalAction::SkipChildren, |v| {
                    TraversalAction::DoChildren(*p + v.offset)
                })
        },
        |s, states, p| {
            if let Some(d) = states.data_map.get::<RendererSurfaceStateUserData>() {
                let r = d.lock().unwrap();
                if let (Some(v), Some(b)) = (r.view(), r.buffer()) {
                    let size = r.buffer_size().unwrap().to_f64();
                    let src = Rectangle::new(
                        (v.src.loc.x / size.w, v.src.loc.y / size.h).into(),
                        (v.src.size.w / size.w, v.src.size.h / size.h).into(),
                    );
                    layers.push(Layer {
                        surface: s.clone(),
                        buffer: b.clone(),
                        commit: r.current_commit(),
                        rect: Rectangle::new(*p + v.offset, v.dst),
                        src,
                        transform: r.buffer_transform(),
                    });
                }
            }
        },
        |_, _, _| true,
    );
}
pub struct Window {
    pub surface: WlSurface,
    pub shell: ShellWindow,
    pub transform: Matrix,
    pub revision: u64,
    pub layers: Vec<Layer>,
    pub bounds: Rectangle<i32, Logical>,
    pub geometry: Rectangle<i32, Logical>,
    x11_popups: Vec<(WlSurface, Point<i32, Logical>)>,
    pub minimized: bool,
    /// Presentation, written by `Registry::arrange`: size relative to the
    /// client's own, opacity, and curvature (0 flat, 1 a full cylinder).
    pub scale: f32,
    pub opacity: f32,
    pub curve: f32,
    pub order: crate::geom::ZOrder,
    /// The client's process, for audio routing and media controls.
    pub pid: Option<u32>,
}
impl Window {
    pub fn surface_under(
        &self,
        point: impl Into<Point<f64, Logical>>,
        surface_type: WindowSurfaceType,
    ) -> Option<(WlSurface, Point<i32, Logical>)> {
        let point = point.into();
        if surface_type.contains(WindowSurfaceType::POPUP) {
            for (surface, offset) in self.x11_popups.iter().rev() {
                if let Some(hit) = under_from_surface_tree(surface, point, *offset, surface_type) {
                    return Some(hit);
                }
            }
        }
        self.shell.surface_under(point, surface_type)
    }
    /// Whether anything of the window is on screen this frame.
    pub fn visible(&self) -> bool {
        self.opacity > 0.001
    }
    pub fn size(&self) -> [u32; 2] {
        let s = self
            .bounds
            .size
            .to_f64()
            .upscale(SCALE)
            .to_i32_round::<i32>();
        [s.w as u32, s.h as u32]
    }
    /// Where the window itself is in a picture of its bounds this large:
    /// left, top, right and bottom, without shadows.
    pub fn part(&self, [w, h]: [u32; 2]) -> Option<[i32; 4]> {
        let at = (self.geometry.loc - self.bounds.loc)
            .to_f64()
            .upscale(SCALE);
        let size = self.geometry.size.to_f64().upscale(SCALE);
        let within = |v: f64, most: u32| (v.round() as i32).clamp(0, most as i32);
        let (left, top) = (within(at.x, w), within(at.y, h));
        let (right, bottom) = (within(at.x + size.w, w), within(at.y + size.h, h));
        (left < right && top < bottom).then_some([left, top, right, bottom])
    }
    pub fn width_m(&self) -> f32 {
        self.size()[0] as f32 / PIXELS_PER_METER * self.scale
    }
    /// Where the window's picture stands: all of its bounds, which reach
    /// past the geometry the layout places.
    pub fn placement(&self) -> crate::geom::Placement {
        let [w, h] = self.size();
        let width = self.width_m();
        crate::geom::Placement {
            pose: self.picture_pose(),
            size: [width, width * h as f32 / w as f32],
            curve: self.curve,
        }
    }
    /// The nearest size to `size` that the client allows, by its own
    /// minimum and maximum.
    pub fn fit(&self, [x, y]: [i32; 2]) -> [i32; 2] {
        use smithay::desktop::WindowSurface;
        let s = match self.shell.underlying_surface() {
            WindowSurface::Wayland(t) => crate::compositor::constrained(t.wl_surface(), x, y),
            WindowSurface::X11(x11) => crate::x11::constrained(x11, x, y),
        };
        [s.w, s.h]
    }
    /// Whether the client has caught up with everything asked of it: a
    /// Wayland client has acknowledged the last configure and committed a
    /// frame for it. The X server applies an X11 client's configures at
    /// once, and the client folds those it is late for into one redraw.
    pub fn settled(&self) -> bool {
        use smithay::wayland::{compositor::with_states, shell::xdg::XdgToplevelSurfaceData};
        if self.shell.x11_surface().is_some() {
            return true;
        }
        with_states(&self.surface, |s| {
            s.data_map.get::<XdgToplevelSurfaceData>().is_none_or(|d| {
                let d = d.lock().unwrap();
                d.pending_configures().is_empty() && d.current_serial == d.configure_serial
            })
        })
    }
    pub fn picture_pose(&self) -> Matrix {
        let m = self.transform;
        let delta = self.bounds.loc - self.geometry.loc;
        let scale = M * self.scale;
        let x = (delta.x as f32 + (self.bounds.size.w - self.geometry.size.w) as f32 * 0.5) * scale;
        let y =
            -(delta.y as f32 + (self.bounds.size.h - self.geometry.size.h) as f32 * 0.5) * scale;
        Pose(m).translate_local(x, y, 0.)
    }
}
#[derive(Default)]
pub struct Registry {
    pub windows: BTreeMap<Id, Window>,
    next: Id,
    pub desktop: crate::ui::Desktop,
    events: VecDeque<Event>,
    pub(crate) commands: VecDeque<Command>,
    /// The window last given keyboard focus.
    focus: Option<Id>,
}
impl Registry {
    /// Present every window for the current frame time: the stage eases
    /// the layout's arrangement and theater lays its own over it.
    pub fn arrange(&mut self) {
        let d = &mut self.desktop;
        d.stage.arrange(
            &d.layout,
            &mut self.windows,
            &d.shell.theater.floating(),
            d.now,
        );
        crate::ui::shell::theater::apply(self)
    }
    /// Whether the window is meant to be seen and used, whatever its
    /// animation is doing right now.
    pub fn shown(&self, id: Id) -> bool {
        !self.windows[&id].minimized
            && !self.desktop.shell.theater.hides(id)
            && !matches!(self.desktop.layout.drag,Some(crate::layout::Drag::Pill{id:i,..}) if i==id)
    }
    /// Whether the window's picture is needed this frame. One that others are
    /// shown goes on when it is out of sight here.
    pub fn drawn(&self, id: Id) -> bool {
        self.windows[&id].visible() || self.desktop.shell.share.wants(id)
    }
    /// Whether a laser can point at the window now.
    pub fn reachable(&self, id: Id) -> bool {
        self.shown(id) && !self.desktop.shell.theater.watching()
    }
    pub fn emit(&mut self, e: Event) {
        self.events.push_back(e)
    }
    pub fn events(&mut self) -> impl Iterator<Item = Event> + '_ {
        self.events.drain(..)
    }
    /// The window with keyboard focus, while it is open.
    pub fn focused(&self) -> Option<Id> {
        self.focus.filter(|id| self.windows.contains_key(id))
    }
    pub fn command(&mut self, c: Command) {
        if let Command::Focus(id) = c {
            self.focus = id
        }
        self.commands.push_back(c)
    }
    /// Minimize a window, or bring it back. A minimized window and its pill
    /// leave the world for its taskbar icon, freeing their space; it comes
    /// back where it was. Keys stop going to a window out of sight.
    pub fn minimize(&mut self, id: Id, on: bool) {
        let Some(w) = self.windows.get_mut(&id) else {
            return;
        };
        if w.minimized == on {
            return;
        }
        w.minimized = on;
        let l = &mut self.desktop.layout;
        if on {
            l.hide(id);
            if self.focus == Some(id) {
                self.command(Command::Focus(None))
            }
        } else {
            l.show(id)
        }
        self.arrange()
    }
    pub fn request_size(&mut self, id: Id, w: i32, h: i32) {
        self.command(Command::Size(id, w, h))
    }
    pub fn id(&self, s: &WlSurface) -> Option<Id> {
        self.windows
            .iter()
            .find(|(_, w)| w.surface == *s)
            .map(|(id, _)| *id)
    }
    pub fn refresh(
        &mut self,
        surface: &WlSurface,
        shell: ShellWindow,
        x11_popups: Vec<(WlSurface, Point<i32, Logical>)>,
        above: [Option<(&WlSurface, Point<i32, Logical>)>; 2],
        pid: impl FnOnce() -> Option<u32>,
    ) {
        shell.on_commit();
        let mut layers = vec![];
        tree(surface, (0, 0).into(), &mut layers);
        if layers.is_empty() {
            self.remove(surface);
            return;
        }
        let geometry = shell.geometry();
        let mut bounds = shell.bbox_with_popups();
        for (popup, pos) in PopupManager::popups_for_surface(surface)
            .collect::<Vec<_>>()
            .into_iter()
            .rev()
        {
            tree(
                popup.wl_surface(),
                geometry.loc + pos - popup.geometry().loc,
                &mut layers,
            );
        }
        for (popup, offset) in &x11_popups {
            let start = layers.len();
            tree(popup, *offset, &mut layers);
            for l in &layers[start..] {
                if l.rect.size.w > 0 && l.rect.size.h > 0 {
                    bounds = bounds.merge(l.rect);
                }
            }
        }
        for (s, p) in above.into_iter().flatten() {
            let start = layers.len();
            tree(s, p, &mut layers);
            let mut i = start;
            while i < layers.len() {
                if layers[i].rect.overlaps(bounds) {
                    i += 1;
                } else {
                    layers.remove(i);
                }
            }
        }
        let size = [geometry.size.w, geometry.size.h];
        if let Some(id) = self.id(surface) {
            let w = self.windows.get_mut(&id).unwrap();
            w.x11_popups = x11_popups;
            let resized = w.geometry.size != geometry.size;
            if w.layers != layers || w.bounds != bounds || w.geometry != geometry {
                w.revision += 1;
                w.layers = layers;
                w.bounds = bounds;
                w.geometry = geometry;
            }
            if resized {
                if !self.desktop.shell.theater.is_mini(id)
                    && self.desktop.shell.theater.screen != Some(id)
                {
                    self.desktop.layout.set_size(id, size);
                }
                self.arrange();
                self.emit(Event::Resized(id, size))
            }
            return;
        }
        self.next += 1;
        self.windows.insert(
            self.next,
            Window {
                surface: surface.clone(),
                shell,
                transform: [[0.; 4]; 3],
                revision: 1,
                layers,
                bounds,
                geometry,
                x11_popups,
                minimized: false,
                scale: 1.,
                opacity: 0.,
                curve: 0.,
                order: crate::geom::ZOrder::Window,
                pid: pid(),
            },
        );
        // A game's window is for theater's screen, never beside it.
        if self.desktop.shell.theater.active()
            && crate::ui::shell::games::game_of(self, self.next).is_none()
        {
            crate::ui::shell::theater::opened(self, self.next, size)
        } else {
            self.desktop.layout.set_size(self.next, size);
        }
        self.arrange();
        self.emit(Event::Mapped(self.next, size));
    }
    pub fn remove(&mut self, s: &WlSurface) {
        if let Some(id) = self.id(s) {
            self.windows.remove(&id);
            self.desktop.layout.remove(id);
            self.arrange();
            self.emit(Event::Unmapped(id))
        }
    }
}
