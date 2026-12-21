use crate::registry::Matrix;
use anyhow::{Context, Result, ensure};
use openvr_sys::*;
use std::ffi::{CString, c_char};

pub mod headset;
pub mod passthrough;
pub mod scene;
#[cfg(test)]
pub mod stand_in;
/// What SteamVR knows veron as: `APP_KEY` in scripts/steam-install.py.
const APP: &std::ffi::CStr = c"pxl.veron";
/// Where SteamVR's client looks for which app of its library a process is.
/// SteamVR sets it for what it starts itself. The apps in veron are none of
/// it, so it is kept from them.
pub const NAME: &str = "STEAMVR_APPKEY";
/// Say which app this process is. SteamVR did not start it, and refuses
/// anybody else while it waits for the app that was chosen in its library.
///
/// # Safety
/// Only while no other thread runs: it changes the environment.
pub unsafe fn name() {
    unsafe { std::env::set_var(NAME, APP.to_str().unwrap()) }
}
/// The way into SteamVR: OpenVR's client library, whose place a stand-in
/// takes in tests. The function tables it hands out are good only until
/// `shutdown`, so they live and die with a `Session`.
#[derive(Clone, Copy)]
pub struct Library {
    pub init: unsafe extern "C" fn(*mut EVRInitError, EVRApplicationType) -> isize,
    pub interface: unsafe extern "C" fn(*const c_char, *mut EVRInitError) -> isize,
    pub shutdown: unsafe extern "C" fn(),
    /// The process that is SteamVR's server now. Connecting while there is
    /// none can start SteamVR, which is never veron's to do.
    pub server: fn() -> Option<u32>,
}
impl Library {
    pub const STEAMVR: Self = Self {
        init: VR_InitInternal,
        interface: VR_GetGenericInterface,
        shutdown: VR_ShutdownInternal,
        server,
    };
    // Each version string must match T in the same openvr_sys bindings.
    unsafe fn table<T>(self, version: &[u8]) -> Result<&'static T> {
        let name = [b"FnTable:".as_slice(), version].concat();
        let mut error = 0;
        let p = unsafe { (self.interface)(name.as_ptr().cast(), &mut error) };
        ensure!(
            p != 0 && error == 0,
            "SteamVR interface {} unavailable ({error})",
            String::from_utf8_lossy(version)
        );
        Ok(unsafe { &*(p as *const T) })
    }
}
fn server() -> Option<u32> {
    std::fs::read_dir("/proc").ok()?.flatten().find_map(|e| {
        let pid = e.file_name().to_str()?.parse().ok()?;
        let name = std::fs::read(e.path().join("comm")).ok()?;
        (name == b"vrserver\n").then_some(pid)
    })
}
/// Why veron is not in the headset.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Refusal {
    /// SteamVR is not running, or is on its way out.
    Absent,
    /// A game has the scene.
    Occupied,
    /// SteamVR cannot take anyone in now, as with no headset connected.
    Later(String),
    /// It never will as things are.
    Never(String),
}
impl std::fmt::Display for Refusal {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Absent => f.write_str("SteamVR is not running"),
            Self::Occupied => f.write_str("a VR game is running"),
            Self::Later(why) | Self::Never(why) => f.write_str(why),
        }
    }
}
/// What a refused connection means. Whatever SteamVR's reason, it is one
/// that can pass.
#[allow(non_upper_case_globals)]
fn refusal(code: EVRInitError) -> Refusal {
    match code {
        EVRInitError_VRInitError_Init_ShuttingDown
        | EVRInitError_VRInitError_Init_NoServerForBackgroundApp => Refusal::Absent,
        EVRInitError_VRInitError_Driver_WirelessHmdNotConnected => {
            Refusal::Later("the headset is not connected".into())
        }
        _ => Refusal::Later(format!("SteamVR is not ready (error {code})")),
    }
}
/// This process's connection to SteamVR.
pub struct Session {
    library: Library,
    compositor: &'static VR_IVRCompositor_FnTable,
    system: &'static VR_IVRSystem_FnTable,
}
impl Drop for Session {
    fn drop(&mut self) {
        unsafe { (self.library.shutdown)() }
    }
}
/// veron in SteamVR: a scene application, like a game.
pub struct Runtime {
    pub actions: crate::input::Actions,
    pub session: Session,
}
fn extensions(query: impl Fn(*mut c_char, u32) -> u32) -> Result<Vec<CString>> {
    let n = query(std::ptr::null_mut(), 0);
    ensure!(n > 0, "SteamVR Vulkan extension query failed");
    let mut bytes = vec![0u8; n as usize];
    let count = query(bytes.as_mut_ptr().cast(), n);
    ensure!(
        count > 0 && count <= n,
        "SteamVR Vulkan extension list changed"
    );
    Ok(std::ffi::CStr::from_bytes_until_nul(&bytes)?
        .to_str()?
        .split_whitespace()
        .map(CString::new)
        .collect::<Result<_, _>>()?)
}
/// A string SteamVR writes into a caller's buffer.
fn text(fill: impl FnOnce(*mut c_char, u32)) -> String {
    let mut bytes = [0u8; 256];
    fill(bytes.as_mut_ptr().cast(), bytes.len() as u32);
    std::ffi::CStr::from_bytes_until_nul(&bytes)
        .map(|s| s.to_string_lossy().into_owned())
        .unwrap_or_default()
}
/// A connection that ends with the guard.
fn connect(
    library: Library,
    kind: EVRApplicationType,
) -> Result<scopeguard::ScopeGuard<(), impl FnOnce(())>, Refusal> {
    if (library.server)().is_none() {
        return Err(Refusal::Absent);
    }
    let mut error = 0;
    unsafe { (library.init)(&mut error, kind) };
    if error != 0 {
        return Err(refusal(error));
    }
    Ok(scopeguard::guard((), move |_| unsafe {
        (library.shutdown)()
    }))
}
/// Whether no game has the scene or is about to. Looking does not take
/// part in anything: a background application is neither shown nor waited
/// for, and never starts SteamVR.
fn free(library: Library) -> Result<bool, Refusal> {
    let _guard = connect(library, EVRApplicationType_VRApplication_Background)?;
    let state = || -> Result<_> {
        let apps: &VR_IVRApplications_FnTable = unsafe { library.table(IVRApplications_Version)? };
        let state = apps
            .GetSceneApplicationState
            .context("missing GetSceneApplicationState")?;
        Ok(unsafe { state() })
    };
    let state = state().map_err(|e| Refusal::Never(format!("{e:#}")))?;
    Ok(state == EVRSceneApplicationState_None)
}
impl Session {
    fn new(library: Library) -> Result<Self, Refusal> {
        let guard = connect(library, EVRApplicationType_VRApplication_Scene)?;
        let session = || -> Result<_> {
            unsafe {
                Ok(Self {
                    library,
                    compositor: library.table(IVRCompositor_Version)?,
                    system: library.table(IVRSystem_Version)?,
                })
            }
        };
        let session = session().map_err(|e| Refusal::Never(format!("{e:#}")))?;
        scopeguard::ScopeGuard::into_inner(guard);
        session.identify();
        Ok(session)
    }
    /// SteamVR did not start this process, so it is told which entry of its
    /// library it is, which the controller bindings are kept under.
    fn identify(&self) {
        let identify = || -> Result<()> {
            let apps: &VR_IVRApplications_FnTable =
                unsafe { self.library.table(IVRApplications_Version)? };
            let identify = apps
                .IdentifyApplication
                .context("missing IdentifyApplication")?;
            let code = unsafe { identify(std::process::id(), APP.as_ptr().cast_mut()) };
            ensure!(code == 0, "error {code}: run scripts/steam-install.py");
            Ok(())
        };
        if let Err(e) = identify() {
            eprintln!("SteamVR does not know veron: {e:#}")
        }
    }
    pub fn head(&self) -> Option<Matrix> {
        let mut p = TrackedDevicePose_t::default();
        unsafe {
            self.system.GetDeviceToAbsoluteTrackingPose?(
                ETrackingUniverseOrigin_TrackingUniverseStanding,
                0.,
                &mut p,
                1,
            )
        }
        p.bPoseIsValid.then_some(p.mDeviceToAbsoluteTracking.m)
    }
    /// Raw tracking space in the standing one, which moves when SteamVR is
    /// recentered.
    pub fn floor(&self) -> Option<Matrix> {
        Some(unsafe { self.system.GetRawZeroPoseToStandingAbsoluteTrackingPose?() }.m)
    }
    /// SteamVR asked this application to leave: another one wants the
    /// scene, or SteamVR is shutting down, which it also does half a minute
    /// after the headset is gone. Whoever is still connected five seconds
    /// later is killed, so the answer is to end the session at once.
    pub fn told_to_quit(&self) -> bool {
        let Some(poll) = self.system.PollNextEvent else {
            return false;
        };
        let mut quit = false;
        unsafe {
            let mut event: VREvent_t = std::mem::zeroed();
            while poll(&mut event, size_of::<VREvent_t>() as u32) {
                quit |= { event.eventType } == EVREventType_VREvent_Quit
            }
            if quit && let Some(acknowledge) = self.system.AcknowledgeQuit_Exiting {
                acknowledge()
            }
        }
        quit
    }
    pub fn instance_extensions(&self) -> Result<Vec<CString>> {
        let f = self
            .compositor
            .GetVulkanInstanceExtensionsRequired
            .context("missing Vulkan support")?;
        extensions(|p, n| unsafe { f(p, n) })
    }
    pub fn device_extensions(&self, gpu: u64) -> Result<Vec<CString>> {
        let f = self
            .compositor
            .GetVulkanDeviceExtensionsRequired
            .context("missing Vulkan support")?;
        extensions(|p, n| unsafe { f(gpu as *mut _, p, n) })
    }
    pub fn gpu(&self, instance: u64) -> Result<u64> {
        let mut gpu = 0;
        unsafe {
            self.system
                .GetOutputDevice
                .context("missing GetOutputDevice")?(
                &mut gpu,
                ETextureType_TextureType_Vulkan,
                instance as *mut _,
            )
        };
        ensure!(gpu != 0, "SteamVR returned no Vulkan output device");
        Ok(gpu)
    }
}
impl Runtime {
    pub fn new(library: Library) -> Result<Self, Refusal> {
        let session = Session::new(library)?;
        let actions = unsafe { library.table(IVRInput_Version) }
            .and_then(crate::input::Actions::new)
            .map_err(|e| Refusal::Later(format!("{e:#}")))?;
        Ok(Self { actions, session })
    }
}
