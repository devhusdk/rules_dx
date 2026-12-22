"""Tests that GCC fails with the unsupported-target message where it has no toolchain."""

load("//cc/private/toolchain:unavailable.bzl", "GCC_UNSUPPORTED")
load("//core:failure_test.bzl", "failure_test")
load(":identity_subject.bzl", "cc_toolchain_identity_subject")

visibility("private")

def gcc_unsupported_tests(name):
    """Declares the tests that the stub toolchain fails when used and that GCC resolves to it on musl platforms."""
    failure_test(
        name = name,
        target = "//cc/private/toolchain:gcc_unsupported_impl",
        expected_failure_substring = GCC_UNSUPPORTED,
    )
    for cpu in ["arm64", "x86_64"]:
        subject = "%s_musl_%s_subject" % (name, cpu)
        cc_toolchain_identity_subject(
            name = subject,
            compiler = "gcc",
            platforms = ["//tools/platforms:linux_%s_musl" % cpu],
            tags = ["manual"],
        )
        failure_test(
            name = "%s_musl_%s" % (name, cpu),
            target = ":" + subject,
            expected_failure_substring = GCC_UNSUPPORTED,
        )
