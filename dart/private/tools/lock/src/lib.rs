mod path_packages;

use std::path::Path;

use dx_lock::{Error, MarkedSet, RESOLVER_TIMEOUT, Scratch, run_marked};
use std::env;

#[must_use]
#[inline]
pub fn pub_args(upgrade: Option<&[String]>) -> Vec<&str> {
    let mut args = vec!["--suppress-analytics", "pub"];
    match upgrade {
        None => args.push("get"),
        Some(names) => {
            args.push("upgrade");
            args.extend(names.iter().map(String::as_str));
        }
    }
    args
}

#[inline]
pub fn resolve(
    dart: &Path,
    path: Option<&Path>,
    set: &MarkedSet,
    scratch: &Scratch,
) -> Result<(), Error> {
    let work = path_packages::stage(set, scratch)?;
    let mut command = scratch.command(dart);
    let args = pub_args(set.upgrade.as_deref());
    let _output: Vec<u8> = Scratch::run(
        command
            .current_dir(&work)
            .env("PUB_CACHE", scratch.tmp().join("pub-cache"))
            .envs(path.map(|dir| ("PATH", dir)))
            .envs(env::var_os("SYSTEMROOT").map(|root| ("SYSTEMROOT", root)))
            .args(&args),
        RESOLVER_TIMEOUT,
    )?;
    if work != scratch.set() {
        path_packages::copy(&work.join(&set.lock), &scratch.set().join(&set.lock))?;
    }
    Ok(())
}

#[must_use]
#[inline]
pub fn run_process(argv: &[String]) -> i32 {
    run_marked(
        "dart_lock",
        "pub",
        ["--dart", "--chmod"],
        argv,
        |[dart, chmod], set, scratch| resolve(dart, chmod.parent(), set, scratch),
    )
}
