#[cfg(unix)]
extern crate alloc;

mod build_failure_launcher_tests;
mod error_boundary_launcher_tests;
mod help_launcher_tests;
mod multicall_launcher_tests;
mod startup_defaults_launcher_tests;
mod stream_output_tests;
#[cfg(unix)]
mod stream_probe_tests;
mod test_case_launcher_tests;
mod test_support;
