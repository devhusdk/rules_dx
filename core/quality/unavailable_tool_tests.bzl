"""Tests that a tool with no build names the platform and the recorded reason."""

load("@bazel_skylib//lib:unittest.bzl", "asserts")
load("//cli/prebuilt:tools.bzl", "PYTHON_BUNDLE_TOOLS", "TOOLS")
load("//core:platform_analysistest.bzl", "platform_target_test")
load("//core/modules:platforms.bzl", "HOST_PLATFORMS")
load("//core/quality/reasons:defs.bzl", "recorded_reasons")
load("//core/testing:defs.bzl", "expect_equal", "load_tests")
load(":unavailable_tool.bzl", "DxUnavailableToolInfo", "unavailable_message")

visibility(["//core/quality/tests"])

_RECORDED = struct(
    langs = {"ocaml": "no OCaml"},
    platform = "windows_arm64",
    platform_reason = "not qualified",
    tools = {"zanuda": "no .cmt files"},
)

def _gives_no_reason(tool, host):
    return "Reason: " not in unavailable_message(struct(**recorded_reasons(host)), tool)

def _message_checks():
    return [
        expect_equal("the reason a stub declares wins", unavailable_message(_RECORDED, "zanuda", "ocaml", {"windows_arm64": "no wheel"}), "not supported on windows_arm64. Reason: no wheel"),
        expect_equal("the reason of the tool wins over its language", unavailable_message(_RECORDED, "zanuda", "ocaml"), "not supported on windows_arm64. Reason: no .cmt files"),
        expect_equal("a tool with no reason gives the one of its language", unavailable_message(_RECORDED, "odoc", "ocaml"), "not supported on windows_arm64. Reason: no OCaml"),
        expect_equal("a reason declared for another platform is not used", unavailable_message(_RECORDED, "odoc", reasons = {"macos_x86_64": "no wheel"}), "not supported on windows_arm64. Reason: not qualified"),
        expect_equal("a platform that is no host has no name to give", unavailable_message(struct(langs = {}, platform = "", platform_reason = "", tools = {}), "odoc"), "unavailable on this execution platform"),
        expect_equal(
            "every python tool gives a reason on each host it has no bundle for",
            [
                (name, host)
                for name, tool in PYTHON_BUNDLE_TOOLS.items()
                for host in HOST_PLATFORMS
                if host not in TOOLS[name].platforms and _gives_no_reason(tool.launcher, host)
            ],
            [],
        ),
    ]

_message_tests = load_tests(_message_checks)

def _stub_impl(env, target):
    want = "not supported on windows_arm64. Reason: " + recorded_reasons("windows_arm64")["tools"]["zanuda"]
    asserts.equals(env, want, target[DxUnavailableToolInfo].message)

_stub_test = platform_target_test(
    _stub_impl,
    config_settings = {"//command_line_option:platforms": str(Label("//tools/platforms:windows_arm64"))},
)

def unavailable_tool_tests(name):
    """Declares the message tests and the analysis test of the zanuda tool on Windows arm64."""
    _message_tests(name = name + "_message")
    _stub_test(
        name = name + "_stub",
        size = "small",
        target_under_test = "//ocaml/private/quality:zanuda_tool",
    )
    native.test_suite(name = name, tests = [name + "_message", name + "_stub"])
