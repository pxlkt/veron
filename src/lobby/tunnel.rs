//! A Cloudflare quick tunnel to the lobby's server: cloudflared asks for one
//! and gets a name nobody has to sign up for, for as long as it runs.
use anyhow::{Context, Result};
use std::{
    io::{BufRead, BufReader},
    net::{SocketAddr, ToSocketAddrs, UdpSocket},
    os::unix::process::CommandExt,
    process::{Child, Command, Stdio},
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering::Relaxed},
        mpsc,
    },
    time::{Duration, Instant},
};

/// All that a code leaves out of the lobby's address.
pub const DOMAIN: &str = ".trycloudflare.com";
/// Who knows that domain's names first. Whoever else is asked for one before
/// it is known says for a minute that there is none, so nobody may be.
const KNOWS: &str = "kevin.ns.cloudflare.com:53";
/// They are asked this often at first, and later this often.
const ASK: Duration = Duration::from_millis(250);
const ASK_LATER: Duration = Duration::from_secs(2);
/// Most names are known by now. The others are late, by minutes on Cloudflare's
/// worse days, but they do come. Another tunnel would have to wait as long again.
const LATE: Duration = Duration::from_secs(20);
/// If they have not answered at all by now, they cannot be reached from here.
const SILENT: Duration = Duration::from_secs(30);
/// They are many computers behind one address, which do not hear of it at the
/// same time. This many yeses in a row are taken to be from all of them.
const SURE: usize = 8;
#[derive(Debug, Clone, PartialEq)]
pub enum Told {
    /// It is there, but Cloudflare takes its time to make its name known.
    Late,
    /// It can be reached, under this name.
    Open(String),
    /// It has ended, for this reason if it gave one.
    Closed(String),
}
pub struct Tunnel {
    child: Option<Child>,
    told: mpsc::Receiver<Told>,
    ended: Arc<AtomicBool>,
}
/// Have it end with this process, whatever ends that.
pub fn bound(command: &mut Command) -> &mut Command {
    // SAFETY: prctl is all that runs between fork and exec, and may there.
    unsafe {
        command.pre_exec(|| {
            libc::prctl(libc::PR_SET_PDEATHSIG, libc::SIGTERM);
            Ok(())
        })
    }
}
/// The name in what cloudflared says, if this line has it.
fn named(line: &str) -> Option<&str> {
    let (_, rest) = line.split_once("https://")?;
    let name = rest.split_once(DOMAIN)?.0;
    // The address it asks for one is under the same domain.
    (super::is_code(name) && name != "api").then_some(name)
}
/// A question for the address of `host`, as DNS has it.
fn question(host: &str) -> Vec<u8> {
    // Any number, no flags, and one question.
    let mut bytes = vec![0x56, 0x52, 0, 0, 0, 1, 0, 0, 0, 0, 0, 0];
    for label in host.split('.') {
        bytes.push(label.len() as u8);
        bytes.extend(label.as_bytes())
    }
    // An address, on the internet.
    bytes.extend([0, 0, 1, 0, 1]);
    bytes
}
/// Whether there is an address in an answer, or None if they will not say.
fn answered(answer: &[u8]) -> Option<bool> {
    let [_, _, _, flags, _, _, high, low, ..] = *answer else {
        return None;
    };
    match flags & 15 {
        0 => Some([high, low] != [0, 0]),
        // There is no such name.
        3 => Some(false),
        _ => None,
    }
}
/// What they have said so far.
#[derive(Default)]
struct Heard {
    any: bool,
    /// Yeses since the last no.
    sure: usize,
}
impl Heard {
    /// Whether the name can be told, given one more answer, or None while that is
    /// to be waited for.
    fn enough(&mut self, answer: Option<bool>, waited: Duration) -> Option<Result<()>> {
        self.any |= answer.is_some();
        match answer {
            Some(true) => self.sure += 1,
            Some(false) => self.sure = 0,
            None => {}
        }
        if self.sure == SURE {
            return Some(Ok(()));
        }
        let silent = !self.any && waited > SILENT;
        silent.then(|| Err(anyhow::anyhow!("the nameserver does not say")))
    }
}
/// Ask once whether they know a name. Which of them answers goes by the port that
/// asks.
fn ask(to: SocketAddr, question: &[u8]) -> Option<bool> {
    let socket = UdpSocket::bind(("0.0.0.0", 0)).ok()?;
    socket.connect(to).ok()?;
    socket.set_read_timeout(Some(ASK * 2)).ok()?;
    socket.send(question).ok()?;
    let mut answer = [0; 512];
    let size = socket.recv(&mut answer).ok()?;
    answered(&answer[..size])
}
/// Wait until the tunnel of this name can be found, for as long as it is open.
/// Fails if there is no telling.
fn findable(name: &str, ended: &AtomicBool, late: impl FnOnce()) -> Result<()> {
    let to: SocketAddr = KNOWS
        .to_socket_addrs()?
        .find(SocketAddr::is_ipv4)
        .context("no nameserver")?;
    let question = question(&format!("{name}{DOMAIN}"));
    let (start, mut heard, mut late) = (Instant::now(), Heard::default(), Some(late));
    while !ended.load(Relaxed) {
        let answer = ask(to, &question);
        let waited = start.elapsed();
        if let Some(enough) = heard.enough(answer, waited) {
            return enough;
        }
        if waited > LATE
            && heard.any
            && let Some(late) = late.take()
        {
            eprintln!("lobby: Cloudflare has not made {name} known yet");
            late()
        }
        let often = waited < LATE || heard.sure > 0;
        std::thread::sleep(if often { ASK } else { ASK_LATER })
    }
    Ok(())
}
impl Tunnel {
    pub fn open(port: u16) -> Result<Self> {
        // Packages for systems that don't have it bring their own.
        let own = crate::files::at("bin/cloudflared");
        let mut command = if own.is_file() {
            Command::new(own)
        } else {
            Command::new("cloudflared")
        };
        // The user's own tunnels, if they have any, are none of its business.
        command
            .args(["tunnel", "--no-autoupdate", "--config", "/dev/null"])
            .args(["--url", &format!("http://127.0.0.1:{port}")])
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::piped());
        let mut child = bound(&mut command)
            .spawn()
            .context("cloudflared does not start")?;
        let output = child.stderr.take().context("cloudflared's output")?;
        let (tell, told) = mpsc::channel();
        let ended = Arc::new(AtomicBool::new(false));
        let over = ended.clone();
        std::thread::spawn(move || {
            let (mut name, mut open, mut trouble) = (None, false, String::new());
            // Read to the end, or it would wait for room to say more.
            for line in BufReader::new(output).lines().map_while(Result::ok) {
                if name.is_none() {
                    name = named(&line).map(String::from)
                }
                if line.contains(" ERR ") {
                    eprintln!("cloudflared: {line}");
                    trouble.clone_from(&line)
                }
                // The name leads nowhere until it is connected.
                if line.contains("Registered tunnel connection")
                    && let Some(name) = &name
                    && !std::mem::replace(&mut open, true)
                {
                    let (tell, name, over) = (tell.clone(), name.clone(), over.clone());
                    std::thread::spawn(move || {
                        let late = || drop(tell.send(Told::Late));
                        if let Err(e) = findable(&name, &over, late) {
                            eprintln!("lobby: {e:#}")
                        }
                        let _ = tell.send(Told::Open(name));
                    });
                }
            }
            over.store(true, Relaxed);
            let _ = tell.send(Told::Closed(trouble));
        });
        Ok(Self {
            child: Some(child),
            told,
            ended,
        })
    }
    pub fn told(&self) -> Option<Told> {
        self.told.try_recv().ok()
    }
}
impl Drop for Tunnel {
    fn drop(&mut self) {
        self.ended.store(true, Relaxed);
        let Some(mut child) = self.child.take() else {
            return;
        };
        // It says goodbye to Cloudflare if it is asked to stop.
        unsafe { libc::kill(child.id() as i32, libc::SIGTERM) };
        std::thread::spawn(move || child.wait());
    }
}
#[test]
fn the_name_is_found_in_what_it_says() {
    let line =
        "2026-12-21T22:00:00Z INF |  https://seasonal-deck-organisms-sf.trycloudflare.com   |";
    assert_eq!(named(line), Some("seasonal-deck-organisms-sf"));
    assert_eq!(named("ERR https://api.trycloudflare.com/tunnel: 500"), None);
    assert_eq!(named("INF Thank you for trying Cloudflare Tunnel."), None)
}
#[test]
fn asks_for_an_address() {
    let bytes = question("a-b.example");
    assert_eq!(bytes[12..], *b"\x03a-b\x07example\0\0\x01\0\x01");
    let answer = |code, count| answered(&[0, 0, 0x84, code, 0, 1, 0, count, 0, 0]);
    assert_eq!(answer(0, 2), Some(true));
    assert_eq!([answer(0, 0), answer(3, 0)], [Some(false); 2]);
    assert_eq!([answer(5, 0), answered(&[])], [None; 2]);
}
#[test]
fn a_late_name_is_waited_for() {
    let minutes = |m: u64| Duration::from_secs(60 * m);
    let mut heard = Heard::default();
    assert!(heard.enough(Some(false), minutes(0)).is_none());
    // However long that takes, and however many of them do not answer.
    assert!(heard.enough(Some(false), minutes(9)).is_none());
    assert!(heard.enough(None, minutes(9)).is_none());
    // Not all of them know it yet.
    assert!(heard.enough(Some(true), minutes(9)).is_none());
    assert!(heard.enough(Some(false), minutes(9)).is_none());
    for _ in 1..SURE {
        assert!(heard.enough(Some(true), minutes(9)).is_none())
    }
    assert!(heard.enough(Some(true), minutes(9)).unwrap().is_ok());
    // Where nobody can be asked, there is nothing to wait for.
    let mut heard = Heard::default();
    assert!(heard.enough(None, minutes(0)).is_none());
    assert!(heard.enough(None, minutes(1)).unwrap().is_err())
}
