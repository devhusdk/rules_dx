"""Tests that a Go binary builds without a Go program that runs in the build."""

load("@bazel_skylib//lib:unittest.bzl", "analysistest", "asserts")
load("@rules_go//go:def.bzl", "GoArchive")

visibility("private")

_ExecGoInfo = provider(doc = "The Go targets below a target that are built for the exec platform.", fields = {"labels": "A depset of their labels."})

def _exec_go_impl(target, ctx):
    transitive = []
    for name in dir(ctx.rule.attr):
        if name == "_nogo":
            continue
        value = getattr(ctx.rule.attr, name)
        for dep in value if type(value) == "list" else [value]:
            if type(dep) == "Target" and _ExecGoInfo in dep:
                transitive.append(dep[_ExecGoInfo].labels)
    built_for_exec = GoArchive in target and "-exec" in ctx.bin_dir.path
    return [_ExecGoInfo(labels = depset([str(target.label)] if built_for_exec else [], transitive = transitive))]

_exec_go = aspect(
    implementation = _exec_go_impl,
    doc = "Collects the Go targets built for the exec platform, also behind generated sources, without the linter only the root module sets.",
    apply_to_generating_rules = True,
    attr_aspects = ["*"],
)

def _exec_go_tools_test_impl(ctx):
    env = analysistest.begin(ctx)
    asserts.equals(env, [], sorted(analysistest.target_under_test(env)[_ExecGoInfo].labels.to_list()), "Go targets built for the exec platform")
    return analysistest.end(env)

exec_go_tools_test = analysistest.make(
    _exec_go_tools_test_impl,
    extra_target_under_test_aspects = [_exec_go],
)
