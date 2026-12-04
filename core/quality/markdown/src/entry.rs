use std::fs;
// LCOV_EXCL_START - reason: thin shim, issue: 1055
/// Run process.
#[must_use]
#[inline]
pub fn run_process(args: &[String]) -> i32 {
    dx_output::init_diagnostics(false);
    crate::run_cli(
        args,
        &|path| {
            fs::read(path).map_err(|err| crate::MarkdownError::Io {
                message: err.to_string(),
            })
        },
        &mut |line| println!("{line}"),
        &mut |line| tracing::error!("{line}"),
    )
}
// LCOV_EXCL_STOP - reason: end thin shim, issue: 1055
