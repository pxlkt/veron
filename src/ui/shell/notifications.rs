//! Toasts and the notification list. Both rise from the middle of the taskbar.
use super::{services::Notice, *};
const WIDTH: f32 = 368.;
const CARD: f32 = 62.;
const PITCH: f32 = 70.;
const HEADER: f32 = 40.;
const VISIBLE: usize = 4;
const KEPT: usize = 100;
/// A toast stays this long, with a rise and a sink at either end.
const STAY: f32 = 4.;
const RISE_TIME: f32 = 0.55;
const SINK_TIME: f32 = 0.35;
const TOAST_RISE: f32 = 0.137;
pub const TOAST_TILT: f32 = 22.;
const TILT: f32 = 14.;
/// Cards arrive one after another when the list opens.
const STAGGER: f32 = 0.05;
#[derive(Default)]
pub struct Inbox {
    items: Vec<Notice>,
    pub unread: bool,
    /// When the current toast appeared.
    toast: Option<f32>,
    offset: usize,
}
/// It comes now, unless it says when.
fn stamp(notice: &mut Notice) {
    if notice.time.is_empty() {
        notice.time = clock_time()
    }
}
impl Inbox {
    pub fn push(&mut self, mut notice: Notice, now: f32, silent: bool) {
        stamp(&mut notice);
        // A replacement keeps its place in the session's numbering.
        if notice.id > 0 {
            self.items.retain(|item| item.id != notice.id)
        }
        self.items.insert(0, notice);
        self.items.truncate(KEPT);
        self.unread = true;
        self.offset = 0;
        self.toast = (!silent).then_some(now)
    }
    /// Change a notice in place, without a new toast. A notice that has
    /// gone is shown anew.
    pub fn replace(&mut self, mut notice: Notice, now: f32) {
        stamp(&mut notice);
        match self.items.iter_mut().find(|item| item.id == notice.id) {
            Some(item) => *item = notice,
            None => self.push(notice, now, false),
        }
    }
    #[cfg(test)]
    pub fn items(&self) -> &[Notice] {
        &self.items
    }
    /// Forget what apps have told of, which is another on every machine.
    #[cfg(test)]
    pub fn only_ours(&mut self) {
        let shown = self.items.first().is_some_and(|v| v.glyph.is_some());
        self.items.retain(|v| v.glyph.is_some());
        self.toast = self.toast.filter(|_| shown);
        // The mark for this is on the list's button.
        self.unread = false
    }
    pub fn read(&mut self) {
        self.unread = false;
    }
    pub fn clear(&mut self) {
        *self = Default::default()
    }
    /// Start sinking the toast now.
    pub fn dismiss(&mut self, now: f32) {
        if let Some(t) = &mut self.toast {
            *t = t.min(now - RISE_TIME - STAY)
        }
    }
    pub fn scroll(&mut self, d: i32) {
        self.offset = self
            .offset
            .saturating_add_signed(d as isize)
            .min(self.items.len().saturating_sub(VISIBLE))
    }
}
const CARD_RADIUS: f32 = 20.;
/// The button on a notice from veron, at the card's right.
const ACTION: [f32; 2] = [92., 28.];
fn card(c: &mut Canvas, v: &Notice, y: f32) {
    c.fill([0., y, WIDTH, CARD], CARD_RADIUS, GLASS);
    let icon = [14., y + 15., 32., 32.];
    match v.glyph {
        Some(glyph) => c.glyph(glyph, icon, 26., Ink::Bright),
        None => c.icon(icon, &v.icon, 1.),
    }
    if !v.note.is_empty() || v.action.is_some() {
        // veron's own: what happened, then small print beside its button.
        let right = WIDTH - 14.;
        c.line(
            [58., y + 8., right - 58., 21.],
            &*v.message,
            14.,
            Ink::Bright,
        );
        let button = [right - ACTION[0], y + 28., ACTION[0], ACTION[1]];
        let note = right
            - 58.
            - if v.action.is_some() {
                ACTION[0] + 8.
            } else {
                0.
            };
        let lines = v.note.lines().count() as f32;
        for (i, line) in v.note.lines().enumerate() {
            let y = y + 42. + 15. * (i as f32 - (lines - 1.) / 2.);
            c.line([58., y - 11., note, 22.], line, 11.5, Ink::Dim)
        }
        if let Some(action) = v.action {
            c.primary(button, "Move here", action)
        }
        return;
    }
    let w = if v.image.is_empty() { 288. } else { 218. };
    c.line([58., y + 9., w - 68., 21.], &*v.app, 14., Ink::Bright);
    c.line([58. + w - 60., y + 9., 64., 21.], &*v.time, 11.5, Ink::Dim);
    c.line([58., y + 30., w, 22.], &*v.message, 13., Ink::Alpha(0.65));
    if !v.image.is_empty() {
        c.icon([294., y + 8., 66., 46.], &v.image, 1.)
    }
}
pub fn draw(d: &Desktop, a: f32) -> Spec {
    let s = &d.shell;
    let n = &s.notifications;
    let height = HEADER + PITCH * VISIBLE as f32;
    let mut c = Canvas::new(WIDTH, height);
    c.line([8., 0., 152., 34.], "Notifications", 14., Ink::Bright);
    c.button([280., 0., 88., 32.], "Clear all", Btn::Clear);
    if n.offset > 0 {
        c.button(
            [166., 0., 44., 32.],
            Glyph::Left,
            Btn::Scroll(-(VISIBLE as i32)),
        )
    }
    if n.items.len() > n.offset + VISIBLE {
        c.button(
            [218., 0., 44., 32.],
            Glyph::Right,
            Btn::Scroll(VISIBLE as i32),
        )
    }
    if n.items.is_empty() {
        c.text([0., HEADER, WIDTH, CARD], "No notifications", 13.)
    }
    let opened = s.motion(Panel::Notifications).elapsed(d.now);
    for (i, v) in n.items.iter().skip(n.offset).take(VISIBLE).enumerate() {
        let t = Ease::Out.at((opened - STAGGER * i as f32) / PANEL);
        card(&mut c, v, HEADER + PITCH * i as f32 + 18. * (1. - t))
    }
    c.finish(
        Panel::Notifications.key(),
        s.above(d, Panel::Notifications, height, TILT),
        a,
    )
}
/// How far the toast has risen, while there is one.
fn risen(d: &Desktop) -> Option<f32> {
    let s = &d.shell;
    let elapsed = d.now - s.notifications.toast?;
    let leaving = elapsed - RISE_TIME - STAY;
    // Apps do not come between them and a film, but who joins them there does.
    let ours = (s.notifications.items.first()).is_some_and(|v| v.glyph.is_some());
    if leaving >= SINK_TIME || s.theater.open && !ours {
        return None;
    }
    Some(if leaving > 0. {
        1. - Ease::Out.at(leaving / SINK_TIME)
    } else {
        Ease::Spring.at(elapsed / RISE_TIME)
    })
}
/// The height the toast takes up above the taskbar's top edge.
pub fn clearance(d: &Desktop) -> f32 {
    risen(d).map_or(0., |a| TOAST_RISE * a.max(0.))
}
pub fn toast(d: &Desktop) -> Option<Spec> {
    let s = &d.shell;
    let a = risen(d)?;
    let mut c = Canvas::new(WIDTH, CARD);
    // Pressed anywhere it opens the list, but for its button, which is on
    // top of that.
    #[allow(unused_mut)]
    let mut opens = s.open.is_none();
    #[cfg(test)]
    {
        // A browser has no list.
        opens &= !s.lobby.browser
    }
    if opens {
        c.hit(
            [0., 0., WIDTH, CARD],
            CARD_RADIUS,
            Btn::Open(Panel::Notifications),
        )
    }
    card(&mut c, s.notifications.items.first()?, 0.);
    let pose = s.anchor(
        d,
        taskbar::TOP - CARD * UNIT / 2. + TOAST_RISE * a,
        taskbar::DEPTH + 0.01,
        TOAST_TILT,
    );
    Some(c.finish("toast", pose, a))
}
#[cfg(test)]
mod tests {
    use super::*;
    use crate::ui::{Action, touch};
    #[test]
    fn in_theater_only_who_joins_is_told_of() {
        let mut d = Desktop::default();
        d.shell.theater.open = true;
        for (glyph, shown) in [(None, false), (Some(Glyph::Group), true)] {
            let notice = Notice {
                glyph,
                ..Default::default()
            };
            d.shell.notifications.push(notice, 0., false);
            d.now = 1.;
            assert_eq!(toast(&d).is_some(), shown)
        }
    }
    #[test]
    fn a_toasts_button_is_pressed_on_the_toast() {
        let mut d = Desktop::default();
        let notice = Notice {
            message: "Discord is open on your desktop".into(),
            action: Some(Btn::MoveHere(7)),
            ..Default::default()
        };
        d.shell.notifications.push(notice, 0., false);
        d.now = 1.;
        let toast = [toast(&d).unwrap()];
        let press = |x: f32, y: f32| {
            let at = place(toast[0].pose, [WIDTH, CARD], [x, y]);
            let ray = Pose(at).translate_local(0., 0., 0.3);
            match touch(&toast, ray).and_then(|t| t.action) {
                Some(Action::Shell(b)) => Some(b),
                _ => None,
            }
        };
        assert_eq!(press(WIDTH - 60., 42.), Some(Btn::MoveHere(7)));
        assert_eq!(press(100., 20.), Some(Btn::Open(Panel::Notifications)));
    }
}
