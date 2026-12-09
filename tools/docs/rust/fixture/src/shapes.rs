//! Plane shapes measured in meters.
use core::f64::consts;

/// A circle with a radius in meters.
#[derive(Clone, Copy, Debug)]
pub struct Circle {
    /// Radius in meters.
    pub radius: f64,
}

impl Circle {
    /// Returns the area in square meters.
    #[must_use]
    #[inline]
    pub fn area(&self) -> f64 {
        consts::PI * self.radius * self.radius
    }
}

/// Returns the circle with radius one.
#[cfg(feature = "extra")]
#[must_use]
#[inline]
pub const fn unit_circle() -> Circle {
    Circle { radius: 1.0 }
}

/// Only present without the extra feature.
#[cfg(not(feature = "extra"))]
#[inline]
pub const fn without_extra() {}
