"""Runs the real aspect on a target and checks the result file for strings."""

load("@bazel_skylib//lib:shell.bzl", "shell")
load("//core:native_test.bzl", "native_test")
load("//core/quality/testdata:real_aspect_subject.bzl", "REAL_SUBJECT_BY_CLASS")
load("//core/quality/testdata:real_typecheck_subject.bzl", "real_typecheck_subject")
load("//core/quality/testdata:runner_matrix_tests.bzl", "compatible")
load("//core/testing:config_subject.bzl", "config_results")

visibility("private")

def check_args(contains, absent, diagnostics = [], reported = []):
    """Returns real_result_check args; quoted because Bazel shell-tokenizes args."""
    return [shell.quote("+" + s) for s in contains] + [shell.quote("-" + s) for s in absent] + [
        shell.quote("=%s:%s:%d" % (d["tool"], d["path"], d["start_byte"]))
        for d in diagnostics
    ] + [shell.quote("@%s:%s" % (r["tool"], r["path"])) for r in reported]

def real_result_test(name, target, file_class, config, contains = [], absent = [], diagnostics = [], reported = [], typecheck_subject = False, target_compatible_with = None, **flags):
    """Declares a test that greps the real aspect result of target under config."""
    if file_class not in REAL_SUBJECT_BY_CLASS:
        fail("%s: unknown file class %s" % (name, file_class))
    subject_rule = real_typecheck_subject if typecheck_subject else REAL_SUBJECT_BY_CLASS[file_class]
    subject_rule(name = name + "_subject", target = target, tags = ["manual"], testonly = True)
    config_results(
        name = name + "_results",
        config = config,
        subject = name + "_subject",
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
        target_compatible_with = target_compatible_with or compatible(flags),
    )
