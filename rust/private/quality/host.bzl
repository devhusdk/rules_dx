"""The hosts clippy lints every rules_dx Rust target for, and the canonical one whose counts every other host's extras are measured against."""

load("//core/modules:platforms.bzl", "HOST_PLATFORMS", "PLATFORMS")

CLIPPY_CANONICAL_HOST = "linux_x86_64"

_CC_RS_CI_ONLY = {
    "macos": "cc-rs archives with llvm-libtool-darwin, which the minimal LLVM toolchain lacks; lint from Linux once it ships it",
    "windows": "cc-rs cannot run msvc_lib from the build-script sandbox; lint from Linux once it can",
}

CLIPPY_HOSTS = {
    host: struct(
        platform = Label("//tools/platforms:" + host),
        cc_rs_ci_only = _CC_RS_CI_ONLY.get(PLATFORMS[host]["os"]),
    )
    for host in HOST_PLATFORMS
}
