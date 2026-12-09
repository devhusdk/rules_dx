//! An iOS static library the e2e consumer builds for the simulator.

/// Returns the number of items shared, always 1.
#[unsafe(no_mangle)]
pub extern "C" fn share_count() -> u32 {
    1
}
