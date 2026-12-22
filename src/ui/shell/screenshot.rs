//! Screenshot, from the radial menu. Four white corner brackets, locked to
//! the head, frame the middle of the view while 3 · 2 · 1 counts down. At
//! zero they vanish, the frame loop grabs that frame (see
//! [`crate::capture`]), a soft flash plays inside the frame, and the image
//! is saved, put on the clipboard and announced. B cancels the countdown.
use super::{services::Notice, *};
use crate::capture::Image;
use std::{
    path::{Path, PathBuf},
    sync::{Arc, mpsc},
};

/// Numbers counted down, one a second.
const COUNT: u32 = 3;
const STEP: f32 = 1.;
/// The frame stands this far ahead of the eyes, so it is easy to focus.
const DISTANCE: f32 = 1.5;
/// Half the frame, as tangents of the head's view: the middle of the view,
/// about 63° by 44°.
const HALF: [f32; 2] = [0.62, 0.4];
/// Brackets, in the frame's mockup pixels: arm length, line width and the
/// radius of their bend.
const ARM: f32 = 96.;
const LINE: f32 = 7.;
const BEND: f32 = 30.;
/// The brackets ease in from this much larger.
const GROW: f32 = 0.06;
/// The number's square and type size, in mockup pixels.
const NUMBER: f32 = 260.;
const NUMBER_PX: f32 = 190.;
/// Each number fades and scales in from this share of its size, and fades
/// out just before the next.
const NUMBER_IN: f32 = 0.3;
const NUMBER_OUT: f32 = 0.2;
const NUMBER_SMALL: f32 = 0.6;
/// The flash peaks at once at this opacity and fades over this long.
const FLASH: f32 = 0.5;
const FLASH_PEAK: f32 = 0.55;
/// The hand that held B.
const HAND: usize = 1;
/// When a shot was taken, as its file name says it.
const STAMP: &str = "%Y-%m-%d-%H%M%S";
/// The thumbnail fits a notice's picture at twice its size.
const THUMBNAIL: [i32; 2] = [132, 92];

