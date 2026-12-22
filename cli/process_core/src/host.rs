use dx_host_env::{Arch, host_arch as host_arch_for};
use dx_os_sys::host::sysctl_flag;
use dx_path::host::Os;
use std::env::consts::ARCH;

#[inline]
#[must_use]
pub fn host_arch() -> Option<Arch> {
    Some(host_arch_for(Os::host(), Arch::parse(ARCH)?, &sysctl_flag))
}
