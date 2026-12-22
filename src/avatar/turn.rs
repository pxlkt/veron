//! Rotations as unit quaternions: x, y, z, w. web/src/avatar/turn.ts is the
//! same in the browser.
use crate::geom::{cross, dot};

pub type Point = [f32; 3];
pub type Turn = [f32; 4];
pub const NONE: Turn = [0., 0., 0., 1.];

/// `a` and `by` times `b`.
pub fn add(a: Point, b: Point, by: f32) -> Point {
    std::array::from_fn(|i| a[i] + b[i] * by)
}
pub fn sub(a: Point, b: Point) -> Point {
    add(a, b, -1.)
}
pub fn length(v: Point) -> f32 {
    dot(v, v).sqrt()
}
pub fn unit(v: Point) -> Point {
    let l = length(v).max(1e-6);
    v.map(|v| v / l)
}
pub fn lerp(a: Point, b: Point, t: f32) -> Point {
    add(a, sub(b, a), t)
}
/// First `b`, then `a`.
pub fn then(a: Turn, b: Turn) -> Turn {
    let ([ax, ay, az, aw], [bx, by, bz, bw]) = (a, b);
    [
        aw * bx + ax * bw + ay * bz - az * by,
        aw * by - ax * bz + ay * bw + az * bx,
        aw * bz + ax * by - ay * bx + az * bw,
        aw * bw - ax * bx - ay * by - az * bz,
    ]
}
pub fn back([x, y, z, w]: Turn) -> Turn {
    [-x, -y, -z, w]
}
pub fn turn(q: Turn, v: Point) -> Point {
    let axis = [q[0], q[1], q[2]];
    let t = cross(axis, v).map(|v| v * 2.);
    add(add(v, t, q[3]), cross(axis, t), 1.)
}
/// Round a unit axis, in radians.
pub fn about(axis: Point, angle: f32) -> Turn {
    let (s, c) = (angle / 2.).sin_cos();
    [axis[0] * s, axis[1] * s, axis[2] * s, c]
}
/// The shortest turn that takes one unit direction to another.
pub fn between(a: Point, b: Point) -> Turn {
    let d = dot(a, b);
    if d < -0.9999 {
        let side = if a[0].abs() < 0.9 {
            [1., 0., 0.]
        } else {
            [0., 1., 0.]
        };
        return about(unit(cross(a, side)), std::f32::consts::PI);
    }
    let [x, y, z] = cross(a, b);
    whole([x, y, z, 1. + d])
}
fn whole(q: Turn) -> Turn {
    let l = q.iter().map(|v| v * v).sum::<f32>().sqrt().max(1e-9);
    q.map(|v| v / l)
}
/// Part of the way from one turn to another.
pub fn mix(a: Turn, b: Turn, t: f32) -> Turn {
    let near: f32 = (0..4).map(|i| a[i] * b[i]).sum();
    let sign = if near < 0. { -1. } else { 1. };
    whole(std::array::from_fn(|i| a[i] + (b[i] * sign - a[i]) * t))
}
/// The turn whose x, y and z axes are these.
pub fn axes([x, y, z]: [Point; 3]) -> Turn {
    let trace = x[0] + y[1] + z[2];
    whole(if trace > 0. {
        [y[2] - z[1], z[0] - x[2], x[1] - y[0], 1. + trace]
    } else if x[0] > y[1] && x[0] > z[2] {
        [
            1. + x[0] - y[1] - z[2],
            x[1] + y[0],
            z[0] + x[2],
            y[2] - z[1],
        ]
    } else if y[1] > z[2] {
        [
            x[1] + y[0],
            1. + y[1] - x[0] - z[2],
            y[2] + z[1],
            z[0] - x[2],
        ]
    } else {
        [
            z[0] + x[2],
            y[2] + z[1],
            1. + z[2] - x[0] - y[1],
            x[1] - y[0],
        ]
    })
}
/// How something stands that points along `along`, its side toward `side`.
pub fn frame(along: Point, side: Point) -> Turn {
    let y = unit(along);
    let z = unit(cross(side, y));
    axes([cross(y, z), y, z])
}
/// How much of a turn is round this unit axis.
pub fn twist(q: Turn, axis: Point) -> Turn {
    let along = dot([q[0], q[1], q[2]], axis);
    let q = [axis[0] * along, axis[1] * along, axis[2] * along, q[3]];
    if q.iter().map(|v| v * v).sum::<f32>() < 1e-6 {
        NONE
    } else {
        whole(q)
    }
}
/// A point from this far down and up a line, and how far away it is.
pub fn nearest(p: Point, a: Point, b: Point) -> Point {
    let ab = sub(b, a);
    let t = dot(sub(p, a), ab) / dot(ab, ab).max(1e-9);
    add(a, ab, t.clamp(0., 1.))
}
#[cfg(test)]
mod tests {
    use super::*;
    fn near(a: Point, b: Point) -> bool {
        length(sub(a, b)) < 1e-4
    }
    #[test]
    fn turns_do_what_they_say() {
        let q = about([0., 1., 0.], std::f32::consts::FRAC_PI_2);
        assert!(near(turn(q, [0., 0., 1.]), [1., 0., 0.]));
        assert!(near(turn(then(back(q), q), [1., 2., 3.]), [1., 2., 3.]));
        let (a, b) = (unit([1., 2., -1.]), unit([-0.3, 0.1, 0.8]));
        assert!(near(turn(between(a, b), a), b));
        assert!(near(turn(between(a, a.map(|v| -v)), a), a.map(|v| -v)));
        for (along, side) in [(a, b), ([0., -1., 0.], [1., 0., 0.]), ([0., 0., -1.], a)] {
            let f = frame(along, side);
            assert!(near(turn(f, [0., 1., 0.]), along), "{along:?}");
            assert!(dot(turn(f, [1., 0., 0.]), side) > 0.)
        }
        let both = then(about([1., 0., 0.], 0.4), about([0., 1., 0.], 1.1));
        assert!(near(turn(twist(both, [0., 1., 0.]), [1., 0., 0.]), {
            turn(about([0., 1., 0.], 1.1), [1., 0., 0.])
        }));
    }
}
