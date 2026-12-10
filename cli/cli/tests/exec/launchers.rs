#![cfg_attr(
    unix,
    expect(
        clippy::disallowed_methods,
        reason = "tests run local programs under the Bazel test timeout"
    )
)]

#[cfg(unix)]
extern crate alloc;

#[cfg(unix)]
mod build_failure_launcher_tests;
#[cfg(unix)]
mod build_slots_launcher_tests;
#[cfg(unix)]
mod error_boundary_launcher_tests;
mod help_launcher_tests;
mod startup_defaults_launcher_tests;
#[cfg(unix)]
mod stream_probe_tests;
#[cfg(unix)]
mod test_case_launcher_tests;
#[cfg(unix)]
mod test_support;
