"""Runs a check target and checks its result file for strings."""

load("@bazel_skylib//lib:shell.bzl", "shell")
load("//core:native_test.bzl", "native_test")
load("//core:platform_key.bzl", "platform_constraints")
load("//core/testing:config_subject.bzl", "config_results")

visibility(["//core/quality/testdata/..."])

def check_args(contains, absent, diagnostics = [], reported = []):
    """Returns real_result_check args; quoted because Bazel shell-tokenizes args."""
    return [shell.quote("+" + s) for s in contains] + [shell.quote("-" + s) for s in absent] + [
        shell.quote("=%s:%s:%d" % (d["tool"], d["path"], d["start_byte"]))
        for d in diagnostics
    ] + [shell.quote("@%s:%s" % (r["tool"], r["path"])) for r in reported]

def result_text_test(name, subject, config, contains, absent, target_compatible_with, diagnostics = [], reported = []):
    """Declares a test that greps the results of subject under config."""
    config_results(
        name = name + "_results",
        config = config,
        subject = subject,
        tags = ["manual"],
        testonly = True,
    )
    native_test(
        name = name,
        src = "//core/quality:real_result_check",
        args = ["$(rootpaths :" + name + "_results)"] + check_args(contains, absent, diagnostics, reported),
        data = [":" + name + "_results"],
        size = "small",
        tags = ["no-coverage"],
        target_compatible_with = target_compatible_with,
    )

def check_target_result_test(name, target, contains):
    """Declares a test that greps the results of a check target of this package under the shared policy, which turns on tools that are off by default."""
    result_text_test(
        name = name,
        absent = ["Fatal error"],
        config = "shared",
        contains = contains,
        subject = target,
        target_compatible_with = platform_constraints("linux_x86_64"),
    )
