use crate::{Case, footprint};

pub fn measure_warm(case: &Case) -> Result<footprint::Warm, String> {
    let dump = run_ok(
        case,
        &[
            "dump",
            "--skyframe=value",
            "--skykey_filter=^REGISTERED_TOOLCHAINS:",
        ],
        "dump registered toolchains",
    )?;
    let config = run_ok(case, &["config", "--output=json"], "config")?;
    let heap = run_ok(
        case,
        &["info", "used-heap-size-after-gc"],
        "info used-heap-size-after-gc",
    )?;
    footprint::measure_warm(&dump.stdout, &config.stdout, &heap.stdout)
}

fn run_ok(case: &Case, args: &[&str], what: &str) -> Result<dx_testing::Run, String> {
    let run = case.bazel(args);
    if run.status.code() == Some(0) {
        Ok(run)
    } else {
        Err(format!("{what}: {}", run.combined()))
    }
}
