//! Shared geometry for drawing and picking. Artwork uses mockup units.
use crate::{
    glyph::Glyph,
    layout::{Drag, Side, Tile, Zone},
    registry::{Matrix, Registry, Window},
};
use anyhow::Result;
use pangocairo::{
    cairo::{self, Context, ImageSurface},
    pango,
};
use std::f64::consts::{FRAC_PI_2, PI};
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Kind {
    Pill,
    Bar,
    Handle,
    Outline,
    Zone(Side),
}
#[derive(Clone, Copy, Debug)]
pub struct Part {
    pub tile: Tile,
    pub kind: Kind,
    pub pose: Matrix,
    pub size: [f32; 2],
    /// Drawn this many times `size`, and this opaque: a pill on its way to
    /// or from the taskbar shrinks and fades, and cannot be pointed at.
    pub scale: f32,
    pub alpha: f32,
    pub flying: bool,
    pub active: bool,
}
impl Part {
    pub fn zone(self) -> Option<Zone> {
        if let Kind::Zone(side) = self.kind {
            Some(Zone(self.tile.id, side))
        } else {
            None
        }
    }
}
/// The pill hangs this far below its window.
pub const PILL_GAP: f32 = 0.055;
/// Chrome stands this far in front of its window.
const LIFT: f32 = 0.002;
/// The resize handle: a rounded ⌟ round a window's bottom-right corner. Its
/// picture is a square of side `HANDLE` meters reaching `HANDLE_OUT` past
/// the corner, right and down; the rest of it lies over the window, drawn
/// clear and never pressed.
pub const HANDLE: f32 = 0.1;
const HANDLE_OUT: f32 = 0.045;
/// It is pressed only this far clear of the window's edges, so a press
/// anywhere on the window, its corner included, reaches the client.
const HANDLE_CLEAR: f32 = 0.004;
/// A laser this close to the corner brings the handle in.
const HANDLE_NEAR: f32 = 0.15;
/// The handle stands a little behind the rest of the chrome, so where a
/// narrow window's pill reaches under it, the pill's buttons win.
const HANDLE_LIFT: f32 = 0.0015;
/// How much smaller the handle draws while held.
const HANDLE_PRESS: f32 = 0.12;
/// The sizes the handle asks for, per axis, in logical pixels.
const RESIZE: [f64; 2] = [64., 8192.];
/// The window's corner in the handle's UV.
const HANDLE_CORNER: f32 = (HANDLE - HANDLE_OUT) / HANDLE;
/// A group's bar is a thin line. It is held this far past its ends, above it,
/// short of the pill, and below it, short of a window standing there.
const BAR_REACH: [f32; 3] = [0.05, 0.036, 0.032];
/// How far a dashed outline stands out from the window it surrounds.
const OUTLINE: f32 = 0.018;
pub fn parts(r: &Registry) -> Vec<Part> {
    let l = &r.desktop.layout;
    let mut out = vec![];
    for &t in &r.desktop.stage.tiles {
        let [w, h] = l.size(t.id);
        // The window's own chrome hangs in its plane, tilted with it.
        let window = l.room(t.at);
        let mut add = |kind, size, pose: Matrix, active| {
            out.push(Part {
                tile: t,
                kind,
                pose,
                size,
                scale: 1.,
                alpha: 1.,
                flying: false,
                active,
            })
        };
        add(Kind::Pill, pill_size(w), pill_pose(window, [w, h]), false);
        if let Some(bar) = t.bar {
            let scale = (w / 0.58).clamp(0.5, 1.);
            add(
                Kind::Bar,
                [0.29 * scale, 0.012 * scale],
                Pose(l.room(bar)).translate_local(0., 0., LIFT),
                t.held,
            )
        }
        // While its handle is held, the new size is previewed about the
        // window's center, where the window grows from, and the handle
        // rides the previewed corner under the laser.
        let resizing = match l.drag {
            Some(Drag::Resize { id, want, .. }) if id == t.id => {
                Some(want.map(|v| v as f32 * crate::geom::M))
            }
            _ => None,
        };
        if let Some(want) = resizing {
            let size = want.map(|v| v + 2. * OUTLINE);
            let pose = Pose(window).translate_local(0., 0., LIFT);
            add(Kind::Outline, size, pose, true)
        }
        if r.shown(t.id) {
            let pose = handle_pose(window, resizing.unwrap_or([w, h]));
            add(Kind::Handle, [HANDLE; 2], pose, false)
        }
    }
    if let Some(Drag::Pill {
        id,
        trail,
        floating,
        hover,
        ..
    }) = l.drag
    {
        let tile = |id, at| Tile {
            id,
            at,
            bar: None,
            held: false,
        };
        for (z, at) in l.zones() {
            let active = hover == Some(z);
            out.push(Part {
                tile: tile(z.0, at),
                kind: Kind::Zone(z.1),
                pose: l.room(at),
                size: l.size(id).map(|n| n * if active { 1.07 } else { 1. }),
                scale: 1.,
                alpha: 1.,
                flying: false,
                active,
            });
        }
        out.push(Part {
            tile: tile(id, Pose(trail.at).within(l.frame())),
            kind: Kind::Pill,
            pose: floating,
            size: [0.63, 0.077],
            scale: 1.,
            alpha: 1.,
            flying: false,
            active: true,
        });
    }
    // Minimized pills fly into their app's taskbar icon and out again.
    for &(t, along) in &r.desktop.stage.flights {
        let size = pill_size(l.size(t.id)[0]);
        let from = pill_pose(l.room(t.at), l.size(t.id));
        let e = Ease::InOut.at(along);
        let (pose, scale) = match crate::ui::shell::icon_of(&r.desktop, t.id) {
            Some((to, width)) => (Pose(from).blend(to, e), 1. + (width / size[0] - 1.) * e),
            None => (from, 1. - 0.5 * e),
        };
        out.push(Part {
            tile: t,
            kind: Kind::Pill,
            pose,
            size,
            scale,
            // It fades as it lands in the icon.
            alpha: 1. - Ease::Out.at((along - 0.7) / 0.3),
            flying: true,
            active: false,
        })
    }
    out
}
/// The size of the pill of a window this wide.
pub fn pill_size(width: f32) -> [f32; 2] {
    let scale = (width / 0.58).clamp(0.5, 1.);
    [0.54 * scale, 0.066 * scale]
}
/// Where the pill of a window hangs, given the window's place and size.
pub fn pill_pose(window: Matrix, [_, h]: [f32; 2]) -> Matrix {
    Pose(window).translate_local(0., -h / 2. - PILL_GAP, LIFT)
}
/// Where a window's resize handle stands, `HANDLE` meters square.
pub fn handle_pose(window: Matrix, [w, h]: [f32; 2]) -> Matrix {
    let center = HANDLE_OUT - HANDLE / 2.;
    Pose(window).translate_local(w / 2. + center, -h / 2. - center, HANDLE_LIFT)
}
/// Where the handle is pressed: an L of its picture's right and bottom,
/// clear of the window, whose own corner is the client's.
pub fn handle_rects() -> [[f32; 4]; 2] {
    let edge = HANDLE_CORNER + HANDLE_CLEAR / HANDLE;
    [[edge, 0., 1. - edge, 1.], [0., edge, 1., 1. - edge]]
}
/// Where the pill's button at `x` is pressed, and its corner radius.
fn button(x: f64) -> ([f32; 4], f32) {
    let [w, h] = PILL.map(|v| v as f32);
    let (d, x) = (BUTTON as f32, x as f32);
    (
        [(x - d / 2.) / w, (h - d) / 2. / h, d / w, d / h],
        d / 2. / h,
    )
}
/// Where a pill is pressed to close its window.
pub fn close_button() -> ([f32; 4], f32) {
    button(CLOSE.1)
}
pub fn label(w: &Window) -> (String, String) {
    if let Some(x) = w.shell.x11_surface() {
        return (x.class(), x.title());
    }
    use smithay::wayland::{compositor::with_states, shell::xdg::XdgToplevelSurfaceData};
    with_states(&w.surface, |s| {
        s.data_map
            .get::<XdgToplevelSurfaceData>()
            .map(|d| {
                let d = d.lock().unwrap();
                (
                    d.app_id.clone().unwrap_or_default(),
                    d.title.clone().unwrap_or_default(),
                )
            })
            .unwrap_or_default()
    })
}
pub fn round(c: &Context, x: f64, y: f64, w: f64, h: f64, r: f64) {
    let r = r.min(w / 2.).min(h / 2.);
    c.new_sub_path();
    for (i, (a, b)) in [
        (x + w - r, y + r),
        (x + w - r, y + h - r),
        (x + r, y + h - r),
        (x + r, y + r),
    ]
    .into_iter()
    .enumerate()
    {
        let t = i as f64 * FRAC_PI_2;
        c.arc(a, b, r, t - FRAC_PI_2, t)
    }
    c.close_path();
}
use crate::icons::icon;
/// The pill's artwork is 180 × 22 units; its buttons are circles of this
/// diameter on its center line.
pub const PILL: [f64; 2] = [180., 22.];
const BUTTON: f64 = 18.;
/// How a part's targets are lit, quantized so that a settled light does
/// not redraw.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub enum Lights {
    #[default]
    None,
    /// How far each pill button is lit, in `BUTTONS` order.
    Buttons([f32; 3]),
    /// How far the resize handle is lit, and how far it is pressed in.
    Handle { lit: f32, held: f32 },
    /// How far a group's bar is lit.
    Bar(f32),
}
/// Steps fine enough to fade smoothly, coarse enough that a settled light
/// does not redraw.
pub fn step(v: f32) -> f32 {
    (v * 64.).round() / 64.
}
/// `buttons` are lit by their place in `lights`.
fn pill(
    c: &Context,
    (app, title): (&str, &str),
    held: bool,
    buttons: &[(Control, f64)],
    lights: &[f32],
) -> Result<()> {
    round(c, 0.25, 0.25, PILL[0] - 0.5, PILL[1] - 0.5, PILL[1] / 2.);
    let g = cairo::LinearGradient::new(0., 0., 0., 22.);
    g.add_color_stop_rgba(0., 0.15, 0.12, 0.19, 0.78);
    g.add_color_stop_rgba(1., 0.06, 0.04, 0.1, if held { 0.62 } else { 0.8 });
    c.set_source(&g)?;
    c.fill_preserve()?;
    c.set_source_rgba(1., 1., 1., 0.28);
    c.set_line_width(0.5);
    c.stroke()?;
    c.set_source_rgba(1., 1., 1., 0.94);
    if let Some(img) = icon(app) {
        c.save()?;
        c.scale(0.25, 0.25);
        c.set_source_surface(img, 28., 18.)?;
        c.paint()?;
        c.restore()?
    } else {
        Glyph::Window.draw(c, [14., 11.], 16.)?
    }
    let layout = pangocairo::functions::create_layout(c);
    layout.set_single_paragraph_mode(true);
    layout.set_text(if title.is_empty() { app } else { title });
    layout.set_width(90 * pango::SCALE);
    layout.set_ellipsize(pango::EllipsizeMode::End);
    layout.set_font_description(Some(&pango::FontDescription::from_string(
        "Google Sans Flex Medium 10.5px",
    )));
    c.move_to(26., 11. - layout.pixel_size().1 as f64 / 2.);
    pangocairo::functions::show_layout(c, &layout);
    // Hover and press light the round button itself.
    for (&(_, x), &lit) in buttons.iter().zip(lights) {
        if lit > 0. {
            c.new_path();
            c.arc(x, PILL[1] / 2., BUTTON / 2., 0., 2. * PI);
            c.set_source_rgba(1., 1., 1., lit as f64);
            c.fill()?
        }
    }
    c.set_source_rgba(1., 1., 1., 0.94);
    for &(button, x) in buttons {
        let (glyph, size) = match button {
            Control::Minimize => (Glyph::Minimize, 12.),
            Control::Theater => (Glyph::Seat, 12.),
            Control::Close => (Glyph::Close, 12.),
            _ => unreachable!(),
        };
        glyph.draw(c, [x, 11.], size)?
    }
    Ok(())
}
/// The ⌟ round the window's corner, in millimeters across the handle's
/// picture: hover brightens it, and held it presses in and glows.
fn handle(c: &Context, [w, h]: [f64; 2], lit: f64, held: f64) -> Result<()> {
    let mm = HANDLE as f64 * 1000.;
    c.scale(w / mm, h / mm);
    // The corner of the window, and the bracket's line 14 mm outside it.
    let corner = HANDLE_CORNER as f64 * mm;
    let (line, arm, radius) = (corner + 14., corner - 30., 12.);
    let middle = (arm + line + 3.) / 2.;
    c.translate(middle, middle);
    let scale = 1. - HANDLE_PRESS as f64 * held;
    c.scale(scale, scale);
    c.translate(-middle, -middle);
    let bracket = || {
        c.new_path();
        c.move_to(line, arm);
        c.arc(line - radius, line - radius, radius, 0., PI / 2.);
        c.line_to(arm, line)
    };
    c.set_line_cap(cairo::LineCap::Round);
    c.set_line_join(cairo::LineJoin::Round);
    // A soft glow: wide faint strokes under the line.
    let glow = (held + lit * 2.).min(1.);
    if glow > 0. {
        for width in [24., 20., 16., 12., 9.] {
            bracket();
            c.set_source_rgba(0.86, 0.8, 1., 0.075 * glow);
            c.set_line_width(width);
            c.stroke()?
        }
    }
    bracket();
    c.set_source_rgba(1., 1., 1., (0.72 + lit * 3.).min(1.));
    c.set_line_width(6.);
    c.stroke()?;
    Ok(())
}
/// Premultiplied RGBA of what `draw` draws.
fn paint([w, h]: [u32; 2], draw: impl FnOnce(&Context, f64, f64) -> Result<()>) -> Result<Vec<u8>> {
    let mut s = ImageSurface::create(cairo::Format::ARgb32, w as i32, h as i32)?;
    let c = Context::new(&s)?;
    draw(&c, w as f64, h as f64)?;
    drop(c);
    let mut bytes = s.data()?.to_vec();
    for p in bytes.as_chunks_mut::<4>().0 {
        p.swap(0, 2)
    }
    Ok(bytes)
}
/// The pill of a window that can only be closed, its button lit by `lit`.
pub fn lone_pill(size: [u32; 2], title: &str, lit: f32) -> Result<Vec<u8>> {
    paint(size, |c, w, h| {
        c.scale(w / PILL[0], h / PILL[1]);
        pill(c, ("", title), false, &[CLOSE], &[lit])
    })
}
/// The pill of a window in theater, on a surface of theirs.
pub fn pill_in(c: &Context, [x, y, w, h]: [f32; 4], label: (&str, &str)) -> Result<()> {
    c.translate(x as f64, y as f64);
    c.scale(w as f64 / PILL[0], h as f64 / PILL[1]);
    pill(c, label, false, &BUTTONS, &[0.; 3])
}
/// The pill of a window that can only be closed, on a surface of its own.
pub fn lone_in(c: &Context, [x, y, w, h]: [f32; 4], title: &str, lit: f32) -> Result<()> {
    c.translate(x as f64, y as f64);
    c.scale(w as f64 / PILL[0], h as f64 / PILL[1]);
    pill(c, ("", title), false, &[CLOSE], &[lit])
}
/// Its buttons, on a surface this wide: where each is and what it does.
pub fn pill_buttons(wide: f32) -> [(Control, [f32; 4]); 3] {
    let by = wide / PILL[0] as f32;
    BUTTONS.map(|(control, x)| {
        let [x, y] = [x, PILL[1] / 2.].map(|v| (v - BUTTON / 2.) as f32 * by);
        (control, [x, y, BUTTON as f32 * by, BUTTON as f32 * by])
    })
}
pub fn raster(
    kind: Kind,
    active: bool,
    size: [u32; 2],
    label: &(String, String),
    lights: Lights,
) -> Result<Vec<u8>> {
    paint(size, |c, w, h| part(c, [w, h], kind, active, label, lights))
}
fn part(
    c: &Context,
    [w, h]: [f64; 2],
    kind: Kind,
    active: bool,
    label: &(String, String),
    lights: Lights,
) -> Result<()> {
    match kind {
        Kind::Pill => {
            c.scale(w / PILL[0], h / PILL[1]);
            let lights = match lights {
                Lights::Buttons(b) => b,
                _ => [0.; 3],
            };
            pill(c, (&label.0, &label.1), active, &BUTTONS, &lights)?
        }
        Kind::Bar => {
            round(c, 0., 0., w, h, h / 2.);
            let lit = match lights {
                Lights::Bar(lit) => lit as f64 * 4.,
                _ => 0.,
            };
            let alpha = if active { 0.9 } else { 0.38 + lit };
            c.set_source_rgba(1., 1., 1., alpha.min(0.9));
            c.fill()?
        }
        Kind::Handle => {
            let (lit, held) = match lights {
                Lights::Handle { lit, held } => (lit, held),
                _ => (0., 0.),
            };
            handle(c, [w, h], lit as f64, held as f64)?
        }
        Kind::Outline => {
            round(c, 2., 2., w - 4., h - 4., 16.);
            c.set_source_rgba(1., 1., 1., 0.45);
            c.set_dash(&[8., 6.], 0.);
            c.set_line_width(2.5);
            c.stroke()?
        }
        Kind::Zone(_) => unreachable!("zones sample the environment on GPU"),
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    #[ignore = "requires Vulkan"]
    fn zone_blur() -> Result<()> {
        use crate::environment::Environment;
        let gpu = crate::vulkan::Gpu::new()?;
        let mut sky = Texture::new(&gpu, [512, 256])?;
        sky.environment(Environment::Lanterns, 0., false)?;
        let mut l = crate::layout::Layout::default();
        l.set_size(1, crate::layout::DEFAULT);
        let tile = l.tiles()[0];
        let mut part = crate::chrome::Part {
            tile,
            kind: crate::chrome::Kind::Zone(Side::Above),
            pose: l.room(tile.at),
            size: [1.2, 0.675],
            scale: 1.,
            alpha: 1.,
            flying: false,
            active: false,
        };
        let mut zone = Texture::new(&gpu, [256, 144])?;
        zone.zone(&sky, part, l.frame())?;
        let normal = zone.pixels()?;
        assert_eq!(normal[3], 0);
        assert!(normal[4 * (72 * 256 + 128) + 3] > 200);
        part.active = true;
        zone.zone(&sky, part, l.frame())?;
        let hover = zone.pixels()?;
        let brightness = |rgba: &[u8]| rgba.iter().map(|v| *v as u64).sum::<u64>();
        assert!(brightness(&hover) < brightness(&normal));
        Ok(())
    }
    #[test]
    fn premultiplied_controls() -> Result<()> {
        let handle = Kind::Handle;
        for (name, kind, size, lights) in [
            // Theater hovered, close pressed.
            (
                "pill",
                Kind::Pill,
                [720, 88],
                Lights::Buttons([0., 0.09, 0.25]),
            ),
            ("handle", handle, [120, 120], Lights::None),
            (
                "handle-hover",
                handle,
                [120, 120],
                Lights::Handle {
                    lit: 0.09,
                    held: 0.,
                },
            ),
            (
                "handle-held",
                handle,
                [120, 120],
                Lights::Handle {
                    lit: 0.29,
                    held: 1.,
                },
            ),
            ("bar", Kind::Bar, [384, 16], Lights::None),
            ("bar-hover", Kind::Bar, [384, 16], Lights::Bar(0.09)),
            ("outline", Kind::Outline, [400, 250], Lights::None),
        ] {
            let label = (
                "missing".into(),
                "Long multilingual title • 窗口".repeat(20),
            );
            let rgba = raster(kind, false, size, &label, lights)?;
            let (pixels, _) = rgba.as_chunks::<4>();
            crate::ui::dump(&format!("chrome-{name}"), size, &rgba)?;
            assert!(pixels.iter().any(|p| p[3] > 0));
            assert!(pixels.iter().any(|p| p[3] == 0));
            assert!(pixels.iter().all(|p| p[..3].iter().all(|c| *c <= p[3])));
            if kind == handle {
                // Nothing is drawn over the window: the ⌟ stays outside
                // its corner, pressed in or not.
                let inside = (HANDLE_CORNER * size[0] as f32) as usize;
                for (i, p) in pixels.iter().enumerate() {
                    let (x, y) = (i % size[0] as usize, i / size[0] as usize);
                    if x < inside && y < inside {
                        assert_eq!(p[3], 0, "{name} draws over the window at {x}, {y}")
                    }
                }
            }
        }
        let alpha = |lights| -> Result<u64> {
            let rgba = raster(handle, false, [120, 120], &Default::default(), lights)?;
            Ok(rgba.as_chunks::<4>().0.iter().map(|p| p[3] as u64).sum())
        };
        let rest = alpha(Lights::None)?;
        let hover = alpha(Lights::Handle {
            lit: 0.09,
            held: 0.,
        })?;
        let held = alpha(Lights::Handle {
            lit: 0.29,
            held: 1.,
        })?;
        assert!(rest < hover && hover < held, "{rest} {hover} {held}");
        Ok(())
    }
}

use crate::{
    geom::{Pose, ZOrder},
    input::Sample,
    ui::{Action, Lit, Region, Router, Spec, anim::Ease, shell::Cue},
    vulkan::{Kernel, Texture},
};
#[derive(PartialEq, Clone, Copy, Debug)]
pub enum Control {
    Minimize,
    Theater,
    Close,
    Move,
    Resize,
    Zone,
}
const BUTTONS: [(Control, f64); 3] = [(Control::Minimize, 129.), (Control::Theater, 148.), CLOSE];
const CLOSE: (Control, f64) = (Control::Close, 167.);
pub fn surfaces(r: &Registry) -> Vec<Spec> {
    parts(r)
        .into_iter()
        .map(|p| {
            let id = p.tile.id;
            let mut regions = vec![];
            let mut add = |control, rect, radius| {
                regions.push(Region {
                    rect,
                    radius,
                    action: Action::Chrome(p, control),
                })
            };
            match p.kind {
                _ if p.flying => {}
                Kind::Pill => {
                    add(Control::Move, [0., 0., 1., 1.], 0.5);
                    for (control, x) in BUTTONS {
                        let (rect, radius) = button(x);
                        add(control, rect, radius)
                    }
                }
                Kind::Bar => {
                    let [w, h] = p.size;
                    let [end, over, under] = BAR_REACH;
                    let (end, over, under) = (end / w, over / h, under / h);
                    let rect = [-end, 0.5 - over, 1. + 2. * end, over + under];
                    add(Control::Move, rect, 0.)
                }
                Kind::Handle => {
                    for rect in handle_rects() {
                        add(Control::Resize, rect, 0.)
                    }
                }
                Kind::Zone(_) => add(Control::Zone, [0., 0., 1., 1.], 0.),
                Kind::Outline => {}
            }
            let (h, now) = (&r.desktop.highlights, r.desktop.now);
            let resize = Lit::Chrome(id, Control::Resize);
            let lights = match p.kind {
                Kind::Pill => Lights::Buttons(
                    BUTTONS.map(|(control, _)| step(h.amount(Lit::Chrome(id, control), now))),
                ),
                Kind::Handle => Lights::Handle {
                    lit: step(h.amount(resize, now)),
                    held: step(h.held(resize, now)),
                },
                Kind::Bar => Lights::Bar(step(h.amount(Lit::Chrome(id, Control::Move), now))),
                _ => Lights::None,
            };
            let label = if p.kind == Kind::Pill {
                label(&r.windows[&id])
            } else {
                Default::default()
            };
            let frame = r.desktop.layout.ground();
            let zone = p.zone().is_some();
            Spec {
                material: crate::ui::Material::Plain,
                key: format!("{id}.{:?}", p.kind),
                owner: Some(id),
                pose: p.pose,
                size: p.size,
                scale: p.scale,
                order: if zone {
                    ZOrder::Zone
                } else if p.active {
                    ZOrder::Held
                } else {
                    ZOrder::Chrome
                },
                alpha: if p.kind == Kind::Handle {
                    h.shown(resize, now)
                } else {
                    1.
                } * p.alpha,
                regions,
                solid: false,
                revision: (!zone).then(|| format!("{}{:?}{:?}", p.active, label, lights)),
                draw: Box::new(move |tex, sky| {
                    if zone {
                        tex.zone(sky, p, frame)
                    } else {
                        tex.upload(&raster(p.kind, p.active, tex.size, &label, lights)?)
                    }
                }),
            }
        })
        .collect()
}
impl Router {
    /// Pick up a window by its pill, or its whole group, where the laser
    /// meets it, `length` along, and keep hold until the grip lets go.
    fn hold(
        &mut self,
        r: &mut crate::registry::Registry,
        id: crate::registry::Id,
        group: bool,
        hand: usize,
        (ray, length): (Matrix, f32),
        at: Matrix,
    ) -> bool {
        r.desktop.layout.pickup(id, group, ray, length);
        r.desktop.cues.push((Cue::Pickup, hand, at));
        self.capture = Some(crate::ui::Capture::Grip(hand));
        r.arrange();
        true
    }
    /// The same for a window its app wants moved, by a press on its own title
    /// bar: the trigger holds its group where the press began, until it lets
    /// go. False where windows stay put.
    pub fn carry(
        &mut self,
        r: &mut crate::registry::Registry,
        id: crate::registry::Id,
        from: (Matrix, f32),
    ) -> bool {
        if self.capture.is_some()
            || r.desktop.shell.theater.active()
            || !r.desktop.stage.tiles.iter().any(|t| t.id == id)
        {
            return false;
        }
        let at = r.windows[&id].transform;
        self.hold(r, id, true, self.hand(), from, at);
        self.capture = Some(crate::ui::Capture::Primary);
        true
    }
    /// Ask the window being resized for the size the handle wants, as soon
    /// as it has caught up with the last size it was asked for, and on
    /// `last` whatever it is doing. A slow client is never buried in sizes
    /// it cannot keep up with, and always ends at the size let go at.
    fn ask(&mut self, r: &mut crate::registry::Registry, last: bool) {
        let Some(Drag::Resize { id, want, .. }) = r.desktop.layout.drag else {
            return;
        };
        let Some(w) = r.windows.get(&id) else {
            return;
        };
        if self.asked != Some(want) && (last || w.settled()) {
            r.request_size(id, want[0], want[1]);
            self.asked = Some(want)
        }
    }
    /// Whether the grip `hand` holds is still a tap at `time`, with the
    /// laser along `ray` now.
    fn tapping(&self, hand: usize, time: u32, ray: Option<Matrix>) -> bool {
        self.tap.is_some_and(|t| {
            t.hand == hand
                && time.wrapping_sub(t.time) as f32 <= crate::ui::TAP * 1000.
                && ray
                    .is_some_and(|ray| crate::ui::moved(t.ray, ray, t.distance) < crate::ui::SLACK)
        })
    }
    /// Let go of whatever is held and settle it into the layout. A grip
    /// on a window let go quickly with the laser still is a tap: the window
    /// stays put and the pointer right-clicks there. A resize ends at the
    /// size let go at.
    fn release(
        &mut self,
        r: &mut crate::registry::Registry,
        hand: usize,
        time: u32,
        ray: Option<Matrix>,
    ) {
        if self.tapping(hand, time, ray) {
            self.tap = None;
            self.tapped = Some(hand);
            self.capture = None;
            r.desktop.layout.drag = None;
            r.arrange();
            return;
        }
        self.tap = None;
        self.ask(r, true);
        self.asked = None;
        let held = match r.desktop.layout.drag {
            Some(Drag::Resize { .. }) | None => None,
            Some(d) => Some(d.id()),
        };
        r.desktop.layout.release();
        r.arrange();
        self.capture = None;
        if let Some(w) = held.and_then(|id| r.windows.get(&id)) {
            r.desktop.cues.push((Cue::Place, hand, w.transform))
        }
    }
    pub fn controls(
        &mut self,
        r: &mut crate::registry::Registry,
        sample: &Sample,
        time: u32,
        clients: [Option<crate::ui::Client>; 2],
    ) -> bool {
        use crate::registry::Command;
        use crate::ui::{Action, Capture};
        let dt = (time.wrapping_sub(self.last_time) as f32 / 1000.).min(0.05);
        self.last_time = time;
        let captured = self.capture.is_some();
        let action = self.capture.unwrap_or_else(|| {
            (0..2)
                .find(|&i| sample.grips[i] && !self.grips[i])
                .map_or(Capture::Primary, Capture::Grip)
        });
        let (hand, pressed) = match action {
            Capture::Grip(i) => (i, sample.grips[i]),
            Capture::Primary => (self.hand(), sample.buttons[0]),
        };
        let client = crate::ui::reach(clients, hand);
        if let Some(id) = r.desktop.layout.drag.and_then(|d| match d {
            Drag::Resize { id, .. } => Some(id),
            _ => None,
        }) {
            r.desktop.highlights.held = Some(Lit::Chrome(id, Control::Resize))
        }
        let Some(ray) = sample.poses[hand] else {
            if !pressed && captured {
                self.release(r, hand, time, None)
            }
            return captured;
        };
        // A grip that may yet be a tap holds the window still; turning the
        // laser or holding on makes it a grab.
        if self.tap.is_some() && !self.tapping(hand, time, Some(ray)) {
            self.tap = None
        }
        if captured {
            if let Some(Drag::Resize {
                id,
                plane,
                start,
                size,
                ref mut want,
            }) = r.desktop.layout.drag
            {
                // The window grows about its center, so the corner
                // follows the laser.
                if let Some((_, xy)) = Pose(ray).ray_plane(plane)
                    && let Some(w) = r.windows.get(&id)
                {
                    *want = w.fit(std::array::from_fn(|i| {
                        (size[i] as f64 + 2. * crate::geom::logical(xy[i] - start[i]))
                            .round()
                            .clamp(RESIZE[0], RESIZE[1]) as i32
                    }))
                }
                if pressed {
                    self.ask(r, false)
                }
            } else {
                let hover = r
                    .desktop
                    .frame
                    .iter()
                    .filter_map(|s| s.hit(ray))
                    .filter_map(|h| match h.action {
                        Action::Chrome(p, Control::Zone) => Some((p.zone()?, h.distance)),
                        _ => None,
                    })
                    .min_by(|a, b| a.1.total_cmp(&b.1));
                if self.tap.is_none() {
                    let push = crate::hold::push(sample.scroll[1], dt);
                    r.desktop.layout.motion(ray, push, dt, hover)
                }
            }
            if pressed {
                r.arrange()
            } else {
                self.release(r, hand, time, Some(ray))
            }
            return true;
        }
        // A handle comes in as either laser nears its corner, unless the
        // app that laser points at is nearer.
        for (hand, ray) in sample.poses.iter().enumerate() {
            let Some(ray) = *ray else { continue };
            let reach = crate::ui::reach(clients, hand);
            for p in parts(r).iter().filter(|p| p.kind == Kind::Handle) {
                if near(p.pose, ray).is_some_and(|d| d <= reach) {
                    r.desktop
                        .highlights
                        .near
                        .push(Lit::Chrome(p.tile.id, Control::Resize))
                }
            }
        }
        let hit = r
            .desktop
            .frame
            .iter()
            .filter_map(|s| s.hit(ray))
            .filter(|h| h.distance < client)
            .min_by(|a, b| a.distance.total_cmp(&b.distance));
        let grip = matches!(action, Capture::Grip(_)) && pressed;
        let Some(crate::ui::Hit {
            action: Action::Chrome(p, control),
            distance,
        }) = hit
        else {
            // Grip anywhere on a window holds its whole group, as its bar
            // does, unless it is a tap. In theater windows stay put and a
            // grip on one can only tap.
            if grip
                && hit.is_none()
                && let Some(c) = clients[hand]
            {
                self.tap = Some(crate::ui::Tap {
                    hand,
                    time,
                    ray,
                    distance: c.distance,
                });
                if !r.desktop.shell.theater.active()
                    && r.desktop.stage.tiles.iter().any(|t| t.id == c.id)
                {
                    let at = r.windows[&c.id].transform;
                    return self.hold(r, c.id, true, hand, (ray, c.distance), at);
                }
                self.capture = Some(Capture::Grip(hand));
                return true;
            }
            return false;
        };
        if matches!(
            control,
            Control::Minimize | Control::Theater | Control::Close | Control::Resize
        ) || p.kind == Kind::Bar
        {
            r.desktop.highlights.hover = Some(Lit::Chrome(p.tile.id, control))
        }
        if !pressed || (matches!(action, Capture::Primary) && self.buttons[0]) {
            return false;
        }
        let id = p.tile.id;
        let w = &r.windows[&id];
        let size = [w.geometry.size.w, w.geometry.size.h];
        match (action, control) {
            (Capture::Primary, Control::Minimize | Control::Theater | Control::Close) => {
                if control == Control::Minimize {
                    r.minimize(id, true)
                } else if control == Control::Theater {
                    crate::ui::shell::theater::show(r, id)
                } else {
                    r.command(Command::Close(id))
                }
                let now = r.desktop.now;
                r.desktop.highlights.press(Lit::Chrome(id, control), now);
                r.desktop.cues.push((Cue::Press, hand, p.pose))
            }
            (Capture::Grip(_), Control::Move) => {
                let group = p.kind == Kind::Bar;
                return self.hold(r, p.tile.id, group, hand, (ray, distance), p.pose);
            }
            (Capture::Primary, Control::Resize) => {
                let Some((_, start)) = Pose(ray).ray_plane(w.transform) else {
                    return false;
                };
                self.asked = Some(size);
                r.desktop.layout.drag = Some(Drag::Resize {
                    id,
                    plane: w.transform,
                    start,
                    size,
                    want: size,
                });
                r.desktop.highlights.held = Some(Lit::Chrome(id, control));
                r.desktop.cues.push((Cue::Press, hand, p.pose))
            }
            _ => return false,
        }
        self.capture = Some(action);
        r.arrange();
        true
    }
}
/// How far along `ray` it meets the plane of the handle at `pose`, when
/// that is within reach of the window's corner.
pub fn near(pose: Matrix, ray: Matrix) -> Option<f32> {
    let (distance, [x, y]) = Pose(ray).ray_plane(pose)?;
    let corner = (HANDLE_CORNER - 0.5) * HANDLE;
    let off = (x as f32 - corner).hypot(y as f32 - corner);
    (off <= HANDLE_NEAR).then_some(distance)
}
impl Texture {
    pub fn zone(&mut self, sky: &Texture, part: crate::chrome::Part, frame: Matrix) -> Result<()> {
        // The panorama is the world's, so it is sampled from its frame.
        let m = Pose(part.pose).within(frame);
        let mut params = [0.; 16];
        params[..2].copy_from_slice(&part.size);
        params[2] = if part.active { 0.5 } else { 0.32 };
        params[4..].copy_from_slice(m.as_flattened());
        self.run(
            Kernel::new::<16>(include_bytes!(concat!(env!("OUT_DIR"), "/zone.spv")), 1),
            &[sky],
            &params.map(f32::to_bits),
        )
    }
}
