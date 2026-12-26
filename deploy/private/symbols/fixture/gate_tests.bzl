"""Analysis tests for the constraints of split_debug_info, dsym and pdb targets."""

load("//core:cells.bzl", "unsupported")
load("//core/testing:gate_test.bzl", "gate_probe", "gate_test_rule")
load("//deploy/private:debug_info.bzl", "dsym", "pdb", "split_debug_info")

visibility("private")

def _make(platform):
    return gate_test_rule({"//command_line_option:platforms": str(Label("//tools/platforms:" + platform))})

_linux_x86_64_test = _make("linux_x86_64")

_macos_arm64_test = _make("macos_arm64")

_windows_x86_64_test = _make("windows_x86_64")

_TESTS = {
    "linux": _linux_x86_64_test,
    "macos": _macos_arm64_test,
    "windows": _windows_x86_64_test,
}

_MACROS = {
    "cc_dsym": struct(macro = dsym, binary = ":known_macos", os = "macos"),
    "cc_pdb": struct(macro = pdb, binary = ":known_windows", os = "windows"),
    "cc_split_debug_info": struct(macro = split_debug_info, binary = ":known", os = "linux"),
}

_CALLER = str(Label("@platforms//cpu:x86_64"))

def debug_info_gate_tests(name):
    """Checks that each macro keeps its own operating system next to the constraints of the caller."""
    tests = []
    for limit, row in _MACROS.items():
        subject = name + "_" + limit
        row.macro(
            name = subject,
            binary = row.binary,
            tags = ["manual"],
            target_compatible_with = [_CALLER],
        )
        probe = subject + "_probe"
        gate_probe(name = probe, gate = native.existing_rule(subject)["target_compatible_with"], tags = ["manual"])
        for os, test in _TESTS.items():
            test_name = subject + "_on_" + os
            test(
                name = test_name,
                size = "small",
                target_under_test = ":" + probe,
                expected = [_CALLER] + ([] if os == row.os else unsupported(limit)),
            )
            tests.append(":" + test_name)
    native.test_suite(name = name, tests = tests)
