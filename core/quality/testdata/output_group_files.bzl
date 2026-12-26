"""Lists the files that the quality and coverage aspects put in their output groups."""

load("//cc/private/quality:cc.bzl", _CC_MEMBER = "MEMBER")
load("//core/quality:coverage_sources.bzl", "dx_coverage_sources_aspect")
load("//core/quality:families/core.bzl", _BIOME_MEMBER = "BIOME_MEMBER", _CORE_MEMBER = "MEMBER")
load("//core/quality:real_core.bzl", "real_make_bundle_aspect")
load("//core/testing:defs.bzl", "coverage_subject_settings")

visibility(["//core/quality/testdata"])

_LINT_BUNDLE = real_make_bundle_aspect("lint", [_CORE_MEMBER, _BIOME_MEMBER, _CC_MEMBER])

def _covered_transition_impl(_settings, _attr):
    return coverage_subject_settings()

_covered_transition = transition(
    implementation = _covered_transition_impl,
    inputs = [],
    outputs = coverage_subject_settings().keys(),
)

def _output_group_files_impl(ctx):
    rows = {}
    for target in ctx.attr.checked + ctx.attr.covered:
        groups = target[OutputGroupInfo]
        for group in groups:
            for file in groups[group].to_list():
                rows[group + "\t" + file.path + "\n"] = True
    out = ctx.actions.declare_file(ctx.label.name + ".txt")
    ctx.actions.write(out, "".join(sorted(rows.keys())))
    return [DefaultInfo(files = depset([out]))]

output_group_files = rule(
    implementation = _output_group_files_impl,
    doc = "Writes one line per file, with its output group and its path, for the groups that the aspects add to the targets.",
    attrs = {
        "checked": attr.label_list(aspects = [_LINT_BUNDLE], doc = "Targets to lint."),
        "covered": attr.label_list(aspects = [dx_coverage_sources_aspect], cfg = _covered_transition, doc = "Targets to build with coverage."),
    },
)
