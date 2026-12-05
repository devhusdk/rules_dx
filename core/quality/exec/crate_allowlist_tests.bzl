"""Analysis test that pins the crates linked into quality_exec."""

load("@bazel_skylib//lib:unittest.bzl", "analysistest", "asserts")
load("@rules_rust//rust:rust_common.bzl", "rust_common")

visibility("private")

QUALITY_EXEC_CRATES = [
    "bitflags",
    "dx_os_sys",
    "errno",
    "itoa",
    "libc",
    "linux_raw_sys",
    "memchr",
    "quality_exec",
    "rustix",
    "ryu",
    "serde",
    "serde_core",
    "serde_json",
    "windows_link",
    "windows_sys",
    "zmij",
]

def _crate_allowlist_impl(ctx):
    """Checks every crate the binary links is on the allowlist."""
    env = analysistest.begin(ctx)
    deps = analysistest.target_under_test(env)[rust_common.dep_info]
    names = sorted({crate.name: None for crate in deps.transitive_crates.to_list()}.keys())
    extra = [name for name in names if name not in QUALITY_EXEC_CRATES]
    asserts.equals(env, [], extra, "quality_exec links crates outside its allowlist")
    asserts.true(env, "serde_json" in names, "quality_exec must link serde_json: {}".format(names))
    return analysistest.end(env)

crate_allowlist_test = analysistest.make(_crate_allowlist_impl)
