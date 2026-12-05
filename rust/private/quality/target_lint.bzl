"""Gives every rules_dx Rust target a generated lint_test that holds it to its clippy debt."""

load("//core/modules:platforms.bzl", "HOST_PLATFORMS")
load(":clippy_debt.bzl", "CLIPPY_DEBT")
load(":lint_test.bzl", "lint_test")

_HOME_REPO = Label("//:MODULE.bazel").repo_name

def clippy_debt(key):
    """Returns the host/lint=count entries CLIPPY_DEBT lists for the target key pkg:name."""
    return [
        "%s/%s=%d" % (host, lint, count)
        for host, targets in CLIPPY_DEBT.items()
        for lint, count in targets.get(key, {}).items()
    ]

def rust_target_lint(name, tags = None):
    """Declares <name>_lint_test, which runs clippy on the rules_dx Rust target name and is manual when the target is."""
    if native.repo_name() != _HOME_REPO:
        return
    key = native.package_name() + ":" + name
    lint_test(
        name = name + "_lint_test",
        size = "small",
        targets = [":" + name],
        debt = clippy_debt(key),
        debt_key = key,
        host = select({Label("//rust/private/quality:" + host): host for host in HOST_PLATFORMS} | {"//conditions:default": ""}),
        tags = [tag for tag in tags or [] if tag == "manual"],
        visibility = ["//rust/tests:__pkg__"],
    )
