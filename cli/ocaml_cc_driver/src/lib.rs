extern crate alloc;

mod compile;
#[cfg(test)]
mod compile_tests;
mod driver;
#[cfg(test)]
mod driver_tests;

mod dune;
#[cfg(test)]
mod dune_tests;
#[cfg(test)]
mod lib_tests;
mod msvc;
#[cfg(test)]
mod msvc_tests;
use std::ffi::{OsStr, OsString};
use std::path::Path;

fn is_driver(argv0: &OsStr) -> bool {
    compile::is_compile(argv0)
        || msvc::tool_of(argv0).is_some()
        || Path::new(argv0)
            .file_stem()
            .and_then(OsStr::to_str)
            .and_then(|stem| stem.strip_prefix(driver::PREFIX))
            .is_some_and(|tool| driver::TOOLS.contains(&tool))
}

#[must_use]
#[inline]
pub fn run_tool(argv0: &OsStr, args: Vec<OsString>) -> i32 {
    if compile::is_compile(argv0) {
        return exit_code(compile::run(argv0, args));
    }
    if let Some(tool) = msvc::tool_of(argv0) {
        return exit_code(msvc::run(tool, args));
    }
    exit_code(driver::run(argv0, args))
}

#[must_use]
#[inline]
pub fn run_by_argv0(argv: impl Iterator<Item = OsString>) -> Option<i32> {
    let (program, rest) = dx_path_core::program_and_args(argv)?;
    is_driver(&program).then(|| run_tool(&program, rest))
}

#[must_use]
#[inline]
pub fn run_dune(args: &[String]) -> i32 {
    exit_code(dune::run_from_args(args))
}

fn exit_code(result: Result<i32, String>) -> i32 {
    result.unwrap_or_else(|error| {
        eprintln!("ocaml_cc_driver: {error}");
        1i32
    })
}
