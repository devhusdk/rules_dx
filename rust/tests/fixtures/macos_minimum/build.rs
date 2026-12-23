//! Passes the macOS deployment target of the build script to the test.

use std::env;

fn main() -> Result<(), env::VarError> {
    let minimum = env::var("MACOSX_DEPLOYMENT_TARGET")?;
    println!("cargo:rustc-env=BUILD_SCRIPT_MACOS_MINIMUM={minimum}");
    Ok(())
}
