"""The hosts clippy lints every rules_dx Rust target for, and the hosts that lint the others under the opt-in config."""

load("//core/modules:platforms.bzl", "HOST_PLATFORMS", "PLATFORMS")

visibility(["//core/quality", "//tools/ci"])

CLIPPY_ALL_HOSTS_TAG = "dx-clippy-all-hosts"

CLIPPY_LINT_TAG = "dx-clippy-lint"

CLIPPY_HOSTS = {
    host: struct(
        platform = Label("//tools/platforms:" + host),
        lints_other_hosts = PLATFORMS[host]["os"] == "linux",
    )
    for host in HOST_PLATFORMS
}
