"""Tests of the check targets that the public macros of a language declare."""

load("@bazel_skylib//lib:unittest.bzl", "asserts")
load("//core/quality:sources.bzl", "CAPABILITIES")
load(":config_subject.bzl", "config_subject", "subject_results")
load(":defs.bzl", "target_test")

visibility(["//..."])

def _results_impl(env, target):
    asserts.equals(env, env.ctx.attr.results, sorted([f.basename for f in subject_results(target).to_list()]))

_results_test = target_test(_results_impl, attrs = {"results": attr.string_list(doc = "The result files of the check target.")})

def declared_check_kinds(owner):
    """Returns the kinds of check that the owner has a target for."""
    return [kind for kind in sorted(CAPABILITIES) if native.existing_rule(owner + "." + kind) != None]

def check_results_tests(name, families, owner = None, target = None, config = None, **kwargs):
    """Checks that each check target of the owner runs the tools of these families on the target, under one TEST_CONFIGS entry when config names it, and returns the names of the tests."""
    owner = owner or name
    tests = []
    for kind, ran in families.items():
        tests.append(name + "_" + kind + "_results")
        check = ":" + owner + "." + kind
        if config:
            config_subject(
                name = tests[-1] + "_subject",
                config = config,
                tags = ["manual"],
                target = check,
                testonly = True,
                visibility = ["//visibility:private"],
            )
            check = ":" + tests[-1] + "_subject"
        _results_test(
            name = tests[-1],
            size = "small",
            results = sorted([(target or owner) + "-real-" + kind + ("" if family == "core" else "-" + family) + ".pb" for family in ran]),
            target_under_test = check,
            **kwargs,
        )
    return tests
