use crate::capture;
use core::time::Duration;
use dx_host_env::{Arch, host_arch as host_arch_for};
use dx_path::host::Os;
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
    Some(host_arch_for(
        Os::host(),
        Arch::parse(ARCH)?,
        &read_sysctl,
    ))
}
