<<<<<<< HEAD
//! Dispatches to a coverage or test helper named by `DX_RUNTIME_TOOL`.

use dx_error::stdio::eprint_line;
use dx_lcov::to_lcov;
=======
//! Dispatches to the runtime helper named by `DX_RUNTIME_TOOL`.

>>>>>>> origin/main
use std::env;
use std::ffi::OsStr;
use std::io::{self, Write as _};
use std::process::ExitCode;

<<<<<<< HEAD
=======
const TOOL_ENV: &str = "DX_RUNTIME_TOOL";

>>>>>>> origin/main
const TOOLS: &[(&str, Helper)] = &[
    ("android_ops", dx_android_ops::main),
    #[cfg(not(windows))]
    ("apple_ops", dx_apple_ops::main),
    ("bench_report", dx_bench_report::main),
    ("coverlet", dx_coverlet::main),
    ("d_coverage", dx_d_coverage::main),
    ("fuzz_run", dx_fuzz_run::main),
    ("hpc_coverage", dx_hpc_coverage::main),
    ("opa_test", dx_opa_test::main),
    ("php_coverage", dx_php_coverage::main),
    ("sancov", dx_sancov::main),
    ("shard_runner", dx_shard_runner::main),
    ("to_lcov", to_lcov::main),
];

<<<<<<< HEAD
const TOOL_ENV: &str = "DX_RUNTIME_TOOL";

=======
>>>>>>> origin/main
type Helper = fn() -> ExitCode;

fn find(tool: &OsStr) -> Option<Helper> {
    TOOLS
        .iter()
<<<<<<< HEAD
        .find(|entry| tool == entry.0)
        .map(|entry| entry.1)
=======
        .find(|&&(name, _)| tool == name)
        .map(|&(_, run)| run)
>>>>>>> origin/main
}

fn main() -> ExitCode {
    let names = TOOLS
        .iter()
<<<<<<< HEAD
        .map(|entry| entry.0)
        .collect::<Vec<_>>()
        .join(", ");
    let Some(tool) = env::var_os(TOOL_ENV) else {
        eprint_line(format_args!(
=======
        .map(|&(name, _)| name)
        .collect::<Vec<_>>()
        .join(", ");
    let Some(tool) = env::var_os(TOOL_ENV) else {
        drop(writeln!(
            io::stderr(),
>>>>>>> origin/main
            "dx-runtime: {TOOL_ENV} is not set; want one of {names}"
        ));
        return ExitCode::from(2);
    };
<<<<<<< HEAD
    let Some(run) = find(&tool) else {
        eprint_line(format_args!(
            "dx-runtime: unknown {TOOL_ENV}={}; want one of {names}",
            tool.to_string_lossy()
        ));
        return ExitCode::from(2);
    };
    run()
=======
    find(&tool).map_or_else(
        || {
            drop(writeln!(
                io::stderr(),
                "dx-runtime: unknown {TOOL_ENV}={}; want one of {names}",
                tool.to_string_lossy()
            ));
            ExitCode::from(2)
        },
        |run| run(),
    )
>>>>>>> origin/main
}

#[cfg(test)]
mod tests {
    use super::{TOOLS, find};
    use std::ffi::OsStr;

    #[test]
    fn every_helper_is_found_by_its_name() {
        for (name, _) in TOOLS.iter().copied() {
            assert!(find(OsStr::new(name)).is_some(), "{name}");
        }
    }

    #[test]
    fn an_unknown_or_user_name_is_not_a_helper() {
        assert!(find(OsStr::new("my_rego_test")).is_none());
        assert!(find(OsStr::new("")).is_none());
    }
}
