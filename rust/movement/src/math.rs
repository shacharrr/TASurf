//! Vectors and angles.

pub type Vec3 = [f64; 3];

pub fn dot(a: Vec3, b: Vec3) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

/// a + b * k
pub fn add(a: Vec3, b: Vec3, k: f64) -> Vec3 {
    [a[0] + b[0] * k, a[1] + b[1] * k, a[2] + b[2] * k]
}

pub fn scale(a: Vec3, k: f64) -> Vec3 {
    [a[0] * k, a[1] * k, a[2] * k]
}

pub fn cross(a: Vec3, b: Vec3) -> Vec3 {
    [a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0]]
}

pub fn length(a: Vec3) -> f64 {
    dot(a, a).sqrt()
}

/// Horizontal speed.
pub fn speed2d(v: Vec3) -> f64 {
    (v[0] * v[0] + v[1] * v[1]).sqrt()
}

/// The horizontal direction of a velocity, in degrees.
pub fn heading(v: Vec3) -> f64 {
    v[1].atan2(v[0]).to_degrees()
}

/// An angle in degrees as the shortest turn, from -180 to 180.
pub fn wrap(degrees: f64) -> f64 {
    (degrees + 180.0).rem_euclid(360.0) - 180.0
}
