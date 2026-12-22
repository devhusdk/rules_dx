"""Analysis tests for the platforms apple_macos_app accepts."""

load("//apple/private/macos:validate.bzl", "MACOS_COMPATIBLE_WITH")
load("//core:cells.bzl", "unsupported")
load("//core/testing:gate_test.bzl", "gate_probe", "gate_test_rule")

visibility("private")

def _make(platform):
    return gate_test_rule({"//command_line_option:platforms": str(Label("//tools/platforms:" + platform))})

_macos_arm64_test = _make("macos_arm64")
_linux_x86_64_test = _make("linux_x86_64")

def apple_macos_gate_tests(name):
    """Checks that apple_macos_app builds for macOS arm64 and names the reason elsewhere."""
    probe = name + "_probe"
    gate_probe(name = probe, gate = MACOS_COMPATIBLE_WITH, tags = ["manual"])
    _macos_arm64_test(name = name + "_macos_arm64", target_under_test = ":" + probe, expected = [], size = "small")
    _linux_x86_64_test(name = name + "_linux_x86_64", target_under_test = ":" + probe, expected = unsupported("apple"), size = "small")
    native.test_suite(
        name = name,
        tests = [
            ":" + name + "_macos_arm64",
            ":" + name + "_linux_x86_64",
        ],
    )
