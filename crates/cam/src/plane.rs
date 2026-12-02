//! Small plane and vector sums the CAM commands and their views share: lengths, distances, unit
//! directions, angles and dot products, so that the engine and the UI hand their geometry to the
//! CAM crate rather than compute it themselves (`cargo xtask app-geometry`).

/// The length of the vector `(x, y)`.
pub fn length(x: f64, y: f64) -> f64 {
    x.hypot(y)
}

/// The distance between `a` and `b`.
pub fn distance(a: [f64; 2], b: [f64; 2]) -> f64 {
    (b[0] - a[0]).hypot(b[1] - a[1])
}

/// The angle of the vector `(x, y)` from +X, counter-clockwise, in radians.
pub fn angle(y: f64, x: f64) -> f64 {
    y.atan2(x)
}

/// `v` scaled to length one; `fallback` when it has no length.
pub fn unit(v: [f64; 2], fallback: [f64; 2]) -> [f64; 2] {
    let n = v[0].hypot(v[1]);
    if n > 1e-12 { [v[0] / n, v[1] / n] } else { fallback }
}

/// `v` scaled to length one, for a direction on screen; not finite when it has no length.
pub fn unit_f32(v: [f32; 2]) -> [f32; 2] {
    let n = v[0].hypot(v[1]);
    [v[0] / n, v[1] / n]
}

/// The distance between two points on screen.
pub fn distance_f32(a: [f32; 2], b: [f32; 2]) -> f32 {
    (b[0] - a[0]).hypot(b[1] - a[1])
}

/// The dot product of `a` and `b`.
pub fn dot3(a: [f64; 3], b: [f64; 3]) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sums() {
        assert_eq!(length(3.0, 4.0), 5.0);
        assert_eq!(distance([1.0, 1.0], [4.0, 5.0]), 5.0);
        assert_eq!(unit([0.0, 2.0], [1.0, 0.0]), [0.0, 1.0]);
        assert_eq!(unit([0.0, 0.0], [1.0, 0.0]), [1.0, 0.0]);
        assert_eq!(unit_f32([3.0, 4.0]), [0.6, 0.8]);
        assert_eq!(distance_f32([0.0, 0.0], [3.0, 4.0]), 5.0);
        assert_eq!(dot3([1.0, 2.0, 3.0], [4.0, 5.0, 6.0]), 32.0);
        assert!((angle(1.0, 0.0) - std::f64::consts::FRAC_PI_2).abs() < 1e-12);
    }
}
