//! Compiles the C and C++ sources for the native_call fixture.

use std::env;
use std::error::Error;
use std::fs;
use std::io::{self, Write as _};
use std::path::{Path, PathBuf};

fn main() -> Result<(), Box<dyn Error>> {
    let mut stdout = io::stdout();
    writeln!(stdout, "cargo:rerun-if-changed=cc_build.rs")?;
    writeln!(stdout, "cargo:rerun-if-changed=native_cc.c")?;
    writeln!(stdout, "cargo:rerun-if-changed=native_cc.cc")?;
    writeln!(stdout, "cargo:rerun-if-changed=native_cc.h")?;

    cc::Build::new().file("native_cc.c").compile("native_cc_c");

    cc::Build::new()
        .cpp(true)
        .cpp_link_stdlib(None)
        .file("native_cc.cc")
        .compile("native_cc_cxx");

    let compiler = cc::Build::new().get_compiler();
    let out_dir = PathBuf::from(env::var("OUT_DIR")?);
    // The sandbox that holds the execution root differs between runs; the path below it does not.
    let exec_root = out_dir
        .ancestors()
        .find(|ancestor| ancestor.file_name().is_some_and(|name| name == "bazel-out"))
        .and_then(Path::parent);
    let found = compiler.path();
    let compiler_path = exec_root
        .and_then(|root| found.strip_prefix(root).ok())
        .unwrap_or(found);
    fs::write(
        out_dir.join("cc_probe.rs"),
        format!(
            "/// Path of the C compiler the build script found.\npub const CC_PATH: &str = {:?};\n",
            compiler_path.display().to_string()
        ),
    )?;
    Ok(())
}
