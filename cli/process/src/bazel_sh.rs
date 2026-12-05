use std::ffi::OsString;
use std::path::Path;

const UNIX_ROOT_ARG: &str = "-Dbazel.windows_unix_root=";

/// Bazel sh.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub enum BazelSh {
    /// Keep.
    Keep,
    /// Unset.
    Unset,
}

/// Explicit bazel sh.
#[must_use]
#[inline]
pub fn explicit(
    get: &dyn Fn(&str) -> Option<OsString>,
    read: &dyn Fn(&Path) -> Option<Vec<u8>>,
) -> Option<BazelSh> {
    let raw = get("BAZEL_SH").filter(|value| !value.is_empty())?;
    let value = raw.to_string_lossy().into_owned();
    let detected = server_unix_root(get, read).is_some_and(|root| root == value);
    Some(if detected && value.contains('\\') {
        BazelSh::Unset
    } else {
        BazelSh::Keep
    })
}

fn server_unix_root(
    get: &dyn Fn(&str) -> Option<OsString>,
    read: &dyn Fn(&Path) -> Option<Vec<u8>>,
) -> Option<String> {
    let execroot = get("BUILD_EXECROOT").filter(|value| !value.is_empty())?;
    let output_base = crate::output_base_of_execroot(Path::new(&execroot))?;
    let cmdline = read(&output_base.join("server").join("cmdline"))?;
    cmdline
        .split(|byte| *byte == 0)
        .find_map(|arg| arg.strip_prefix(UNIX_ROOT_ARG.as_bytes()))
        .map(|root| String::from_utf8_lossy(root).into_owned())
}

#[cfg(test)]
#[path = "bazel_sh_tests.rs"]
mod bazel_sh_tests;
