use std::fs;

// LCOV_EXCL_START - reason: thin shim, issue: 2321
/// Run process.
#[must_use]
#[inline]
pub fn run_process(args: &[String]) -> i32 {
    crate::run_cli(
        args,
        &|path| fs::read(path),
        &mut |path, bytes| fs::write(path, bytes),
        &mut |line| println!("{line}"),
        &mut |line| eprintln!("{line}"),
    )
}
// LCOV_EXCL_STOP - reason: end thin shim, issue: 2321
