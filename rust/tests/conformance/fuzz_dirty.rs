//! Fuzz fixture with unformatted code, one rustc warning and one Clippy finding.

#![no_main]

use libfuzzer_sys::fuzz_target;

fuzz_target!(|data: &[u8]| {
    let unread = 2;
    assert!(data.len() == 0 || data.len()>0, "a length is negative");
});
