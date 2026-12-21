//! The user's whole view for others to see: the scene once more, as wide as
//! a screen, from between the eyes. A head is never still, which is nothing
//! to whoever wears it and tiring to everyone else, so the picture follows
//! it a little softly.
use super::{Beam, Prop, Scene, View, photograph};
use crate::{
    geom::{Matrix, Pose, dot},
    share::Stream,
    vulkan::{Gpu, Raster, Viewport},
};
use anyhow::Result;
use std::{
    sync::{Arc, Mutex, PoisonError},
    time::Instant,
};
/// The picture's size, and half of it as tangents of the view: about 84° by
/// 54°.
pub const SIZE: [u32; 2] = [1920, 1080];
const WIDE: f32 = 0.9;
/// How long the picture takes to come most of the way to the head, in
/// seconds.
const SOFT: f32 = 0.1;
/// It goes at once where the head is suddenly this far away, in meters.
const JUMP: f32 = 0.5;

/// Those who are shown the view.
pub type Audience = Vec<Arc<Mutex<Stream>>>;
#[derive(Default)]
pub struct Cast {
    viewport: Option<Viewport>,
    from: Option<(Instant, Matrix)>,
}
impl Cast {
    /// Show the audience the scene, those who are due a picture.
    pub fn show(
        &mut self,
        gpu: &Arc<Gpu>,
        audience: &Mutex<Audience>,
        head: Matrix,
        (scene, props, beams): (&Scene, &[Prop], &[Beam]),
    ) -> Result<()> {
        let audience = audience.lock().unwrap_or_else(PoisonError::into_inner);
        if audience.is_empty() {
            *self = Self::default();
            return Ok(());
        }
        let now = Instant::now();
        let pose = match self.from {
            Some((at, from)) => follow(from, head, (now - at).as_secs_f32()),
            None => head,
        };
        self.from = Some((now, pose));
        let mut due: Vec<_> = (audience.iter())
            .map(|stream| stream.lock().unwrap_or_else(PoisonError::into_inner))
            .filter(|stream| stream.due())
            .collect();
        if due.is_empty() {
            return Ok(());
        }
        let viewport = match &mut self.viewport {
            Some(viewport) => viewport,
            None => (self.viewport).insert(Viewport::new(&Raster::new(gpu, SIZE)?)?),
        };
        // The last one is still being drawn: the next frame will do.
        if !viewport.texture.ready()? {
            return Ok(());
        }
        photograph(viewport, &view(pose), scene, props, beams)?;
        let all = [0, 0, SIZE[0] as i32, SIZE[1] as i32];
        for stream in &mut due {
            stream.feed(gpu, &viewport.texture, all, true)?
        }
        Ok(())
    }
}
fn view(pose: Matrix) -> View {
    let high = WIDE * SIZE[1] as f32 / SIZE[0] as f32;
    View {
        pose,
        fov: [-WIDE, WIDE, high, -high],
    }
}
/// Where the picture is seen from, `dt` seconds after it was seen from `from`.
fn follow(from: Matrix, head: Matrix, dt: f32) -> Matrix {
    let (a, b) = (Pose(from).origin(), Pose(head).origin());
    let way: [f32; 3] = std::array::from_fn(|i| b[i] - a[i]);
    if dot(way, way).sqrt() > JUMP {
        return head;
    }
    Pose(Pose(from).blend(head, 1. - (-dt / SOFT).exp())).squared()
}
#[cfg(test)]
mod tests {
    use super::*;
    const HEAD: Matrix = [[1., 0., 0., 0.], [0., 1., 0., 1.6], [0., 0., 1., 0.]];
    #[test]
    fn the_picture_follows_the_head_softly_and_gets_there() {
        let turned = Pose(HEAD).about([0., 1.6, 0.], [0., 1., 0.], 0.4);
        let off = |m: Matrix| Pose(m).turn_to(turned).1;
        let first = follow(HEAD, turned, 0.011);
        assert!((0.3..0.38).contains(&off(first)), "{}", off(first));
        // As far in one step as in many.
        let many = (0..10).fold(HEAD, |m, _| follow(m, turned, 0.011));
        assert!((off(many) - off(follow(HEAD, turned, 0.11))).abs() < 1e-3);
        let there = (0..100).fold(HEAD, |m, _| follow(m, turned, 0.011));
        assert!(off(there) < 1e-3);
        // Somewhere else altogether, it does not travel.
        let mut far = turned;
        far[0][3] = 3.;
        assert_eq!(follow(HEAD, far, 0.011), far)
    }
    #[test]
    #[ignore = "needs Vulkan and PipeWire"]
    fn those_who_are_due_a_picture_get_it() -> Result<()> {
        use crate::{
            environment::{Environment, FILM, Sky},
            geom::{Placement, ZOrder},
            scene::{Quad, tests},
        };
        let gpu = Gpu::new()?;
        let sky = Sky {
            room: None,
            environment: Environment::Black,
            previous: Environment::Black,
            fade: 1.,
            shade: 1.,
            glow: None,
            real: false,
            seconds: 0.,
            frame: HEAD,
        };
        let red = tests::solid(&gpu, [8, 8], [255, 0, 0, 255])?;
        let ahead = Pose(HEAD).translate_local(0., 0., -1.);
        let scene = tests::world(
            sky,
            &tests::solid(&gpu, FILM, [0; 4])?,
            vec![Quad {
                image: red,
                place: Placement::flat(ahead, [0.9; 2]),
                alpha: 1.,
                order: ZOrder::Window,
            }],
        );
        let mut cast = Cast::default();
        let audience = Mutex::new(vec![]);
        cast.show(&gpu, &audience, HEAD, (&scene, &[], &[]))?;
        assert!(cast.viewport.is_none(), "nobody looks");
        let stream = Arc::new(Mutex::new(Stream::new(SIZE)));
        audience.lock().unwrap().push(stream.clone());
        cast.show(&gpu, &audience, HEAD, (&scene, &[], &[]))?;
        assert!(!stream.lock().unwrap().due(), "it has just had one");
        let pixels = cast.viewport.as_mut().unwrap().texture.pixels()?;
        let at = |x: u32, y: u32| &pixels[((y * SIZE[0] + x) * 4) as usize..][..4];
        assert_eq!(at(960, 540), [255, 0, 0, 255]);
        // Half the picture's width, and as high as it is wide.
        assert_eq!(at(490, 540)[0], 255);
        assert_eq!(at(470, 540)[0], 0);
        assert_eq!(at(960, 70)[0], 255);
        assert_eq!(at(960, 50)[0], 0);
        audience.lock().unwrap().clear();
        cast.show(&gpu, &audience, HEAD, (&scene, &[], &[]))?;
        assert!(cast.viewport.is_none());
        Ok(())
    }
}
