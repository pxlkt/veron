//! The interface's icons, built in from `assets/icons` and drawn with cairo
//! in whatever color is set: Google's Material Symbols Rounded, and for
//! what comes from T3 Code the Lucide icons its sidebar has.
use anyhow::{Context as _, Result, bail, ensure};
use pangocairo::cairo::{self, Context};
use std::f64::consts::TAU;
macro_rules! glyphs {
    ($($name:ident $file:literal,)*) => {
        #[derive(Debug, Clone, Copy, PartialEq)]
        #[cfg_attr(test, derive(serde::Serialize))]
        pub enum Glyph { $($name),* }
        impl Glyph {
            #[cfg(test)]
            pub const ALL: &[Self] = &[$(Self::$name),*];
            pub fn svg(self) -> &'static str {
                match self {
                    $(Self::$name => include_str!(concat!("../assets/icons/", $file, ".svg")),)*
                }
            }
        }
    };
}
glyphs! {
    Apps "material/apps",
    Back10 "material/replay_10",
    Backspace "material/backspace",
    Bell "material/notifications",
    Camera "material/photo_camera",
    Close "material/close",
    Copy "material/content_copy",
    Dnd "material/do_not_disturb_on",
    Drag "material/drag_indicator",
    Drone "material/drone",
    Enter "material/keyboard_return",
    Eye "material/visibility",
    Flip "material/flip_camera_ios",
    Forward10 "material/forward_10",
    Gamepad "material/stadia_controller",
    Group "material/group",
    HangUp "material/call_end",
    Headset "material/headset_mic",
    HeadsetOff "material/headset_off",
    Keyboard "material/keyboard",
    Landscape "material/landscape",
    Left "material/chevron_left",
    Louder "material/volume_up",
    Seat "material/event_seat",
    Hdmi "material/settings_input_hdmi",
    Mic "material/mic",
    MicOff "material/mic_off",
    Minimize "material/remove",
    Next "material/skip_next",
    Paste "material/content_paste",
    Pause "material/pause",
    Pip "material/pip",
    Play "material/play_arrow",
    Plus "material/add",
    Previous "material/skip_previous",
    Quieter "material/volume_down",
    Recenter "material/center_focus_strong",
    Right "material/chevron_right",
    Screen "material/screen_share",
    Search "material/search",
    Shift "material/shift",
    Silent "material/volume_off",
    Space "material/space_bar",
    Theater "material/theaters",
    Tilt "material/screen_rotation_up",
    Timer "material/timer",
    View "material/head_mounted_device",
    Widgets "material/widgets",
    Window "material/web_asset",
    ThreadApproval "lucide/shield-question-mark",
    ThreadDone "lucide/circle-check",
    ThreadFailed "lucide/circle-alert",
    ThreadInput "lucide/message-circle-question-mark",
    ThreadWaiting "lucide/circle-dot-dashed",
    ThreadWoke "lucide/alarm-clock",
    ThreadWorking "lucide/circle-dashed",
}
impl Glyph {
    /// Draw it in the source's color, its grid `size` across and centered
    /// on a point.
    pub fn draw(self, c: &Context, [x, y]: [f64; 2], size: f64) -> Result<()> {
        let mut tags = self.svg().split('<').skip(1);
        let svg = tags.next().context("the icon is empty")?;
        let [left, top, grid, _] = numbers(attribute(svg, "viewBox")?)?;
        c.save()?;
        c.translate(x - size / 2., y - size / 2.);
        c.scale(size / grid, size / grid);
        c.translate(-left, -top);
        // Text leaves its place behind, and a path would start from it.
        c.new_path();
        for tag in tags {
            let number = |name| -> Result<f64> { Ok(attribute(tag, name)?.parse()?) };
            match tag.split([' ', '>']).next() {
                Some("path") => trace(c, attribute(tag, "d")?)?,
                Some("circle") => {
                    c.new_sub_path();
                    c.arc(number("cx")?, number("cy")?, number("r")?, 0., TAU);
                    c.close_path()
                }
                Some("line") => {
                    c.move_to(number("x1")?, number("y1")?);
                    c.line_to(number("x2")?, number("y2")?)
                }
                _ => {}
            }
        }
        if let Ok(width) = attribute(svg, "stroke-width") {
            c.set_line_width(width.parse()?);
            c.set_line_cap(cairo::LineCap::Round);
            c.set_line_join(cairo::LineJoin::Round);
            c.stroke()?
        } else {
            c.fill()?
        }
        c.restore()?;
        Ok(())
    }
}
fn attribute<'a>(tag: &'a str, name: &str) -> Result<&'a str> {
    tag.split_once(&format!(" {name}=\""))
        .and_then(|(_, rest)| rest.split_once('"'))
        .map(|(value, _)| value)
        .with_context(|| format!("the icon's {tag:?} has no {name}"))
}
fn numbers<const N: usize>(mut s: &str) -> Result<[f64; N]> {
    let mut v = [0.; N];
    for v in &mut v {
        (*v, s) = number(s).context("the icon lacks a number")?
    }
    Ok(v)
}
/// The number at the start of `s`, and what follows it. Numbers may touch:
/// a sign or a second point starts the next one.
fn number(s: &str) -> Option<(f64, &str)> {
    let s = s.trim_start_matches([' ', ',']);
    let mut point = false;
    let end = s
        .char_indices()
        .find(|&(i, ch)| match ch {
            '-' => i > 0,
            '.' => std::mem::replace(&mut point, true),
            _ => !ch.is_ascii_digit(),
        })
        .map_or(s.len(), |(i, _)| i);
    Some((s[..end].parse().ok()?, &s[end..]))
}
/// Path data, without the few commands these icons never use.
fn trace(c: &Context, mut path: &str) -> Result<()> {
    let mut at = [0.; 2];
    let mut start = at;
    // The last quadratic curve's control point, for a `t` after it.
    let mut control = None;
    while let Some(ch) = path.trim_start().chars().next() {
        path = &path.trim_start()[ch.len_utf8()..];
        let mut command = ch.to_ascii_uppercase();
        let count = match command {
            'Z' => {
                c.close_path();
                (at, control) = (start, None);
                continue;
            }
            'H' | 'V' => 1,
            'M' | 'L' | 'T' => 2,
            'Q' => 4,
            'C' => 6,
            'A' => 7,
            _ => bail!("the icon's path has a {ch:?}"),
        };
        // A command's numbers may repeat without its letter.
        while let Some((first, rest)) = number(path) {
            let mut v = [first, 0., 0., 0., 0., 0., 0.];
            path = rest;
            for v in &mut v[1..count] {
                (*v, path) = number(path).context("the icon's path lacks a number")?
            }
            let from = if ch.is_ascii_lowercase() { at } else { [0.; 2] };
            let point = |i: usize| [from[0] + v[i], from[1] + v[i + 1]];
            let mut bend = None;
            let to = match command {
                'H' => [from[0] + v[0], at[1]],
                'V' => [at[0], from[1] + v[0]],
                'T' => {
                    let [x, y] = control.unwrap_or(at);
                    bend = Some([2. * at[0] - x, 2. * at[1] - y]);
                    point(0)
                }
                _ => point(count - 2),
            };
            match command {
                'M' => {
                    c.move_to(to[0], to[1]);
                    start = to;
                    // Further points after a move are lines.
                    command = 'L'
                }
                'Q' | 'T' => {
                    let [x, y] = *bend.get_or_insert(point(0));
                    // The same curve as a cubic.
                    let near = |end: f64, bend: f64| end + (bend - end) * 2. / 3.;
                    c.curve_to(
                        near(at[0], x),
                        near(at[1], y),
                        near(to[0], x),
                        near(to[1], y),
                        to[0],
                        to[1],
                    )
                }
                'C' => {
                    let ([a, b], [d, e]) = (point(0), point(2));
                    c.curve_to(a, b, d, e, to[0], to[1])
                }
                'A' => {
                    ensure!(v[0] == v[1], "the icon's path has an elliptic arc");
                    arc(c, at, to, v[0], v[3] != 0., v[4] != 0.)
                }
                _ => c.line_to(to[0], to[1]),
            }
            (at, control) = (to, bend)
        }
    }
    Ok(())
}
/// Part of a circle of this radius between two points: the longer or the
/// shorter way round, clockwise or not.
fn arc(c: &Context, from: [f64; 2], to: [f64; 2], radius: f64, long: bool, clockwise: bool) {
    let [x, y] = [0, 1].map(|k| (from[k] - to[k]) / 2.);
    let half = x.hypot(y);
    if half == 0. {
        return;
    }
    // Too small a circle grows until it reaches both.
    let radius = radius.max(half);
    let away = (radius * radius - half * half).max(0.).sqrt() / half;
    let away = if long == clockwise { -away } else { away };
    let middle = [
        (from[0] + to[0]) / 2. + away * y,
        (from[1] + to[1]) / 2. - away * x,
    ];
    let angle = |p: [f64; 2]| (p[1] - middle[1]).atan2(p[0] - middle[0]);
    let turn = if clockwise {
        Context::arc
    } else {
        Context::arc_negative
    };
    turn(c, middle[0], middle[1], radius, angle(from), angle(to))
}
#[cfg(test)]
mod tests {
    use super::*;
    use pangocairo::cairo::{Format, ImageSurface};
    #[test]
    fn every_icon_is_drawn_in_the_middle_of_its_grid() {
        const N: usize = 240;
        for &glyph in Glyph::ALL {
            let mut surface = ImageSurface::create(Format::A8, N as i32, N as i32).unwrap();
            let c = Context::new(&surface).unwrap();
            glyph.draw(&c, [N as f64 / 2.; 2], N as f64).unwrap();
            drop(c);
            let stride = surface.stride() as usize;
            let bytes = surface.data().unwrap();
            let (mut low, mut high) = ([N; 2], [0; 2]);
            for (y, row) in bytes.chunks(stride).enumerate() {
                for (x, _) in row[..N].iter().enumerate().filter(|(_, a)| **a > 64) {
                    for (k, v) in [x, y].into_iter().enumerate() {
                        low[k] = low[k].min(v);
                        high[k] = high[k].max(v)
                    }
                }
            }
            // Inside the grid, and no further off than the icons' own
            // optical corrections: a play triangle sits right of center.
            for k in 0..2 {
                assert!(low[k] > 0 && high[k] < N - 1, "{glyph:?} is cut off");
                let off = (low[k] + high[k]) as f32 / 2. / N as f32 - 0.5;
                assert!(off.abs() < 0.07, "{glyph:?} sits {off} off center")
            }
        }
    }
    #[test]
    fn numbers_may_touch() {
        assert_eq!(number("11-28"), Some((11., "-28")));
        assert_eq!(number("-.5.25 3"), Some((-0.5, ".25 3")));
        assert_eq!(number(", 7Z"), Some((7., "Z")));
        assert_eq!(number("Z"), None)
    }
}
