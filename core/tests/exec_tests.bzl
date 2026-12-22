"""Analysis tests for the gates that follow the registered execution platforms."""

load("//core:cells.bzl", "unsupported")
load("//core/exec:defs.bzl", "EXEC_CONSTRAINTS", "exec_only")
load("//core/testing:gate_test.bzl", "gate_probe", "gate_test_rule")

visibility("private")

def _make(exec_platform):
    return gate_test_rule({
        "//command_line_option:extra_execution_platforms": [str(Label("//core/tests:exec_gate_platform_" + exec_platform))],
        "//command_line_option:host_platform": str(Label("//tools/platforms:linux_riscv64")),
    })

_linux_x86_64_test = _make("linux_x86_64")

_macos_arm64_test = _make("macos_arm64")

_windows_x86_64_test = _make("windows_x86_64")

_EXEC_TESTS = {
    "linux_x86_64": _linux_x86_64_test,
    "macos_arm64": _macos_arm64_test,
    "windows_x86_64": _windows_x86_64_test,
}

_MATCHES = {
    "linux_x86_64": ["linux_x86_64"],
    "macos_arm64": ["macos", "macos_arm64"],
    "windows_x86_64": ["windows_x86_64"],
}

_KEYS = ["linux_arm64", "linux_x86_64", "macos", "macos_arm64", "macos_x86_64", "windows_arm64", "windows_x86_64"]

def exec_gate_tests(name):
    """Declares a test per execution platform and gate key: the gate opens only when the key matches."""
    tests = []
    for exec_platform in _EXEC_TESTS:
        native.platform(name = "exec_gate_platform_" + exec_platform, constraint_values = EXEC_CONSTRAINTS[exec_platform])
    for key in _KEYS:
        gate_probe(name = name + "_" + key + "_probe", gate = exec_only(key, "cc"), tags = ["manual"])
    for exec_platform, test in _EXEC_TESTS.items():
        for key in _KEYS:
            test_name = name + "_" + exec_platform + "_exec_" + key
            test(
                name = test_name,
                size = "small",
                target_under_test = ":" + name + "_" + key + "_probe",
                expected = [] if key in _MATCHES[exec_platform] else unsupported("cc"),
            )
            tests.append(":" + test_name)
    native.test_suite(name = name, tests = tests)
