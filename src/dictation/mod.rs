//! Dictation: what the microphone hears is typed into the focused window.
//! Recognition runs in a worker process (`worker`); this side follows it
//! with a small state machine and turns committed text into keys.
mod gate;
pub mod worker;
use serde::{Deserialize, Serialize};
use std::collections::VecDeque;
use worker::Worker;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Request {
    Start,
    Stop,
    Quit,
}
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "event", rename_all = "snake_case")]
pub enum Message {
    /// The models are being read, which takes a few seconds the first time.
    Loading,
    Listening,
    /// Microphone level, 0 to 1.
    Level {
        value: f32,
    },
    /// The utterance so far. `committed` only ever grows.
    Text {
        committed: String,
        tentative: String,
    },
    /// The speaker paused or stopped, and this is what the utterance was.
    Final {
        text: String,
    },
    /// The recording asked to stop has ended.
    Stopped,
    /// Dictation could not start or carry on. Nothing is recording.
    Failed {
        message: String,
    },
}
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Phase {
    #[default]
    Off,
    Starting,
    Loading,
    Listening,
    /// Stopped by the user; the last words are still being recognized.
    Finishing,
}
/// What the shell should let the user know.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Effect {
    Started,
    Stopped,
    Failed(String),
}
/// The level indicator falls back this much per level report.
const LEVEL_DECAY: f32 = 0.75;
/// Sounds of hesitation, left out of the typed text.
const HESITATIONS: [&str; 7] = ["um", "umm", "uh", "uhh", "uhm", "er", "erm"];
const SENTENCE_END: [char; 3] = ['.', '?', '!'];

