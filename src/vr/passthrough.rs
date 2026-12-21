//! The real world, by way of Steam Link's chroma key: where the picture is
//! pure green, the headset shows its cameras. SteamVR keeps the switch for it
//! per application. It holds the headset's cameras on, which costs battery,
//! so veron turns its own on only while it has something to show there.
use super::*;
use std::time::{Duration, Instant};

/// `Prop_Hmd_SupportsChromaKeyPassthrough_Bool`, newer than openvr_sys.
const SUPPORTED: ETrackedDeviceProperty = 2119;
/// Colors less green than this, in linear light, are not seen through at
/// all. SteamVR's own default.
pub const THRESHOLD: f32 = 0.3;
/// The names of the settings, in the section named after the application.
const MODE: &std::ffi::CStr = c"chromaKeyMode";
const COLOR: &std::ffi::CStr = c"chromaKeyColor";
const FLOOR: &std::ffi::CStr = c"chromaKeyNoiseFloor";
/// `MODE` "Key Content": what the application draws in the color is seen
/// through. The other modes turn its colors away from it instead.
const KEY_CONTENT: i32 = 2;
const GREEN: i32 = 2;
/// Between looks at whether the headset can. Steam Link says so only some
/// time after it connects.
const LOOK: Duration = Duration::from_millis(500);

pub struct Passthrough {
    system: &'static VR_IVRSystem_FnTable,
    settings: Option<&'static VR_IVRSettings_FnTable>,
    /// What SteamVR was last told. A veron that ended badly may have left it
    /// on, so nothing is taken for granted at first.
    on: Option<bool>,
    can: bool,
    looked: Option<Instant>,
}
impl Drop for Passthrough {
    fn drop(&mut self) {
        self.switch(false)
    }
}
impl Passthrough {
    /// The session has to outlive it.
    pub fn new(session: &Session) -> Self {
        let settings = unsafe { session.library.table(IVRSettings_Version) }
            .map_err(|e| eprintln!("passthrough: {e:#}"))
            .ok();
        Self {
            system: session.system,
            settings,
            on: None,
            can: false,
            looked: None,
        }
    }
    /// Turn it on or off. Whether the headset can.
    pub fn show(&mut self, on: bool) -> bool {
        self.switch(on);
        if on && self.looked.is_none_or(|at| at.elapsed() >= LOOK) {
            let can = self.supported();
            if self.looked.is_none() || can != self.can {
                let does = if can { "offers" } else { "does not offer" };
                eprintln!("passthrough: the headset {does} it")
            }
            (self.can, self.looked) = (can, Some(Instant::now()))
        }
        self.can
    }
    fn supported(&self) -> bool {
        let mut error = 0;
        (self.system.GetBoolTrackedDeviceProperty)
            .is_some_and(|get| unsafe { get(0, SUPPORTED, &mut error) } && error == 0)
    }
    fn switch(&mut self, on: bool) {
        if self.on.replace(on) == Some(on) {
            return;
        }
        let Some(s) = self.settings else { return };
        let app = APP.as_ptr().cast_mut();
        let mut errors = [0; 3];
        let [mode, color, floor] = &mut errors;
        unsafe {
            if on {
                if let (Some(int), Some(float)) = (s.SetInt32, s.SetFloat) {
                    int(app, COLOR.as_ptr().cast_mut(), GREEN, color);
                    float(app, FLOOR.as_ptr().cast_mut(), THRESHOLD, floor);
                    int(app, MODE.as_ptr().cast_mut(), KEY_CONTENT, mode)
                }
            } else if let Some(remove) = s.RemoveKeyInSection {
                remove(app, MODE.as_ptr().cast_mut(), mode);
                remove(app, COLOR.as_ptr().cast_mut(), color);
                remove(app, FLOOR.as_ptr().cast_mut(), floor);
                // There may have been nothing to remove.
                errors = [0; 3]
            }
        }
        if errors != [0; 3] {
            eprintln!("passthrough: SteamVR refused its settings {errors:?}")
        }
    }
}
