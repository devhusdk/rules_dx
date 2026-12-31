"""Runs a check target and checks its result file for strings."""

load("@bazel_skylib//lib:shell.bzl", "shell")
load("//core:native_test.bzl", "native_test")
load("//core/testing:config_subject.bzl", "config_results")

visibility(["//core/quality/testdata/..."])

def check_args(contains, absent, diagnostics = [], reported = [], clean = [], unreported = [], capability = None):
    """Returns real_result_check args, quoted because Bazel shell-tokenizes args; reported and clean only read the results of capability, if one is given."""
    scope = "/" + capability if capability else ""
    return [shell.quote("+" + s) for s in contains] + [shell.quote("-" + s) for s in absent] + [
        shell.quote("=%s:%s:%d" % (d["tool"], d["path"], d["start_byte"]))
        for d in diagnostics
    ] + [shell.quote("@%s%s:%s" % (r["tool"], scope, r["path"])) for r in reported] + [shell.quote("%%%s%s:%s" % (c["tool"], scope, c["path"])) for c in clean] + [shell.quote("!%s:%s" % (u["tool"], u["path"])) for u in unreported]

def result_text_test(name, subject, config, contains, absent, target_compatible_with = [], diagnostics = [], reported = [], clean = [], unreported = [], capability = None):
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
        args = ["$(rootpaths :" + name + "_results)"] + check_args(contains, absent, diagnostics, reported, clean, unreported, capability),
        data = [":" + name + "_results"],
        size = "small",
        tags = ["no-coverage"],
        target_compatible_with = target_compatible_with,
    )

def check_target_result_test(name, target, contains = [], clean = [], config = "shared", target_compatible_with = [], unreported = []):
    """Declares a test that greps the results of a check target of this package, and that each tool in clean ran on its path without findings, and that no tool in unreported has findings on its path; the shared policy turns on tools that are off by default."""
    result_text_test(
        name = name,
        absent = ["Fatal error"],
        clean = clean,
        config = config,
        contains = contains,
        subject = target,
        target_compatible_with = target_compatible_with,
        unreported = unreported,
    )
