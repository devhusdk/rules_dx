"""Exposes the scalafix lint results of one target under the scalafix_aux configuration."""

load("//core/quality/testdata:config_subject.bzl", "config_results")
load("//core/quality/testdata:subject_rule.bzl", "real_subject_rule")
load("//scala/tests:scala_aspects.bzl", "real_scala_lint_aspect")

visibility(["//core/quality/testdata"])

SCALAFIX_CONFIG = "shared"

_scalafix_subject = real_subject_rule([real_scala_lint_aspect])

def scalafix_results(name, target):
    """Declares the scalafix lint results of target."""
    _scalafix_subject(name = name + "_subject", target = target, tags = ["manual"], testonly = True)
    config_results(name = name, allow_empty = True, config = SCALAFIX_CONFIG, subject = name + "_subject", tags = ["manual"], testonly = True)
