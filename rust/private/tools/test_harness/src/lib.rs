#![feature(test)]

extern crate test as libtest;

use std::env;
use std::ffi::OsString;
use std::fs;
use std::io::{self, Write as _};
use std::process;

pub use libtest::*;

const BINARY_PREFIX: &str = "CARGO_BIN_EXE_";

const PREMATURE_EXIT_FILE: &str = "TEST_PREMATURE_EXIT_FILE";

const FAILURE: i32 = 101;

#[inline]
pub fn test_main_static(tests: &[&TestDescAndFn]) {
    run(tests, libtest::test_main_static);
}

#[inline]
pub fn test_main_static_abort(tests: &[&TestDescAndFn]) {
    run(tests, libtest::test_main_static_abort);
}

fn run(tests: &[&TestDescAndFn], main: fn(&[&TestDescAndFn])) {
    require_tests(tests);
    resolve_binaries();
    let premature_exit = create_premature_exit_file();
    main(tests);
    if let Some(file) = premature_exit {
        drop(fs::remove_file(file));
    }
}

fn create_premature_exit_file() -> Option<OsString> {
    let file = env::var_os(PREMATURE_EXIT_FILE)?;
    drop(fs::write(&file, ""));
    // SAFETY: this runs before libtest starts a thread, so nothing else reads the environment.
    unsafe { env::remove_var(PREMATURE_EXIT_FILE) };
    Some(file)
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
