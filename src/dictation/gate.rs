//! Silence filtering: only speech, with a little room around it, reaches the
//! recognizer.
use std::collections::VecDeque;

pub const RATE: usize = 16000;
/// Silero scores 32 ms frames.
pub const FRAME: usize = 512;
/// A frame at or below this probability is silence.
const SPEECH: f32 = 0.3;
/// Speech has to last this long to open the gate,
const ONSET_MS: usize = 60;
/// which then reaches back this far to keep the first consonant
const LEAD_MS: usize = 450;
/// and stays open through pauses this long.
const HOLD_MS: usize = 1650;
const fn frames(ms: usize) -> usize {
    (ms * RATE).div_ceil(1000 * FRAME)
}
const ONSET: usize = frames(ONSET_MS);
const LEAD: usize = frames(LEAD_MS);
const HOLD: usize = frames(HOLD_MS);

struct Frame {
    pcm: Vec<f32>,
    keep: bool,
}
/// Frames go in with their speech probability; `take` hands out the audio
/// worth recognizing. Without a voice detector every frame passes.
#[derive(Default)]
pub struct Gate {
    /// Frames not handed out yet. After a `take` only the silent tail that
    /// a later onset may still reach back into remains.
    waiting: VecDeque<Frame>,
    open: bool,
    /// Consecutive speech frames while closed.
    onset: usize,
    /// Silent frames the open gate still lets through.
    hold: usize,
    /// The last frame came without a score, so pauses cannot be told.
    blind: bool,
}
impl Gate {
    pub fn push(&mut self, pcm: Vec<f32>, speech: Option<f32>) {
        let speaking = speech.is_some_and(|p| p > SPEECH);
        self.blind = speech.is_none();
        let mut keep = self.blind;
        if self.blind {
        } else if !self.open && speaking {
            self.onset += 1;
            if self.onset >= ONSET {
                (self.open, self.hold, self.onset) = (true, HOLD, 0);
                self.reach_back();
                keep = true
            }
        } else if self.open && speaking {
            self.hold = HOLD;
            keep = true
        } else if self.open && self.hold > 0 {
            self.hold -= 1;
            keep = true
        } else {
            (self.open, self.onset) = (false, 0)
        }
        self.waiting.push_back(Frame { pcm, keep })
    }
    fn reach_back(&mut self) {
        for frame in self.waiting.iter_mut().rev().take(LEAD) {
            frame.keep = true
        }
    }
    /// The kept audio since the last call. At the end of a recording an
    /// onset that was still being confirmed counts as speech.
    pub fn take(&mut self, last: bool) -> Vec<f32> {
        if last && self.onset > 0 {
            self.reach_back()
        }
        let kept = self
            .waiting
            .iter()
            .rposition(|f| f.keep)
            .map_or(0, |i| i + 1);
        let pcm = self
            .waiting
            .drain(..kept)
            .filter(|f| f.keep)
            .flat_map(|f| f.pcm)
            .collect();
        let extra = self.waiting.len().saturating_sub(LEAD);
        self.waiting.drain(..extra);
        pcm
    }
    /// Closed, with nothing kept left to hand out: the speaker has paused.
    pub fn idle(&self) -> bool {
        !self.blind && !self.open && !self.waiting.iter().any(|f| f.keep)
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    /// Frames are numbered so the test can see which ones came out.
    fn feed(gate: &mut Gate, from: usize, count: usize, speech: Option<f32>) {
        for i in from..from + count {
            gate.push(vec![i as f32], speech)
        }
    }
    #[test]
    fn speech_opens_with_a_lead_and_holds_through_pauses() {
        assert_eq!([ONSET, LEAD, HOLD], [2, 15, 52]);
        let mut gate = Gate::default();
        feed(&mut gate, 0, 40, Some(0.1));
        assert!(gate.take(false).is_empty() && gate.idle());
        // One loud frame is a click, not speech.
        feed(&mut gate, 40, 1, Some(0.9));
        feed(&mut gate, 41, 9, Some(0.1));
        assert!(gate.take(false).is_empty());
        feed(&mut gate, 50, 2, Some(0.9));
        let heard = gate.take(false);
        // The onset frames and the fifteen before them.
        assert_eq!(heard.first(), Some(&36.));
        assert_eq!(heard.last(), Some(&51.));
        assert!(!gate.idle());
        // A pause shorter than the hold stays in.
        feed(&mut gate, 52, HOLD, Some(0.));
        assert_eq!(gate.take(false).len(), HOLD);
        assert!(!gate.idle());
        feed(&mut gate, 52 + HOLD, 3, Some(0.));
        assert!(gate.take(false).is_empty() && gate.idle());
    }
    #[test]
    fn nothing_is_handed_out_twice_or_out_of_order() {
        let mut gate = Gate::default();
        let mut heard = vec![];
        for i in 0..400 {
            let speech = if i % 100 < 30 { 0.9 } else { 0.05 };
            gate.push(vec![i as f32], Some(speech));
            if i % 7 == 0 {
                heard.extend(gate.take(false))
            }
        }
        heard.extend(gate.take(true));
        assert!(heard.windows(2).all(|w| w[0] < w[1]));
        assert!(heard.len() > 4 * 30 && heard.len() < 400);
        assert!(gate.waiting.len() <= LEAD)
    }
    #[test]
    fn the_end_keeps_an_unconfirmed_onset() {
        let mut gate = Gate::default();
        feed(&mut gate, 0, 20, Some(0.));
        feed(&mut gate, 20, 1, Some(0.9));
        assert!(gate.take(false).is_empty());
        let heard = gate.take(true);
        assert_eq!((heard.first(), heard.last()), (Some(&6.), Some(&20.)));
    }
    #[test]
    fn everything_passes_without_a_detector() {
        let mut gate = Gate::default();
        feed(&mut gate, 0, 5, None);
        assert_eq!(gate.take(false).len(), 5);
        // Without scores there is no telling a pause.
        assert!(!gate.idle())
    }
}
