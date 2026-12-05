#![expect(
    unsafe_code,
    reason = "the fixture exists to call across the C FFI boundary"
)]
//! Safe wrapper over the C `abi` library used by the ABI consumer tests.

use core::ffi::{c_char, CStr};

/// The API version this wrapper was written against.
pub const API_VERSION: i32 = 1;
/// Return code for success.
pub const ERROR_OK: i32 = 0;
/// Return code for a rejected argument.
pub const ERROR_ARG: i32 = 1;
/// Return code for a full store.
pub const ERROR_FULL: i32 = 2;
/// Return code for an empty store.
pub const ERROR_EMPTY: i32 = 3;

/// Opaque handle to a C store.
#[derive(Debug, Clone, Copy)]
#[non_exhaustive]
pub enum AbiStore {}

// The declarations match the C signatures of the abi library.
unsafe extern "C" {
    fn abi_api_version() -> i32;
    fn abi_build_id() -> *const c_char;
    fn abi_arch_bits() -> i32;
    fn abi_create(api_version: i32, capacity: i32) -> *mut AbiStore;
    fn abi_destroy(store: *mut AbiStore);
    fn abi_push(store: *mut AbiStore, value: i32) -> i32;
    fn abi_pop(store: *mut AbiStore, out_value: *mut i32) -> i32;
    fn abi_len(store: *const AbiStore) -> i32;
}

/// Owning handle to a C store.
#[derive(Debug)]
pub struct Store {
    raw: *mut AbiStore,
}

impl Store {
    /// Returns the API version reported by the C library.
    #[inline]
    #[must_use]
    pub fn api_version() -> i32 {
        // SAFETY: abi_api_version has no preconditions.
        unsafe { abi_api_version() }
    }

    /// Returns the pointer width in bits reported by the C library.
    #[inline]
    #[must_use]
    pub fn arch_bits() -> i32 {
        // SAFETY: abi_arch_bits has no preconditions.
        unsafe { abi_arch_bits() }
    }

    /// Returns the build identifier of the C library.
    #[inline]
    #[must_use]
    pub fn build_id() -> String {
        // SAFETY: abi_build_id has no preconditions.
        let raw = unsafe { abi_build_id() };
        // SAFETY: abi_build_id returns a static NUL-terminated string.
        let text = unsafe { CStr::from_ptr(raw) };
        text.to_string_lossy().into_owned()
    }

    /// Creates a store, or returns `None` when the library rejects the capacity.
    #[inline]
    #[must_use]
    pub fn create(capacity: i32) -> Option<Self> {
        // SAFETY: abi_create takes plain integers and a null result is handled.
        let raw = unsafe { abi_create(API_VERSION, capacity) };
        if raw.is_null() {
            None
        } else {
            Some(Self { raw })
        }
    }

    /// Returns whether the store holds no values.
    #[inline]
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    /// Returns the number of stored values.
    #[inline]
    #[must_use]
    pub fn len(&self) -> i32 {
        // SAFETY: self.raw is a live store from abi_create.
        unsafe { abi_len(self.raw) }
    }

    /// Removes the newest value, or returns the C error code.
    ///
    /// # Errors
    ///
    /// Returns the C error code, such as `ERROR_EMPTY`, when no value is removed.
    #[inline]
    pub fn pop(&mut self) -> Result<i32, i32> {
        let mut out = 0i32;
        // SAFETY: self.raw is a live store and out is a valid i32 out-pointer.
        let rc = unsafe { abi_pop(self.raw, &raw mut out) };
        if rc == ERROR_OK {
            Ok(out)
        } else {
            Err(rc)
        }
    }

    /// Adds a value and returns the C status code.
    #[inline]
    #[must_use]
    pub fn push(&mut self, value: i32) -> i32 {
        // SAFETY: self.raw is a live store from abi_create, exclusively borrowed.
        unsafe { abi_push(self.raw, value) }
    }
}

impl Drop for Store {
    #[inline]
    fn drop(&mut self) {
        // SAFETY: self.raw came from abi_create and is destroyed once, in drop.
        unsafe { abi_destroy(self.raw) }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn version_matches_independent_pin() {
        assert_eq!(Store::api_version(), API_VERSION);
    }

    #[test]
    fn build_id_records_independent_toolchain() {
        let id = Store::build_id();
        assert!(id.contains('|'), "{id}");
        let bits = size_of::<*const ()>().saturating_mul(8);
        assert_eq!(
            Store::arch_bits(),
            i32::try_from(bits).expect("pointer width fits")
        );
    }

    #[test]
    fn owns_create_destroy_roundtrip() {
        let mut store = Store::create(2i32).expect("independent create");
        assert!(store.is_empty(), "a new store is empty");
        assert_eq!(store.push(11i32), ERROR_OK);
        assert_eq!(store.push(22i32), ERROR_OK);
        assert_eq!(store.len(), 2i32);
        assert_eq!(store.push(33i32), ERROR_FULL);
        assert_eq!(store.pop(), Ok(22i32));
        assert_eq!(store.pop(), Ok(11i32));
        assert_eq!(store.pop(), Err(ERROR_EMPTY));
    }

    #[test]
    fn rejects_bad_capacity() {
        assert!(Store::create(0i32).is_none(), "zero capacity is rejected");
        assert!(
            Store::create(-4i32).is_none(),
            "negative capacity is rejected"
        );
    }
}
