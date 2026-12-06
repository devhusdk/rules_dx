"""The hosts clippy lints every rules_dx Rust target for, the canonical one whose counts every other host's extras are measured against, and the hosts that lint the others under the opt-in config."""

load("//core/modules:platforms.bzl", "HOST_PLATFORMS", "PLATFORMS")

CLIPPY_CANONICAL_HOST = "linux_x86_64"

CLIPPY_ALL_HOSTS_CONFIG = "clippy_all_hosts"

CLIPPY_ALL_HOSTS_TAG = "dx-clippy-all-hosts"

CLIPPY_LINT_TAG = "dx-clippy-lint"

CLIPPY_HOSTS = {
    host: struct(
        platform = Label("//tools/platforms:" + host),
        lints_other_hosts = PLATFORMS[host]["os"] == "linux",
    )
    for host in HOST_PLATFORMS
}
