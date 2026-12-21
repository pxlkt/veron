//! SteamVR as the thread that draws the scene sees it: frame pacing, the
//! eyes, where the hands point, and the controllers' render models.
use super::*;
use crate::vulkan::{Texture, Vertex};
use std::time::Duration;

/// `VRComponentProperty_IsVisible`.
const VISIBLE: u32 = 2;

/// Borrowed from the `Session`, which has to outlive it: whoever starts
/// the drawing thread joins it before the session ends.
#[derive(Clone, Copy)]
pub struct SceneApp {
    compositor: &'static VR_IVRCompositor_FnTable,
    system: &'static VR_IVRSystem_FnTable,
    models: &'static VR_IVRRenderModels_FnTable,
    input: &'static VR_IVRInput_FnTable,
}
pub struct Eye {
    pub to_head: Matrix,
    /// The tangents of the view's edges: left, right, top and bottom, with
    /// y up.
    pub fov: [f32; 4],
}
pub struct Controller {
    pub device: u32,
    pub pose: Matrix,
}
/// The poses to draw one frame with.
pub struct Frame {
    pub head: Matrix,
    pub controllers: Vec<Controller>,
}
/// A render model, copied out of SteamVR.
pub struct Model {
    pub vertices: Vec<Vertex>,
    pub indices: Vec<u16>,
    /// RGBA, `size` pixels.
    pub skin: Vec<u8>,
    pub size: [u32; 2],
}
fn c(text: &str) -> Result<CString> {
    Ok(CString::new(text)?)
}
impl SceneApp {
    pub fn new(session: &Session) -> Result<Self> {
        unsafe {
            Ok(Self {
                compositor: session.compositor,
                system: session.system,
                models: session.library.table(IVRRenderModels_Version)?,
                input: session.library.table(IVRInput_Version)?,
            })
        }
    }
    /// The size SteamVR wants each eye drawn at: the headset's own
    /// resolution, scaled by the user's render resolution setting.
    pub fn size(&self) -> Result<[u32; 2]> {
        let mut size = [0; 2];
        let [w, h] = &mut size;
        unsafe {
            self.system
                .GetRecommendedRenderTargetSize
                .context("missing GetRecommendedRenderTargetSize")?(w, h)
        }
        ensure!(size[0] > 0 && size[1] > 0, "SteamVR gave no eye size");
        Ok(size)
    }
    /// How long the headset shows a picture. Its rate can change.
    pub fn period(&self) -> Option<Duration> {
        let mut error = 0;
        let rate = unsafe {
            self.system.GetFloatTrackedDeviceProperty?(
                0,
                ETrackedDeviceProperty_Prop_DisplayFrequency_Float,
                &mut error,
            )
        };
        (error == 0 && (30. ..=250.).contains(&rate)).then(|| Duration::from_secs_f32(1. / rate))
    }
    pub fn eye(&self, eye: usize) -> Result<Eye> {
        let system = self.system;
        let (mut l, mut r, mut t, mut b) = (0., 0., 0., 0.);
        unsafe {
            system
                .GetProjectionRaw
                .context("missing GetProjectionRaw")?(
                eye as EVREye,
                &mut l,
                &mut r,
                &mut t,
                &mut b,
            );
            ensure!(r > l && b > t, "SteamVR gave no field of view");
            Ok(Eye {
                to_head: system
                    .GetEyeToHeadTransform
                    .context("missing GetEyeToHeadTransform")?(
                    eye as EVREye
                )
                .m,
                fov: fov(l, r, t, b),
            })
        }
    }
    /// Where a hand will point when the frame being drawn is shown.
    /// `action` is its pose action.
    pub fn aim(&self, action: u64) -> Option<Matrix> {
        let mut p: InputPoseActionData_t = unsafe { std::mem::zeroed() };
        let code = unsafe {
            self.input.GetPoseActionDataForNextFrame?(
                action,
                ETrackingUniverseOrigin_TrackingUniverseStanding,
                &mut p,
                size_of_val(&p) as u32,
                0,
            )
        };
        (code == 0 && p.bActive && p.pose.bPoseIsValid)
            .then_some(p.pose.mDeviceToAbsoluteTracking.m)
    }
    /// Sleeps until SteamVR wants the next frame drawn. `None` while this
    /// application may not draw or the headset is not tracked.
    pub fn wait(&self) -> Result<Option<Frame>> {
        let mut poses = [TrackedDevicePose_t::default(); k_unMaxTrackedDeviceCount as usize];
        let system = self.system;
        let class = system
            .GetTrackedDeviceClass
            .context("missing GetTrackedDeviceClass")?;
        let code = unsafe {
            self.compositor
                .WaitGetPoses
                .context("missing WaitGetPoses")?(
                poses.as_mut_ptr(),
                poses.len() as u32,
                std::ptr::null_mut(),
                0,
            )
        };
        if code == EVRCompositorError_VRCompositorError_DoNotHaveFocus || !poses[0].bPoseIsValid {
            return Ok(None);
        }
        ensure!(code == 0, "WaitGetPoses failed (compositor error {code})");
        let controllers = (1u32..)
            .zip(&poses[1..])
            .filter(|(i, p)| {
                p.bPoseIsValid
                    && p.bDeviceIsConnected
                    && unsafe { class(*i) } == ETrackedDeviceClass_TrackedDeviceClass_Controller
            })
            .map(|(device, p)| Controller {
                device,
                pose: p.mDeviceToAbsoluteTracking.m,
            })
            .collect();
        Ok(Some(Frame {
            head: poses[0].mDeviceToAbsoluteTracking.m,
            controllers,
        }))
    }
    /// Hand one eye's picture to the compositor. Its first row is the top
    /// of the view.
    pub fn submit(&self, eye: usize, t: &mut Texture) -> Result<()> {
        let submit = self.compositor.Submit.context("missing Submit")?;
        t.present(|data| {
            let mut texture = Texture_t {
                handle: std::ptr::from_mut(data).cast(),
                eType: ETextureType_TextureType_Vulkan,
                eColorSpace: EColorSpace_ColorSpace_Gamma,
            };
            let code = unsafe {
                submit(
                    eye as EVREye,
                    &mut texture,
                    std::ptr::null_mut(),
                    EVRSubmitFlags_Submit_Default,
                )
            };
            ensure!(code == 0, "Submit failed (compositor error {code})");
            Ok(())
        })
    }
    /// Whether the controllers are this application's to draw. Over the
    /// dashboard SteamVR draws its own.
    pub fn draws_controllers(&self) -> bool {
        (self.system.IsSteamVRDrawingControllers).is_none_or(|f| !unsafe { f() })
    }
    pub fn model_name(&self, device: u32) -> Option<String> {
        let get = self.system.GetStringTrackedDeviceProperty?;
        let name = text(|buffer, len| unsafe {
            get(
                device,
                ETrackedDeviceProperty_Prop_RenderModelName_String,
                buffer,
                len,
                std::ptr::null_mut(),
            );
        });
        (!name.is_empty()).then_some(name)
    }
    /// The moving parts of a model that have a shape: name and render model.
    pub fn components(&self, model: &str) -> Result<Vec<(String, String)>> {
        let (Some(count), Some(name), Some(part)) = (
            self.models.GetComponentCount,
            self.models.GetComponentName,
            self.models.GetComponentRenderModelName,
        ) else {
            return Ok(vec![]);
        };
        let model = c(model)?;
        let model = model.as_ptr().cast_mut();
        let mut out = vec![];
        for i in 0..unsafe { count(model) } {
            let component = text(|buffer, len| unsafe {
                name(model, i, buffer, len);
            });
            let key = c(&component)?;
            let shape = text(|buffer, len| unsafe {
                part(model, key.as_ptr().cast_mut(), buffer, len);
            });
            if !shape.is_empty() {
                out.push((component, shape))
            }
        }
        Ok(out)
    }
    /// Where a component sits on its controller now, as the buttons and
    /// stick stand. `None` while it is hidden.
    pub fn component_pose(&self, model: &str, component: &str, device: u32) -> Option<Matrix> {
        let (model, component) = (c(model).ok()?, c(component).ok()?);
        let mut controller = VRControllerState_t::default();
        let mut mode = RenderModel_ControllerMode_State_t::default();
        let mut state = RenderModel_ComponentState_t::default();
        unsafe {
            self.system.GetControllerState?(
                device,
                &mut controller,
                size_of::<VRControllerState_t>() as u32,
            );
            let known = self.models.GetComponentState?(
                model.as_ptr().cast_mut(),
                component.as_ptr().cast_mut(),
                &mut controller,
                &mut mode,
                &mut state,
            );
            (known && state.uProperties & VISIBLE != 0)
                .then_some(state.mTrackingToComponentRenderModel.m)
        }
    }
    /// A render model by name. SteamVR loads in the background: `None`
    /// means ask again later.
    pub fn load(&self, name: &str) -> Result<Option<Model>> {
        let api = self.models;
        let name = c(name)?;
        let free = api.FreeRenderModel.context("missing FreeRenderModel")?;
        let loading = |code: EVRRenderModelError, what: &str| -> Result<bool> {
            ensure!(
                code == EVRRenderModelError_VRRenderModelError_None
                    || code == EVRRenderModelError_VRRenderModelError_Loading,
                "{what} failed (render model error {code})"
            );
            Ok(code != EVRRenderModelError_VRRenderModelError_None)
        };
        unsafe {
            let mut model = std::ptr::null_mut();
            let code = api
                .LoadRenderModel_Async
                .context("missing LoadRenderModel_Async")?(
                name.as_ptr().cast_mut(), &mut model
            );
            if loading(code, "LoadRenderModel")? || model.is_null() {
                return Ok(None);
            }
            let model = scopeguard::guard(model, |m| free(m));
            let RenderModel_t {
                rVertexData,
                unVertexCount,
                rIndexData,
                unTriangleCount,
                diffuseTextureId,
            } = **model;
            // Models without a picture are drawn white.
            let (mut skin, mut size) = (vec![255; 4], [1, 1]);
            if diffuseTextureId >= 0 {
                let mut map = std::ptr::null_mut();
                let code = api.LoadTexture_Async.context("missing LoadTexture_Async")?(
                    diffuseTextureId,
                    &mut map,
                );
                if loading(code, "LoadTexture")? || map.is_null() {
                    return Ok(None);
                }
                let RenderModel_TextureMap_t {
                    unWidth,
                    unHeight,
                    rubTextureMapData,
                    format,
                    ..
                } = *map;
                if format == EVRRenderModelTextureFormat_VRRenderModelTextureFormat_RGBA8_SRGB
                    && !rubTextureMapData.is_null()
                {
                    size = [unWidth as u32, unHeight as u32];
                    skin = std::slice::from_raw_parts(
                        rubTextureMapData,
                        unWidth as usize * unHeight as usize * 4,
                    )
                    .to_vec()
                }
                if let Some(free) = api.FreeTexture {
                    free(map)
                }
            }
            // `RenderModel_Vertex_t` is eight floats: position, normal, UV.
            const _: () = assert!(size_of::<RenderModel_Vertex_t>() == size_of::<Vertex>());
            Ok(Some(Model {
                vertices: std::slice::from_raw_parts(
                    rVertexData.cast::<Vertex>(),
                    unVertexCount as usize,
                )
                .to_vec(),
                indices: std::slice::from_raw_parts(rIndexData, unTriangleCount as usize * 3)
                    .to_vec(),
                skin,
                size,
            }))
        }
    }
}
/// `View::fov` from `GetProjectionRaw`. OpenVR names the vertical tangents
/// for a picture whose rows run downward: its "top" is the lower edge's
/// tangent and its "bottom" the upper edge's, with y up.
fn fov(left: f32, right: f32, top: f32, bottom: f32) -> [f32; 4] {
    [left, right, bottom, top]
}
#[cfg(test)]
mod tests {
    /// A Quest 3's left eye over Steam Link, which sees more below than
    /// above. `GetProjectionMatrix` for it puts the top of the picture at
    /// a tangent of (1 + m12) / m11, from m11 = 0.8355 and m12 = -0.1932.
    #[test]
    fn more_room_below_than_above() {
        let [_, _, up, down] = super::fov(-1.3764, 0.8391, -1.4281, 0.9657);
        assert!((up - (1. - 0.1932) / 0.8355).abs() < 1e-3);
        assert!((down - -1.4281).abs() < 1e-6);
    }
}
