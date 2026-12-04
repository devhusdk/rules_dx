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
    for arg in &args {
        out.write_all(b"arg=[")?;
        out.write_all(&bytes(arg))?;
        out.write_all(b"]\n")?;
    }
    out.flush()?;
    match args.first().and_then(|first| first.to_str()) {
        Some("stdin") => {
            let mut input = Vec::new();
            let _read = io::stdin().read_to_end(&mut input)?;
            out.write_all(&input)?;
            out.flush()?;
        }
        Some("exit") => {
            let code = args
                .get(1)
                .and_then(|code| code.to_str())
                .and_then(|code| code.parse().ok());
            process::exit(code.unwrap_or(0_i32));
        }
        #[cfg(unix)]
        Some("kill") => {
            use std::os::unix::process::CommandExt as _;
            let err = process::Command::new("/bin/sh")
                .args(["-c", "kill -TERM $$"])
                .exec();
            writeln!(io::stderr(), "exec: {err}")?;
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
