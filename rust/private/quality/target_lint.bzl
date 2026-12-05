"""Gives every rules_dx Rust target in the clippy scope a generated lint_test."""

load(":clippy_debt.bzl", "CLIPPY_DEBT", "CLIPPY_SCOPE")
load(":lint_test.bzl", "lint_test")

_HOME_REPO = Label("//:MODULE.bazel").repo_name

def in_clippy_scope(repo_name, package):
    """Whether the Rust targets of a package get a generated lint_test."""
    if repo_name != _HOME_REPO:
        return False
    return any([package == scope or package.startswith(scope + "/") for scope in CLIPPY_SCOPE])

def rust_target_lint(name):
    """Declares <name>_lint_test, which runs clippy on the in-scope Rust target name."""
    package = native.package_name()
    if not in_clippy_scope(native.repo_name(), package):
        return
    lint_test(
        name = name + "_lint_test",
        size = "small",
        targets = [":" + name],
        debt = package + ":" + name in CLIPPY_DEBT,
        visibility = ["//rust/tests:__pkg__"],
    )
