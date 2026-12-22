"""Exposes the real lint aspect results of one target under the workspace configuration."""

load("//core/quality/testdata:config_subject.bzl", "config_results")
load("//core/quality/testdata:subject_rule.bzl", "real_subject_rule")
load("//java/tests:jvm_aspects.bzl", "real_jvm_lint_aspect")

visibility(["//core/quality/testdata"])

SPOTBUGS_CONFIG = "workspace"

_jvm_lint_subject = real_subject_rule([real_jvm_lint_aspect])

def spotbugs_results(name, target):
    """Declares the lint results of target."""
    _jvm_lint_subject(name = name + "_subject", target = target, tags = ["manual"], testonly = True)
    config_results(name = name, allow_empty = True, config = SPOTBUGS_CONFIG, subject = name + "_subject", tags = ["manual"], testonly = True)
