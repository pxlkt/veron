//! A lobby under a domain of the host's own. They sign in to Cloudflare once,
//! in their browser, and pick one there. That makes a tunnel which stays, and a
//! name for it under that domain, so every later lobby has the same link.
use super::{is_host, tunnel};
use anyhow::{Context, Result, bail, ensure};
use base64::prelude::*;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::{
    ffi::OsStr,
    io::{BufRead, BufReader},
    os::unix::fs::PermissionsExt,
    path::{Path, PathBuf},
    process::{Child, Command, Stdio},
    sync::{Arc, Mutex, mpsc},
};

/// What the lobby is called there, unless something else is.
const NAME: &str = "veron";
/// Where Cloudflare asks which domain it shall be.
const PAGE: &str = "https://dash.cloudflare.com/";

/// Where our own lobby always is, once this has been set up.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Domain {
    /// The whole name, like `veron.example.com`.
    pub host: String,
    /// Cloudflare's IDs of the domain, if it was told, and of the tunnel.
    #[serde(default)]
    pub zone: Option<String>,
    pub tunnel: String,
}
/// Where the key to that tunnel is. It is good for nothing else.
pub fn key() -> PathBuf {
    kept(&folder())
}
pub fn folder() -> PathBuf {
    crate::files::user("cloudflare")
}
fn kept(folder: &Path) -> PathBuf {
    folder.join("tunnel.json")
}
#[derive(Debug, PartialEq)]
pub enum Told {
    /// They sign in and pick a domain here.
    Page(String),
    Done(Domain),
    Failed(String),
}
#[derive(Default)]
struct Asked {
    /// The sign-in, while it waits for them.
    waits: Option<Child>,
    over: bool,
}
/// A sign-in under way. Dropped, it is given up.
pub struct SignIn {
    told: mpsc::Receiver<Told>,
    asked: Arc<Mutex<Asked>>,
}
impl SignIn {
    /// Have them pick a domain. `old` is the one there is, if any.
    pub fn start(program: PathBuf, folder: PathBuf, old: Option<Domain>) -> Self {
        let (tell, told) = mpsc::channel();
        let asked = Arc::<Mutex<Asked>>::default();
        let setup = Setup {
            program,
            new: folder.join("new"),
            folder,
            asked: asked.clone(),
        };
        std::thread::spawn(move || {
            let done = setup.run(old, &tell);
            // What was signed in with could do much more than a lobby needs.
            let _ = std::fs::remove_dir_all(&setup.new);
            let _ = tell.send(match done {
                Ok(domain) => Told::Done(domain),
                Err(e) => {
                    eprintln!("lobby: no domain: {e:#}");
                    Told::Failed(e.to_string())
                }
            });
        });
        Self { told, asked }
    }
    pub fn told(&self) -> Option<Told> {
        self.told.try_recv().ok()
    }
}
impl Drop for SignIn {
    fn drop(&mut self) {
        let mut asked = self.asked.lock().unwrap();
        asked.over = true;
        if let Some(child) = &mut asked.waits {
            let _ = child.kill();
        }
    }
}
struct Setup {
    program: PathBuf,
    folder: PathBuf,
    /// Where everything is until it is known to work.
    new: PathBuf,
    asked: Arc<Mutex<Asked>>,
}
impl Setup {
    fn cloudflared(&self) -> Command {
        let mut command = Command::new(&self.program);
        // It would find the user's own tunnels in their home, and does not sign
        // in where someone has. Without a PATH it opens no browser: we do, where
        // it can be seen.
        command
            .env("HOME", &self.new)
            .env("PATH", "")
            .env_remove("TUNNEL_ORIGIN_CERT")
            .args(["tunnel", "--no-autoupdate", "--config", "/dev/null"])
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::piped());
        tunnel::bound(&mut command);
        command
    }
    fn cert(&self) -> PathBuf {
        self.new.join(".cloudflared/cert.pem")
    }
    fn given_up(&self) -> Result<()> {
        ensure!(!self.asked.lock().unwrap().over, "given up");
        Ok(())
    }
    /// Wait for them to pick a domain.
    fn sign_in(&self, tell: &mpsc::Sender<Told>) -> Result<()> {
        let mut child = (self.cloudflared().arg("login").spawn()).context(tunnel::MISSING)?;
        let output = child.stderr.take().context("cloudflared's output")?;
        {
            let mut asked = self.asked.lock().unwrap();
            if asked.over {
                let _ = child.kill();
            }
            asked.waits = Some(child)
        }
        for line in BufReader::new(output).lines().map_while(Result::ok) {
            if line.trim().starts_with(PAGE) {
                let _ = tell.send(Told::Page(line.trim().into()));
            }
        }
        // It has said all it will, so it ends now.
        let child = self.asked.lock().unwrap().waits.take();
        let status = child.context("no sign-in")?.wait()?;
        self.given_up()?;
        ensure!(
            status.success() && self.cert().is_file(),
            "Nobody signed in"
        );
        Ok(())
    }
    /// Have Cloudflare do something, and hear what it says to that.
    fn have<S: AsRef<OsStr>>(&self, what: impl IntoIterator<Item = S>) -> Result<String> {
        let mut command = self.cloudflared();
        let output = command
            .arg("--origincert")
            .arg(self.cert())
            .args(what)
            .output()?;
        let said = String::from_utf8_lossy(&output.stderr);
        if !output.status.success() {
            bail!("{}", said.lines().last().unwrap_or("cloudflared failed"))
        }
        Ok(said.into())
    }
    fn run(&self, old: Option<Domain>, tell: &mpsc::Sender<Told>) -> Result<Domain> {
        if self.new.exists() {
            std::fs::remove_dir_all(&self.new)?
        }
        std::fs::create_dir_all(&self.new)?;
        for folder in [&self.folder, &self.new] {
            std::fs::set_permissions(folder, PermissionsExt::from_mode(0o700))?
        }
        self.sign_in(tell)?;
        let zone = zone(&std::fs::read_to_string(self.cert())?);
        // No two tunnels of an account have the same name.
        let since = std::time::UNIX_EPOCH.elapsed()?;
        let name = format!("{NAME}-{:x}", since.as_millis());
        let key = self.new.join("tunnel.json");
        let create = ["create", "--credentials-file"].map(OsStr::new);
        self.have(create.into_iter().chain([key.as_ref(), name.as_ref()]))
            .context("Cloudflare made no tunnel")?;
        let read: Value = serde_json::from_slice(&std::fs::read(&key)?)?;
        let tunnel = read["TunnelID"].as_str().context("a tunnel without ID")?;
        let finish = || -> Result<String> {
            self.given_up()?;
            // The name we had there is ours to take along. Any other may lead to
            // something of theirs, and is left alone.
            let ours = old.as_ref().filter(|o| zone.is_some() && o.zone == zone);
            let host = match ours {
                Some(old) => self.route(&["--overwrite-dns", tunnel, &old.host]),
                None => (self.route(&[tunnel, NAME])).or_else(|_| self.route(&[tunnel, &name])),
            };
            let host = host.context("Cloudflare gave the lobby no name")?;
            std::fs::rename(&key, kept(&self.folder))?;
            Ok(host)
        };
        let host = finish().inspect_err(|_| self.delete(tunnel))?;
        if let Some(old) = &old {
            self.delete(&old.tunnel)
        }
        Ok(Domain {
            host,
            zone,
            tunnel: tunnel.into(),
        })
    }
    /// Have a name lead to a tunnel. One without dots is under the domain they
    /// picked, which only the answer tells.
    fn route(&self, what: &[&str]) -> Result<String> {
        let said = self.have(["route", "dns"].iter().chain(what))?;
        named(&said).context("no name in the answer")
    }
    /// It may belong to another account, or be gone.
    fn delete(&self, tunnel: &str) {
        if let Err(e) = self.have(["delete", "-f", tunnel]) {
            eprintln!("lobby: tunnel {tunnel} is still there: {e:#}")
        }
    }
}
/// The name that leads to the tunnel now, in what cloudflared says.
fn named(said: &str) -> Option<String> {
    let line = said
        .lines()
        .find(|l| l.contains(" to your tunnel") || l.contains("Added CNAME"))?;
    line.split(' ').find(|w| is_host(w)).map(String::from)
}
/// Which domain they picked, by its ID.
fn zone(cert: &str) -> Option<String> {
    let (_, rest) = cert.split_once("-----BEGIN ARGO TUNNEL TOKEN-----")?;
    let text: String = rest.split_once("-----")?.0.split_whitespace().collect();
    let token: Value = serde_json::from_slice(&BASE64_STANDARD.decode(text).ok()?).ok()?;
    Some(token["zoneID"].as_str()?.into())
}
#[cfg(test)]
mod tests {
    use super::*;
    use std::time::{Duration, Instant};

