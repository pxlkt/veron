//! The microphone and the voices as streams of PipeWire's.
use super::{Mouth, Order, RATE, Shared, lock, mic::Mic, mixer::Mixer};
use anyhow::{Context, Result};
use pipewire as pw;
use pw::{
    spa::{
        param::{
            ParamType,
            audio::{AudioFormat, AudioInfoRaw, MAX_CHANNELS},
        },
        pod::{Object, Pod, Value, serialize::PodSerializer},
        utils::{Direction, SpaTypes},
    },
    stream::{StreamFlags, StreamRc},
};
use std::{cell::RefCell, rc::Rc, time::Duration};

/// The interface is told this often who speaks.
const OFTEN: Duration = Duration::from_millis(16);

/// Samples as `sound.rs` takes them too, one channel or left and right.
pub fn format(channels: usize) -> Result<Vec<u8>> {
    use pw::spa::sys::{SPA_AUDIO_CHANNEL_FL, SPA_AUDIO_CHANNEL_FR, SPA_AUDIO_CHANNEL_MONO};
    let mut info = AudioInfoRaw::new();
    info.set_format(AudioFormat::F32LE);
    info.set_rate(RATE);
    info.set_channels(channels as u32);
    let mut position = [0; MAX_CHANNELS];
    position[0] = SPA_AUDIO_CHANNEL_MONO;
    if channels == 2 {
        position[..2].copy_from_slice(&[SPA_AUDIO_CHANNEL_FL, SPA_AUDIO_CHANNEL_FR])
    }
    info.set_position(position);
    let object = Value::Object(Object {
        type_: SpaTypes::ObjectParamFormat.as_raw(),
        id: ParamType::EnumFormat.as_raw(),
        properties: info.into(),
    });
    let out = std::io::Cursor::new(vec![]);
    Ok(PodSerializer::serialize(out, &object)?.0.into_inner())
}
fn connect(stream: &StreamRc, direction: Direction, channels: usize) -> Result<()> {
    let format = format(channels)?;
    let format = Pod::from_bytes(&format).context("no format")?;
    let flags = StreamFlags::AUTOCONNECT | StreamFlags::MAP_BUFFERS;
    Ok(stream.connect(direction, None, flags, &mut [format])?)
}
/// Both ways a voice goes, whatever they are connected to.
struct Ours {
    id: u16,
    mic: Mic,
    mixer: Mixer,
    mouth: Mouth,
    /// How loud we are, while we speak, and for how many looks more.
    level: Option<(f32, u32)>,
}
impl Ours {
    fn new(id: u16, mouth: Mouth) -> Result<Rc<RefCell<Self>>> {
        Ok(Rc::new(RefCell::new(Self {
            id,
            mic: Mic::new()?,
            mixer: Mixer::default(),
            mouth,
            level: None,
        })))
    }
    fn hear(&mut self, samples: &[f32]) {
        let said = self.mic.hear(samples);
        if let Some(level) = said.level {
            self.level = Some((level, 12))
        }
        if let Some(tap) = self.mixer.tap.as_ref().filter(|_| !said.text.is_empty()) {
            tap(self.id, &said.text)
        }
        said.packets.into_iter().for_each(&self.mouth)
    }
    fn look(&mut self, told: &Shared) {
        let less = |(v, left): (f32, u32)| Some((v, left.checked_sub(1)?));
        self.level = self.level.and_then(less);
        let own = self.level.map(|(level, _)| (self.id, level));
        lock(told).levels = self.mixer.levels().chain(own).collect()
    }
    /// Says what is left to do: the microphone turned on or off, or the end.
    fn obey(&mut self, order: Order) -> Option<Then> {
        match order {
            Order::Hear(id, opus) => {
                if let Err(e) = self.mixer.hear(id, &opus) {
                    eprintln!("lobby: a voice: {e}")
                }
            }
            Order::Scene(scene) => self.mixer.stand(scene),
            Order::Tap(tap) => self.mixer.tap = tap,
            Order::Muted(muted) => {
                self.mic.forget();
                self.level = None;
                return Some(Then::Listen(!muted));
            }
            Order::Quit => return Some(Then::Quit),
        }
        None
    }
}
enum Then {
    Listen(bool),
    Quit,
}
pub fn run(
    id: u16,
    mouth: Mouth,
    orders: pw::channel::Receiver<Order>,
    told: Shared,
) -> Result<()> {
    pw::init();
    let main = pw::main_loop::MainLoopRc::new(None)?;
    let context = pw::context::ContextRc::new(&main, None)?;
    let core = context.connect_rc(None)?;
    let ours = Ours::new(id, mouth)?;
    let play = StreamRc::new(
        core.clone(),
        "veron-voices",
        pw::properties::properties! {
            *pw::keys::MEDIA_TYPE => "Audio",
            *pw::keys::MEDIA_CATEGORY => "Playback",
            *pw::keys::MEDIA_ROLE => "Communication",
            *pw::keys::NODE_DESCRIPTION => "Veron voices",
            *pw::keys::NODE_LATENCY => "480/48000",
        },
    )?;
    let _playing = play
        .add_local_listener_with_user_data(ours.clone())
        .process(|stream, ours| {
            let Some(mut buffer) = stream.dequeue_buffer() else {
                return;
            };
            let wanted = buffer.requested() as usize;
            let Some(data) = buffer.datas_mut().first_mut() else {
                return;
            };
            let mut count = 0;
            if let Some(bytes) = data.data() {
                count = bytes.len() / 8;
                if wanted > 0 {
                    count = count.min(wanted)
                }
                let mut samples = vec![[0f32; 2]; count];
                ours.borrow_mut().mixer.play(&mut samples);
                for (to, v) in bytes
                    .as_chunks_mut::<4>()
                    .0
                    .iter_mut()
                    .zip(samples.as_flattened())
                {
                    *to = v.to_le_bytes()
                }
            }
            let chunk = data.chunk_mut();
            *chunk.offset_mut() = 0;
            *chunk.stride_mut() = 8;
            *chunk.size_mut() = (count * 8) as u32
        })
        .register()?;
    connect(&play, Direction::Output, 2)?;
    let listen = StreamRc::new(
        core.clone(),
        "veron-voice",
        pw::properties::properties! {
            *pw::keys::MEDIA_TYPE => "Audio",
            *pw::keys::MEDIA_CATEGORY => "Capture",
            *pw::keys::MEDIA_ROLE => "Communication",
            *pw::keys::NODE_DESCRIPTION => "Veron voice",
            *pw::keys::NODE_LATENCY => "480/48000",
            // Muted for another app does not mean muted here.
            "state.restore-props" => "false",
        },
    )?;
    let _listening = listen
        .add_local_listener_with_user_data(ours.clone())
        .process(|stream, ours| {
            let Some(mut buffer) = stream.dequeue_buffer() else {
                return;
            };
            let Some(data) = buffer.datas_mut().first_mut() else {
                return;
            };
            let (from, len) = (data.chunk().offset() as usize, data.chunk().size() as usize);
            let bytes = data.data().and_then(|all| all.get(from..from + len));
            let samples = bytes.unwrap_or_default().as_chunks::<4>().0;
            let samples: Vec<f32> = samples.iter().map(|v| f32::from_le_bytes(*v)).collect();
            ours.borrow_mut().hear(&samples)
        })
        .register()?;
    connect(&listen, Direction::Input, 1)?;
    let quit = main.downgrade();
    let theirs = ours.clone();
    let _orders = orders.attach(main.loop_(), move |order| {
        let then = theirs.borrow_mut().obey(order);
        match then {
            Some(Then::Listen(on)) => {
                // Muted, the microphone is let go of.
                if let Err(e) = listen.set_active(on) {
                    eprintln!("lobby: the microphone: {e}")
                }
            }
            Some(Then::Quit) => {
                if let Some(main) = quit.upgrade() {
                    main.quit()
                }
            }
            None => {}
        }
    });
    let look = (main.loop_()).add_timer(move |_| ours.borrow_mut().look(&told));
    look.update_timer(Some(OFTEN), Some(OFTEN)).into_result()?;
    main.run();
    Ok(())
}
/// What tests have in place of a microphone and a headset: one says this over
/// and over, and what the other plays is kept. Nobody's own are touched.
#[cfg(test)]
#[derive(Clone, Default)]
pub struct Stage {
    pub says: std::sync::Arc<Vec<f32>>,
    pub played: std::sync::Arc<std::sync::Mutex<Vec<[f32; 2]>>>,
}
#[cfg(test)]
pub fn rehearse(
    id: u16,
    mouth: Mouth,
    orders: pw::channel::Receiver<Order>,
    told: Shared,
    stage: Stage,
) -> Result<()> {
    const STEP: usize = RATE as usize / 100;
    pw::init();
    let main = pw::main_loop::MainLoopRc::new(None)?;
    let (ours, on) = (Ours::new(id, mouth)?, Rc::new(std::cell::Cell::new(true)));
    let (quit, theirs, listen) = (main.downgrade(), ours.clone(), on.clone());
    let _orders = orders.attach(main.loop_(), move |order| {
        let then = theirs.borrow_mut().obey(order);
        match then {
            Some(Then::Listen(on)) => listen.set(on),
            Some(Then::Quit) => quit.upgrade().unwrap().quit(),
            None => {}
        }
    });
    let (began, steps) = (std::time::Instant::now(), std::cell::Cell::new(0));
    let clock = main.loop_().add_timer(move |_| {
        let mut ours = ours.borrow_mut();
        while (steps.get() as u128) < began.elapsed().as_millis() / 10 {
            let from = steps.replace(steps.get() + 1) * STEP;
            if on.get() && !stage.says.is_empty() {
                let says = (from..from + STEP).map(|i| stage.says[i % stage.says.len()]);
                ours.hear(&says.collect::<Vec<_>>())
            }
            let mut part = [[0.; 2]; STEP];
            ours.mixer.play(&mut part);
            stage.played.lock().unwrap().extend(part)
        }
        ours.look(&told)
    });
    let often = Some(Duration::from_millis(10));
    clock.update_timer(often, often).into_result()?;
    main.run();
    Ok(())
}
/// The real thing, which says nothing to anyone and plays only silence.
#[test]
#[ignore = "opens the microphone for a moment"]
fn the_streams_open() {
    let (orders, taken) = pw::channel::channel();
    let told = Shared::default();
    let theirs = told.clone();
    let running = std::thread::spawn(move || run(0, Box::new(|_| {}), taken, theirs));
    std::thread::sleep(Duration::from_millis(500));
    for order in [Order::Muted(true), Order::Muted(false), Order::Quit] {
        let _ = orders.send(order);
        std::thread::sleep(Duration::from_millis(200))
    }
    running.join().unwrap().unwrap();
}
