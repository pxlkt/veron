//! A Cloudflare quick tunnel to the lobby's server: cloudflared asks for one
//! and gets a name nobody has to sign up for, for as long as it runs.
use anyhow::{Context, Result};
use std::{
    io::{BufRead, BufReader},
    net::{SocketAddr, ToSocketAddrs, UdpSocket},
    os::unix::process::CommandExt,
    process::{Child, Command, Stdio},
    sync::mpsc,
    time::{Duration, Instant},
};

/// All that a code leaves out of the lobby's address.
pub const DOMAIN: &str = ".trycloudflare.com";
/// Who knows that domain's names first. Whoever else is asked for one before
/// it is known says for a minute that there is none, so nobody may be.
const KNOWS: &str = "kevin.ns.cloudflare.com:53";
/// They are asked this often, and for no longer than this.
const ASK: Duration = Duration::from_millis(250);
const KNOWN: Duration = Duration::from_secs(30);
/// They are many computers behind one address, which do not hear of it at the
/// same time. This many yeses in a row are taken to be from all of them.
const SURE: usize = 8;
#[derive(Debug, Clone, PartialEq)]
pub enum Told {
    /// It can be reached, under this name.
    Open(String),
    /// It has ended, for this reason if it gave one.
    Closed(String),
}
pub struct Tunnel {
    child: Option<Child>,
    told: mpsc::Receiver<Told>,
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
/// Wait until the tunnel of this name can be found, as well as can be told.
fn findable(name: &str) -> Result<()> {
    let to: SocketAddr = KNOWS
        .to_socket_addrs()?
        .find(SocketAddr::is_ipv4)
        .context("no nameserver")?;
    let question = question(&format!("{name}{DOMAIN}"));
    let (start, mut sure) = (Instant::now(), 0);
    while start.elapsed() < KNOWN {
        // Which of them answers goes by the port that asks.
        let socket = UdpSocket::bind(("0.0.0.0", 0))?;
        socket.connect(to)?;
        socket.set_read_timeout(Some(ASK * 2))?;
        socket.send(&question)?;
        let mut answer = [0; 512];
        if let Ok(size) = socket.recv(&mut answer) {
            let known = answered(&answer[..size]).context("the nameserver does not say")?;
            sure = if known { sure + 1 } else { 0 };
            if sure == SURE {
                return Ok(());
            }
        }
        std::thread::sleep(ASK)
    }
    anyhow::bail!("{name} is not known yet")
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
                    let (tell, name) = (tell.clone(), name.clone());
                    std::thread::spawn(move || {
                        if let Err(e) = findable(&name) {
                            eprintln!("lobby: {e:#}")
                        }
                        let _ = tell.send(Told::Open(name));
                    });
                }
            }
            let _ = tell.send(Told::Closed(trouble));
        });
        Ok(Self {
            child: Some(child),
            told,
        })
    }
    pub fn told(&self) -> Option<Told> {
        self.told.try_recv().ok()
    }
}
impl Drop for Tunnel {
    fn drop(&mut self) {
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
