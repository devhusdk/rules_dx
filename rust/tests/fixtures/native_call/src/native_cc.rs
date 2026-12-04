<<<<<<< HEAD
//! Calls the C and C++ libraries built by the cc crate.
=======
//! Calls C and C++ functions built by cc_build.rs.
>>>>>>> origin/main
#![expect(
    unsafe_code,
    reason = "the fixture exists to call across the C FFI boundary"
)]

include!(concat!(env!("OUT_DIR"), "/cc_probe.rs"));

// SAFETY: the declarations match the C and C++ signatures of the fixture library.
unsafe extern "C" {
    fn native_cc_c_value() -> i32;
    fn native_cc_cxx_value() -> i32;
}

<<<<<<< HEAD
/// Returns the value of the C library.
=======
/// Returns the value computed in C.
>>>>>>> origin/main
#[inline]
#[must_use]
pub fn c_value() -> i32 {
    // SAFETY: native_cc_c_value takes no arguments and has no preconditions.
    unsafe { native_cc_c_value() }
}

<<<<<<< HEAD
/// Returns the value of the C++ library.
=======
/// Returns the value computed in C++.
>>>>>>> origin/main
#[inline]
#[must_use]
pub fn cxx_value() -> i32 {
    // SAFETY: native_cc_cxx_value takes no arguments and has no preconditions.
    unsafe { native_cc_cxx_value() }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn calls_c_and_cxx() {
        assert_eq!(c_value(), 7_i32);
        assert_eq!(cxx_value(), 10_i32);
    }

    #[test]
    fn compiler_is_the_selected_toolchain() {
        assert!(!CC_PATH.starts_with("/usr/"), "{CC_PATH}");
        assert!(!["cc", "gcc", "c++"].contains(&CC_PATH), "{CC_PATH}");
    }
}
