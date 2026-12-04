<<<<<<< HEAD
//! Calls across the C FFI boundary and reads the build script probes.

=======
//! Fixture that calls a C library across the FFI boundary.
>>>>>>> origin/main
#![expect(
    unsafe_code,
    reason = "the fixture exists to call across the C FFI boundary"
)]

include!(concat!(env!("OUT_DIR"), "/bindings.rs"));
include!(concat!(env!("OUT_DIR"), "/build_probe.rs"));

#[cfg(has_native_call_stamp)]
const STAMP: u32 = 1;
#[cfg(not(has_native_call_stamp))]
const STAMP: u32 = 0;

<<<<<<< HEAD
/// Why a native division failed.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum DivError {
    /// The divisor was zero.
    DivisionByZero,
}

/// Reports whether the build script stamped this crate.
=======
/// Division failure.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub enum DivError {
    /// The denominator was zero.
    DivisionByZero,
}

/// Returns 1 when the build script stamped this crate.
>>>>>>> origin/main
#[inline]
#[must_use]
pub const fn stamped() -> u32 {
    STAMP
}

<<<<<<< HEAD
/// Adds two integers in native code.
=======
/// Adds two integers in C.
>>>>>>> origin/main
#[inline]
#[must_use]
pub fn add(left: i32, right: i32) -> i32 {
    // SAFETY: native_add takes plain integers and has no other preconditions.
    unsafe { native_add(left, right) }
}

<<<<<<< HEAD
/// Returns the offset selected by the native copts.
=======
/// Returns the offset selected by the C compile options.
>>>>>>> origin/main
#[inline]
#[must_use]
pub fn offset() -> i32 {
    // SAFETY: native_offset takes no arguments and has no preconditions.
    unsafe { native_offset() }
}

<<<<<<< HEAD
/// Divides in native code.
///
/// # Errors
///
/// Returns [`DivError::DivisionByZero`] when `denom` is zero.
=======
/// Divides in C.
///
/// # Errors
///
/// Returns `DivError::DivisionByZero` when `denom` is zero.
>>>>>>> origin/main
#[inline]
pub fn div(numerator: i32, denom: i32) -> Result<i32, DivError> {
    let mut err = 0_i32;
    // SAFETY: native_div takes plain integers and err is a valid i32 out-pointer.
    let value = unsafe { native_div(numerator, denom, &raw mut err) };
    if err == 0 {
        Ok(value)
    } else {
        Err(DivError::DivisionByZero)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
<<<<<<< HEAD
    use std::env::consts::ARCH;
=======
    use std::env;
>>>>>>> origin/main

    #[test]
    fn build_script_stamp_present() {
        assert_eq!(STAMP, 1_u32);
        assert_eq!(stamped(), 1_u32);
    }

    #[test]
    fn binding_version_is_pinned() {
        assert_eq!(BINDING_VERSION, 1_u32);
    }

    #[test]
    fn adds_across_the_boundary() {
        assert_eq!(add(2_i32, 3_i32), 5_i32 + offset());
    }

    #[test]
    fn offset_matches_the_selected_copts() {
        assert!(offset() == 0_i32 || offset() == 100_i32);
    }

    #[test]
    fn divides_across_the_boundary() {
        assert_eq!(div(7_i32, 2_i32), Ok(3_i32));
    }

    #[test]
    fn division_by_zero_is_an_error() {
        assert_eq!(div(1_i32, 0_i32), Err(DivError::DivisionByZero));
    }

    #[test]
    fn build_script_ran_on_the_exec_host_for_this_target() {
        assert_eq!(BUILD_SCRIPT_HOST, BUILD_SCRIPT_TARGET);
        let host_arch = BUILD_SCRIPT_HOST.split('-').next();
<<<<<<< HEAD
        assert_eq!(host_arch, Some(ARCH));
=======
        assert_eq!(host_arch, Some(env::consts::ARCH));
>>>>>>> origin/main
    }
}
