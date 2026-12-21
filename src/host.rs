//! Apps running on the host desktop, outside veron. Single-instance apps
//! (Discord, Electron and Chromium apps) answer a second launch by poking
//! the copy already running, so the shell has to find that copy and, when
//! the user asks, quit it cleanly before launching the app here.
use std::{
    collections::BTreeMap,
    path::Path,
    time::{Duration, Instant},
};

/// veron's Wayland sockets are named this, then a number. A process whose
/// WAYLAND_DISPLAY is one of them was started inside a veron.
pub const SOCKET: &str = "veron";

/// What the process table says about one process.
#[derive(Clone, Debug)]
pub struct Proc {
    pub pid: u32,
    pub parent: u32,
    /// Start time in clock ticks since boot. With the PID it names the
    /// process, so a reused PID is never mistaken for it.
    pub start: u64,
    /// Basenames of its executable and of its argv[0], lowercased.
    names: Vec<String>,
}
/// A running process, named so a reused PID cannot stand in for it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Instance {
    pub pid: u32,
    pub start: u64,
}
/// An app found running outside veron.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Elsewhere {
    /// Its main processes: the matching processes whose parent is not
    /// one. Helpers (renderers, crash handlers, zygotes) are their children.
    pub main: Vec<Instance>,
    /// veron itself runs inside it, so quitting it would end veron too.
    pub hosts_us: bool,
}
fn stat(pid: u32) -> Option<(char, u32, u64)> {
    let text = std::fs::read_to_string(format!("/proc/{pid}/stat")).ok()?;
    // The command name is in parentheses and may hold spaces or parentheses.
    let rest = &text[text.rfind(')')? + 2..];
    let fields: Vec<_> = rest.split(' ').collect();
    let state = fields.first()?.chars().next()?;
    // After the name: state, ppid, ..., starttime is field 22 overall.
    Some((
        state,
        fields.get(1)?.parse().ok()?,
        fields.get(19)?.parse().ok()?,
    ))
}
fn basename(path: &str) -> String {
    let name = path.rsplit('/').next().unwrap_or(path);
    // A replaced executable reads as "path (deleted)".
    name.trim_end_matches(" (deleted)").to_lowercase()
}
/// Every process of this user that can be read.
pub fn table() -> Vec<Proc> {
    let uid = unsafe { libc::getuid() };
    let Ok(dir) = std::fs::read_dir("/proc") else {
        return vec![];
    };
    dir.filter_map(|entry| {
        let entry = entry.ok()?;
        let pid: u32 = entry.file_name().to_str()?.parse().ok()?;
        use std::os::unix::fs::MetadataExt;
        if entry.metadata().ok()?.uid() != uid {
            return None;
        }
        let (state, parent, start) = stat(pid)?;
        if state == 'Z' {
            return None;
        }
        let mut names = vec![];
        if let Ok(exe) = std::fs::read_link(entry.path().join("exe")) {
            names.push(basename(&exe.to_string_lossy()))
        }
        let cmdline = std::fs::read(entry.path().join("cmdline")).unwrap_or_default();
        if let Some(argv0) = cmdline.split(|b| *b == 0).next().filter(|a| !a.is_empty()) {
            names.push(basename(&String::from_utf8_lossy(argv0)))
        }
        names.dedup();
        Some(Proc {
            pid,
            parent,
            start,
            names,
        })
    })
    .collect()
}
/// The names an app's processes go by, from its `.desktop` entry: the
/// executable (and what it links to), the window class and the entry's ID.
pub fn names(id: &str, exec: &str, wm_class: &str) -> Vec<String> {
    let mut out = vec![];
    let stem = id.strip_suffix(".desktop").unwrap_or(id);
    for v in [stem, wm_class] {
        out.push(v.to_lowercase());
        // Reverse-DNS IDs and classes end in the app's own name.
        if let Some(last) = v.rsplit('.').next() {
            out.push(last.to_lowercase())
        }
    }
    if !exec.is_empty() {
        out.push(basename(exec));
        let path = if exec.contains('/') {
            Some(Path::new(exec).to_path_buf())
        } else {
            std::env::var_os("PATH").and_then(|paths| {
                std::env::split_paths(&paths)
                    .map(|dir| dir.join(exec))
                    .find(|p| p.exists())
            })
        };
        // A launcher symlink names the real binary.
        if let Some(real) = path.and_then(|p| p.canonicalize().ok()) {
            out.push(basename(&real.to_string_lossy()))
        }
    }
    // Very short names would match unrelated tools.
    out.retain(|v| v.len() >= 3);
    out.sort();
    out.dedup();
    out
}
/// Whether a process name is one of the app's: the same, or the same
/// followed by a suffix such as "discord-phoenix".
fn matches(name: &str, names: &[String]) -> bool {
    names.iter().any(|n| {
        name == n
            || name
                .strip_prefix(n.as_str())
                .is_some_and(|rest| rest.starts_with(['-', '_']))
    })
}
/// Whether the process was started inside a veron, by its environment.
fn nested(pid: u32) -> bool {
    let environ = std::fs::read(format!("/proc/{pid}/environ")).unwrap_or_default();
    environ.split(|b| *b == 0).any(|var| {
        var.strip_prefix(b"WAYLAND_DISPLAY=")
            .is_some_and(|v| v.starts_with(SOCKET.as_bytes()))
    })
}
/// Find the app among `procs`, outside the veron whose process is `me`.
/// A process is inside when it descends from `me` or names a veron
/// display, which also covers apps that detached from their launcher.
pub fn find(procs: &[Proc], names: &[String], me: u32) -> Option<Elsewhere> {
    let by_pid: BTreeMap<u32, &Proc> = procs.iter().map(|p| (p.pid, p)).collect();
    // A process and its ancestors, as far as the table knows them.
    let lineage = |mut pid: u32| {
        let by_pid = &by_pid;
        std::iter::from_fn(move || {
            let p = by_pid.get(&pid)?;
            pid = p.parent;
            Some(p.pid)
        })
        .take(4096)
    };
    let ours: Vec<u32> = lineage(me).collect();
    let found: Vec<&Proc> = procs
        .iter()
        .filter(|p| p.names.iter().any(|n| matches(n, names)))
        .filter(|p| p.pid != me && !lineage(p.pid).any(|a| a == me) && !nested(p.pid))
        .collect();
    let main: Vec<Instance> = found
        .iter()
        .filter(|p| found.iter().all(|q| q.pid != p.parent))
        .map(|p| Instance {
            pid: p.pid,
            start: p.start,
        })
        .collect();
    let hosts_us = found.iter().any(|p| ours.contains(&p.pid));
    (!main.is_empty()).then_some(Elsewhere { main, hosts_us })
}
fn alive(i: Instance) -> bool {
    stat(i.pid).is_some_and(|(state, _, start)| start == i.start && state != 'Z')
}
/// Ask each main process to quit with SIGTERM, as the desktop's own
/// session would, and wait up to `patience` for all of them to exit.
/// Nothing is ever killed: returns the ones still running.
pub fn quit(main: &[Instance], patience: Duration) -> Vec<Instance> {
    for &i in main {
        if alive(i) {
            // SAFETY: plain syscall on a PID we just confirmed by start time.
            unsafe { libc::kill(i.pid as i32, libc::SIGTERM) };
        }
    }
    let deadline = Instant::now() + patience;
    loop {
        let left: Vec<_> = main.iter().copied().filter(|&i| alive(i)).collect();
        if left.is_empty() || Instant::now() >= deadline {
            return left;
        }
        std::thread::sleep(Duration::from_millis(50))
    }
}
#[cfg(test)]
pub mod tests {
    use super::*;
    use std::process::{Child, Command};
    /// A desktop the stand-ins run on, whatever display the tests run in.
    pub const DESKTOP: (&str, &str) = ("WAYLAND_DISPLAY", "wayland-0");
    /// A stand-in app: `sleep` running under a name no real app has.
    fn stand_in(name: &str, script: &str, env: &[(&str, &str)]) -> Child {
        let mut cmd = Command::new("sh");
        cmd.arg("-c")
            .arg(format!("{script}exec -a {name} sleep 30"))
            .env(DESKTOP.0, DESKTOP.1);
        for (k, v) in env {
            cmd.env(k, v);
        }
        cmd.spawn().unwrap()
    }
    fn settle(pid: u32, name: &str) {
        // Wait for the shell to exec into the stand-in.
        let deadline = Instant::now() + Duration::from_secs(5);
        while !table()
            .iter()
            .any(|p| p.pid == pid && p.names.contains(&name.to_string()))
        {
            assert!(Instant::now() < deadline, "{name} never started");
            std::thread::sleep(Duration::from_millis(10))
        }
    }
    #[test]
    fn names_come_from_the_entry() {
        let n = names(
            "com.t3tools.T3Code.desktop",
            "t3code-nightly",
            "com.t3tools.T3Code",
        );
        assert!(n.contains(&"t3code".into()) && n.contains(&"t3code-nightly".into()));
        assert!(!n.contains(&"com".into()));
        let discord = names("discord.desktop", "/usr/bin/discord", "discord");
        assert!(matches("discord-phoenix", &discord));
        assert!(matches("discord", &discord));
        assert!(!matches("discordant", &discord));
        assert!(!matches(
            "sonic the drug addict (discord user app)",
            &discord
        ));
    }
    #[test]
    fn finds_main_processes_outside_and_quits_them() {
        let tag = format!("veron-standin-{}", std::process::id());
        let names = vec![tag.clone()];
        // `me` stands for a veron the stand-ins are not part of.
        let mut veron = Command::new("sleep").arg("30").spawn().unwrap();
        let me = veron.id();
        let mut outside = stand_in(&tag, "", &[]);
        let mut nested = stand_in(&tag, "", &[("WAYLAND_DISPLAY", "veron-7")]);
        let mut stubborn = stand_in(&format!("{tag}-stubborn"), "trap '' TERM; ", &[]);
        settle(outside.id(), &tag);
        settle(nested.id(), &tag);
        settle(stubborn.id(), &format!("{tag}-stubborn"));
        let found = find(&table(), &names, me).expect("found");
        let pids: Vec<_> = found.main.iter().map(|i| i.pid).collect();
        // The nested one runs inside a veron; the stubborn one is a match
        // by its suffix but not a child of another match, so it is a main.
        assert!(pids.contains(&outside.id()) && pids.contains(&stubborn.id()));
        assert!(!pids.contains(&nested.id()));
        assert!(!found.hosts_us);
        // Seen from inside: the test process descends from none of them,
        // but every one of them descends from it.
        assert_eq!(find(&table(), &names, std::process::id()), None);
        // One quits on SIGTERM, the other refuses and is left running.
        let left = quit(&found.main, Duration::from_millis(600));
        assert_eq!(
            left.iter().map(|i| i.pid).collect::<Vec<_>>(),
            [stubborn.id()]
        );
        assert!(outside.try_wait().unwrap().is_some());
        for child in [&mut nested, &mut stubborn, &mut veron] {
            child.kill().unwrap();
            child.wait().unwrap();
        }
        outside.wait().unwrap();
    }
    #[test]
    fn never_offers_to_quit_what_veron_runs_in() {
        let tag = format!("veron-host-{}", std::process::id());
        // A stand-in "app" whose child plays veron.
        let mut host = Command::new("sh")
            .arg("-c")
            .arg(format!("exec -a {tag} sh -c 'sleep 30 & wait'"))
            .env(DESKTOP.0, DESKTOP.1)
            .spawn()
            .unwrap();
        settle(host.id(), &tag);
        let deadline = Instant::now() + Duration::from_secs(5);
        let me = loop {
            if let Some(p) = table().into_iter().find(|p| p.parent == host.id()) {
                break p.pid;
            }
            assert!(Instant::now() < deadline);
            std::thread::sleep(Duration::from_millis(10))
        };
        let found = find(&table(), &[tag], me).expect("found");
        assert!(found.hosts_us);
        unsafe { libc::kill(me as i32, libc::SIGKILL) };
        host.kill().unwrap();
        host.wait().unwrap();
    }
}
