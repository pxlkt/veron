//! Display list in mockup pixels. A button registers exactly the rectangle
//! it paints, and one scale turns every panel into meters.
use super::*;
use crate::icons::Art;
use anyhow::Result;
use pangocairo::{
    cairo::{self, Context, ImageSurface},
    pango,
};
pub type Rect = [f32; 4];
/// Meters per mockup pixel, for every shell surface.
pub const UNIT: f32 = 0.0014;
/// Corner radius of text buttons, and of icons and previews.
pub const BUTTON_RADIUS: f32 = 12.;
pub const GLASS: [f64; 4] = [12. / 255., 9. / 255., 18. / 255., 0.42];
pub const HI: [f64; 4] = [1., 1., 1., 0.09];
pub const WHITE: [f64; 4] = [1.; 4];
/// Text, and text that matters less.
pub const BRIGHT: [f64; 4] = [1., 1., 1., 0.94];
pub const DIM: [f64; 4] = [1., 1., 1., 0.58];
/// A tile that is switched on. Something small that is on is white, with dark
/// ink.
pub const ON: [f64; 4] = [1., 1., 1., 0.22];
pub const DARK: [f64; 3] = [0.08, 0.05, 0.11];
/// The radial menu's hub, and its wedges at rest and hovered.
pub const HUB: [f64; 4] = [0.05, 0.03, 0.08, 0.8];
const WEDGE: [[f64; 4]; 2] = [[0.07, 0.05, 0.11, 0.66], [0.78, 0.75, 0.86, 0.5]];
const WEDGE_CORNER: f64 = 14.;
/// The hovered wedge's glow: this many soft rings, each this much wider.
const GLOW: (i32, f64, f64) = (4, 5., 0.05);
/// The size of a button's glyph for each pixel its text would have.
const GLYPH: f32 = 1.55;
pub const FONT: &str = "Google Sans Flex";
#[derive(Debug, Clone, Copy, PartialEq)]
#[cfg_attr(test, derive(serde::Serialize))]
pub enum Weight {
    Medium,
    /// For large numerals.
    Light,
    /// For a word that fills the view.
    Bold,
}
#[derive(Debug, Clone, Copy, PartialEq)]
#[cfg_attr(test, derive(serde::Serialize))]
pub enum Ink {
    Bright,
    Dim,
    /// On white.
    Dark,
    Alpha(f64),
    Color([f64; 4]),
}
impl Ink {
    fn set(self, c: &Context) {
        match self {
            Ink::Bright => Ink::Color(BRIGHT).set(c),
            Ink::Dim => Ink::Color(DIM).set(c),
            Ink::Alpha(a) => c.set_source_rgba(1., 1., 1., a),
            Ink::Color([r, g, b, a]) => c.set_source_rgba(r, g, b, a),
            Ink::Dark => c.set_source_rgb(DARK[0], DARK[1], DARK[2]),
        }
    }
}
#[derive(Debug, Clone, Copy, PartialEq)]
#[cfg_attr(test, derive(serde::Serialize))]
pub enum Align {
    /// Ellipsized at the end.
    Start,
    Center,
    /// Ellipsized at the start, so the newest words stay in view.
    End,
}
/// What a button shows.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Mark<'a> {
    Text(&'a str),
    Glyph(Glyph),
}
impl<'a> From<&'a str> for Mark<'a> {
    fn from(text: &'a str) -> Self {
        Self::Text(text)
    }
}
impl From<Glyph> for Mark<'_> {
    fn from(glyph: Glyph) -> Self {
        Self::Glyph(glyph)
    }
}
/// A piece of a stroked path, in mockup pixels.
#[derive(Debug, Clone, Copy, PartialEq)]
#[cfg_attr(test, derive(serde::Serialize))]
pub enum Seg {
    Move([f32; 2]),
    Line([f32; 2]),
    /// A cubic Bézier through two control points to the third point.
    Curve([f32; 2], [f32; 2], [f32; 2]),
    Close,
}
#[derive(Debug)]
#[cfg_attr(test, derive(serde::Serialize))]
pub enum Item {
    Box(Rect, f32, [f64; 4]),
    Text {
        rect: Rect,
        text: String,
        px: f32,
        ink: Ink,
        align: Align,
        weight: Weight,
    },
    Icon(Rect, String, f64),
    /// The pill of a window: its app and its title.
    Pill(Rect, String, String),
    /// The pill of one that can only be closed: its title, and how lit that is.
    Lone(Rect, String, f32),
    Preview(
        Rect,
        &'static str,
        #[cfg_attr(test, serde(skip))] &'static [u8],
    ),
    /// A picture file: corner radius, picture, opacity.
    Art(
        Rect,
        f32,
        #[cfg_attr(test, serde(serialize_with = "web::art"))] Arc<Art>,
        f64,
        Fit,
    ),
    /// A stroked rounded rectangle: corner radius, line width, color.
    Outline(Rect, f32, f32, [f64; 4]),
    /// A stroked path: line width, color.
    Path(Vec<Seg>, f32, [f64; 4]),
    /// A filled outline.
    Shape(Vec<Seg>, [f64; 4]),
    /// Centered in the rectangle, its grid this many pixels across.
    Glyph(Glyph, Rect, f32, Ink),
    /// One of the radial menu's wedges, lit by this much.
    Wedge([f32; 2], radial::Wedge, f32),
    /// The part of a page this far down it that its place has room for.
    Page(
        Rect,
        #[cfg_attr(test, serde(serialize_with = "web::page"))] Arc<talk::Page>,
        f32,
    ),
    /// What follows is drawn only inside this rectangle, or everywhere.
    Clip(Option<Rect>),
}
#[derive(Debug, Clone, Copy, PartialEq)]
#[cfg_attr(test, derive(serde::Serialize))]
pub enum Fit {
    /// Cropped to its place.
    Fill,
    /// Whole, at the bottom left.
    Corner,
    /// Whole, in the middle.
    Center,
}
fn trace(c: &cairo::Context, path: &[Seg]) {
    let p = |[x, y]: [f32; 2]| (x as f64, y as f64);
    c.new_path();
    for seg in path {
        match *seg {
            Seg::Move(to) => c.move_to(p(to).0, p(to).1),
            Seg::Line(to) => c.line_to(p(to).0, p(to).1),
            Seg::Curve(a, b, to) => {
                let [(x1, y1), (x2, y2), (x3, y3)] = [a, b, to].map(p);
                c.curve_to(x1, y1, x2, y2, x3, y3)
            }
            Seg::Close => c.close_path(),
        }
    }
}
/// The pose of a point on a surface of `size`, both in mockup pixels.
pub fn place(pose: Matrix, size: [f32; 2], [x, y]: [f32; 2]) -> Matrix {
    Pose(pose).translate_local((x - size[0] / 2.) * UNIT, (size[1] / 2. - y) * UNIT, 0.)
}
/// Where a ray meets the plane of a surface of `size`, in its mockup
/// pixels. The point may lie outside the surface.
pub fn point(pose: Matrix, size: [f32; 2], ray: Matrix) -> Option<[f32; 2]> {
    let (_, [x, y]) = Pose(ray).ray_plane(pose)?;
    Some([
        x as f32 / UNIT + size[0] / 2.,
        y as f32 / UNIT + size[1] / 2.,
    ])
}
/// The pixels a picture needs to be drawn this large.
pub fn art_size(size: [f32; 2]) -> [i32; 2] {
    crate::geom::pixels(size.map(|v| v * UNIT)).map(|v| v as i32)
}
/// A line of text as it is drawn, `width` wide.
pub fn lay(
    c: &Context,
    text: &str,
    width: f64,
    px: f32,
    align: Align,
    weight: Weight,
) -> pango::Layout {
    let l = pangocairo::functions::create_layout(c);
    l.set_font_description(Some(&pango::FontDescription::from_string(&format!(
        "{FONT} {weight:?} {px}px"
    ))));
    l.set_single_paragraph_mode(true);
    l.set_text(text);
    l.set_width((width * pango::SCALE as f64) as i32);
    let (ellipsis, alignment) = match align {
        Align::Start => (pango::EllipsizeMode::End, pango::Alignment::Left),
        Align::Center => (pango::EllipsizeMode::End, pango::Alignment::Center),
        Align::End => (pango::EllipsizeMode::Start, pango::Alignment::Right),
    };
    l.set_ellipsize(ellipsis);
    l.set_alignment(alignment);
    l
}
pub struct Canvas {
    pub size: [f32; 2],
    pub items: Vec<Item>,
    regions: Vec<Region>,
}
impl Canvas {
    pub fn new(w: f32, h: f32) -> Self {
        Self {
            size: [w, h],
            items: vec![],
            regions: vec![],
        }
    }
    /// Draw what follows only inside `r`, or everywhere again. Regions
    /// are not clipped.
    pub fn clip(&mut self, r: Option<Rect>) {
        self.items.push(Item::Clip(r))
    }
    pub fn fill(&mut self, r: Rect, radius: f32, color: [f64; 4]) {
        self.items.push(Item::Box(r, radius, color))
    }
    /// Centered label.
    pub fn text(&mut self, rect: Rect, text: impl Into<String>, px: f32) {
        self.label(rect, text, px, Ink::Bright)
    }
    /// Centered label in any ink.
    pub fn label(&mut self, rect: Rect, text: impl Into<String>, px: f32, ink: Ink) {
        self.items.push(Item::Text {
            rect,
            text: text.into(),
            px,
            ink,
            align: Align::Center,
            weight: Weight::Medium,
        })
    }
    /// A large, bold, centered word.
    pub fn shout(&mut self, rect: Rect, text: impl Into<String>, px: f32, ink: Ink) {
        self.items.push(Item::Text {
            rect,
            text: text.into(),
            px,
            ink,
            align: Align::Center,
            weight: Weight::Bold,
        })
    }
    /// A large, light, centered numeral.
    pub fn numeral(&mut self, rect: Rect, text: impl Into<String>, px: f32) {
        self.items.push(Item::Text {
            rect,
            text: text.into(),
            px,
            ink: Ink::Bright,
            align: Align::Center,
            weight: Weight::Light,
        })
    }
    /// Left-aligned, ellipsized line.
    pub fn line(&mut self, rect: Rect, text: impl Into<String>, px: f32, ink: Ink) {
        self.items.push(Item::Text {
            rect,
            text: text.into(),
            px,
            ink,
            align: Align::Start,
            weight: Weight::Medium,
        })
    }
    /// A line that keeps its end in view as it grows.
    pub fn tail(&mut self, rect: Rect, text: impl Into<String>, px: f32, ink: Ink) {
        self.items.push(Item::Text {
            rect,
            text: text.into(),
            px,
            ink,
            align: Align::End,
            weight: Weight::Medium,
        })
    }
    pub fn icon(&mut self, r: Rect, app: &str, alpha: f64) {
        self.items.push(Item::Icon(r, app.into(), alpha))
    }
    /// A window's pill, without what its buttons do.
    pub fn pill(&mut self, r: Rect, (app, title): (String, String)) {
        self.items.push(Item::Pill(r, app, title))
    }
    /// The pill of a window that can only be closed.
    pub fn lone(&mut self, r: Rect, title: &str, lit: f32) {
        self.items.push(Item::Lone(r, title.into(), lit))
    }
    /// `size` is the largest it is ever drawn.
    fn picture(
        &mut self,
        r: Rect,
        radius: f32,
        path: &str,
        size: [f32; 2],
        a: f64,
        fit: Fit,
    ) -> bool {
        let art = crate::icons::art(path, art_size(size));
        let loaded = art.is_some();
        if let Some(art) = art {
            self.items.push(Item::Art(r, radius, art, a, fit))
        }
        loaded
    }
    /// A picture file, filling `r`. Returns whether it has loaded; until
    /// then nothing is drawn.
    pub fn art(&mut self, r: Rect, radius: f32, path: &str, alpha: f64) -> bool {
        self.picture(r, radius, path, [r[2], r[3]], alpha, Fit::Fill)
    }
    /// The same for one that grows and shrinks, up to `largest`, or that
    /// loses this much to its place.
    pub fn cover(
        &mut self,
        r: Rect,
        radius: f32,
        path: &str,
        largest: [f32; 2],
        alpha: f64,
    ) -> bool {
        self.picture(r, radius, path, largest, alpha, Fit::Fill)
    }
    /// The same, whole and in the bottom left corner of `r`.
    pub fn logo(&mut self, r: Rect, path: &str, alpha: f64) -> bool {
        self.picture(r, 0., path, [r[2], r[3]], alpha, Fit::Corner)
    }
    /// The same, in the middle of `r`.
    pub fn emblem(&mut self, r: Rect, path: &str, alpha: f64) -> bool {
        self.picture(r, 0., path, [r[2], r[3]], alpha, Fit::Center)
    }
    /// Centered in `r`, its grid `size` pixels across.
    pub fn glyph(&mut self, glyph: Glyph, r: Rect, size: f32, ink: Ink) {
        self.items.push(Item::Glyph(glyph, r, size, ink))
    }
    /// Centered in `r`: a glyph's grid is larger than text of the same
    /// weight, as some of it is margin.
    pub fn mark<'a>(&mut self, r: Rect, mark: impl Into<Mark<'a>>, px: f32, ink: Ink) {
        match mark.into() {
            Mark::Text(text) => self.label(r, text, px, ink),
            Mark::Glyph(glyph) => self.glyph(glyph, r, px * GLYPH, ink),
        }
    }
    /// The part of `page` from `down` it that `r` has room for.
    pub fn page(&mut self, r: Rect, page: &Arc<talk::Page>, down: f32) {
        self.items.push(Item::Page(r, page.clone(), down))
    }
    pub fn wedge(&mut self, center: [f32; 2], wedge: radial::Wedge, lit: f32) {
        self.items.push(Item::Wedge(center, wedge, lit))
    }
    /// The white ring around a selected card.
    pub fn ring(&mut self, r: Rect) {
        self.outline(r, BUTTON_RADIUS, 2., WHITE)
    }
    pub fn outline(&mut self, r: Rect, radius: f32, width: f32, color: [f64; 4]) {
        self.items.push(Item::Outline(r, radius, width, color))
    }
    pub fn stroke(&mut self, path: Vec<Seg>, width: f32, color: [f64; 4]) {
        self.items.push(Item::Path(path, width, color))
    }
    /// A target with the shape it is drawn with: `radius` is the corner
    /// radius of what is painted there, so hover and press light that shape.
    pub fn hit(&mut self, [x, y, w, h]: Rect, radius: f32, action: Btn) {
        let [a, b] = self.size;
        self.regions.push(Region {
            rect: [x / a, y / b, w / a, h / b],
            radius: radius / b,
            action: Action::Shell(action),
        })
    }
    pub fn button<'a>(&mut self, r: Rect, mark: impl Into<Mark<'a>>, action: Btn) {
        self.fill(r, BUTTON_RADIUS, HI);
        self.mark(r, mark, 13., Ink::Bright);
        self.hit(r, BUTTON_RADIUS, action)
    }
    /// The primary choice: white with dark ink.
    pub fn primary<'a>(&mut self, r: Rect, mark: impl Into<Mark<'a>>, action: Btn) {
        self.fill(r, BUTTON_RADIUS, WHITE);
        self.mark(r, mark, 13., Ink::Dark);
        self.hit(r, BUTTON_RADIUS, action)
    }
    /// A 30×18 switch whose knob sits at `on`, 0 to 1.
    pub fn switch(&mut self, x: f32, y: f32, on: f32) {
        let mix = |from: f64, to: f64| from + (to - from) * on as f64;
        let track = [1., 1., 1., mix(HI[3] * 2., 1.)];
        let knob = DARK.map(|v| mix(1., v));
        self.fill([x, y, 30., 18.], 9., track);
        self.fill(
            [x + 2. + 12. * on, y + 2., 14., 14.],
            7.,
            [knob[0], knob[1], knob[2], 1.],
        )
    }
    pub fn shape(&mut self, corners: Vec<[f32; 2]>, color: [f64; 4]) {
        self.solid(corners.into_iter().map(Seg::Line).collect(), color)
    }
    /// A filled outline. Parts of it that overlap, drawn the same way round,
    /// are one.
    pub fn solid(&mut self, path: Vec<Seg>, color: [f64; 4]) {
        self.items.push(Item::Shape(path, color))
    }
    pub fn preview(&mut self, r: Rect, e: Environment) {
        match e.thumbnail() {
            Some(picture) => self.items.push(Item::Preview(r, e.name(), picture)),
            None => {
                self.fill(r, BUTTON_RADIUS, HI);
                self.glyph(Glyph::Eye, r, 26., Ink::Bright)
            }
        }
    }
    pub fn room_preview(&mut self, r: Rect, room: crate::environment::World) {
        self.items
            .push(Item::Preview(r, room.name(), room.thumbnail()))
    }
    pub fn finish(mut self, key: &str, pose: Matrix, alpha: f32) -> Spec {
        let regions = std::mem::take(&mut self.regions);
        let drawing = Arc::new(self);
        #[cfg(test)]
        web::keep(key, &drawing);
        Spec {
            material: Material::Glass(None),
            key: key.into(),
            owner: None,
            pose,
            size: drawing.size.map(|v| v * UNIT),
            scale: 1.,
            order: ZOrder::Shell,
            alpha: alpha.clamp(0., 1.),
            regions,
            solid: true,
            revision: Some(format!("{:?}", drawing.items)),
            draw: Box::new(move |t, _| t.upload(&drawing.raster(t.size)?)),
        }
    }
    pub fn raster(&self, [w, h]: [u32; 2]) -> Result<Vec<u8>> {
        let mut surface = ImageSurface::create(cairo::Format::ARgb32, w as i32, h as i32)?;
        let c = Context::new(&surface)?;
        c.scale(
            w as f64 / self.size[0] as f64,
            h as f64 / self.size[1] as f64,
        );
        let round = |r: Rect, radius: f32| {
            let [x, y, w, h] = r.map(f64::from);
            chrome::round(&c, x, y, w, h, radius as f64)
        };
        let mut clip = None;
        for item in &self.items {
            c.save()?;
            if let Some([x, y, w, h]) = clip.map(|r: Rect| r.map(f64::from)) {
                c.rectangle(x, y, w, h);
                c.clip()
            }
            match item {
                Item::Clip(r) => clip = *r,
                Item::Page(r, page, down) => {
                    let [x, y, w, h] = r.map(f64::from);
                    c.rectangle(x, y, w, h);
                    c.clip();
                    page.draw(&c, *r, *down)?
                }
                Item::Glyph(glyph, r, size, ink) => {
                    let [x, y, w, h] = r.map(f64::from);
                    ink.set(&c);
                    glyph.draw(&c, [x + w / 2., y + h / 2.], *size as f64)?
                }
                Item::Pill(r, app, title) => chrome::pill_in(&c, *r, (app, title))?,
                Item::Lone(r, title, lit) => chrome::lone_in(&c, *r, title, *lit)?,
                Item::Box(r, radius, [a, b, d, e]) => {
                    round(*r, *radius);
                    c.set_source_rgba(*a, *b, *d, *e);
                    c.fill()?
                }
                Item::Wedge(center, wedge, lit) => {
                    // The ring's sector, drawn inset and stroked back out to
                    // round every corner. Its sides keep a straight slit of
                    // even width from its neighbors.
                    let lit = *lit as f64;
                    let edge = radial::SLIT as f64 / 2. + WEDGE_CORNER;
                    let outer = radial::RADIUS as f64 - WEDGE_CORNER;
                    let inner = radial::HOLE as f64 + WEDGE_CORNER;
                    let half = radial::SPAN as f64 / 2.;
                    c.translate(center[0] as f64, center[1] as f64);
                    // Cairo turns clockwise; the wedge's angle counts up.
                    c.rotate(-wedge.angle() as f64);
                    let path = || {
                        let far = half - (edge / outer).asin();
                        let near = half - (edge / inner).asin();
                        c.new_path();
                        c.arc(0., 0., outer, -far, far);
                        c.arc_negative(0., 0., inner, near, -near);
                        c.close_path()
                    };
                    c.set_line_join(cairo::LineJoin::Round);
                    for i in (1..=GLOW.0).rev() {
                        path();
                        c.set_line_width(WEDGE_CORNER * 2. + i as f64 * GLOW.1 * 2.);
                        c.set_source_rgba(1., 1., 1., GLOW.2 * lit);
                        c.stroke()?
                    }
                    let [r, g, b, a] =
                        std::array::from_fn(|i| WEDGE[0][i] + (WEDGE[1][i] - WEDGE[0][i]) * lit);
                    c.push_group();
                    path();
                    c.set_line_width(WEDGE_CORNER * 2.);
                    c.set_source_rgb(r, g, b);
                    c.stroke_preserve()?;
                    c.fill()?;
                    c.pop_group_to_source()?;
                    c.paint_with_alpha(a)?
                }
                Item::Outline(r, radius, width, [a, b, d, e]) => {
                    round(*r, *radius);
                    c.set_source_rgba(*a, *b, *d, *e);
                    c.set_line_width(*width as f64);
                    c.stroke()?
                }
                Item::Shape(path, [a, b, d, e]) => {
                    trace(&c, path);
                    c.set_source_rgba(*a, *b, *d, *e);
                    c.fill()?
                }
                Item::Path(path, width, [a, b, d, e]) => {
                    trace(&c, path);
                    c.set_line_join(cairo::LineJoin::Round);
                    c.set_line_cap(cairo::LineCap::Round);
                    c.set_source_rgba(*a, *b, *d, *e);
                    c.set_line_width(*width as f64);
                    c.stroke()?
                }
                Item::Text {
                    rect,
                    text,
                    px,
                    ink,
                    align,
                    weight,
                } => {
                    let [x, y, w, h] = rect.map(f64::from);
                    let l = lay(&c, text, w, *px, *align, *weight);
                    c.move_to(x, y + (h - l.pixel_size().1 as f64) / 2.);
                    ink.set(&c);
                    pangocairo::functions::show_layout(&c, &l);
                }
                Item::Art(r, radius, art, alpha, fit) => {
                    let [x, y, w, h] = r.map(f64::from);
                    if let Some(img) = art.surface() {
                        let (iw, ih) = (img.width() as f64, img.height() as f64);
                        round(*r, *radius);
                        c.clip();
                        let (wide, tall) = (w / iw, h / ih);
                        let scale = match fit {
                            Fit::Fill => wide.max(tall),
                            Fit::Corner | Fit::Center => wide.min(tall),
                        };
                        let (dx, dy) = (w - iw * scale, h - ih * scale);
                        match fit {
                            Fit::Fill | Fit::Center => c.translate(x + dx / 2., y + dy / 2.),
                            Fit::Corner => c.translate(x, y + dy),
                        }
                        c.scale(scale, scale);
                        c.set_source_surface(img, 0., 0.)?;
                        c.paint_with_alpha(*alpha)?
                    }
                }
                Item::Icon(r, _, _) | Item::Preview(r, ..) => {
                    let (img, alpha) = match item {
                        Item::Icon(_, name, a) => (crate::icons::icon(name), *a),
                        Item::Preview(_, name, bytes) => (crate::icons::preview(name, bytes), 1.),
                        _ => unreachable!(),
                    };
                    let [x, y, w, h] = r.map(f64::from);
                    round(*r, BUTTON_RADIUS);
                    c.clip();
                    c.translate(x, y);
                    if let Some(img) = img {
                        // Fills its place, cropped where the shapes differ.
                        let (iw, ih) = (img.width() as f64, img.height() as f64);
                        let scale = (w / iw).max(h / ih);
                        c.translate((w - iw * scale) / 2., (h - ih * scale) / 2.);
                        c.scale(scale, scale);
                        c.set_source_surface(img, 0., 0.)?;
                        c.paint_with_alpha(alpha)?
                    } else if let Item::Icon(_, name, _) = item {
                        // No themed icon: a tinted tile with the app's initial.
                        c.set_source_rgba(0.23, 0.24, 0.41, alpha);
                        c.paint()?;
                        c.set_source_rgba(1., 1., 1., alpha);
                        c.set_font_size(h * 0.55);
                        c.move_to(w * 0.27, h * 0.72);
                        c.show_text(
                            &name
                                .chars()
                                .next()
                                .unwrap_or('?')
                                .to_uppercase()
                                .to_string(),
                        )?
                    }
                }
            }
            c.restore()?
        }
        drop(c);
        let mut bytes = surface.data()?.to_vec();
        for p in bytes.as_chunks_mut::<4>().0 {
            p.swap(0, 2)
        }
        Ok(bytes)
    }
}