    /// A cloudflared that writes down what it is asked. `$ZONE` is picked, and
    /// `veron` is taken in the zone called busy.
    const STAND_IN: &str = r#"#!/bin/sh
PATH=/usr/bin:/bin
log=$(dirname "$0")/log
zone=$(cat "$(dirname "$0")/zone")
shift 4
if [ "$1" = login ]; then
    echo "Please open the following URL:" >&2
    echo "https://dash.cloudflare.com/argotunnel?aud=" >&2
    [ "$zone" = nobody ] && exec sleep 30
    mkdir "$HOME/.cloudflared"
    { echo "-----BEGIN ARGO TUNNEL TOKEN-----"
      printf '{"zoneID":"%s","apiToken":"x"}' "$zone" | base64
      echo "-----END ARGO TUNNEL TOKEN-----"; } > "$HOME/.cloudflared/cert.pem"
    exit
fi
[ -f "$2" ] || exit 1
shift 2
echo "$*" | sed "s|$HOME|NEW|; s|veron-[0-9a-f]*|veron-N|" >> "$log"
case "$1 $2" in
"create "*) printf '{"TunnelID":"id-%s"}' "$zone" > "$3" ;;
"route dns")
    for name; do :; done
    [ "$zone $name" = "busy veron" ] && { echo "record already exists" >&2; exit 1; }
    case $name in *.*) ;; *) name=$name.$zone.example ;; esac
    echo "2026-12-22T20:00:00Z INF Added CNAME $name which will route to this tunnel tunnelID=x" >&2 ;;
