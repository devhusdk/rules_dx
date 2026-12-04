<<<<<<< HEAD
//! Echoes its shim name and arguments, then acts on the first argument.

use std::env;
use std::ffi::OsStr;
use std::io::{self, Read as _, Write as _};
use std::process;

fn main() -> io::Result<()> {
    let args: Vec<_> = env::args_os().skip(1).collect();
    let mut out = io::stdout().lock();
    let shim = env::var_os("DX_SHIM").unwrap_or_default();
    out.write_all(b"shim=")?;
    out.write_all(&bytes(&shim))?;
    out.write_all(b"\n")?;
=======
//! Fake dx binary that echoes its shim name and arguments.

use std::env;
use std::ffi::OsStr;
use std::io::{self, Read as _, Write as _};
use std::process;

#[expect(clippy::unwrap_used, reason = "tracked in #12395")]
fn main() {
    let args: Vec<_> = env::args_os().skip(1).collect();
    let mut out = io::stdout().lock();
    let shim = env::var_os("DX_SHIM").unwrap_or_default();
    out.write_all(b"shim=").unwrap();
    out.write_all(&bytes(&shim)).unwrap();
    out.write_all(b"\n").unwrap();
>>>>>>> origin/main
    for arg in &args {
        out.write_all(b"arg=[")?;
        out.write_all(&bytes(arg))?;
        out.write_all(b"]\n")?;
    }
<<<<<<< HEAD
    out.flush()?;
    match args.first().and_then(|first| first.to_str()) {
        Some("stdin") => {
            let mut input = Vec::new();
            let _read = io::stdin().read_to_end(&mut input)?;
            out.write_all(&input)?;
            out.flush()?;
=======
    out.flush().unwrap();
    match args.first().and_then(|first| first.to_str()) {
        Some("stdin") => {
            let mut input = Vec::new();
            let _read = io::stdin().read_to_end(&mut input).unwrap();
            out.write_all(&input).unwrap();
            out.flush().unwrap();
>>>>>>> origin/main
        }
        Some("exit") => {
            let code = args
                .get(1)
<<<<<<< HEAD
                .and_then(|code| code.to_str())
                .and_then(|code| code.parse().ok());
=======
                .and_then(|second| second.to_str())
                .and_then(|text| text.parse().ok());
>>>>>>> origin/main
            process::exit(code.unwrap_or(0_i32));
        }
        #[cfg(unix)]
        Some("kill") => {
            use std::os::unix::process::CommandExt as _;
            let err = process::Command::new("/bin/sh")
                .args(["-c", "kill -TERM $$"])
                .exec();
<<<<<<< HEAD
            writeln!(io::stderr(), "exec: {err}")?;
=======
            writeln!(io::stderr(), "exec: {err}").unwrap();
>>>>>>> origin/main
            process::abort();
        }
        _ => {}
    }
    Ok(())
}

#[cfg(unix)]
fn bytes(value: &OsStr) -> Vec<u8> {
    use std::os::unix::ffi::OsStrExt as _;
    value.as_bytes().to_vec()
}

#[cfg(not(unix))]
fn bytes(value: &OsStr) -> Vec<u8> {
    value.to_string_lossy().into_owned().into_bytes()
}
