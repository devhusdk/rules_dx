#![no_main]

use libfuzzer_sys::fuzz_target;

fuzz_target!(|name: &str| {
    assert!(
        checks_library::greet(name).ends_with(name),
        "the name is lost"
    );
});
