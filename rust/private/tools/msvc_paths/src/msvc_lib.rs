//! Crate root.
#![deny(clippy::indexing_slicing, clippy::string_slice)]
#![expect(
    clippy::disallowed_methods,
    reason = "runs local tools that exit on their own"
)]

use std::env;
use std::io::{self, Write as _};
use std::path::{self, Path};
use std::process::{Command, ExitCode};

use msvc_paths::{Rewriter, edit_args, execroot, exit_code};

fn main() -> ExitCode {
    run().unwrap_or_else(|err| {
        writeln!(io::stderr().lock(), "msvc_lib: {err}").unwrap_or_default();
        ExitCode::FAILURE
    })
}

fn run() -> io::Result<ExitCode> {
    let root = execroot(&env::current_dir()?)?;
    let rewriter = Rewriter::new(&root.to_string_lossy(), "");
    let tool = env::var_os("TARGET_AR").ok_or_else(|| io::Error::other("TARGET_AR is not set"))?;
    let ar = path::absolute(Path::new(&tool))?;
    let mut args: Vec<String> = env::args().skip(1).collect();
    edit_args(&mut args, |arg| Ok(rewriter.rewrite(arg)))?;
    for arg in &mut args {
        if let Some(file) = arg.strip_prefix('@') {
            let absolute = path::absolute(file)?;
            *arg = format!("@{}", rewriter.rewrite(&absolute.to_string_lossy()));
        }
    }
    let status = Command::new(ar).args(&args).current_dir(&root).status()?;
    Ok(exit_code(status))
}
