//! Fuzz target of the parse fixture. It calls the C runtime's `abort`, which libFuzzer catches on
//! every OS: on Windows `std::process::abort` ends the process without a signal.

#![no_main]

use libfuzzer_sys::fuzz_target;

unsafe extern "C" {
    safe fn abort() -> !;
}

fuzz_target!(|data: &[u8]| {
    if data.starts_with(b"fuz") {
        abort();
    }
});
