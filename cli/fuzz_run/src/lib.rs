mod run;
#[cfg(test)]
mod run_tests;

use std::env;
use std::process;

#[inline]
#[must_use]
pub fn main() -> process::ExitCode {
    let end = run::main_end(
        &env::args_os()
            .skip(1)
            .map(|arg| arg.to_string_lossy().into_owned())
            .collect::<Vec<_>>(),
    );
    if let Some(signal) = end.signal {
        die_by_signal(signal);
    }
    process::exit(end.code)
}

#[cfg(unix)]
fn die_by_signal(signal: i32) {
    if let Err(error) = dx_os_sys::signals::raise_default(signal) {
        dx_error::stdio::eprint_line(format_args!(
            "fuzz runner: cannot re-raise signal {signal}: {error}"
        ));
    }
}

#[cfg(not(unix))]
fn die_by_signal(_signal: i32) {}