esac
"#;
    struct Place(PathBuf);
    impl Place {
        fn new(name: &str) -> Self {
            let folder = std::env::temp_dir().join(format!("veron-{name}-{}", std::process::id()));
            std::fs::create_dir_all(&folder).unwrap();
            let place = Self(folder);
            // Written by a process of its own: a file this one has open for
            // writing may be inherited by a child of another test, and does not
            // run until that is gone.
            let mut sh = Command::new("sh")
                .args(["-c", "cat > \"$0\" && chmod +x \"$0\""])
                .arg(place.program())
                .stdin(Stdio::piped())
                .spawn()
                .unwrap();
            use std::io::Write;
            let mut to = sh.stdin.take().unwrap();
            to.write_all(STAND_IN.as_bytes()).unwrap();
            drop(to);
            assert!(sh.wait().unwrap().success());
            place
        }
        fn program(&self) -> PathBuf {
            self.0.join("cloudflared")
        }
        fn sign_in(&self, zone: &str, old: Option<&Domain>) -> SignIn {
            std::fs::write(self.0.join("zone"), zone).unwrap();
            let _ = std::fs::remove_file(self.0.join("log"));
            SignIn::start(self.program(), self.0.join("data"), old.cloned())
        }
        fn asked(&self) -> Vec<String> {
            let log = std::fs::read_to_string(self.0.join("log")).unwrap_or_default();
            log.lines().map(String::from).collect()
        }
    }
    impl Drop for Place {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }
    fn next(sign_in: &SignIn) -> Told {
        let told = sign_in.told.recv_timeout(Duration::from_secs(20));
        told.expect("nothing was told")
    }
    fn done(sign_in: &SignIn) -> Domain {
        assert!(matches!(next(sign_in), Told::Page(url) if url.starts_with(PAGE)));
        match next(sign_in) {
            Told::Done(domain) => domain,
            told => panic!("{told:?}"),
        }
    }
    #[test]
    fn a_domain_is_picked_once_and_can_be_changed() {
        let place = Place::new("domain");
        let first = done(&place.sign_in("fox", None));
        assert_eq!(first.host, "veron.fox.example");
        assert_eq!(
            (first.zone.as_deref(), &*first.tunnel),
            (Some("fox"), "id-fox")
        );
        let create = "create --credentials-file NEW/tunnel.json veron-N";
        assert_eq!(place.asked(), [create, "route dns id-fox veron"]);
        // The key to the tunnel is kept, and what made it is not.
        let data = place.0.join("data");
        assert!(kept(&data).is_file() && !data.join("new").exists());
        // The same domain again: its name is ours.
        let again = done(&place.sign_in("fox", Some(&first)));
        assert_eq!(again.host, first.host);
        let route = "route dns --overwrite-dns id-fox veron.fox.example";
        assert_eq!(place.asked(), [create, route, "delete -f id-fox"]);
        // One where the name leads to something else, which stays.
        let busy = done(&place.sign_in("busy", Some(&first)));
        assert!(busy.host.starts_with("veron-") && busy.host.ends_with(".busy.example"));
        let routes = ["route dns id-busy veron", "route dns id-busy veron-N"];
        assert_eq!(
            place.asked(),
            [create, routes[0], routes[1], "delete -f id-fox"]
        );
    }
    #[test]
    fn a_sign_in_can_be_given_up() {
        let place = Place::new("nobody");
        let sign_in = place.sign_in("nobody", None);
        assert!(matches!(next(&sign_in), Told::Page(_)));
        drop(sign_in);
        // All of it is gone long before it would have ended by itself.
        let (new, start) = (place.0.join("data/new"), Instant::now());
        while new.exists() {
            assert!(start.elapsed() < Duration::from_secs(10));
            std::thread::sleep(Duration::from_millis(20))
        }
        assert!(place.asked().is_empty() && !kept(&place.0.join("data")).exists())
    }
    #[test]
    fn a_name_is_found_in_every_answer() {
        for said in [
            "ERR Configuration file /dev/null was empty\nx INF Added CNAME a.b-c.de which will route to this tunnel tunnelID=1",
            "x INF a.b-c.de is already configured to route to your tunnel tunnelID=1",
        ] {
            assert_eq!(named(said).as_deref(), Some("a.b-c.de"))
        }
        assert_eq!(named("x INF something else.entirely"), None);
        assert_eq!(zone("nonsense"), None)
    }
}
