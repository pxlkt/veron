//! The virtual pad as a Linux uinput device. It has the identity and the
//! input layout of the kernel's `xpad` driver for a wired Xbox 360 pad, so
//! games, SDL, Steam Input and Proton all take it for an XInput pad, and it
//! accepts rumble the way that driver does.
use super::{
    Pad, Xbox,
    rumble::{Effect, Rumble},
};
use anyhow::{Context, Result, bail};
use std::{
    ffi::CString,
    fs::{File, OpenOptions},
    io::{ErrorKind, Read, Write},
    os::{fd::AsRawFd, unix::fs::OpenOptionsExt},
    time::Duration,
};

pub const NAME: &str = "Microsoft X-Box 360 pad";
pub const VENDOR: u16 = 0x045e;
pub const PRODUCT: u16 = 0x028e;
const VERSION: u16 = 0x0114;
const BUS_USB: u16 = 0x03;
/// Set as the device's physical path, so it can be told from a real pad.
pub const PHYS: &str = "veron/gamepad";
const EFFECTS: u32 = 16;

// linux/input-event-codes.h
const EV_SYN: u16 = 0x00;
const EV_KEY: u16 = 0x01;
const EV_ABS: u16 = 0x03;
const EV_FF: u16 = 0x15;
const EV_UINPUT: u16 = 0x0101;
const SYN_REPORT: u16 = 0;
const UI_FF_UPLOAD: u16 = 1;
const UI_FF_ERASE: u16 = 2;
const FF_RUMBLE: u16 = 0x50;
const ABS_X: u16 = 0x00;
const ABS_Y: u16 = 0x01;
const ABS_Z: u16 = 0x02;
const ABS_RX: u16 = 0x03;
const ABS_RY: u16 = 0x04;
const ABS_RZ: u16 = 0x05;
const ABS_HAT0X: u16 = 0x10;
const ABS_HAT0Y: u16 = 0x11;
/// The guide button exists on the pad but nothing presses it.
const BTN_MODE: u16 = 0x13c;
const STICK: i32 = 32767;
const TRIGGER: i32 = 255;

/// How a pad input is reported.
enum Report {
    Key(u16),
    Trigger(u16),
    /// Horizontal and vertical axes, with down positive as evdev has it.
    Axes(u16, u16, i32),
}
fn report(x: Xbox) -> Report {
    match x {
        Xbox::A => Report::Key(0x130),
        Xbox::B => Report::Key(0x131),
        Xbox::X => Report::Key(0x133),
        Xbox::Y => Report::Key(0x134),
        Xbox::LB => Report::Key(0x136),
        Xbox::RB => Report::Key(0x137),
        Xbox::View => Report::Key(0x13a),
        Xbox::Menu => Report::Key(0x13b),
        Xbox::L3 => Report::Key(0x13d),
        Xbox::R3 => Report::Key(0x13e),
        Xbox::LT => Report::Trigger(ABS_Z),
        Xbox::RT => Report::Trigger(ABS_RZ),
        Xbox::LeftStick => Report::Axes(ABS_X, ABS_Y, STICK),
        Xbox::RightStick => Report::Axes(ABS_RX, ABS_RY, STICK),
        Xbox::DPad => Report::Axes(ABS_HAT0X, ABS_HAT0Y, 1),
    }
}
/// The pad as `(type, code, value)` input events, in a fixed order.
fn events(pad: &Pad) -> Vec<(u16, u16, i32)> {
    let mut out = vec![];
    for x in Xbox::ALL {
        let [h, v] = pad.get(x);
        let scale = |value: f32, max: i32| (value.clamp(-1., 1.) * max as f32).round() as i32;
        match report(x) {
            Report::Key(code) => out.push((EV_KEY, code, i32::from(pad.pressed(x)))),
            Report::Trigger(code) => out.push((EV_ABS, code, scale(h.max(0.), TRIGGER))),
            Report::Axes(across, down, max) => {
                out.push((EV_ABS, across, scale(h, max)));
                out.push((EV_ABS, down, scale(-v, max)))
            }
        }
    }
    out
}

