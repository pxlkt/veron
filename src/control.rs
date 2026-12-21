//! Talking to the veron that is running: `veron --attach`, `--status` and
//! `--quit`. It listens on a socket in the user's runtime directory, which
//! also keeps a second one from starting. One request a connection: a line
//! each way.
use anyhow::{Context, Result, bail};
use std::{
    io::{BufRead, BufReader, Write},
    os::unix::net::{UnixListener, UnixStream},
    path::{Path, PathBuf},
    sync::mpsc::{self, Receiver, Sender},
    time::{Duration, Instant},
};

/// How long either side waits for the other's line.
const TIMEOUT: Duration = Duration::from_secs(3);
/// `--attach` waits this long for a veron that is just starting to listen,
/// and then for it to be in the headset.
const STARTING: Duration = Duration::from_secs(20);
const ENTERING: Duration = Duration::from_secs(100);
const STEP: Duration = Duration::from_millis(300);
/// The answers, before their reason if they have one.
const IN: &str = "in the headset";
const COMING: &str = "waiting";
const OUT: &str = "out of the headset";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Request {
    /// Go into the headset.
    Attach,
    Status,
    /// End veron and every app in it.
    Quit,
}
impl Request {
    const ALL: [Self; 3] = [Self::Attach, Self::Status, Self::Quit];
    fn word(self) -> &'static str {
        match self {
            Self::Attach => "attach",
            Self::Status => "status",
            Self::Quit => "quit",
        }
    }
    /// The request a command line argument makes.
    pub fn of(arg: &std::ffi::OsStr) -> Option<Self> {
        let word = arg.to_str()?.strip_prefix("--")?;
        Self::ALL.into_iter().find(|r| r.word() == word)
    }
}
pub fn socket() -> Result<PathBuf> {
    let dir = std::env::var_os("XDG_RUNTIME_DIR").context("XDG_RUNTIME_DIR is not set")?;
    Ok(Path::new(&dir).join("veron.control"))
}
/// The running veron's end.
pub struct Control {
    path: PathBuf,
    requests: Receiver<(Request, Sender<String>)>,
}
impl Drop for Control {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.path);
    }
}
impl Control {
    pub fn listen(path: PathBuf) -> Result<Self> {
        if UnixStream::connect(&path).is_ok() {
            bail!("veron is already running")
        }
        // Left behind by one that did not end in good order.
        let _ = std::fs::remove_file(&path);
        let listener = UnixListener::bind(&path)
            .with_context(|| format!("listening on {}", path.display()))?;
        let (tx, requests) = mpsc::channel();
        std::thread::Builder::new()
            .name("control".into())
            .spawn(move || {
                for stream in listener.incoming().flatten() {
                    if let Err(e) = serve(stream, &tx) {
                        eprintln!("control: {e:#}")
                    }
                }
            })?;
        Ok(Self { path, requests })
    }
    /// The requests since the last frame. Each is answered with a line.
    pub fn requests(&self) -> impl Iterator<Item = (Request, Sender<String>)> + '_ {
        self.requests.try_iter()
    }
}
fn serve(mut stream: UnixStream, tx: &Sender<(Request, Sender<String>)>) -> Result<()> {
    stream.set_read_timeout(Some(TIMEOUT))?;
    let mut line = String::new();
    BufReader::new(&stream).read_line(&mut line)?;
    // Another veron that only looked whether this one is there.
    if line.is_empty() {
        return Ok(());
    }
    let Some(request) = Request::ALL.into_iter().find(|r| r.word() == line.trim()) else {
        writeln!(stream, "unknown request")?;
        return Ok(());
    };
    let (reply, answer) = mpsc::channel();
    tx.send((request, reply))?;
    writeln!(stream, "{}", answer.recv_timeout(TIMEOUT)?)?;
    Ok(())
}
pub fn answer(standing: &crate::vr::headset::Standing) -> String {
    use crate::vr::headset::Standing;
    match standing {
        Standing::In => IN.into(),
        Standing::Coming(None) => COMING.into(),
        Standing::Coming(Some(why)) => format!("{COMING}: {why}"),
        Standing::Out(why) => format!("{OUT}: {why}"),
    }
}
fn send(path: &Path, request: Request) -> Result<String> {
    let mut stream = UnixStream::connect(path).context("veron is not running")?;
    stream.set_read_timeout(Some(2 * TIMEOUT))?;
    writeln!(stream, "{}", request.word())?;
    let mut line = String::new();
    BufReader::new(&stream).read_line(&mut line)?;
    anyhow::ensure!(!line.is_empty(), "veron did not answer");
    Ok(line.trim().into())
}
/// Make a request of the running veron and say what came of it. Attaching
/// waits until veron is in the headset, or is not going to be.
pub fn ask(path: &Path, request: Request) -> Result<()> {
    if request != Request::Attach {
        println!("{}", send(path, request)?);
        return Ok(());
    }
    let start = Instant::now();
    let mut answer = loop {
        match send(path, request) {
            Err(e) if start.elapsed() > STARTING => return Err(e),
            Err(_) => std::thread::sleep(STEP),
            Ok(answer) => break answer,
        }
    };
    println!("{answer}");
    let start = Instant::now();
    while answer != IN {
        if answer.starts_with(OUT) {
            bail!("veron is not in the headset")
        }
        if start.elapsed() > ENTERING {
            bail!("veron keeps waiting, and goes in once SteamVR lets it")
        }
        std::thread::sleep(STEP);
        let now = send(path, Request::Status)?;
        if now != answer {
            println!("{now}")
        }
        answer = now
    }
    Ok(())
}
#[cfg(test)]
mod tests {
    use super::*;
    use crate::vr::headset::Standing;
    #[test]
    fn requests_reach_the_running_veron_and_only_one_runs() {
        let dir = std::env::temp_dir().join(format!("veron-control-{}", std::process::id()));
        // One that died left its socket behind.
        drop(UnixListener::bind(&dir));
        assert!(send(&dir, Request::Status).is_err());
        let control = Control::listen(dir.clone()).unwrap();
        assert!(Control::listen(dir.clone()).is_err());
        let path = dir.clone();
        let user = std::thread::spawn(move || {
            ask(&path, Request::Attach).unwrap();
            send(&path, Request::Quit).unwrap()
        });
        let mut seen = vec![];
        let deadline = Instant::now() + Duration::from_secs(10);
        while !user.is_finished() {
            assert!(Instant::now() < deadline);
            for (request, reply) in control.requests() {
                seen.push(request);
                let standing = match seen.len() {
                    1 => Standing::Coming(Some("SteamVR is not running".into())),
                    _ => Standing::In,
                };
                reply.send(answer(&standing)).unwrap()
            }
            std::thread::sleep(Duration::from_millis(5))
        }
        assert_eq!(seen, [Request::Attach, Request::Status, Request::Quit]);
        assert_eq!(user.join().unwrap(), IN);
        drop(control);
        assert!(!dir.exists());
        for (arg, request) in [
            ("--attach", Some(Request::Attach)),
            ("--headless", None),
            ("quit", None),
        ] {
            assert_eq!(Request::of(arg.as_ref()), request)
        }
    }
}
