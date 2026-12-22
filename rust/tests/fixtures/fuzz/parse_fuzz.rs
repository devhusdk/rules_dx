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
