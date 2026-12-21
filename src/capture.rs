//! Screenshots: the scene as the left eye sees it, cropped to a frame.
//!
//! SteamVR offers an application on Linux no dependable way to read back
//! the frame it composites, and there is no need: veron draws the whole
//! scene itself, so a screenshot is one more view of it, through the same
//! eye, with a narrower field of view. The controllers and their lasers are
//! left out of that view.
use crate::{
    geom::Pose,
    scene::{self, Scene, View},
    vulkan::{Gpu, Raster, Viewport},
};
use anyhow::Result;
use std::sync::Arc;

/// The part of a view to keep, as tangents like `View::fov`, and the image
/// size that keeps the eye's resolution.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Crop {
    pub tangents: [f32; 4],
    pub size: [u32; 2],
}
/// The crop that frames these points (in standing space), as the eye sees
/// them, limited to its field of view. `density` is the eye's pixels per
/// unit of tangent. None when any point lies behind it.
pub fn crop(view: &View, density: f32, corners: &[[f32; 3]]) -> Option<Crop> {
    let local = Pose(view.pose).inverse();
    let mut t = [f32::MAX, f32::MIN, f32::MIN, f32::MAX];
    for &p in corners {
        let [x, y, z] = Pose(local).apply(p);
        if z >= -1e-4 {
            return None;
        }
        let [u, v] = [x / -z, y / -z];
        t = [t[0].min(u), t[1].max(u), t[2].max(v), t[3].min(v)];
    }
    let [l, r, top, bottom] = view.fov;
    let t = [t[0].max(l), t[1].min(r), t[2].min(top), t[3].max(bottom)];
    let extent = [t[1] - t[0], t[2] - t[3]];
    if extent.iter().any(|e| *e <= 0.) {
        return None;
    }
    Some(Crop {
        tangents: t,
        size: extent.map(|e| (e * density).round().max(1.) as u32),
    })
}
/// A screenshot on its way back from the GPU.
pub struct Shot(Viewport);
/// Straight RGBA rows, top first.
pub struct Image {
    pub size: [u32; 2],
    pub rgba: Vec<u8>,
}
impl Shot {
    /// Start drawing `crop` of what `view` sees of the scene. The GPU works
    /// on it while frames go on.
    pub fn take(gpu: &Arc<Gpu>, scene: &Scene, view: &View, crop: &Crop) -> Result<Self> {
        let mut viewport = Viewport::new(&Raster::new(gpu, crop.size)?)?;
        let view = View {
            pose: view.pose,
            fov: crop.tangents,
        };
        scene::photograph(&mut viewport, &view, scene, &[], &[])?;
        Ok(Self(viewport))
    }
    /// The finished image, once the GPU is done.
    pub fn developed(&mut self) -> Result<Option<Image>> {
        let texture = &mut self.0.texture;
        if !texture.ready()? {
            return Ok(None);
        }
        Ok(Some(Image {
            size: texture.size,
            rgba: texture.pixels()?,
        }))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        geom::{Matrix, Placement, ZOrder},
        scene::{Quad, tests::solid},
    };
    const FORWARD: Matrix = [[1., 0., 0., 0.], [0., 1., 0., 1.6], [0., 0., 1., 0.]];
    fn view() -> View {
        View {
            pose: FORWARD,
            fov: [-1.2, 1., 1.1, -1.3],
        }
    }
    #[test]
    fn the_crop_frames_the_corners_at_the_eye_resolution() {
        // A 2 x 1 m frame 2 m ahead: tangents ±0.5 and ±0.25.
        let corners = [
            [-1., 2.1, -2.],
            [1., 2.1, -2.],
            [-1., 1.1, -2.],
            [1., 1.1, -2.],
        ];
        let near = |a: [f32; 4], b: [f32; 4]| a.iter().zip(b).all(|(a, b)| (a - b).abs() < 1e-4);
        let c = crop(&view(), 500., &corners).unwrap();
        assert!(near(c.tangents, [-0.5, 0.5, 0.25, -0.25]), "{c:?}");
        assert_eq!(c.size, [500, 250]);
        // An eye off to the left sees the frame to its right.
        let mut left = view();
        left.pose[0][3] = -0.032;
        let c = crop(&left, 500., &corners).unwrap();
        assert!(near(c.tangents, [-0.484, 0.516, 0.25, -0.25]), "{c:?}");
        // Past the field of view it is cut to it, and behind it is nothing.
        let wide = corners.map(|[x, y, z]| [x * 4., y, z]);
        assert_eq!(
            crop(&view(), 500., &wide).unwrap().tangents[..2],
            [-1.2, 1.]
        );
        let behind = corners.map(|[x, y, z]| [x, y, -z]);
        assert_eq!(crop(&view(), 500., &behind), None);
    }
    #[test]
    #[ignore = "Vulkan"]
    fn a_shot_is_the_scene_through_the_crop() -> Result<()> {
        use crate::environment::{Environment, FILM, Sky};
        let gpu = Gpu::new()?;
        let ahead = |z: f32| Pose(FORWARD).translate_local(0., 0., -z);
        let quad = |image, z, width, order| Quad {
            image,
            place: Placement::flat(ahead(z), [width; 2]),
            alpha: 1.,
            order,
        };
        let sky = Sky {
            room: None,
            environment: Environment::Black,
            previous: Environment::Black,
            fade: 1.,
            shade: 1.,
            glow: None,
            real: false,
            seconds: 0.,
            frame: FORWARD,
        };
        let red = solid(&gpu, [8, 8], [255, 0, 0, 255])?;
        // Premultiplied half-transparent white.
        let veil = solid(&gpu, [8, 8], [128, 128, 128, 128])?;
        let mut scene = scene::tests::world(
            sky,
            &solid(&gpu, FILM, [0; 4])?,
            // Out of order on purpose: the veil is nearer but listed first.
            vec![
                quad(veil, 1., 0.2, ZOrder::Shell),
                quad(red, 1.5, 0.75, ZOrder::Window),
            ],
        );
        // A laser across the view, which the shot leaves out.
        scene.beams[0] = Some(scene::Beam {
            ray: Pose(FORWARD).translate_local(0.05, -0.05, -0.2),
            length: 1.,
        });
        scene.aims[0] = scene.beams[0].map(|b| b.ray);
        let view = View {
            pose: FORWARD,
            fov: [-1., 1., 1., -1.],
        };
        let whole = Crop {
            tangents: view.fov,
            size: [100, 100],
        };
        let develop = |mut shot: Shot| loop {
            if let Some(image) = shot.developed()? {
                break anyhow::Ok(image);
            }
        };
        let image = develop(Shot::take(&gpu, &scene, &view, &whole)?)?;
        assert_eq!(image.size, [100, 100]);
        let px = |x: usize, y: usize| &image.rgba[(y * 100 + x) * 4..][..4];
        // The red window spans tangents ±0.25 round the middle, the veil
        // ±0.1 over it, and the black sky is everywhere else.
        assert_eq!(px(5, 5), [0, 0, 0, 255]);
        assert_eq!(px(40, 50), [255, 0, 0, 255]);
        assert_eq!(px(50, 60), [255, 0, 0, 255]);
        assert_eq!(px(50, 35), [0, 0, 0, 255]);
        let middle = px(50, 50);
        assert!(
            middle[0] > 250 && (120..136).contains(&middle[1]),
            "{middle:?}"
        );
        // The right half of the window alone, at twice the detail.
        let part = Crop {
            tangents: [0., 0.25, 0.25, -0.25],
            size: [50, 100],
        };
        let half = develop(Shot::take(&gpu, &scene, &view, &part)?)?;
        assert_eq!(half.size, [50, 100]);
        assert_eq!(&half.rgba[(50 * 50 + 45) * 4..][..4], [255, 0, 0, 255]);
        crate::ui::dump("capture-layers", image.size, &image.rgba)
    }
}
