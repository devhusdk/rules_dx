"""Analysis tests for the platforms python_fuzz_test accepts."""

load("//core:cells.bzl", "unsupported")
load("//core/testing:gate_test.bzl", "gate_probe", "gate_test_rule")
load("//python/private:defs.bzl", "FUZZ_COMPATIBLE_WITH")

visibility("private")

def _make(platform):
    return gate_test_rule({"//command_line_option:platforms": str(Label("//tools/platforms:" + platform))})

_linux_x86_64_test = _make("linux_x86_64")
_linux_arm64_test = _make("linux_arm64")
_windows_x86_64_test = _make("windows_x86_64")

def python_fuzz_gate_tests(name):
    """Checks that python_fuzz_test builds where Atheris has a wheel and names the reason elsewhere."""
    probe = name + "_probe"
    gate_probe(name = probe, gate = FUZZ_COMPATIBLE_WITH, tags = ["manual"])
    _linux_x86_64_test(name = name + "_linux_x86_64", target_under_test = ":" + probe, expected = [], size = "small")
    _linux_arm64_test(name = name + "_linux_arm64", target_under_test = ":" + probe, expected = unsupported("python_fuzz"), size = "small")
    _windows_x86_64_test(name = name + "_windows_x86_64", target_under_test = ":" + probe, expected = unsupported("python_fuzz"), size = "small")
    native.test_suite(
        name = name,
        tests = [
            ":" + name + "_linux_x86_64",
            ":" + name + "_linux_arm64",
            ":" + name + "_windows_x86_64",
        ],
    )
