"""Analysis tests for the platforms that build a CMake project."""

load("//cmake/private:defs.bzl", "PROJECT_COMPATIBLE_WITH")
load("//core:cells.bzl", "unsupported")
load("//core/testing:gate_test.bzl", "gate_probe", "gate_test_rule")

visibility("private")

def _make(platform):
    return gate_test_rule({"//command_line_option:platforms": str(Label("//tools/platforms:" + platform))})

_linux_riscv64_test = _make("linux_riscv64")
_macos_arm64_test = _make("macos_arm64")

def cmake_gate_tests(name):
    """Checks that cmake_library builds a project where CMake is pinned and names the reason elsewhere."""
    probe = name + "_probe"
    gate_probe(name = probe, gate = PROJECT_COMPATIBLE_WITH, tags = ["manual"])
    _macos_arm64_test(name = name + "_macos_arm64", target_under_test = ":" + probe, expected = [], size = "small")
    _linux_riscv64_test(name = name + "_linux_riscv64", target_under_test = ":" + probe, expected = unsupported("cmake"), size = "small")
    native.test_suite(
        name = name,
        tests = [
            ":" + name + "_macos_arm64",
            ":" + name + "_linux_riscv64",
        ],
    )