// linux/uinput.h and linux/input.h
#[repr(C)]
struct InputId {
    bustype: u16,
    vendor: u16,
    product: u16,
    version: u16,
}
#[repr(C)]
struct Setup {
    id: InputId,
    name: [u8; 80],
    ff_effects_max: u32,
}
#[repr(C)]
#[derive(Default)]
struct AbsInfo {
    value: i32,
    minimum: i32,
    maximum: i32,
    fuzz: i32,
    flat: i32,
    resolution: i32,
}
#[repr(C)]
struct AbsSetup {
    code: u16,
    info: AbsInfo,
}
#[repr(C)]
struct InputEvent {
    time: libc::timeval,
    kind: u16,
    code: u16,
    value: i32,
}
/// `struct ff_effect`. Its union is 32 bytes, aligned for the pointer in
/// `ff_periodic_effect`; a rumble effect is its first two words.
#[repr(C)]
#[derive(Clone, Copy)]
pub(crate) struct FfEffect {
    pub kind: u16,
    pub id: i16,
    direction: u16,
    trigger: [u16; 2],
    pub length: u16,
    pub delay: u16,
    pub magnitudes: FfUnion,
}
#[repr(C, align(8))]
#[derive(Clone, Copy)]
pub(crate) struct FfUnion(pub [u16; 16]);
#[repr(C)]
struct FfUpload {
    request_id: u32,
    retval: i32,
    effect: FfEffect,
    old: FfEffect,
}
#[repr(C)]
struct FfErase {
    request_id: u32,
    retval: i32,
    effect_id: u32,
}
const _: () = {
    assert!(size_of::<Setup>() == 92);
    assert!(size_of::<AbsSetup>() == 28);
    assert!(size_of::<InputEvent>() == 24);
    assert!(size_of::<FfEffect>() == 48);
    assert!(size_of::<FfUpload>() == 104);
    assert!(size_of::<FfErase>() == 12);
};
/// `_IOC` from asm-generic/ioctl.h.
pub(crate) const fn ioc(dir: u64, kind: u8, nr: u8, size: usize) -> u64 {
    dir << 30 | (size as u64) << 16 | (kind as u64) << 8 | nr as u64
}
const fn ui(dir: u64, nr: u8, size: usize) -> u64 {
    ioc(dir, b'U', nr, size)
}
const NONE: u64 = 0;
pub(crate) const WRITE: u64 = 1;
const READ: u64 = 2;
const UI_DEV_CREATE: u64 = ui(NONE, 1, 0);
const UI_DEV_DESTROY: u64 = ui(NONE, 2, 0);
const UI_DEV_SETUP: u64 = ui(WRITE, 3, size_of::<Setup>());
const UI_ABS_SETUP: u64 = ui(WRITE, 4, size_of::<AbsSetup>());
const UI_SET_EVBIT: u64 = ui(WRITE, 100, 4);
const UI_SET_KEYBIT: u64 = ui(WRITE, 101, 4);
const UI_SET_ABSBIT: u64 = ui(WRITE, 103, 4);
const UI_SET_FFBIT: u64 = ui(WRITE, 107, 4);
const UI_SET_PHYS: u64 = ui(WRITE, 108, size_of::<*const u8>());
const UI_BEGIN_FF_UPLOAD: u64 = ui(READ | WRITE, 200, size_of::<FfUpload>());
const UI_END_FF_UPLOAD: u64 = ui(WRITE, 201, size_of::<FfUpload>());
const UI_BEGIN_FF_ERASE: u64 = ui(READ | WRITE, 202, size_of::<FfErase>());
const UI_END_FF_ERASE: u64 = ui(WRITE, 203, size_of::<FfErase>());
const fn ui_get_sysname(len: usize) -> u64 {
    ui(READ, 44, len)
}

