//! What the app on the theater screen plays, as Opus for the guests. A stream
//! of veron's own is linked to every one of the app's, beside wherever they
//! play already, and PipeWire mixes them. Silence is not sent.
use super::{hall::Hall, voice::format};
use anyhow::Result;
use pipewire as pw;
use pw::{
    spa::{pod::Pod, utils::Direction},
    types::ObjectType,
};
use std::{
    cell::{Cell, RefCell},
    collections::{BTreeMap, HashMap, VecDeque},
    rc::Rc,
    sync::Arc,
    thread::JoinHandle,
};

pub const RATE: u32 = 48000;
const CHANNELS: usize = 2;
/// Every packet has this many samples of each channel: 10 ms.
pub const PACKET: usize = RATE as usize / 100;
const BITRATE: i32 = 128_000;
/// The samples are taken to follow each other unless they come this much sooner
/// or later than that, in microseconds: the app has paused.
const OFF: i64 = 30_000;
/// We hear of samples late if the computer is busy, and never too soon. So their
/// stamp goes one part in this many of the way to a sooner time each time, but
/// to a later one only as much as clocks come apart, in microseconds.
const SOONER: i64 = 8;
const LATER: i64 = 20;
/// After this many silent packets, what the encoder still had is out.
const QUIET: u32 = 3;