#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub enum Phase {
    #[default]
    Idle,
    /// Counting down since `start`; `ticked` numbers have been felt.
    Counting {
        start: f32,
        ticked: u32,
    },
    /// The frame without the brackets is being grabbed.
    Shutter,
    Flash {
        start: f32,
    },
}
/// Where a finished screenshot went.
struct Saved {
    path: PathBuf,
    thumbnail: PathBuf,
    png: Arc<[u8]>,
}
#[derive(Default)]
pub struct State {
    pub phase: Phase,
    /// The brackets' presence.
    show: Tween,
    /// The frame's corners in standing space, for the frame loop to grab
    /// and crop to. Set on the frame that shows no brackets.
    pub request: Option<[[f32; 3]; 4]>,
    /// Shots being encoded and written, off the frame loop.
    saving: Vec<(&'static str, mpsc::Receiver<Result<Saved, String>>)>,
    /// Where shots are saved, when not the user's Pictures/Screenshots.
    pub folder: Option<PathBuf>,
}
fn head(d: &Desktop) -> Matrix {
    let [x, y, z] = crate::geom::CENTER;
    d.shell
        .head
        .unwrap_or([[1., 0., 0., x], [0., 1., 0., y], [0., 0., 1., z]])
}
/// The frame's middle, facing the eyes.
fn pose(d: &Desktop) -> Matrix {
    Pose(head(d)).translate_local(0., 0., -DISTANCE)
}
/// The frame's corners in standing space: top left, top right, bottom
/// left, bottom right.
pub fn corners(head: Matrix) -> [[f32; 3]; 4] {
    let [w, h] = HALF.map(|t| t * DISTANCE);
    [[-w, h], [w, h], [-w, -h], [w, -h]].map(|[x, y]| Pose(head).apply([x, y, -DISTANCE]))
}
/// Start counting down, unless a countdown or capture is under way.
pub fn start(d: &mut Desktop) {
    let s = &mut d.shell.screenshot;
    if matches!(s.phase, Phase::Counting { .. } | Phase::Shutter) {
        return;
    }
    s.phase = Phase::Counting {
        start: d.now,
        ticked: 1,
    };
    s.show.toggle(d.now, true, PANEL, Ease::Out);
    let at = pose(d);
    d.cues.push((Cue::Tick, HAND, at))
}
/// B during the countdown cancels it. Returns whether this frame's B press
/// was spent on that, so it does not also open the radial menu.
pub fn input(router: &Router, d: &mut Desktop, sample: &Sample) -> bool {
    let b = crate::registry::Action::Radial as usize;
    let s = &mut d.shell.screenshot;
    let pressed = sample.buttons[b] && !router.buttons[b];
    if !pressed || !matches!(s.phase, Phase::Counting { .. }) {
        return false;
    }
    s.phase = Phase::Idle;
    s.show.toggle(d.now, false, QUICK, Ease::Out);
    let at = pose(d);
    d.cues.push((Cue::Press, HAND, at));
    true
}
/// Count, shoot and flash; and announce saved shots.
pub fn update(r: &mut Registry) {
    let d = &mut r.desktop;
    let now = d.now;
    let at = pose(d);
    let corners = corners(head(d));
    let s = &mut d.shell.screenshot;
    match s.phase {
        Phase::Counting { start, ticked } => {
            let passed = ((now - start) / STEP).max(0.) as u32;
            if passed >= COUNT {
                // This frame shows no brackets or number, and is the one
                // grabbed.
                s.phase = Phase::Shutter;
                s.show.snap(0.);
                s.request = Some(corners);
                d.cues.push((Cue::Press, HAND, at))
            } else if passed + 1 > ticked {
                s.phase = Phase::Counting {
                    start,
                    ticked: passed + 1,
                };
                d.cues.push((Cue::Tick, HAND, at))
            }
        }
        // The frame loop took the request: the grab has its frame.
        Phase::Shutter if s.request.is_none() => s.phase = Phase::Flash { start: now },
        Phase::Flash { start } if now - start >= FLASH => s.phase = Phase::Idle,
        _ => {}
    }
    let mut done = vec![];
    s.saving.retain(|(what, saving)| match saving.try_recv() {
        Ok(result) => {
            done.push((*what, result));
            false
        }
        Err(mpsc::TryRecvError::Empty) => true,
        Err(mpsc::TryRecvError::Disconnected) => false,
    });
    for (what, result) in done {
        let mut notice = Notice {
            app: "veron".into(),
            icon: "veron".into(),
            ..Default::default()
        };
        match result {
            Ok(saved) => {
                notice.message = format!("{what} saved");
                notice.image = format!("file:{}", saved.thumbnail.display());
                let mut contents = crate::clipboard::Contents::new();
                contents.insert("image/png".into(), saved.png);
                // Image viewers and file managers take the file itself.
                let uri = format!("file://{}", saved.path.display());
                contents.insert(
                    "text/uri-list".into(),
                    format!("{uri}\r\n").as_bytes().into(),
                );
                r.command(Command::Copy(contents))
            }
            Err(e) => notice.message = format!("{what} failed: {e}"),
        }
        let d = &mut r.desktop;
        d.shell.notifications.push(notice, d.now, false)
    }
}
/// The frame loop could not grab the view.
fn failed(r: &mut Registry, what: &'static str, e: anyhow::Error) {
    let (tell, saving) = mpsc::channel();
    let _ = tell.send(Err(format!("{e:#}")));
    r.desktop.shell.screenshot.saving.push((what, saving))
}
/// The grabbed view, or the camera's picture: save it and copy it, off the
/// frame loop. `what` it is will be told.
pub fn developed(r: &mut Registry, what: &'static str, image: anyhow::Result<Image>) {
    let image = match image {
        Ok(image) => image,
        Err(e) => return failed(r, what, e),
    };
    let s = &mut r.desktop.shell.screenshot;
    let folder = s
        .folder
        .clone()
        .or_else(|| std::env::var_os("HOME").map(|h| Path::new(&h).join("Pictures/Screenshots")));
    let stamp = local_time(STAMP);
    let (tell, saving) = mpsc::channel();
    s.saving.push((what, saving));
    std::thread::spawn(move || {
        let saved = match folder {
            Some(folder) => save(&image, &folder, &stamp).map_err(|e| format!("{e:#}")),
            None => Err("no home folder".into()),
        };
        let _ = tell.send(saved);
    });
}
/// `veron-YYYY-MM-DD-HHMMSS.png` in the folder, numbered on when a shot
/// in the same second has the name.
fn unused(folder: &Path, stamp: &str) -> PathBuf {
    (1..)
        .map(|n| match n {
            1 => format!("veron-{stamp}.png"),
            n => format!("veron-{stamp}-{n}.png"),
        })
        .map(|name| folder.join(name))
        .find(|path| !path.exists())
        .unwrap()
}
fn save(image: &Image, folder: &Path, stamp: &str) -> anyhow::Result<Saved> {
    use gdk_pixbuf::{Colorspace, InterpType, Pixbuf, glib::Bytes};
    let [w, h] = image.size.map(|v| v as i32);
    // The view is opaque.
    let rgb: Vec<u8> = image
        .rgba
        .as_chunks::<4>()
        .0
        .iter()
        .flat_map(|p| [p[0], p[1], p[2]])
        .collect();
    let pixbuf = Pixbuf::from_bytes(
        &Bytes::from_owned(rgb),
        Colorspace::Rgb,
        false,
        8,
        w,
        h,
        w * 3,
    );
    let png: Arc<[u8]> = pixbuf.save_to_bufferv("png", &[])?.into();
    std::fs::create_dir_all(folder)?;
    let path = unused(folder, stamp);
    std::fs::write(&path, &png)?;
    // The thumbnail is cut to the notice's picture, not squeezed.
    let [tw, th] = THUMBNAIL;
    let (cw, ch) = if w * th > h * tw {
        (h * tw / th, h)
    } else {
        (w, w * th / tw)
    };
    let thumb = pixbuf
        .new_subpixbuf((w - cw) / 2, (h - ch) / 2, cw.max(1), ch.max(1))
        .scale_simple(tw, th, InterpType::Bilinear)
        .ok_or_else(|| anyhow::anyhow!("no thumbnail"))?;
    let dir = std::env::var_os("XDG_RUNTIME_DIR").map_or_else(std::env::temp_dir, PathBuf::from);
    let dir = dir.join("veron");
    std::fs::create_dir_all(&dir)?;
    let thumbnail = dir.join(path.file_name().unwrap());
    thumb.savev(&thumbnail, "png", &[])?;
    Ok(Saved {
        path,
        thumbnail,
        png,
    })
}
/// The frame's size in mockup pixels.
fn frame() -> [f32; 2] {
    HALF.map(|t| (2. * t * DISTANCE / UNIT).round())
}
fn brackets(at: Matrix, alpha: f32) -> Spec {
    let [w, h] = frame();
    let mut c = Canvas::new(w, h);
    // The bend's Bézier handles: a quarter circle.
    let k = BEND * 0.5523;
    let m = LINE / 2.;
    for [sx, sy] in [[1., 1.], [-1., 1.], [1., -1.], [-1., -1.]] {
        // Drawn for the top left corner and mirrored into the others.
        let p = |[x, y]: [f32; 2]| {
            [
                if sx > 0. { x } else { w - x },
                if sy > 0. { y } else { h - y },
            ]
        };
        c.stroke(
            vec![
                Seg::Move(p([m, m + ARM])),
                Seg::Line(p([m, m + BEND])),
                Seg::Curve(p([m, m + BEND - k]), p([m + BEND - k, m]), p([m + BEND, m])),
                Seg::Line(p([m + ARM, m])),
            ],
            LINE,
            WHITE,
        )
    }
    let mut spec = c.finish("screenshot", at, alpha);
    spec.material = Material::Plain;
    spec.size = spec.size.map(|v| v * (1. + GROW * (1. - alpha)));
    spec
}
fn number(at: Matrix, n: u32, t: f32) -> Spec {
    let mut c = Canvas::new(NUMBER, NUMBER);
    c.numeral([0., 0., NUMBER, NUMBER], n.to_string(), NUMBER_PX);
    let appear = Ease::Out.at((t / NUMBER_IN).clamp(0., 1.));
    let leave = 1. - ((t - (STEP - NUMBER_OUT)) / NUMBER_OUT).clamp(0., 1.);
    let mut spec = c.finish("screenshot-number", at, appear * leave);
    spec.material = Material::Plain;
    spec.size = spec
        .size
        .map(|v| v * (NUMBER_SMALL + (1. - NUMBER_SMALL) * appear));
    spec
}
/// A soft white glow filling the frame, drawn small and stretched so its
/// edges blur.
fn flash(at: Matrix, t: f32) -> Spec {
    const SMALL: [f32; 2] = [66., 43.];
    const FEATHER: usize = 6;
    let mut c = Canvas::new(SMALL[0], SMALL[1]);
    for i in 0..FEATHER {
        let inset = i as f32 * 2.5;
        let r = [inset, inset, SMALL[0] - inset * 2., SMALL[1] - inset * 2.];
        c.fill(r, 8., [1., 1., 1., 1. / FEATHER as f64])
    }
    let fade = 1. - Ease::Out.at((t / FLASH).clamp(0., 1.));
    let mut spec = c.finish("screenshot-flash", at, FLASH_PEAK * fade);
    spec.material = Material::Plain;
    spec.size = frame().map(|v| v * UNIT);
    spec
}
pub fn draw(d: &Desktop) -> Vec<Spec> {
    let s = &d.shell.screenshot;
    let at = pose(d);
    let mut out = vec![];
    match s.phase {
        Phase::Shutter => {}
        Phase::Flash { start } => out.push(flash(at, d.now - start)),
        Phase::Counting { start, .. } => {
            let passed = ((d.now - start) / STEP).max(0.);
            let n = COUNT.saturating_sub(passed as u32);
            if n > 0 {
                out.push(number(at, n, passed.fract() * STEP))
            }
        }
        Phase::Idle => {}
    }
    let a = s.show.value(d.now);
    if a > 0. && s.phase != Phase::Shutter {
        // Brackets first, so the number draws over them.
        out.insert(0, brackets(at, a))
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    fn keys(d: &Desktop) -> Vec<String> {
        draw(d).into_iter().map(|s| s.key).collect()
    }
    fn ticks(d: &mut Desktop) -> Vec<Cue> {
        d.cues.drain(..).map(|(cue, _, _)| cue).collect()
    }
    fn step(r: &mut Registry, now: f32) {
        r.desktop.now = now;
        update(r)
    }
    #[test]
    fn it_counts_three_ticks_then_grabs_a_frame_without_its_brackets() {
        let mut r = Registry::default();
        r.desktop.now = 1.;
        start(&mut r.desktop);
        assert_eq!(ticks(&mut r.desktop), [Cue::Tick]);
        step(&mut r, 1.05);
        assert_eq!(keys(&r.desktop), ["screenshot", "screenshot-number"]);
        let mut felt = vec![];
        let mut t = 1.05;
        while r.desktop.shell.screenshot.request.is_none() {
            t += 1. / 60.;
            step(&mut r, t);
            felt.extend(ticks(&mut r.desktop));
            assert!(t < 4.1, "no shot");
        }
        // One tick per number, then the press as it grabs, at zero.
        assert_eq!(felt, [Cue::Tick, Cue::Tick, Cue::Press]);
        assert!((t - 4.).abs() < 0.02, "{t}");
        // The grabbed frame has nothing of the screenshot's own in it.
        assert!(keys(&r.desktop).is_empty());
        // The frame is head-locked: straight ahead of the default head.
        let [tl, _, _, br] = r.desktop.shell.screenshot.request.unwrap();
        assert!((tl[2] - -DISTANCE).abs() < 1e-5 && tl[0] < 0. && br[0] > 0. && tl[1] > br[1]);
        // The frame loop takes the request, and the flash follows.
        r.desktop.shell.screenshot.request = None;
        step(&mut r, t + 0.02);
        assert_eq!(keys(&r.desktop), ["screenshot-flash"]);
        step(&mut r, t + 0.02 + FLASH + 0.01);
        assert_eq!(r.desktop.shell.screenshot.phase, Phase::Idle);
        assert!(keys(&r.desktop).is_empty());
    }
    #[test]
    fn b_cancels_the_countdown() {
        let mut r = Registry::default();
        r.desktop.now = 1.;
        start(&mut r.desktop);
        step(&mut r, 2.5);
        let router = Router::default();
        // Without B the countdown runs on, and the pointer is free.
        assert!(!input(&router, &mut r.desktop, &Sample::default()));
        assert!(matches!(
            r.desktop.shell.screenshot.phase,
            Phase::Counting { .. }
        ));
        let mut sample = Sample::default();
        sample.buttons[crate::registry::Action::Radial as usize] = true;
        assert!(input(&router, &mut r.desktop, &sample));
        assert_eq!(r.desktop.shell.screenshot.phase, Phase::Idle);
        // The brackets fade away and no frame is ever grabbed.
        assert_eq!(keys(&r.desktop), ["screenshot"]);
        for i in 0..240 {
            step(&mut r, 2.5 + i as f32 / 60.);
            assert!(r.desktop.shell.screenshot.request.is_none());
        }
        assert!(keys(&r.desktop).is_empty());
        // Outside a countdown B is the radial menu's.
        assert!(!input(&router, &mut r.desktop, &sample));
    }
    #[test]
    fn shots_are_named_by_the_second_and_never_overwrite() -> anyhow::Result<()> {
        let folder = std::env::temp_dir().join(format!("veron-shots-{}", std::process::id()));
        let _clean = scopeguard::guard((), |_| {
            let _ = std::fs::remove_dir_all(&folder);
        });
        let stamp = "2026-12-20-041501";
        // Two pixels wide, one high: red, then blue.
        let image = Image {
            size: [2, 1],
            rgba: vec![255, 0, 0, 255, 0, 0, 255, 255],
        };
        let first = save(&image, &folder.join("new"), stamp)?;
        assert_eq!(first.path, folder.join("new/veron-2026-12-20-041501.png"));
        let second = save(&image, &folder.join("new"), stamp)?;
        assert_eq!(
            second.path.file_name().unwrap(),
            "veron-2026-12-20-041501-2.png"
        );
        // What was written is the image, and is what the clipboard gets.
        assert_eq!(std::fs::read(&first.path)?, &*first.png);
        let back = gdk_pixbuf::Pixbuf::from_file(&first.path)?;
        assert_eq!([back.width(), back.height()], [2, 1]);
        let px = back.read_pixel_bytes();
        assert_eq!(px[..3], [255, 0, 0]);
        assert_eq!(px[px.len() - 3..], [0, 0, 255]);
        let thumb = gdk_pixbuf::Pixbuf::from_file(&first.thumbnail)?;
        assert_eq!([thumb.width(), thumb.height()], THUMBNAIL);
        let _ = std::fs::remove_file(&first.thumbnail);
        let _ = std::fs::remove_file(&second.thumbnail);
        Ok(())
    }
    #[test]
    fn the_stamp_reads_as_the_file_name_wants() {
        let t = gdk_pixbuf::glib::DateTime::from_local(2026, 12, 20, 4, 15, 1.).unwrap();
        assert_eq!(t.format(STAMP).unwrap(), "2026-12-20-041501");
    }
}
