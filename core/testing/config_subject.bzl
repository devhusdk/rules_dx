"""Applies one TEST_CONFIGS entry to the subjects of a quality test."""

load("//core:no_coverage.bzl", "COVERAGE_SETTINGS", "coverage_settings")
load(":defs.bzl", "coverage_subject_settings")
load(":test_configs.bzl", "TEST_CONFIGS", "TEST_CONFIG_SETTINGS")

visibility(["//avro/...", "//core/...", "//flutter/...", "//go/...", "//php/...", "//qt/...", "//tools/..."])

def _config_transition_impl(_settings, attr):
    """Writes the settings of the configuration named by the config attribute."""
    return TEST_CONFIGS[attr.config]

config_transition = transition(
    implementation = _config_transition_impl,
    inputs = [],
    outputs = TEST_CONFIG_SETTINGS,
)

def config_attr():
    """Returns the attribute that names one TEST_CONFIGS entry."""
    return attr.string(
        doc = "Name of one TEST_CONFIGS entry.",
        mandatory = True,
        values = sorted(TEST_CONFIGS.keys()),
    )

SubjectResultsInfo = provider(
    doc = "Real aspect results of a subject's target, kept out of its output groups so dx check skips dirty fixtures.",
    fields = {
        "results": "depset of File: the dx_results output group of the target.",
    },
)

def subject_results(subject):
    """Returns the result files of a target, also when a config subject keeps them out of its output groups."""
    if SubjectResultsInfo in subject:
        return subject[SubjectResultsInfo].results
    return subject[OutputGroupInfo].dx_results

def _config_results_impl(ctx):
    files = depset(transitive = [subject_results(subject) for subject in ctx.attr.subject])
    if not ctx.attr.allow_empty and not files.to_list():
        fail("%s: no result files" % ctx.label)
    return [DefaultInfo(files = files, runfiles = ctx.runfiles(transitive_files = files))]

def _results_transition_impl(settings, attr):
    """Builds the subject as dx check does, or instrumented as the joined check of CI does."""
    return coverage_subject_settings() if attr.coverage else coverage_settings(settings)

_results_transition = transition(
    implementation = _results_transition_impl,
    inputs = COVERAGE_SETTINGS,
    outputs = COVERAGE_SETTINGS,
)

config_results = rule(
    implementation = _config_results_impl,
    cfg = _results_transition,
    doc = "Exposes the real aspect results of a subject under one configuration, without coverage because dx check lints uninstrumented code.",
    attrs = {
        "allow_empty": attr.bool(doc = "Accepts a subject without result files."),
        "config": config_attr(),
        "coverage": attr.bool(doc = "Lints an instrumented build instead, as the check that CI joins to its coverage run does."),
        "subject": attr.label(doc = "Subject that carries the results.", mandatory = True, cfg = config_transition),
    },
)

def config_subject_rule(aspects = [], providers = [], cfg = None):
    """Returns a rule that builds its target under one TEST_CONFIGS entry and forwards the listed providers."""

    def _impl(ctx):
        target = ctx.attr.target[0]
        forwarded = [target[provider] for provider in providers if provider in target]
        groups = target[OutputGroupInfo] if OutputGroupInfo in target else {}
        results = SubjectResultsInfo(results = groups["dx_results"] if "dx_results" in groups else depset())
        return [DefaultInfo(files = target[DefaultInfo].files), results] + forwarded

    return rule(
        implementation = _impl,
        doc = "Builds the target under one TEST_CONFIGS entry.",
        cfg = cfg,
        attrs = {
            "config": config_attr(),
            "target": attr.label(doc = "Target built under the entry.", mandatory = True, cfg = config_transition, aspects = aspects),
        },
    )

config_subject = config_subject_rule()
