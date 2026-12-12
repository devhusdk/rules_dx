use crate::capture;
use core::time::Duration;
use dx_path::host;
use dx_path::host::{Arch, Os};
use dx_path_resolve::lookup;
use std::env;
use std::env::consts::ARCH;
use std::process::Command;

const SYSCTL_TIMEOUT: Duration = Duration::from_secs(10);

#[inline]
#[must_use]
pub fn read_sysctl(key: &str) -> Option<String> {
    let path = env::var_os("PATH").unwrap_or_default();
    let joined = lookup::join_around([], &path, ["/usr/sbin".into(), "/sbin".into()]).ok()?;
    let mut command = Command::new("sysctl");
    let _configured = command.args(["-n", key]).env("PATH", joined);
    let output = capture::run_captured(&mut command, SYSCTL_TIMEOUT).ok()?;
    String::from_utf8(output.stdout).ok()
}

#[inline]
#[must_use]
pub fn host_arch() -> Option<Arch> {
    Some(host::host_arch(
        Os::host(),
        Arch::parse(ARCH)?,
        &read_sysctl,
    ))
}
