//! What the app on the theater screen plays, as Opus for the guests. A stream
//! of veron's own is linked to every one of the app's, beside wherever they
//! play already, and PipeWire mixes them. While the app is silent, or there is
//! none, silence goes out: the sound is the clock that players go by.
use super::hall::Hall;
use anyhow::Result;
use pipewire as pw;
use pw::{
    spa::{
        param::{
            ParamType,
            audio::{AudioFormat, AudioInfoRaw},
        },
        pod::{Object, Pod, Value, serialize::PodSerializer},
        utils::{Direction, SpaTypes},
    },
    types::ObjectType,
};
use std::{
    cell::RefCell,
    collections::{BTreeMap, HashMap, VecDeque},
    rc::Rc,
    sync::Arc,
    thread::JoinHandle,
    time::Duration,
};

const RATE: u32 = 48000;
const CHANNELS: usize = 2;
/// Every packet is this long, and as many samples of each channel.
const PACKET: Duration = Duration::from_millis(20);
const SAMPLES: usize = RATE as usize / 50;
const BITRATE: i32 = 128_000;
/// Sound this late is not waited for. Any that waits longer than `FULL` is
/// left out: the clocks have come apart, or the app was stopped for a while.
const LATE: Duration = Duration::from_millis(60);
const FULL: usize = RATE as usize / 5 * CHANNELS;

enum Order {
    /// Listen to this process and those it has started.
    Listen(Option<u32>),
    Quit,
}
pub struct Sound {
    orders: pw::channel::Sender<Order>,
    pid: Option<u32>,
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
            thread: Some(thread),
        }
    }
    pub fn listen(&mut self, pid: Option<u32>) {
        if std::mem::replace(&mut self.pid, pid) != pid {
            let _ = self.orders.send(Order::Listen(pid));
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
/// Sound on its way out.
struct Out {
    encoder: opus::Encoder,
    heard: VecDeque<f32>,
    /// When the next packet's first sample was heard, on the host's clock.
    next: u64,
}
impl Out {
    fn hear(&mut self, samples: impl Iterator<Item = f32>) {
        self.heard.extend(samples);
        let over = self.heard.len().saturating_sub(FULL);
        // Whole samples of both channels.
        self.heard
            .drain(..over.next_multiple_of(CHANNELS).min(self.heard.len()));
    }
    /// Send all that is due by now.
    fn send(&mut self, hall: &Hall) {
        let now = hall.stamp();
        let packet = PACKET.as_micros() as u64;
        let late = LATE.as_micros() as u64;
        // After a pause it goes on from here.
        if now > self.next + 10 * late {
            self.next = now - packet
        }
        while self.next + packet <= now {
            let ready = self.heard.len() >= SAMPLES * CHANNELS;
            if !ready && self.next + packet + late > now {
                return;
            }
            let mut samples: Vec<f32> = if ready {
                self.heard.drain(..SAMPLES * CHANNELS).collect()
            } else {
                self.heard.drain(..).collect()
            };
            samples.resize(SAMPLES * CHANNELS, 0.);
            match self.encoder.encode_vec_float(&samples, 1500) {
                Ok(bytes) => hall.sound(self.next, &bytes),
                Err(e) => eprintln!("lobby: sound: {e}"),
            }
            self.next += packet
        }
    }
}
fn format() -> Result<Vec<u8>> {
    let mut info = AudioInfoRaw::new();
    info.set_format(AudioFormat::F32LE);
    info.set_rate(RATE);
    info.set_channels(CHANNELS as u32);
    let mut position = [0; pw::spa::param::audio::MAX_CHANNELS];
    position[..2].copy_from_slice(&[
        pw::spa::sys::SPA_AUDIO_CHANNEL_FL,
        pw::spa::sys::SPA_AUDIO_CHANNEL_FR,
    ]);
    info.set_position(position);
    let object = Value::Object(Object {
        type_: SpaTypes::ObjectParamFormat.as_raw(),
        id: ParamType::EnumFormat.as_raw(),
        properties: info.into(),
    });
    let out = std::io::Cursor::new(vec![]);
    Ok(PodSerializer::serialize(out, &object)?.0.into_inner())
}
fn run(hall: &Arc<Hall>, orders: pw::channel::Receiver<Order>) -> Result<()> {
    let mut encoder = opus::Encoder::new(RATE, opus::Channels::Stereo, opus::Application::Audio)?;
    encoder.set_bitrate(opus::Bitrate::Bits(BITRATE))?;
    // Silence costs next to nothing.
    encoder.set_dtx(true)?;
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
            // Only what is linked below is for it to hear.
            *pw::keys::NODE_AUTOCONNECT => "false",
        },
    )?;
    let out = Rc::new(RefCell::new(Out {
        encoder,
        heard: VecDeque::new(),
        next: hall.stamp(),
    }));
    let graph = Rc::new(RefCell::new(Graph::default()));
    let relink = {
        let (graph, core, stream) = (graph.clone(), core.clone(), stream.clone());
        Rc::new(move || graph.borrow_mut().link(&core, stream.node_id()))
    };
    let _heard = stream
        .add_local_listener_with_user_data(out.clone())
        .process(|stream, out| {
            let Some(mut buffer) = stream.dequeue_buffer() else {
                return;
            };
            let Some(data) = buffer.datas_mut().first_mut() else {
                return;
            };
            let (from, len) = (data.chunk().offset() as usize, data.chunk().size() as usize);
            let bytes = data.data().and_then(|all| all.get(from..from + len));
            let samples = bytes.unwrap_or_default().as_chunks::<4>().0;
            out.borrow_mut()
                .hear(samples.iter().map(|v| f32::from_le_bytes(*v)))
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
    let format = format()?;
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
        Order::Quit => {
            if let Some(main) = quit.upgrade() {
                main.quit()
            }
        }
    });
    let hall = hall.clone();
    let clock = main
        .loop_()
        .add_timer(move |_| out.borrow_mut().send(&hall));
    clock
        .update_timer(Some(PACKET / 2), Some(PACKET / 2))
        .into_result()?;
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
    #[test]
    fn children_belong_to_who_started_them() {
        let own = std::process::id();
        let mut child = Command::new("sleep").arg("5").spawn().unwrap();
        assert!(descends(child.id(), own) && descends(own, own));
        assert!(!descends(own, child.id()));
        let _ = child.kill();
        let _ = child.wait();
    }
    /// A program plays a tone, and a guest hears that and nothing else, then
    /// silence, without a gap in the clock.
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
            let mut samples = [0.; SAMPLES * CHANNELS];
            decoder.decode_float(data, &mut samples, false)?;
            let left = samples.iter().step_by(2).map(|v| v * v).sum::<f32>() / SAMPLES as f32;
            loud += ((0.008..0.03).contains(&left.sqrt())) as i32
        }
        eprintln!("{} packets, {loud} with the tone", stamps.len());
        assert!(stamps.windows(2).all(|v| v[1] - v[0] == 20_000));
        assert!(stamps.len() > 150 && loud > 60);
        Ok(())
    }
}