enum Order {
    /// Listen to this process and those it has started.
    Listen(Option<u32>),
    /// The host has it this much quieter.
    Volume(f32),
    Quit,
}
pub struct Sound {
    orders: pw::channel::Sender<Order>,
    pid: Option<u32>,
    volume: f32,
    thread: Option<JoinHandle<()>>,
}
impl Sound {
    pub fn new(hall: Arc<Hall>) -> Self {
        let (orders, taken) = pw::channel::channel();
        let thread = std::thread::spawn(move || {
            if let Err(e) = run(&hall, taken) {
                hall.fail(format!("The sound is not heard: {e:#}"))
            }
        });
        Self {
            orders,
            pid: None,
            volume: 1.,
            thread: Some(thread),
        }
    }
    pub fn listen(&mut self, pid: Option<u32>) {
        if std::mem::replace(&mut self.pid, pid) != pid {
            let _ = self.orders.send(Order::Listen(pid));
        }
    }
}
impl Sound {
    /// The host has the app this loud, from 0 to 1, which is no matter to the
    /// guests.
    pub fn at(&mut self, volume: f32) {
        if std::mem::replace(&mut self.volume, volume) != volume {
            let _ = self.orders.send(Order::Volume(volume));
        }
    }
}
/// What undoes a volume, which the system takes to the third power. It is never
/// less than services/audio.py makes it.
fn undoes(volume: f32) -> f32 {
    volume.max(0.01).powi(-3)
}
/// Samples as loud as they were before the host's volume. Those that would be too
/// loud then have not been turned down yet.
fn as_loud(samples: &mut [f32], gain: f32) {
    let peak = samples.iter().fold(0f32, |a, v| a.max(v.abs()));
    if peak * gain <= 1.1 {
        for v in samples {
            *v *= gain
        }
    }
}
impl Drop for Sound {
    fn drop(&mut self) {
        let _ = self.orders.send(Order::Quit);
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}
/// Whether `pid` is `family` or was started by it, at any remove.
fn descends(mut pid: u32, family: u32) -> bool {
    // Anything started by the first process is an orphan, not its child.
    while pid > 1 {
        if pid == family {
            return true;
        }
        let stat = std::fs::read_to_string(format!("/proc/{pid}/stat")).unwrap_or_default();
        // The name before the closing bracket may have anything in it.
        let after = stat.rsplit_once(')').map_or("", |v| v.1);
        let Some(parent) = after.split_whitespace().nth(1).and_then(|v| v.parse().ok()) else {
            return false;
        };
        pid = parent
    }
    false
}
/// Which of the two channels a port's goes to.
fn sides(channel: &str) -> &'static [&'static str] {
    match channel {
        "FL" | "SL" | "RL" | "FLC" => &["FL"],
        "FR" | "SR" | "RR" | "FRC" => &["FR"],
        "LFE" => &[],
        _ => &["FL", "FR"],
    }
}
struct Port {
    node: u32,
    output: bool,
    channel: String,
}
/// What PipeWire has that matters here, by its number.
#[derive(Default)]
struct Graph {
    listening: Option<u32>,
    /// Streams that play, and the client each belongs to.
    players: BTreeMap<u32, u32>,
    /// The process of each client.
    clients: BTreeMap<u32, u32>,
    ports: BTreeMap<u32, Port>,
    /// By the ports they join. A link is gone once this is dropped.
    links: HashMap<(u32, u32), pw::link::Link>,
}
impl Graph {
    /// The links there should be, for a stream of our own with this number.
    fn wanted(&self, own: u32) -> Vec<(u32, u32)> {
        let heard = |node: &u32| {
            let pid = self.players.get(node).and_then(|c| self.clients.get(c));
            (pid.zip(self.listening)).is_some_and(|(pid, to)| descends(*pid, to))
        };
        let from = (self.ports.iter()).filter(|(_, p)| p.output && heard(&p.node));
        from.flat_map(|(from, port)| {
            let to = (self.ports.iter()).filter(move |(_, to)| {
                !to.output && to.node == own && sides(&port.channel).contains(&&*to.channel)
            });
            to.map(|(to, _)| (*from, *to))
        })
        .collect()
    }
    fn link(&mut self, core: &pw::core::CoreRc, own: u32) {
        let wanted = self.wanted(own);
        self.links.retain(|ports, _| wanted.contains(ports));
        for (from, to) in wanted {
            if self.links.contains_key(&(from, to)) {
                continue;
            }
            let made = core.create_object::<pw::link::Link>(
                "link-factory",
                &pw::properties::properties! {
                    "link.output.node" => self.ports[&from].node.to_string(),
                    "link.output.port" => from.to_string(),
                    "link.input.node" => own.to_string(),
                    "link.input.port" => to.to_string(),
                    // It goes when we do.
                    "object.linger" => "false",
                },
            );
            match made {
                Ok(link) => {
                    self.links.insert((from, to), link);
                }
                Err(e) => eprintln!("lobby: a sound is not heard: {e}"),
            }
        }
    }
}
/// How long this many samples of both channels take, in microseconds.
fn length(samples: usize) -> i64 {
    (samples / CHANNELS) as i64 * 1_000_000 / i64::from(RATE)
}
/// How much of it to make up for if samples seem to be this much later than
/// they should be.
fn follow(off: i64) -> i64 {
    match off {
        _ if off.abs() > OFF => off,
        ..0 => off / SOONER,
        _ => off.min(LATER),
    }
}
/// Sound on its way out.
struct Out {
    hall: Arc<Hall>,
    encoder: opus::Encoder,
    heard: VecDeque<f32>,
    gain: Rc<Cell<f32>>,
    /// When the first of it was heard, on the host's clock.
    first: i64,
    /// How many packets were silent since the last that was not.
    quiet: u32,
}
impl Out {
    /// The last of these samples is heard now.
    fn hear(&mut self, samples: &[f32]) {
        self.heard.extend(samples);
        let off = self.hall.stamp() as i64 - length(self.heard.len()) - self.first;
        self.first += follow(off);
        while self.heard.len() >= PACKET * CHANNELS {
            let mut packet: Vec<f32> = self.heard.drain(..PACKET * CHANNELS).collect();
            as_loud(&mut packet, self.gain.get());
            let stamp = self.first.max(0) as u64;
            self.first += length(packet.len());
            self.quiet = if packet.iter().all(|v| *v == 0.) {
                self.quiet.saturating_add(1)
            } else {
                0
            };
            if self.quiet > QUIET {
                continue;
            }
            match self.encoder.encode_vec_float(&packet, 1500) {
                Ok(bytes) => self.hall.sound(stamp, &bytes),
                Err(e) => eprintln!("lobby: sound: {e}"),
            }
        }
    }
}
fn run(hall: &Arc<Hall>, orders: pw::channel::Receiver<Order>) -> Result<()> {
    // It looks ahead less than it does for `Audio`, and sounds the same.
    let application = opus::Application::LowDelay;
    let mut encoder = opus::Encoder::new(RATE, opus::Channels::Stereo, application)?;
    encoder.set_bitrate(opus::Bitrate::Bits(BITRATE))?;
    pw::init();
    let main = pw::main_loop::MainLoopRc::new(None)?;
    let context = pw::context::ContextRc::new(&main, None)?;
    let core = context.connect_rc(None)?;
    let registry = core.get_registry_rc()?;
    let stream = pw::stream::StreamRc::new(
        core.clone(),
        "veron-lobby",
        pw::properties::properties! {
            *pw::keys::MEDIA_TYPE => "Audio",
            *pw::keys::MEDIA_CATEGORY => "Capture",
            *pw::keys::NODE_DESCRIPTION => "Veron lobby",
            *pw::keys::NODE_LATENCY => "480/48000",
            // Only what is linked below is for it to hear.
            *pw::keys::NODE_AUTOCONNECT => "false",
        },
    )?;
    let gain = Rc::new(Cell::new(1.));
    let out = Out {
        gain: gain.clone(),
        hall: hall.clone(),
        encoder,
        heard: VecDeque::new(),
        first: 0,
        quiet: QUIET,
    };
    let graph = Rc::new(RefCell::new(Graph::default()));
    let relink = {
        let (graph, core, stream) = (graph.clone(), core.clone(), stream.clone());
        Rc::new(move || graph.borrow_mut().link(&core, stream.node_id()))
    };
    let _heard = stream
        .add_local_listener_with_user_data(out)
        .process(|stream, out| {
            // There are several if this thread was held up, and only the last
            // of them is of now.
            let mut heard = vec![];
            while let Some(mut buffer) = stream.dequeue_buffer() {
                let Some(data) = buffer.datas_mut().first_mut() else {
                    continue;
                };
                let (from, len) = (data.chunk().offset() as usize, data.chunk().size() as usize);
                let bytes = data.data().and_then(|all| all.get(from..from + len));
                let samples = bytes.unwrap_or_default().as_chunks::<4>().0;
                heard.extend(samples.iter().map(|v| f32::from_le_bytes(*v)))
            }
            if !heard.is_empty() {
                out.hear(&heard)
            }
        })
        .register()?;
    // A client's process is told only to who looks at the client.
    let looked: Rc<RefCell<HashMap<u32, (pw::client::Client, pw::client::ClientListener)>>> =
        Default::default();
    let (found, looking) = (graph.clone(), looked.clone());
    let (link, bind) = (relink.clone(), registry.clone());
    let (lost, gone) = (graph.clone(), looked.clone());
    let _changes = registry
        .add_listener_local()
        .global(move |global| {
            let get = |key| global.props.and_then(|p| p.get(key));
            match global.type_ {
                ObjectType::Client => {
                    let id = global.id;
                    let Ok(client) = bind.bind::<pw::client::Client, _>(global) else {
                        return;
                    };
                    let (found, link) = (found.clone(), link.clone());
                    let listener = client
                        .add_listener_local()
                        .info(move |info| {
                            // What it does not say has not changed.
                            let pid = info.props().and_then(|p| p.get("application.process.id"));
                            let Some(pid) = pid.and_then(|v| v.parse().ok()) else {
                                return;
                            };
                            let known = found.borrow_mut().clients.insert(id, pid);
                            if known != Some(pid) {
                                link()
                            }
                        })
                        .register();
                    looking.borrow_mut().insert(id, (client, listener));
                }
                ObjectType::Node if get("media.class") == Some("Stream/Output/Audio") => {
                    if let Some(client) = get("client.id").and_then(|v| v.parse().ok()) {
                        found.borrow_mut().players.insert(global.id, client);
                        link()
                    }
                }
                ObjectType::Port => {
                    let Some(node) = get("node.id").and_then(|v| v.parse().ok()) else {
                        return;
                    };
                    let port = Port {
                        node,
                        output: get("port.direction") == Some("out"),
                        channel: get("audio.channel").unwrap_or("MONO").into(),
                    };
                    found.borrow_mut().ports.insert(global.id, port);
                    link()
                }
                _ => {}
            }
        })
        .global_remove(move |id| {
            let mut graph = lost.borrow_mut();
            graph.players.remove(&id);
            graph.clients.remove(&id);
            graph.ports.remove(&id);
            graph.links.retain(|(from, to), _| *from != id && *to != id);
            gone.borrow_mut().remove(&id);
        })
        .register();
    let format = format(CHANNELS)?;
    let format = Pod::from_bytes(&format).ok_or_else(|| anyhow::anyhow!("no format"))?;
    stream.connect(
        Direction::Input,
        None,
        pw::stream::StreamFlags::MAP_BUFFERS,
        &mut [format],
    )?;
    let quit = main.downgrade();
    let _orders = orders.attach(main.loop_(), move |order| match order {
        Order::Listen(pid) => {
            graph.borrow_mut().listening = pid;
            relink()
        }
        Order::Volume(volume) => gain.set(undoes(volume)),
        Order::Quit => {
            if let Some(main) = quit.upgrade() {
                main.quit()
            }
        }
    });
    main.run();
    Ok(())
}
#[cfg(test)]
mod tests {
    use super::*;
    use crate::lobby::{
        hall::tests::room,
        wire::{Kind, stamp},
    };
    use std::process::Command;
    use std::time::Duration;
    #[test]
    fn guests_hear_it_as_loud_as_ever() {
        for volume in [1., 0.5, 0.1, 0.] {
            // As audio.py and the system turn it down.
            let share = f32::max(volume, 0.01).powi(3);
            let mut samples = [0.9 * share, -0.2 * share];
            as_loud(&mut samples, undoes(volume));
            assert!((samples[0] - 0.9).abs() < 1e-3 && (samples[1] + 0.2).abs() < 1e-3);
            // Not turned down yet, it does not hurt them.
            let mut samples = [0.9, -0.2];
            as_loud(&mut samples, undoes(volume));
            assert!(samples.iter().all(|v| v.abs() <= 1.1))
        }
    }
    #[test]
    fn children_belong_to_who_started_them() {
        let own = std::process::id();
        let mut child = Command::new("sleep").arg("5").spawn().unwrap();
        assert!(descends(child.id(), own) && descends(own, own));
        assert!(!descends(own, child.id()));
        let _ = child.kill();
        let _ = child.wait();
    }
    /// We hear of most samples late, and now and then at once. Their clock is
    /// slower than ours.
    #[test]
    fn a_busy_computer_does_not_shift_the_sound() {
        let mut first = 0;
        for i in 0..6000 {
            let late = [22_000, 7_000, 0, 15_000, 3_000][i % 5];
            let time = 1_000_000 + i as i64 * 10_001;
            let step = follow(time + late - first);
            first += step;
            if i > 100 {
                assert!(step.abs() < 500, "{i} {step}");
                assert!((first - time).abs() < 1500, "{i} {}", first - time)
            }
            first += 10_000
        }
        // It goes on from where it is after a pause.
        assert_eq!((follow(400_000), follow(-400_000)), (400_000, -400_000));
    }
    /// A program plays a tone, and a guest hears that and nothing else, for as
    /// long as it plays.
    #[test]
    #[ignore = "needs PipeWire"]
    fn an_app_is_heard() -> Result<()> {
        let hall = Hall::new("Pxl", "", room(None), 0);
        let (_, mut media) = hall.watch();
        let mut sound = Sound::new(hall.clone());
        let tone: Vec<u8> = (0..RATE * 2)
            .flat_map(|i| {
                let v = (i as f32 * 440. * std::f32::consts::TAU / RATE as f32).sin() * 0.02;
                [v, -v]
            })
            .flat_map(f32::to_le_bytes)
            .collect();
        let file = std::env::temp_dir().join(format!("veron-tone-{}", std::process::id()));
        std::fs::write(&file, tone)?;
        let mut player = Command::new("pw-cat")
            .args([
                "-p",
                "--raw",
                "--format",
                "f32",
                "--rate",
                "48000",
                "--channels",
                "2",
            ])
            .arg(&file)
            // Nobody at this computer is to hear it.
            .env("PIPEWIRE_AUTOCONNECT", "false")
            .spawn()?;
        // By the process that started it, as a browser's sound is.
        sound.listen(Some(std::process::id()));
        std::thread::sleep(Duration::from_millis(3500));
        let _ = player.kill();
        let _ = player.wait();
        let _ = std::fs::remove_file(&file);
        let mut decoder = opus::Decoder::new(RATE, opus::Channels::Stereo)?;
        let (mut loud, mut stamps) = (0, vec![]);
        while let Ok(m) = media.try_recv() {
            let Some((Kind::Sound, rest)) = Kind::of(&m.bytes) else {
                continue;
            };
            let (at, data) = stamp(rest).unwrap();
            stamps.push(at);
            let mut samples = [0.; PACKET * CHANNELS];
            decoder.decode_float(data, &mut samples, false)?;
            let left = samples.iter().step_by(2).map(|v| v * v).sum::<f32>() / PACKET as f32;
            loud += ((0.008..0.03).contains(&left.sqrt())) as i32
        }
        eprintln!("{} packets, {loud} with the tone", stamps.len());
        // If we heard of the first late, those after them make up for it.
        // Guests do not mind 5 ms.
        let most = |i: usize| if i < 20 { 5000 } else { 500 };
        let apart = stamps.windows(2).map(|v| v[1].abs_diff(v[0] + 10_000));
        let apart: Vec<_> = apart.enumerate().filter(|v| v.1 >= most(v.0)).collect();
        assert!(apart.is_empty(), "{apart:?}");
        assert!((180..240).contains(&stamps.len()) && loud > 170);
        Ok(())
    }
}
