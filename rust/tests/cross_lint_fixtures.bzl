"""Cross lint binaries over one Rust target for some hosts, run from Linux by the cross lint test."""

load("//rust/private/quality:host.bzl", "CLIPPY_ALL_HOSTS_CONFIG", "CLIPPY_CANONICAL_HOST")
load("//rust/private/quality:lint_test.bzl", "cross_lint_binary")
load("//rust/private/quality:target_lint.bzl", "clippy_debt", "clippy_host")

def cross_lint_fixture(name, target, hosts):
    """Declares name, the cross lint binaries of target for each of hosts, and name_env, their clippy env files in the same order."""
    label = Label(target)
    key = "%s:%s" % (label.package, label.name)
    binaries = []
    for host in hosts:
        binary = "%s_%s" % (name, host)
        cross_lint_binary(
            name = binary,
            testonly = True,
            canonical_host = CLIPPY_CANONICAL_HOST,
            config = CLIPPY_ALL_HOSTS_CONFIG,
            debt = clippy_debt(key),
            debt_key = key,
            host = clippy_host(),
            host_test = "//%s:%s_lint_test" % (label.package, label.name),
            lint_host = host,
            target_compatible_with = ["@platforms//os:linux"],
            targets = [target],
        )
        binaries.append(":" + binary)
    native.filegroup(
        name = name,
        testonly = True,
        srcs = binaries,
    )
    native.filegroup(
        name = name + "_env",
        testonly = True,
        srcs = binaries,
        output_group = "clippy_env",
    )
