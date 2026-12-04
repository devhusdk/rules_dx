"""Analysis tests for the Zig guard switch in the lint request."""

load("@bazel_skylib//lib:unittest.bzl", "analysistest", "asserts")
load("//zig/private/quality:zig.bzl", "real_zig_lint_aspect")

_LintActionsInfo = provider(doc = "Actions of the subject under the Zig lint aspect.", fields = {"actions": "list of actions"})

def _subject_impl(ctx):
    return [_LintActionsInfo(actions = ctx.attr.target.actions)]

_subject = rule(
    implementation = _subject_impl,
    doc = "Forwards the actions of target under the Zig lint aspect.",
    attrs = {"target": attr.label(mandatory = True, aspects = [real_zig_lint_aspect])},
)

def _guard_impl(ctx):
    env = analysistest.begin(ctx)
    requests = [
        a.content
        for a in analysistest.target_under_test(env)[_LintActionsInfo].actions
        if a.mnemonic == "FileWrite" and "-real-lint" in a.outputs.to_list()[0].basename and a.outputs.to_list()[0].basename.endswith("-request.json")
    ]
    asserts.equals(env, 1, len(requests), "want one lint request")
    tools = json.decode(requests[0])["tools"] if len(requests) == 1 else {}
    asserts.equals(env, ["strict"], tools.get("zig_ast_check", {}).get("args", []))
    return analysistest.end(env)

_guard_test = analysistest.make(_guard_impl)

def zig_guard_test(name, target, size):
    """Asserts that the lint request of target turns on the guard."""
    _subject(name = name + "_subject", target = target, testonly = True)
    _guard_test(name = name, size = size, target_under_test = name + "_subject")