pub struct Device {
    file: File,
    /// What the game last saw, to send only changes.
    sent: Vec<(u16, u16, i32)>,
    rumble: Rumble,
}
impl Device {
    pub fn new() -> Result<Self> {
        let file = OpenOptions::new()
            .read(true)
            .write(true)
            .custom_flags(libc::O_NONBLOCK)
            .open("/dev/uinput")
            .context("open /dev/uinput")?;
        let device = Self {
            file,
            sent: vec![],
            rumble: Rumble::default(),
        };
        let set = |request, value: u16| device.ioctl(request, value as libc::c_ulong as _);
        for kind in [EV_KEY, EV_ABS, EV_FF] {
            set(UI_SET_EVBIT, kind)?
        }
        set(UI_SET_FFBIT, FF_RUMBLE)?;
        set(UI_SET_KEYBIT, BTN_MODE)?;
        for x in Xbox::ALL {
            let axis = |code: u16, minimum: i32, maximum: i32| -> Result<()> {
                set(UI_SET_ABSBIT, code)?;
                let (fuzz, flat) = if maximum == STICK { (16, 128) } else { (0, 0) };
                let setup = AbsSetup {
                    code,
                    info: AbsInfo {
                        minimum,
                        maximum,
                        fuzz,
                        flat,
                        ..Default::default()
                    },
                };
                device.ioctl(UI_ABS_SETUP, &setup as *const _ as _)
            };
            match report(x) {
                Report::Key(code) => set(UI_SET_KEYBIT, code)?,
                Report::Trigger(code) => axis(code, 0, TRIGGER)?,
                Report::Axes(a, b, max) => {
                    axis(a, -max - (max == STICK) as i32, max)?;
                    axis(b, -max - (max == STICK) as i32, max)?
                }
            }
        }
        let phys = CString::new(PHYS)?;
        device.ioctl(UI_SET_PHYS, phys.as_ptr() as _)?;
        let mut setup = Setup {
            id: InputId {
                bustype: BUS_USB,
                vendor: VENDOR,
                product: PRODUCT,
                version: VERSION,
            },
            name: [0; 80],
            ff_effects_max: EFFECTS,
        };
        setup.name[..NAME.len()].copy_from_slice(NAME.as_bytes());
        device.ioctl(UI_DEV_SETUP, &setup as *const _ as _)?;
        device.ioctl(UI_DEV_CREATE, 0)?;
        match device.sysname() {
            Ok(name) => eprintln!("game mode: virtual Xbox pad is {name}"),
            Err(e) => eprintln!("game mode: {e:#}"),
        }
        Ok(device)
    }
    fn ioctl(&self, request: u64, arg: libc::c_ulong) -> Result<()> {
        // SAFETY: every request here takes an integer or a pointer to a
        // live value of the size encoded in the request.
        if unsafe { libc::ioctl(self.file.as_raw_fd(), request, arg) } < 0 {
            bail!(
                "uinput ioctl {request:#x}: {}",
                std::io::Error::last_os_error()
            )
        }
        Ok(())
    }
    /// The kernel's name for the device, like `input42`.
    pub fn sysname(&self) -> Result<String> {
        let mut name = [0u8; 64];
        self.ioctl(ui_get_sysname(name.len()), name.as_mut_ptr() as _)?;
        let end = name.iter().position(|&b| b == 0).unwrap_or(name.len());
        Ok(String::from_utf8_lossy(&name[..end]).into_owned())
    }
    fn write(&mut self, events: &[(u16, u16, i32)]) -> Result<()> {
        let mut bytes = vec![];
        for &(kind, code, value) in events.iter().chain([&(EV_SYN, SYN_REPORT, 0)]) {
            let event = InputEvent {
                time: libc::timeval {
                    tv_sec: 0,
                    tv_usec: 0,
                },
                kind,
                code,
                value,
            };
            // SAFETY: a plain C struct with no padding.
            bytes.extend_from_slice(unsafe {
                std::slice::from_raw_parts(&event as *const _ as *const u8, size_of::<InputEvent>())
            })
        }
        self.file.write_all(&bytes).context("uinput write")
    }
    fn upload(&mut self, request_id: u32) -> Result<()> {
        // SAFETY: all-zero is a valid `uinput_ff_upload`.
        let mut upload: FfUpload = unsafe { std::mem::zeroed() };
        upload.request_id = request_id;
        self.ioctl(UI_BEGIN_FF_UPLOAD, &mut upload as *mut _ as _)?;
        let e = upload.effect;
        upload.retval = if e.kind == FF_RUMBLE {
            let [strong, weak] = [e.magnitudes.0[0], e.magnitudes.0[1]];
            self.rumble.upload(
                e.id,
                Effect {
                    strong,
                    weak,
                    length: e.length,
                    delay: e.delay,
                },
            );
            0
        } else {
            -libc::EINVAL
        };
        self.ioctl(UI_END_FF_UPLOAD, &upload as *const _ as _)
    }
    fn erase(&mut self, request_id: u32) -> Result<()> {
        let mut erase = FfErase {
            request_id,
            retval: 0,
            effect_id: 0,
        };
        self.ioctl(UI_BEGIN_FF_ERASE, &mut erase as *mut _ as _)?;
        self.rumble.erase(erase.effect_id as i16);
        self.ioctl(UI_END_FF_ERASE, &erase as *const _ as _)
    }
}
impl super::Device for Device {
    fn send(&mut self, pad: &Pad) -> Result<()> {
        let now = events(pad);
        let changed: Vec<_> = if self.sent.len() == now.len() {
            now.iter()
                .zip(&self.sent)
                .filter(|(a, b)| a != b)
                .map(|(a, _)| *a)
                .collect()
        } else {
            now.clone()
        };
        if !changed.is_empty() {
            self.write(&changed)?;
            self.sent = now
        }
        Ok(())
    }
    fn rumble(&mut self, now: f32) -> Result<[f32; 2]> {
        let mut buf = [0u8; size_of::<InputEvent>()];
        loop {
            match self.file.read(&mut buf) {
                Ok(n) if n == buf.len() => {}
                Ok(_) => break,
                Err(e) if e.kind() == ErrorKind::WouldBlock => break,
                Err(e) => return Err(e).context("uinput read"),
            }
            // SAFETY: the kernel wrote a whole `input_event`.
            let event: InputEvent = unsafe { std::ptr::read_unaligned(buf.as_ptr().cast()) };
            match (event.kind, event.code) {
                (EV_UINPUT, UI_FF_UPLOAD) => self.upload(event.value as u32)?,
                (EV_UINPUT, UI_FF_ERASE) => self.erase(event.value as u32)?,
                (EV_FF, id) if u32::from(id) < EFFECTS => {
                    self.rumble.play(id as i16, event.value, now)
                }
                _ => {}
            }
        }
        Ok(self.rumble.motors(now))
    }
    fn wait(&mut self, longest: Duration) -> Result<()> {
        let mut asked = libc::pollfd {
            fd: self.file.as_raw_fd(),
            events: libc::POLLIN,
            revents: 0,
        };
        // SAFETY: one live `pollfd`.
        if unsafe { libc::poll(&mut asked, 1, longest.as_millis() as i32) } < 0 {
            let e = std::io::Error::last_os_error();
            if e.kind() != ErrorKind::Interrupted {
                return Err(e).context("uinput poll");
            }
        }
        Ok(())
    }
}
impl Drop for Device {
    fn drop(&mut self) {
        if let Err(e) = self.ioctl(UI_DEV_DESTROY, 0) {
            eprintln!("game mode: {e:#}")
        }
    }
}
#[cfg(test)]
mod tests {
    use super::{super::Device as _, *};
    use crate::gamepad::{Controls, Layer, Quest, map};
    use std::time::Instant;
    #[test]
    fn the_pad_reports_like_xpad() {
        let mut c = Controls::default();
        c.set(Quest::LeftStick, [1., 1.]);
        c.set(Quest::RightTrigger, [0.5, 0.]);
        c.set(Quest::A, [1., 0.]);
        let base = events(&map(Layer::Base, &c));
        let has = |e| base.contains(&e);
        // Up on the stick is negative on the axis.
        assert!(has((EV_ABS, ABS_X, STICK)) && has((EV_ABS, ABS_Y, -STICK)));
        assert!(has((EV_ABS, ABS_RZ, 128)) && has((EV_ABS, ABS_Z, 0)));
        assert!(has((EV_KEY, 0x130, 1)) && has((EV_KEY, 0x131, 0)));
        c.set(Quest::LeftStick, [-0.9, -0.9]);
        let alternate = events(&map(Layer::Alternate, &c));
        assert!(alternate.contains(&(EV_ABS, ABS_HAT0X, -1)));
        // Down on the D-pad is positive, as on the sticks.
        assert!(alternate.contains(&(EV_ABS, ABS_HAT0Y, 1)));
    }
    /// The device as the rest of the system sees it, from
    /// `/proc/bus/input/devices`, if it is listed.
    fn listing(sysname: &str) -> Option<String> {
        let all = std::fs::read_to_string("/proc/bus/input/devices").ok()?;
        all.split("\n\n")
            .find(|block| block.contains(&format!("Sysfs=/devices/virtual/input/{sysname}\n")))
            .map(str::to_owned)
    }
    #[test]
    #[ignore = "creates a uinput device"]
    fn a_real_pad_appears_rumbles_and_goes() -> Result<()> {
        let mut pad = Device::new()?;
        let sysname = pad.sysname()?;
        let listed = listing(&sysname).context("not listed")?;
        assert!(listed.contains("Vendor=045e Product=028e"), "{listed}");
        assert!(listed.contains(&format!("Name=\"{NAME}\"")), "{listed}");
        assert!(listed.contains(&format!("Phys={PHYS}")), "{listed}");
        assert!(listed.contains("js"), "not a joystick: {listed}");
        println!("{listed}");
        let event = std::fs::read_dir(format!("/sys/class/input/{sysname}"))?
            .filter_map(|e| e.ok()?.file_name().into_string().ok())
            .find(|n| n.starts_with("event"))
            .context("no event node")?;
        // udev creates the node and grants access a moment later.
        let path = format!("/dev/input/{event}");
        let start = Instant::now();
        let mut game = loop {
            match OpenOptions::new().read(true).write(true).open(&path) {
                Ok(f) => break f,
                Err(_) if start.elapsed() < Duration::from_secs(3) => {
                    std::thread::sleep(Duration::from_millis(50))
                }
                Err(e) => return Err(e).context(path),
            }
        };
        pad.send(&Pad::default())?;
        // The game uploads a rumble effect, which waits for the pad to
        // take it, and plays it.
        let fd = game.as_raw_fd();
        let upload = std::thread::spawn(move || {
            // SAFETY: all-zero is a valid `ff_effect`.
            let mut effect: FfEffect = unsafe { std::mem::zeroed() };
            effect.kind = FF_RUMBLE;
            effect.id = -1;
            effect.length = 1000;
            effect.magnitudes.0[0] = 0xc000;
            effect.magnitudes.0[1] = 0x4000;
            let eviocsff = ioc(WRITE, b'E', 0x80, size_of::<FfEffect>());
            // SAFETY: EVIOCSFF takes a pointer to a `struct ff_effect`.
            let ok = unsafe { libc::ioctl(fd, eviocsff, &mut effect as *mut FfEffect) } >= 0;
            ok.then_some(effect.id)
                .ok_or_else(std::io::Error::last_os_error)
        });
        let mut now = 0.;
        let serve = |pad: &mut Device, now: f32, done: &dyn Fn() -> bool| -> Result<()> {
            let start = Instant::now();
            while !done() {
                pad.rumble(now)?;
                std::thread::sleep(Duration::from_millis(10));
                assert!(start.elapsed() < Duration::from_secs(3), "not served")
            }
            Ok(())
        };
        serve(&mut pad, now, &|| upload.is_finished())?;
        let id = upload.join().unwrap()?;
        let play = InputEvent {
            time: libc::timeval {
                tv_sec: 0,
                tv_usec: 0,
            },
            kind: EV_FF,
            code: id as u16,
            value: 1,
        };
        // SAFETY: a plain C struct with no padding.
        game.write_all(unsafe {
            std::slice::from_raw_parts(&play as *const _ as *const u8, size_of::<InputEvent>())
        })?;
        std::thread::sleep(Duration::from_millis(20));
        let [left, right] = pad.rumble(now)?;
        assert!(
            (left - 0.75).abs() < 0.01 && (right - 0.25).abs() < 0.01,
            "{left} {right}"
        );
        now += 1.5;
        assert_eq!(pad.rumble(now)?, [0., 0.]);
        // The game letting go erases its effects, which also waits on the pad.
        let close = std::thread::spawn(move || drop(game));
        serve(&mut pad, now, &|| close.is_finished())?;
        drop(pad);
        assert!(listing(&sysname).is_none(), "still listed");
        Ok(())
    }
}
