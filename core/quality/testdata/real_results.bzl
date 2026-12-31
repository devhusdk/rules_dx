"""Runs the real aspect on a target and checks the result file for strings."""

load("//core/quality/testdata:check_target_results.bzl", "result_text_test")
load("//core/quality/testdata:real_aspect_subject.bzl", "REAL_SUBJECT_BY_CLASS")
load("//core/quality/testdata:real_typecheck_subject.bzl", "real_typecheck_subject")
load("//core/quality/testdata:runner_matrix_tests.bzl", "compatible")

visibility("private")

def real_result_test(name, target, file_class, config, capability, contains = [], absent = [], diagnostics = [], reported = [], clean = [], typecheck_subject = False, target_compatible_with = None, **flags):
    """Declares a test that greps the real aspect result of target under config."""
    if file_class not in REAL_SUBJECT_BY_CLASS:
        fail("%s: unknown file class %s" % (name, file_class))
    subject_rule = real_typecheck_subject if typecheck_subject else REAL_SUBJECT_BY_CLASS[file_class]
    subject_rule(name = name + "_subject", target = target, tags = ["manual"], testonly = True)
    result_text_test(
        name = name,
        absent = absent,
        capability = capability,
        clean = clean,
        config = config,
        contains = contains,
        diagnostics = diagnostics,
        reported = reported,
        subject = name + "_subject",
        target_compatible_with = target_compatible_with or compatible(flags),
    )
