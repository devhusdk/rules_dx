//! Nested bazel shim.
use std::process::ExitCode;

fn main() -> ExitCode {
    u8::try_from(dx_nested::shim_main()).map_or(
        ExitCode::FAILURE,
        ExitCode::from,
    )
}
