"""Gives every rules_dx Rust target generated lint tests that hold it to its clippy debt on this host and, from Linux, on every host."""

load("//core/modules:platforms.bzl", "HOST_PLATFORMS")
load(":clippy_debt.bzl", "CLIPPY_DEBT")
load(":host.bzl", "CLIPPY_CANONICAL_HOST")
load(":lint_test.bzl", "all_hosts_lint_test", "lint_test", "lint_update")

_HOME_REPO = Label("//:MODULE.bazel").repo_name

def clippy_debt(key):
    """Returns the host/lint=count entries CLIPPY_DEBT lists for the target key pkg:name."""
    return [
        "%s/%s=%d" % (host, lint, count)
        for host, targets in CLIPPY_DEBT.items()
        for lint, count in targets.get(key, {}).items()
    ]

def clippy_host():
    """Returns a select for the platform key of the host a lint test runs on, empty when it is not one of the HOST_PLATFORMS."""
    return select({Label("//core/env:" + host): host for host in HOST_PLATFORMS} | {"//conditions:default": ""})

def rust_target_lint(name, tags = None):
    """Declares <name>_lint_test, which runs clippy on the rules_dx Rust target name for this host, and <name>_all_hosts_lint_test, which runs it for every host from Linux; both are manual when the target is."""
    if native.repo_name() != _HOME_REPO:
        return
    key = native.package_name() + ":" + name
    common = dict(
        size = "small",
        targets = [":" + name],
        debt = clippy_debt(key),
        debt_key = key,
        host = clippy_host(),
        canonical_host = CLIPPY_CANONICAL_HOST,
        tags = ["dx-clippy-lint"] + [tag for tag in tags or [] if tag == "manual"],
        visibility = ["//:__subpackages__"],
    )
    lint_test(name = name + "_lint_test", **common)
    all_hosts_lint_test(
        name = name + "_all_hosts_lint_test",
        target_compatible_with = ["@platforms//os:linux"],
        **common
    )

def rust_lint_update(name, targets):
    """Declares name, which records the clippy debt of the Rust targets on every host in one write of the table: tools/dx run //pkg:name -- --update."""
    if native.repo_name() != _HOME_REPO:
        return
    lint_update(
        name = name,
        tests = [target + "_all_hosts_lint_test" for target in targets],
        canonical_host = CLIPPY_CANONICAL_HOST,
        tags = ["manual"],
        target_compatible_with = ["@platforms//os:linux"],
        testonly = True,
    )
