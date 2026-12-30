"""Tests which pin a prebuilt_pin_test takes, and runs one on a toy recipe."""

load("//core/testing:defs.bzl", "expect_equal", "starlark_test")
load(":pin.bzl", "pinned_file", "prebuilt_bytes_test", "prebuilt_pin_test")

visibility("private")

_PREBUILT = {
    "archive": {"fingerprint": {"linux_x86_64": "f"}, "inputs_sha256": "k", "release": "archive-1", "sha256": {"linux_x86_64": "a"}},
    "tool": {"release": "tool-1", "sha256": {"linux_x86_64": "b"}},
}

def _toy_build_impl(ctx):
    shipped = ctx.actions.declare_file(ctx.label.name + ".txt")
    ctx.actions.write(shipped, "abc")
    sidecar = ctx.actions.declare_file(ctx.label.name + ".txt.SOURCE")
    ctx.actions.write(sidecar, "recipe toy\n")
    return [DefaultInfo(files = depset([shipped, sidecar]))]

_toy_build = rule(
    implementation = _toy_build_impl,
    doc = "Writes the shipped file abc and a sidecar.",
)

def _toy_fingerprint_impl(ctx):
    digest = ctx.actions.declare_file(ctx.label.name + ".fingerprint")
    ctx.actions.write(digest, "abc\n")
    return [DefaultInfo(files = depset([digest]))]

_toy_fingerprint = rule(
    implementation = _toy_fingerprint_impl,
    doc = "Writes the fingerprint abc.",
)

def _toy_recipe_impl(ctx):
    return [ctx.attr.build[DefaultInfo]]

_toy_recipe = rule(
    implementation = _toy_recipe_impl,
    doc = "Builds build in the exec configuration, as a prebuilt recipe does.",
    attrs = {"build": attr.label(mandatory = True, cfg = "exec")},
)

def prebuilt_pin_tests(name):
    """Declares the unit test of pinned_file, a prebuilt_bytes_test whose pin is the published SHA-256 of abc a prebuilt_pin_test whose pinned fingerprint is that of the toy and one of an unpublished file, and the suite name of all four."""
    starlark_test(
        name = name + "_pinned_file",
        mode = "unit",
        checks = [
            expect_equal("a pinned tool has a sha256 and no key", pinned_file(_PREBUILT, "tool", "linux_x86_64"), struct(fingerprint = "", key = "", sha256 = "b")),
            expect_equal("a pinned archive has its key", pinned_file(_PREBUILT, "archive", "linux_x86_64"), struct(fingerprint = "f", key = "k", sha256 = "a")),
            expect_equal("a platform without a pin has no sha256", pinned_file(_PREBUILT, "tool", "macos_arm64"), struct(fingerprint = "", key = "", sha256 = "")),
            expect_equal("a tool without an entry has no sha256", pinned_file(_PREBUILT, "other", "linux_x86_64"), struct(fingerprint = "", key = "", sha256 = "")),
        ],
    )
    toy = name + "_toy"
    _toy_build(name = toy + "_build", tags = ["manual"])
    _toy_recipe(name = toy, build = ":" + toy + "_build", tags = ["manual"])
    sha256 = "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
    prebuilt_bytes_test(
        name = toy + "_bytes_test",
        size = "small",
        asset = toy + "_build.txt",
        pin_name = "toy",
        pinned_sha256 = sha256,
        platform = "any",
        recipe = ":" + toy,
    )
    _toy_fingerprint(name = toy + "_fingerprint", tags = ["manual"])
    prebuilt_pin_test(
        name = toy + "_pin_test",
        size = "small",
        fingerprint = ":" + toy + "_fingerprint",
        pin_name = "toy",
        pinned_fingerprint = "abc",
        pinned_sha256 = sha256,
        platform = "any",
        recipe = ":" + toy,
    )
    prebuilt_pin_test(
        name = toy + "_unpublished_pin_test",
        size = "small",
        fingerprint = ":" + toy + "_fingerprint",
        pin_name = "toy",
        pinned_fingerprint = "",
        pinned_sha256 = "",
        platform = "any",
        recipe = ":" + toy,
        unpublished_issue = 1,
    )
    native.test_suite(name = name, tests = [":" + name + "_pinned_file", ":" + toy + "_bytes_test", ":" + toy + "_pin_test", ":" + toy + "_unpublished_pin_test"])
