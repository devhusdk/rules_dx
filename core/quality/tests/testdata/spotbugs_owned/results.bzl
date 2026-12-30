"""Exposes the real lint aspect results of one target under the workspace configuration."""

load("//core/quality/testdata:subject_rule.bzl", "real_subject_rule")
load("//core/testing:config_subject.bzl", "config_results")
load("//java/tests:jvm_aspects.bzl", "real_bytecode_lint_aspect", "real_jvm_lint_aspect")

visibility(["//core/quality/testdata"])

SPOTBUGS_CONFIG = "workspace"

_lint_subject = real_subject_rule([real_jvm_lint_aspect, real_bytecode_lint_aspect])

def spotbugs_results(name, target, coverage = False):
    """Declares the lint results of target, instrumented for coverage or as dx check builds it."""
    _lint_subject(name = name + "_subject", target = target, tags = ["manual"], testonly = True)
    config_results(name = name, allow_empty = True, config = SPOTBUGS_CONFIG, coverage = coverage, subject = name + "_subject", tags = ["manual"], testonly = True)
