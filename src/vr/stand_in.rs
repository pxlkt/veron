//! A SteamVR for tests: a server that comes and goes, a headset that is or
//! is not connected, games, and quit events. It notes every use of a
//! function table while nobody is connected, which with the real one reads
//! memory that is gone. There is one per process, so one test uses it.
use super::*;
use ash::vk::Handle;
use std::sync::{
    Mutex, MutexGuard, PoisonError,
    atomic::{AtomicBool, AtomicU32, Ordering::SeqCst},
};

/// What the test decides.
pub struct Steam {
    /// SteamVR's process, while it runs.
    pub server: Option<u32>,
    pub headset: bool,
    pub game: bool,
    /// A quit event waits.
    pub quit: bool,
    /// The compositor takes no pictures.
    pub broken: bool,
    /// Steam Link on the headset can show the cameras in place of a color.
    pub passthrough: bool,
    /// veron's own SteamVR settings.
    pub settings: std::collections::BTreeMap<String, f32>,
    /// The right hand's laser, and whether its trigger is down.
    pub hand: Option<(Matrix, bool)>,
    /// The A button in game mode.
    pub game_a: bool,
}
static STEAM: Mutex<Steam> = Mutex::new(Steam {
    server: None,
    headset: false,
    game: false,
    quit: false,
    broken: false,
    passthrough: false,
    settings: std::collections::BTreeMap::new(),
    hand: None,
    game_a: false,
});
pub fn steam() -> MutexGuard<'static, Steam> {
    STEAM.lock().unwrap_or_else(PoisonError::into_inner)
}
/// What veron did.
#[derive(Debug)]
pub struct Seen {
    /// Attempts to connect while SteamVR was not running, which start it.
    pub started: AtomicU32,
    pub scenes: AtomicU32,
    pub shutdowns: AtomicU32,
    pub connected: AtomicBool,
    pub pictures: AtomicU32,
    /// Uses of a function table while not connected.
    pub stale: AtomicU32,
}
pub static SEEN: Seen = Seen {
    started: AtomicU32::new(0),
    scenes: AtomicU32::new(0),
    shutdowns: AtomicU32::new(0),
    connected: AtomicBool::new(false),
    pictures: AtomicU32::new(0),
    stale: AtomicU32::new(0),
};
pub const LIBRARY: Library = Library {
    init,
    interface,
    shutdown,
    server: || steam().server,
};
/// Every table function begins with this.
fn used() {
    if !SEEN.connected.load(SeqCst) {
        SEEN.stale.fetch_add(1, SeqCst);
    }
}
unsafe extern "C" fn init(error: *mut EVRInitError, kind: EVRApplicationType) -> isize {
    let s = steam();
    let code = if s.server.is_none() {
        SEEN.started.fetch_add(1, SeqCst);
        EVRInitError_VRInitError_Init_ShuttingDown
    } else if kind == EVRApplicationType_VRApplication_Scene && !s.headset {
        EVRInitError_VRInitError_Driver_WirelessHmdNotConnected
    } else {
        assert!(!SEEN.connected.swap(true, SeqCst), "connected twice");
        if kind == EVRApplicationType_VRApplication_Scene {
            SEEN.scenes.fetch_add(1, SeqCst);
        }
        0
    };
    unsafe { *error = code };
    1
}
unsafe extern "C" fn shutdown() {
    assert!(SEEN.connected.swap(false, SeqCst), "shut down twice");
    SEEN.shutdowns.fetch_add(1, SeqCst);
}
unsafe extern "C" fn interface(name: *const c_char, error: *mut EVRInitError) -> isize {
    fn leak<T>(table: T) -> isize {
        std::ptr::from_ref(Box::leak(Box::new(table))) as isize
    }
    used();
    unsafe { *error = 0 };
    let name = unsafe { std::ffi::CStr::from_ptr(name) }.to_bytes_with_nul();
    let version = name.strip_prefix(b"FnTable:").unwrap();
    if version == IVRCompositor_Version {
        leak(VR_IVRCompositor_FnTable {
            WaitGetPoses: Some(wait),
            Submit: Some(submit),
            GetVulkanInstanceExtensionsRequired: Some(instance_extensions),
            GetVulkanDeviceExtensionsRequired: Some(device_extensions),
            ..Default::default()
        })
    } else if version == IVRSystem_Version {
        leak(VR_IVRSystem_FnTable {
            GetOutputDevice: Some(output),
            GetDeviceToAbsoluteTrackingPose: Some(poses),
            PollNextEvent: Some(event),
            GetRecommendedRenderTargetSize: Some(size),
            GetProjectionRaw: Some(projection),
            GetEyeToHeadTransform: Some(eye),
            GetTrackedDeviceClass: Some(class),
            GetFloatTrackedDeviceProperty: Some(float_property),
            GetBoolTrackedDeviceProperty: Some(property),
            ..Default::default()
        })
    } else if version == IVRSettings_Version {
        leak(VR_IVRSettings_FnTable {
            SetInt32: Some(set_int),
            SetFloat: Some(set_float),
            RemoveKeyInSection: Some(remove),
            ..Default::default()
        })
    } else if version == IVRApplications_Version {
        leak(VR_IVRApplications_FnTable {
            GetSceneApplicationState: Some(scene),
            IdentifyApplication: Some(identify),
            ..Default::default()
        })
    } else if version == IVRInput_Version {
        leak(VR_IVRInput_FnTable {
            SetActionManifestPath: Some(manifest),
            GetActionSetHandle: Some(handle),
            GetActionHandle: Some(handle),
            GetInputSourceHandle: Some(handle),
            UpdateActionState: Some(update),
            GetPoseActionDataRelativeToNow: Some(pose_now),
            GetPoseActionDataForNextFrame: Some(pose_next),
            GetAnalogActionData: Some(analog),
            GetDigitalActionData: Some(digital),
            ..Default::default()
        })
    } else {
        leak(VR_IVRRenderModels_FnTable::default())
    }
}
/// Upright, at the middle of the world.
fn head() -> TrackedDevicePose_t {
    let [x, y, z] = crate::geom::CENTER;
    placed([[1., 0., 0., x], [0., 1., 0., y], [0., 0., 1., z]])
}
fn placed(m: Matrix) -> TrackedDevicePose_t {
    TrackedDevicePose_t {
        mDeviceToAbsoluteTracking: HmdMatrix34_t { m },
        bPoseIsValid: true,
        bDeviceIsConnected: true,
        ..Default::default()
    }
}
unsafe extern "C" fn wait(
    poses: *mut TrackedDevicePose_t,
    _: u32,
    _: *mut TrackedDevicePose_t,
    _: u32,
) -> EVRCompositorError {
    used();
    static ZERO: std::sync::OnceLock<std::time::Instant> = std::sync::OnceLock::new();
    let zero = *ZERO.get_or_init(std::time::Instant::now);
    let period = 1. / 90.;
    let beat = (zero.elapsed().as_secs_f64() / period).floor() + 1.;
    let target = zero + std::time::Duration::from_secs_f64(beat * period);
    let margin = std::time::Duration::from_micros(300);
    if let Some(nap) = target.checked_duration_since(std::time::Instant::now() + margin) {
        std::thread::sleep(nap);
    }
    while std::time::Instant::now() < target {
        std::hint::spin_loop();
    }
    unsafe { *poses = head() };
    0
}
unsafe extern "C" fn submit(
    _: EVREye,
    _: *mut Texture_t,
    _: *mut VRTextureBounds_t,
    _: EVRSubmitFlags,
) -> EVRCompositorError {
    used();
    if steam().broken {
        return EVRCompositorError_VRCompositorError_RequestFailed;
    }
    SEEN.pictures.fetch_add(1, SeqCst);
    0
}
fn list(names: &std::ffi::CStr, to: *mut c_char, room: u32) -> u32 {
    used();
    let names = names.to_bytes_with_nul();
    if room as usize >= names.len() {
        unsafe { std::ptr::copy_nonoverlapping(names.as_ptr().cast(), to, names.len()) }
    }
    names.len() as u32
}
// Both lists are what SteamVR on Linux asks for, as of December 2026.
unsafe extern "C" fn instance_extensions(to: *mut c_char, room: u32) -> u32 {
    list(
        c"VK_KHR_external_memory_capabilities VK_KHR_get_physical_device_properties2 \
          VK_KHR_external_fence_capabilities VK_KHR_surface \
          VK_KHR_external_semaphore_capabilities",
        to,
        room,
    )
}
unsafe extern "C" fn device_extensions(
    _: *mut VkPhysicalDevice_T,
    to: *mut c_char,
    room: u32,
) -> u32 {
    list(
        c"VK_KHR_external_memory VK_KHR_external_semaphore VK_KHR_timeline_semaphore \
          VK_KHR_dedicated_allocation VK_KHR_get_memory_requirements2 \
          VK_KHR_external_memory_fd VK_KHR_external_semaphore_fd VK_KHR_image_format_list",
        to,
        room,
    )
}
unsafe extern "C" fn output(to: *mut u64, _: ETextureType, instance: *mut VkInstance_T) {
    used();
    // The same choice of GPU as veron's, made with the instance it gave.
    unsafe {
        let entry = ash::Entry::load().unwrap();
        let instance = ash::vk::Instance::from_raw(instance as u64);
        let instance = ash::Instance::load(entry.static_fn(), instance);
        let devices = instance.enumerate_physical_devices().unwrap();
        let gpu = devices.into_iter().min_by_key(|&p| {
            let kind = instance.get_physical_device_properties(p).device_type;
            kind != ash::vk::PhysicalDeviceType::DISCRETE_GPU
        });
        *to = gpu.unwrap().as_raw()
    }
}
unsafe extern "C" fn poses(
    _: ETrackingUniverseOrigin,
    _: f32,
    to: *mut TrackedDevicePose_t,
    _: u32,
) {
    used();
    unsafe { *to = head() }
}
unsafe extern "C" fn event(to: *mut VREvent_t, _: u32) -> bool {
    used();
    if !std::mem::take(&mut steam().quit) {
        return false;
    }
    unsafe { (*to).eventType = EVREventType_VREvent_Quit as _ };
    true
}
unsafe extern "C" fn size(w: *mut u32, h: *mut u32) {
    used();
    unsafe { (*w, *h) = (64, 64) }
}
unsafe extern "C" fn projection(
    _: EVREye,
    left: *mut f32,
    right: *mut f32,
    top: *mut f32,
    bottom: *mut f32,
) {
    used();
    unsafe { (*left, *right, *top, *bottom) = (-1., 1., -1., 1.) }
}
unsafe extern "C" fn eye(_: EVREye) -> HmdMatrix34_t {
    used();
    HmdMatrix34_t {
        m: [[1., 0., 0., 0.], [0., 1., 0., 0.], [0., 0., 1., 0.]],
    }
}
unsafe extern "C" fn class(_: TrackedDeviceIndex_t) -> ETrackedDeviceClass {
    used();
    ETrackedDeviceClass_TrackedDeviceClass_Invalid
}
unsafe extern "C" fn float_property(
    _: TrackedDeviceIndex_t,
    prop: ETrackedDeviceProperty,
    error: *mut ETrackedPropertyError,
) -> f32 {
    used();
    if prop == ETrackedDeviceProperty_Prop_DisplayFrequency_Float {
        unsafe { *error = 0 };
        90.
    } else {
        unsafe { *error = ETrackedPropertyError_TrackedProp_UnknownProperty };
        0.
    }
}
unsafe extern "C" fn property(
    _: TrackedDeviceIndex_t,
    _: ETrackedDeviceProperty,
    error: *mut ETrackedPropertyError,
) -> bool {
    used();
    unsafe { *error = 0 };
    steam().passthrough
}
fn setting(section: *mut c_char, key: *mut c_char) -> String {
    used();
    let text = |p| unsafe { std::ffi::CStr::from_ptr(p) };
    assert_eq!(text(section), APP);
    text(key).to_str().unwrap().to_owned()
}
unsafe extern "C" fn set_int(
    section: *mut c_char,
    key: *mut c_char,
    value: i32,
    _: *mut EVRSettingsError,
) {
    let key = setting(section, key);
    steam().settings.insert(key, value as f32);
}
unsafe extern "C" fn set_float(
    section: *mut c_char,
    key: *mut c_char,
    value: f32,
    _: *mut EVRSettingsError,
) {
    let key = setting(section, key);
    steam().settings.insert(key, value);
}
unsafe extern "C" fn remove(section: *mut c_char, key: *mut c_char, _: *mut EVRSettingsError) {
    let key = setting(section, key);
    steam().settings.remove(&key);
}
unsafe extern "C" fn scene() -> EVRSceneApplicationState {
    used();
    match steam().game {
        true => EVRSceneApplicationState_Running,
        false => EVRSceneApplicationState_None,
    }
}
unsafe extern "C" fn identify(pid: u32, key: *mut c_char) -> EVRApplicationError {
    used();
    assert_eq!(pid, std::process::id());
    assert_eq!(unsafe { std::ffi::CStr::from_ptr(key) }, APP);
    0
}
unsafe extern "C" fn manifest(_: *mut c_char) -> EVRInputError {
    used();
    0
}
/// The handles that matter: the right hand, its laser, the trigger, and
/// game mode's A button.
const RIGHT: u64 = 2;
const LASER: u64 = 3;
const TRIGGER: u64 = 4;
const GAME_A: u64 = 5;
unsafe extern "C" fn handle(name: *mut c_char, to: *mut u64) -> EVRInputError {
    used();
    let handle = match unsafe { std::ffi::CStr::from_ptr(name) }.to_bytes() {
        b"/user/hand/right" => RIGHT,
        b"/actions/desktop/in/right" => LASER,
        b"/actions/desktop/in/click" => TRIGGER,
        b"/actions/game/in/a" => GAME_A,
        _ => 1,
    };
    unsafe { *to = handle };
    0
}
unsafe extern "C" fn update(_: *mut VRActiveActionSet_t, _: u32, _: u32) -> EVRInputError {
    used();
    0
}
fn laser(action: u64, to: *mut InputPoseActionData_t) -> EVRInputError {
    used();
    if let Some((at, _)) = steam().hand.filter(|_| action == LASER) {
        unsafe { ((*to).bActive, (*to).pose) = (true, placed(at)) }
    }
    0
}
unsafe extern "C" fn pose_now(
    action: u64,
    _: ETrackingUniverseOrigin,
    _: f32,
    to: *mut InputPoseActionData_t,
    _: u32,
    _: u64,
) -> EVRInputError {
    laser(action, to)
}
unsafe extern "C" fn pose_next(
    action: u64,
    _: ETrackingUniverseOrigin,
    to: *mut InputPoseActionData_t,
    _: u32,
    _: u64,
) -> EVRInputError {
    laser(action, to)
}
unsafe extern "C" fn analog(
    _: u64,
    _: *mut InputAnalogActionData_t,
    _: u32,
    _: u64,
) -> EVRInputError {
    used();
    0
}
unsafe extern "C" fn digital(
    action: u64,
    to: *mut InputDigitalActionData_t,
    _: u32,
    hand: u64,
) -> EVRInputError {
    used();
    let state = if action == GAME_A {
        steam().game_a
    } else {
        let down = steam().hand.is_some_and(|(_, down)| down);
        down && action == TRIGGER && hand == RIGHT
    };
    unsafe { ((*to).bActive, (*to).bState) = (true, state) };
    0
}
