#![feature(test)]

extern crate test as libtest;

use std::env;
use std::io::{self, Write as _};
use std::process;

pub use libtest::*;

const FAILURE: i32 = 101;

#[inline]
pub fn test_main_static(tests: &[&TestDescAndFn]) {
    require_tests(tests);
    libtest::test_main_static(tests);
}

#[inline]
pub fn test_main_static_abort(tests: &[&TestDescAndFn]) {
    require_tests(tests);
    libtest::test_main_static_abort(tests);
}

fn require_tests(tests: &[&TestDescAndFn]) {
    if !tests.is_empty() {
        return;
    }
    let target = env::var("TEST_TARGET").unwrap_or_else(|_| "This target".to_owned());
    drop(writeln!(
        io::stderr(),
        "{target} contains no tests. Add one, or remove the target."
    ));
    process::exit(FAILURE);
}
