//! Dictation in the shell: the taskbar's level bars, a caption with what is
//! being heard and Backspace and Enter at its end, the start and stop cues,
//! and a notice when it fails.
use super::*;
use crate::{
    compositor::REPEAT_DELAY,
    dictation::{Effect, Phase, Session},
};
const KEY: &str = "caption";
const WIDTH: f32 = 440.;
const HEIGHT: f32 = 40.;
/// The round buttons at its right end, and the room around them.
const BUTTON: f32 = 32.;
const INSET: f32 = (HEIGHT - BUTTON) / 2.;
/// The caption is this far above the taskbar, before the windows that stand
/// there in theater, or this far above a toast.
const GAP: f32 = 0.008;
const RISE: f32 = 0.03;
/// Characters typed per frame: faster than speech, gentle on the client.
const TYPING: usize = 6;
/// The A button is under the right thumb.
const HAND: usize = 1;
/// How far each bar grows at full level.
const BARS: [f32; 3] = [13., 21., 10.];
const BAR: f32 = 7.;
/// While the microphone is not open yet the bars roll slowly.
const WAITING: f32 = 0.35;
const WAITING_SPEED: f32 = 5.;
/// Words that Backspace deletes in a second while it is held.
const ERASE: f32 = 8.;
/// The caption's buttons, which type into the focused window.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[cfg_attr(test, derive(serde::Serialize))]
pub enum Key {
    /// Deletes the word before the cursor.
    Backspace,
    Enter,
}
impl Key {
    const ALL: [Self; 2] = [Self::Backspace, Self::Enter];
    fn tap(self, r: &mut Registry) {
        match self {
            Self::Backspace if terminal(r) => keyboard::tap(r, W, Some(keyboard::CTRL)),
            Self::Backspace => keyboard::tap(r, keyboard::BACKSPACE, Some(keyboard::CTRL)),
            Self::Enter => keyboard::tap(r, keyboard::ENTER, None),
        }
    }
    fn glyph(self) -> Glyph {
        match self {
            Self::Backspace => Glyph::Backspace,
            Self::Enter => Glyph::Enter,
        }
    }
    /// Held, it acts again and again, as a keyboard's key does.
    fn repeats(self) -> bool {
        self == Self::Backspace
    }
    /// Where it sits on the caption, from the right end.
    fn rect(self) -> Rect {
        let from_right = Self::ALL.len() - Self::ALL.iter().position(|k| *k == self).unwrap();
        let x = WIDTH - (INSET + BUTTON) * from_right as f32;
        [x, INSET, BUTTON, BUTTON]
    }
}
const W: u16 = 17;
/// Whether the focused window is a terminal. Shells take Ctrl+Backspace for
/// a plain Backspace, and delete a word with Ctrl+W.
fn terminal(r: &Registry) -> bool {
    let Some(w) = r.focused().and_then(|id| r.windows.get(&id)) else {
        return false;
    };
    let (class, _) = chrome::label(w);
    let mut apps = r.desktop.shell.launcher.apps.iter();
    apps.any(|a| a.terminal && a.owns(&class))
}
#[derive(Default)]
pub struct State {
    pub show: Tween,
    caption: Tween,
    /// Whether the services were told that dictation listens.
    listening: bool,
    /// While a held key repeats: which, and when it next does.
    repeat: Option<(Key, f32)>,
}
pub fn toggle(d: &mut Desktop) {
    if let Some(effect) = d.shell.dictation.toggle() {
        react(d, effect)
    }
}
pub fn listens(s: &Shell) -> bool {
    use crate::dictation::Phase;
    !matches!(s.dictation.session.phase, Phase::Off | Phase::Finishing)
}
/// Stop listening, if it is.
pub fn hush(d: &mut Desktop) {
    if listens(&d.shell) {
        toggle(d)
    }
}
fn react(d: &mut Desktop, effect: Effect) {
    let cue = match effect {
        Effect::Started => Cue::VoiceStart,
        Effect::Stopped => Cue::VoiceStop,
        Effect::Failed(message) => {
            let notice = services::Notice {
                app: "Dictation".into(),
                icon: "audio-input-microphone".into(),
                message,
                ..Default::default()
            };
            let silent = d.shell.open.is_some();
            d.shell.notifications.push(notice, d.now, silent);
            return;
        }
    };
    d.cues.push((cue, HAND, taskbar::pose(d)))
}
/// Follow the speech process and type what it has committed.
pub fn update(r: &mut Registry) {
    let d = &mut r.desktop;
    for effect in d.shell.dictation.poll() {
        react(d, effect)
    }
    // The caption stays while a laser is on it, so its buttons can be
    // reached after dictation stops, and while one of them is held.
    let aimed = (d.beams.iter().flatten())
        .any(|(ray, _)| crate::ui::touch(&d.frame, *ray).is_some_and(|t| t.spec.key == KEY));
    let (now, s) = (d.now, &mut d.shell);
    let on = s.dictation.active();
    let listening = s.dictation.session.phase == Phase::Listening;
    if listening != s.voice.listening
        && let Some(services) = &s.services
    {
        services.send(services::Request::Dictating(listening));
        s.voice.listening = listening
    }
    s.voice.show.toggle(now, on, QUICK, Ease::Out);
    let wanted = on || aimed || s.voice.repeat.is_some();
    let wanted = wanted && s.open.is_none();
    s.voice.caption.toggle(now, wanted, QUICK, Ease::Out);
    for c in s.dictation.keys(TYPING) {
        keyboard::type_char(r, c)
    }
}
/// A caption button was pressed: do what it does, and start repeating it.
pub fn press(r: &mut Registry, key: Key) {
    key.tap(r);
    let v = &mut r.desktop.shell.voice;
    let delay = REPEAT_DELAY as f32 / 1000.;
    v.repeat = key.repeats().then_some((key, r.desktop.now + delay))
}
/// Each frame the trigger that pressed a caption button is `down`, it acts
/// again as often as `ERASE` says; letting go stops it.
pub fn hold(r: &mut Registry, down: bool) {
    let now = r.desktop.now;
    let v = &mut r.desktop.shell.voice;
    let Some((key, next)) = v.repeat else {
        return;
    };
    if !down {
        v.repeat = None;
        return;
    }
    if now < next {
        return;
    }
    // On time, it keeps the rate; after a stall it starts again from now
    // rather than catching up in a burst.
    let interval = 1. / ERASE;
    let after = next + interval;
    v.repeat = Some((key, if after > now { after } else { now + interval }));
    key.tap(r)
}
/// What the caption says about dictation when it is not hearing words.
pub fn status(session: &Session) -> &str {
    match (&session.problem, session.phase) {
        (Some(problem), _) => problem,
        (_, Phase::Off) => "Off",
        (_, Phase::Starting) => "Starting…",
        (_, Phase::Loading) => "Loading the speech model…",
        (_, Phase::Listening) => "Listening",
        (_, Phase::Finishing) => "Finishing…",
    }
}
/// The color of voices, the only one the shell has of its own.
pub const HEARD: [f64; 4] = [0.243, 0.91, 0.839, 1.];
/// Three bars in a 40-pixel slot of the taskbar that move with the level.
pub fn bars(c: &mut Canvas, s: &Shell, x: f32, now: f32) {
    let show = s.voice.show.value(now);
    if show <= 0. {
        return;
    }
    let session = &s.dictation.session;
    for (i, reach) in BARS.into_iter().enumerate() {
        let level = if session.phase == Phase::Listening {
            session.level
        } else {
            WAITING * (0.5 + 0.5 * (now * WAITING_SPEED - i as f32).sin())
        };
        let h = (BAR + level * reach) * show;
        c.fill([x + 8. + 8. * i as f32, 32. - h / 2., 4., h], 2., HEARD)
    }
}
/// What is being heard, before it is typed.
pub fn caption(d: &Desktop) -> Option<Spec> {
    let s = &d.shell;
    let a = s.voice.caption.value(d.now);
    if a <= 0. {
        return None;
    }
    let session = &s.dictation.session;
    let mut c = Canvas::new(WIDTH, HEIGHT);
    c.fill([0., 0., WIDTH, HEIGHT], HEIGHT / 2., GLASS);
    let buttons = Key::ALL[0].rect()[0];
    let line = [16., 0., buttons - 8. - 16., HEIGHT];
    if session.phase == Phase::Listening && !session.heard.trim().is_empty() {
        c.tail(line, session.heard.trim(), 14., Ink::Bright)
    } else {
        c.text(line, status(session), 14.)
    }
    for key in Key::ALL {
        let r = key.rect();
        c.fill(r, BUTTON / 2., HI);
        c.glyph(key.glyph(), r, 21., Ink::Bright);
        c.hit(r, BUTTON / 2., Btn::Caption(key))
    }
    let y = taskbar::TOP + notifications::clearance(d) + GAP + HEIGHT * UNIT / 2.;
    let pose = s.anchor(
        d,
        y - RISE * (1. - a),
        taskbar::DEPTH + 0.01,
        notifications::TOAST_TILT,
    );
    let mut spec = c.finish(KEY, pose, a);
    // On its way out it is no longer in the way.
    if s.voice.caption.target() == 0. {
        spec.regions.clear();
        spec.solid = false
    }
    Some(spec)
}
#[cfg(test)]
mod tests {
    use super::*;
    fn downs(r: &mut Registry) -> Vec<u16> {
        std::mem::take(&mut r.commands)
            .into_iter()
            .filter_map(|c| match c {
                Command::Key(k, true, _) if k != keyboard::CTRL => Some(k),
                _ => None,
            })
            .collect()
    }
    #[test]
    fn backspace_repeats_after_the_delay_at_the_rate() {
        let mut r = Registry::default();
        r.desktop.now = 1.;
        press(&mut r, Key::Backspace);
        // With Ctrl round it, which deletes a word.
        let keys: Vec<_> = (r.commands.iter())
            .filter_map(|c| match c {
                Command::Key(k, down, _) => Some((*k, *down)),
                _ => None,
            })
            .collect();
        let (ctrl, back) = (keyboard::CTRL, keyboard::BACKSPACE);
        assert_eq!(
            keys,
            [(ctrl, true), (back, true), (back, false), (ctrl, false)]
        );
        assert_eq!(downs(&mut r), [keyboard::BACKSPACE]);
        let delay = REPEAT_DELAY as f32 / 1000.;
        // Held at 60 frames a second: nothing more until the delay.
        let mut at = 1.;
        let mut times = vec![];
        while at < 1. + delay + 1. {
            at += 1. / 60.;
            r.desktop.now = at;
            hold(&mut r, true);
            for _ in downs(&mut r) {
                times.push(at - 1.)
            }
        }
        assert!(times[0] >= delay && times[0] < delay + 0.02, "{times:?}");
        // Then the keyboard's rate for the second after it.
        let rate = ERASE as usize;
        assert!((rate..=rate + 1).contains(&times.len()), "{times:?}");
        // Letting go stops it at once.
        r.desktop.now += 0.5;
        hold(&mut r, false);
        r.desktop.now += 0.5;
        hold(&mut r, true);
        assert!(downs(&mut r).is_empty());
    }
    #[test]
    fn after_a_stall_it_does_not_burst() {
        let mut r = Registry::default();
        press(&mut r, Key::Backspace);
        r.desktop.now = 3.;
        hold(&mut r, true);
        hold(&mut r, true);
        assert_eq!(downs(&mut r).len(), 2, "the press and one repeat");
        r.desktop.now = 3. + 1. / ERASE;
        hold(&mut r, true);
        assert_eq!(downs(&mut r).len(), 1);
    }
    #[test]
    fn enter_types_once_however_long_it_is_held() {
        let mut r = Registry::default();
        press(&mut r, Key::Enter);
        for i in 1..120 {
            r.desktop.now = i as f32 / 60.;
            hold(&mut r, true)
        }
        assert_eq!(downs(&mut r), [keyboard::ENTER]);
    }
    /// The trigger on the caption's buttons, through the shell's routing.
    #[test]
    fn the_caption_buttons_are_pressed_with_the_laser_and_keep_it_shown() {
        let mut r = Registry::default();
        let mut router = Router::default();
        r.desktop.shell.dictation.session.phase = Phase::Listening;
        let mut time = 0;
        let mut frame = |r: &mut Registry, sample: &Sample, ms: u32| {
            for _ in 0..ms / 16 {
                time += 16;
                super::super::update(r, time);
                crate::ui::prepare(r);
                router.deliver(r, sample, time, [None; 2]);
            }
        };
        frame(&mut r, &Sample::default(), 500);
        let at = |r: &Registry, key: Key| {
            let spec = r.desktop.frame.iter().find(|s| s.key == KEY).unwrap();
            let [x, y, w, h] = key.rect();
            let on = place(spec.pose, [WIDTH, HEIGHT], [x + w / 2., y + h / 2.]);
            Pose(on).translate_local(0., 0., 0.3)
        };
        let mut sample = Sample {
            poses: [None, Some(at(&r, Key::Backspace))],
            ..Default::default()
        };
        frame(&mut r, &sample, 32);
        assert_eq!(
            r.desktop.highlights.hover,
            Some(Lit::Shell(Btn::Caption(Key::Backspace)))
        );
        // Dictation stops, but the laser is on the caption: it stays.
        r.desktop.shell.dictation.session.phase = Phase::Off;
        frame(&mut r, &sample, 800);
        assert!(
            r.desktop
                .frame
                .iter()
                .any(|s| s.key == KEY && s.alpha == 1.)
        );
        // Held for a second: the press, then repeats after the delay.
        downs(&mut r);
        sample.buttons[0] = true;
        frame(&mut r, &sample, 1008);
        let erased = downs(&mut r);
        assert!(erased.iter().all(|k| *k == keyboard::BACKSPACE));
        let repeats = (1. - REPEAT_DELAY as f32 / 1000.) * ERASE;
        assert!(
            (erased.len() as f32 - 1. - repeats).abs() <= 1.,
            "{}",
            erased.len()
        );
        sample.buttons[0] = false;
        frame(&mut r, &sample, 32);
        assert!(downs(&mut r).is_empty());
        // Enter, once.
        sample.poses[1] = Some(at(&r, Key::Enter));
        frame(&mut r, &sample, 32);
        sample.buttons[0] = true;
        frame(&mut r, &sample, 600);
        assert_eq!(downs(&mut r), [keyboard::ENTER]);
        // The laser leaves and it goes.
        sample = Sample::default();
        frame(&mut r, &sample, 600);
        assert!(r.desktop.frame.iter().all(|s| s.key != KEY));
    }
}
