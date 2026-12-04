//! Dispatches to a coverage or test helper named by `DX_RUNTIME_TOOL`.

use dx_error::stdio::eprint_line;
use dx_lcov::to_lcov;
use std::env;
use std::ffi::OsStr;
use std::process::ExitCode;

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

const TOOL_ENV: &str = "DX_RUNTIME_TOOL";

type Helper = fn() -> ExitCode;

fn find(tool: &OsStr) -> Option<Helper> {
    TOOLS
        .iter()
        .find(|entry| tool == entry.0)
        .map(|entry| entry.1)
}

fn main() -> ExitCode {
    let names = TOOLS
        .iter()
        .map(|entry| entry.0)
        .collect::<Vec<_>>()
        .join(", ");
    let Some(tool) = env::var_os(TOOL_ENV) else {
        eprint_line(format_args!(
            "dx-runtime: {TOOL_ENV} is not set; want one of {names}"
        ));
        return ExitCode::from(2);
    };
    let Some(run) = find(&tool) else {
        eprint_line(format_args!(
            "dx-runtime: unknown {TOOL_ENV}={}; want one of {names}",
            tool.to_string_lossy()
        ));
        return ExitCode::from(2);
    };
    run()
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