/// Turns committed text into the characters to type. Words are typed whole,
/// with single spaces between everything said in one recording.
#[derive(Default)]
struct Typist {
    /// How much of the utterance's committed text has been typed.
    seen: String,
    last: Option<char>,
    /// A dropped hesitation opened the sentence, so the next word does.
    capitalize: bool,
    keys: VecDeque<char>,
}
impl Typist {
    fn commit(&mut self, committed: &str, last: bool) {
        // Committed text is a promise not to change. Should it change
        // anyway, typing resumes with the first whole word after the change.
        let shared = if committed.starts_with(&self.seen) {
            self.seen.len()
        } else {
            let parted = committed
                .char_indices()
                .zip(self.seen.chars())
                .find(|((_, a), b)| a != b)
                .map_or(committed.len(), |((i, _), _)| i);
            let word = committed[parted..].find(char::is_whitespace);
            word.map_or(committed.len(), |i| parted + i)
        };
        let fresh = &committed[shared..];
        let whole = if last {
            fresh.len()
        } else {
            // The last word may still be growing.
            fresh
                .char_indices()
                .rfind(|(_, c)| c.is_whitespace())
                .map_or(0, |(i, c)| i + c.len_utf8())
        };
        for word in fresh[..whole].split_whitespace() {
            self.word(word)
        }
        self.seen = if last {
            String::new()
        } else {
            committed[..shared + whole].into()
        }
    }
    fn word(&mut self, word: &str) {
        let bare = word.trim_matches(|c: char| !c.is_alphanumeric());
        if HESITATIONS.contains(&bare.to_lowercase().as_str()) {
            self.capitalize |= bare.starts_with(char::is_uppercase);
            // The sentence it closed still ends.
            let end = word.chars().last().filter(|c| SENTENCE_END.contains(c));
            if let Some(end) = end
                && self.last.is_some_and(char::is_alphanumeric)
            {
                self.push(end)
            }
            return;
        }
        if self.last.is_some() {
            self.push(' ')
        }
        for (i, c) in word.chars().enumerate() {
            let c = match c {
                '‘' | '’' => '\'',
                '“' | '”' => '"',
                '–' | '—' => '-',
                c if i == 0 && self.capitalize => c.to_ascii_uppercase(),
                c => c,
            };
            self.push(c)
        }
        self.capitalize = false
    }
    fn push(&mut self, c: char) {
        self.last = Some(c);
        self.keys.push_back(c)
    }
    /// A new recording starts wherever the cursor is by then.
    fn rest(&mut self) {
        (self.seen, self.last, self.capitalize) = Default::default()
    }
}
/// The worker's state as far as its messages have told.
#[derive(Default)]
pub struct Session {
    pub phase: Phase,
    /// Microphone level for the indicator, 0 to 1.
    pub level: f32,
    /// The current utterance, typed or not, for the caption.
    pub heard: String,
    /// Why dictation last failed, until it is tried again.
    pub problem: Option<String>,
    typist: Typist,
}
impl Session {
    /// The user's on/off press: what to ask of the worker, and whether a
    /// recording they could hear start just ended.
    fn toggle(&mut self) -> (Request, Option<Effect>) {
        self.problem = None;
        match self.phase {
            // A press while the last words are still being recognized
            // starts the next recording behind them.
            Phase::Off | Phase::Finishing => {
                self.phase = Phase::Starting;
                (Request::Start, None)
            }
            Phase::Starting | Phase::Loading | Phase::Listening => {
                let stopped = (self.phase == Phase::Listening).then_some(Effect::Stopped);
                (self.phase, self.level) = (Phase::Finishing, 0.);
                (Request::Stop, stopped)
            }
        }
    }
    pub fn handle(&mut self, message: Message) -> Option<Effect> {
        match message {
            Message::Loading if self.phase == Phase::Starting => self.phase = Phase::Loading,
            Message::Listening if matches!(self.phase, Phase::Starting | Phase::Loading) => {
                self.phase = Phase::Listening;
                self.heard.clear();
                return Some(Effect::Started);
            }
            Message::Level { value } if self.phase == Phase::Listening => {
                self.level = value.clamp(0., 1.).max(self.level * LEVEL_DECAY)
            }
            Message::Text {
                committed,
                tentative,
            } => {
                self.typist.commit(&committed, false);
                self.heard = committed + &tentative
            }
            Message::Final { text } => {
                self.typist.commit(&text, true);
                self.heard = text
            }
            Message::Stopped => {
                self.typist.rest();
                if self.phase == Phase::Finishing {
                    self.phase = Phase::Off
                }
            }
            Message::Failed { message } => {
                self.typist.rest();
                (self.phase, self.level) = (Phase::Off, 0.);
                self.problem = Some(message.clone());
                return Some(Effect::Failed(message));
            }
            // Late news from a recording that was already stopped.
            Message::Loading | Message::Listening | Message::Level { .. } => {}
        }
        None
    }
}
/// Dictation as the shell sees it: a session and the process behind it,
/// started on first use and again should it ever die.
#[derive(Default)]
pub struct Dictation {
    pub spawn: Option<fn() -> anyhow::Result<Worker>>,
    worker: Option<Worker>,
    pub session: Session,
}
impl Dictation {
    pub fn toggle(&mut self) -> Option<Effect> {
        if self.worker.as_ref().is_none_or(Worker::closed) {
            self.worker = match self.spawn.map(|spawn| spawn()) {
                Some(Ok(worker)) => Some(worker),
                Some(Err(e)) => {
                    eprintln!("dictation: {e}");
                    return self.fail("The speech process did not start");
                }
                None => return self.fail("Not available here"),
            }
        }
        let (request, effect) = self.session.toggle();
        self.worker.as_ref()?.send(request);
        effect
    }
    fn fail(&mut self, message: &str) -> Option<Effect> {
        self.session.handle(Message::Failed {
            message: message.into(),
        })
    }
    /// Take in what the worker has said since the last frame.
    pub fn poll(&mut self) -> Vec<Effect> {
        let mut effects = vec![];
        let Some(worker) = &self.worker else {
            return effects;
        };
        while let Some(message) = worker.receive() {
            effects.extend(self.session.handle(message))
        }
        if worker.closed() {
            self.worker = None;
            if self.session.phase != Phase::Off {
                effects.extend(self.fail("The speech process stopped"))
            }
        }
        effects
    }
    pub fn active(&self) -> bool {
        self.session.phase != Phase::Off
    }
    /// Up to `limit` of the characters waiting to be typed.
    pub fn keys(&mut self, limit: usize) -> Vec<char> {
        let keys = &mut self.session.typist.keys;
        let count = limit.min(keys.len());
        keys.drain(..count).collect()
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    fn text(committed: &str, tentative: &str) -> Message {
        Message::Text {
            committed: committed.into(),
            tentative: tentative.into(),
        }
    }
    fn typed(s: &mut Session) -> String {
        s.typist.keys.drain(..).collect()
    }
    #[test]
    fn a_recording_runs_from_press_to_press() {
        let mut s = Session::default();
        assert_eq!(s.toggle(), (Request::Start, None));
        assert_eq!(s.phase, Phase::Starting);
        assert_eq!(s.handle(Message::Loading), None);
        assert_eq!(s.phase, Phase::Loading);
        // Nothing is heard before the microphone is open.
        assert_eq!(s.handle(Message::Level { value: 1. }), None);
        assert_eq!(s.level, 0.);
        assert_eq!(s.handle(Message::Listening), Some(Effect::Started));
        s.handle(Message::Level { value: 0.8 });
        s.handle(Message::Level { value: 0.1 });
        assert_eq!(s.level, 0.8 * LEVEL_DECAY);
        assert_eq!(s.toggle(), (Request::Stop, Some(Effect::Stopped)));
        assert_eq!((s.phase, s.level), (Phase::Finishing, 0.));
        s.handle(Message::Final {
            text: "Done.".into(),
        });
        assert_eq!(s.handle(Message::Stopped), None);
        assert_eq!(s.phase, Phase::Off);
        assert_eq!(typed(&mut s), "Done.")
    }
    #[test]
    fn a_press_while_loading_cancels_quietly() {
        let mut s = Session::default();
        s.toggle();
        s.handle(Message::Loading);
        assert_eq!(s.toggle(), (Request::Stop, None));
        // The worker still opens the microphone before it sees the stop.
        assert_eq!(s.handle(Message::Listening), None);
        assert_eq!(s.phase, Phase::Finishing);
        s.handle(Message::Stopped);
        assert_eq!(s.phase, Phase::Off)
    }
    #[test]
    fn restarting_keeps_the_words_still_in_flight() {
        let mut s = Session::default();
        s.toggle();
        s.handle(Message::Listening);
        s.handle(text("One ", "two"));
        s.toggle();
        assert_eq!(s.toggle(), (Request::Start, None));
        s.handle(Message::Final {
            text: "One two.".into(),
        });
        s.handle(Message::Stopped);
        assert_eq!(s.phase, Phase::Starting);
        assert_eq!(s.handle(Message::Listening), Some(Effect::Started));
        s.handle(Message::Final {
            text: "Three.".into(),
        });
        // The cursor may have moved between recordings: no space is assumed.
        assert_eq!(typed(&mut s), "One two.Three.")
    }
    #[test]
    fn failure_turns_everything_off_and_says_why() {
        let mut s = Session::default();
        s.toggle();
        let failed = Message::Failed {
            message: "No speech model".into(),
        };
        assert_eq!(
            s.handle(failed),
            Some(Effect::Failed("No speech model".into()))
        );
        assert_eq!((s.phase, s.level), (Phase::Off, 0.));
        assert_eq!(s.problem.as_deref(), Some("No speech model"));
        s.toggle();
        assert_eq!((s.phase, s.problem.take()), (Phase::Starting, None));
        let mut d = Dictation::default();
        assert!(matches!(d.toggle(), Some(Effect::Failed(_))));
        assert!(!d.active() && d.poll().is_empty())
    }
    #[test]
    fn committed_words_are_typed_once_and_whole() {
        let mut s = Session::default();
        s.handle(text("", "hell"));
        assert_eq!(typed(&mut s), "");
        s.handle(text("Hello wor", "ld"));
        assert_eq!(typed(&mut s), "Hello");
        assert_eq!(s.heard, "Hello world");
        s.handle(text("Hello world, it’s ", "me"));
        assert_eq!(typed(&mut s), " world, it's");
        s.handle(Message::Final {
            text: "Hello world, it’s me.".into(),
        });
        assert_eq!(typed(&mut s), " me.");
        // The next utterance of the same recording follows after a space.
        s.handle(text("And ", "more"));
        assert_eq!(typed(&mut s), " And");
        // A revision of committed text resumes where it differs.
        s.handle(Message::Final {
            text: "Any more?".into(),
        });
        assert_eq!(typed(&mut s), " more?")
    }
    #[test]
    fn hesitations_are_left_out() {
        let mut s = Session::default();
        s.handle(Message::Final {
            text: "Um, so I think, uh, we should go. Uh. Erm, yes".into(),
        });
        assert_eq!(typed(&mut s), "So I think, we should go. Yes");
        s.handle(Message::Final {
            text: "it works um. Umbrella".into(),
        });
        assert_eq!(typed(&mut s), " it works. Umbrella")
    }
    #[test]
    fn the_wire_format_round_trips() {
        let line = serde_json::to_string(&Request::Start).unwrap();
        assert_eq!(line, r#""start""#);
        assert_eq!(
            serde_json::from_str::<Request>(&line).unwrap(),
            Request::Start
        );
        let line = serde_json::to_string(&text("a", "b")).unwrap();
        assert_eq!(line, r#"{"event":"text","committed":"a","tentative":"b"}"#);
        assert_eq!(
            serde_json::from_str::<Message>(&line).unwrap(),
            text("a", "b")
        );
        let stopped: Message = serde_json::from_str(r#"{"event":"stopped"}"#).unwrap();
        assert_eq!(stopped, Message::Stopped)
    }
}
