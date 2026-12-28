#![feature(test)]

extern crate test as libtest;

use std::env;
use std::io::{self, Write as _};
use std::process;

pub use libtest::*;

const BINARY_PREFIX: &str = "CARGO_BIN_EXE_";

const FAILURE: i32 = 101;

#[inline]
pub fn test_main_static(tests: &[&TestDescAndFn]) {
    require_tests(tests);
    resolve_binaries();
    libtest::test_main_static(tests);
}

#[inline]
pub fn test_main_static_abort(tests: &[&TestDescAndFn]) {
    require_tests(tests);
    resolve_binaries();
    libtest::test_main_static_abort(tests);
}

fn require_tests(tests: &[&TestDescAndFn]) {
    if !tests.is_empty() || env::var_os("DX_ALLOW_EMPTY_TESTS").is_some() {
        return;
    }
    let target = env::var("TEST_TARGET").unwrap_or_else(|_| "This target".to_owned());
    drop(writeln!(
        io::stderr(),
        "{target} contains no tests. Add one, or remove the target."
    ));
    process::exit(FAILURE);
}

fn resolve_binaries() {
    let Ok(dir) = env::current_dir() else {
        return;
    };
    for (name, path) in env::vars_os() {
        if name.to_string_lossy().starts_with(BINARY_PREFIX) {
            // SAFETY: this runs before libtest starts a thread, so nothing else reads the environment.
            unsafe { env::set_var(name, dir.join(path)) };
        }
    }
}
