"""Tests of the notes for the Zig files that `dx typecheck` does not check."""

load("//core/testing:defs.bzl", "skip_notes_test")
load("//zig/private/quality:zig.bzl", "real_zig_typecheck_aspect")

visibility("private")

_notes_test = skip_notes_test(real_zig_typecheck_aspect, flags = {"//config:workspace": "//core/quality/tests/fixtures/consumer_policy:shared_policy"})

def zig_skip_notes_tests(name, **kwargs):
    """Declares the tests that unchecked Zig files are named with a reason and that checked ones give no note."""
    _notes_test(
        name = name + "_library",
        notes = ["zig on zig/tests/fixtures/hello/greet.zig: skipped, it does not check a library on its own; nothing to do if a zig_binary or zig_test uses these files, otherwise add a zig_test that uses them\n"],
        target_under_test = "//zig/tests/fixtures/hello:greet",
        **kwargs,
    )
    _notes_test(
        name = name + "_build_script",
        notes = ["zig on zig/tests/fixtures/build_runner/build.zig: skipped, nothing to do; `zig build` compiles this file and dx does not run it\n"],
        target_under_test = "//zig/tests/fixtures/build_runner:build_script",
        **kwargs,
    )
    _notes_test(
        name = name + "_binary",
        target_under_test = "//zig/tests/fixtures/hello",
        **kwargs,
    )
    native.test_suite(name = name, tests = [name + "_library", name + "_build_script", name + "_binary"])
