"""Analysis tests for the operating systems a limit of a lang.json accepts."""

load("//core:cells.bzl", "unsupported")
load("//core/platforms:limits.bzl", "limit_by_os")
load("//core/testing:gate_test.bzl", "gate_probe", "gate_test_rule")

visibility("private")

def _make(platform):
    return gate_test_rule({"//command_line_option:platforms": str(Label("//tools/platforms:" + platform))})

_linux_riscv64_test = _make("linux_riscv64")

_macos_arm64_test = _make("macos_arm64")

_macos_x86_64_test = _make("macos_x86_64")

_windows_x86_64_test = _make("windows_x86_64")

_TESTS = {
    "linux_riscv64": _linux_riscv64_test,
    "macos_arm64": _macos_arm64_test,
    "macos_x86_64": _macos_x86_64_test,
    "windows_x86_64": _windows_x86_64_test,
}

_SYSTEMS = {
    "cc_dsym": ["macos"],
    "dotnet_fuzz": ["linux", "macos"],
}

def limit_gate_tests(name):
    """Checks that a gate opens on every CPU of the limit's operating systems and names the limit elsewhere."""
    tests = []
    for limit, systems in _SYSTEMS.items():
        probe = name + "_" + limit + "_probe"
        gate_probe(name = probe, gate = limit_by_os(limit), tags = ["manual"])
        for platform, test in _TESTS.items():
            test_name = name + "_" + limit + "_on_" + platform
            test(
                name = test_name,
                size = "small",
                target_under_test = ":" + probe,
                expected = [] if platform.split("_")[0] in systems else unsupported(limit),
            )
            tests.append(":" + test_name)
    native.test_suite(name = name, tests = tests)
