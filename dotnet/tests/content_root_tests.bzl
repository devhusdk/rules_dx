"""Checks where a .NET binary looks for its content files when it runs."""

load("@bazel_skylib//lib:unittest.bzl", "asserts")
load("//core/testing:defs.bzl", "target_test")

visibility(["//csharp/tests/conformance", "//fsharp/tests/conformance"])

def _content_root_impl(env, target):
    environment = target[RunEnvironmentInfo].environment if RunEnvironmentInfo in target else {}
    asserts.equals(env, env.ctx.attr.expected, environment.get("DOTNET_CONTENTROOT", "unset"))

_content_root_test = target_test(_content_root_impl, attrs = {
    "expected": attr.string(doc = "Content root of the binary, or unset."),
})

_CASES = {
    "content": struct(expected = ".", kwargs = {"content_files": ["data.txt"]}),
    "own_root": struct(expected = "/srv", kwargs = {
        "content_files": ["data.txt"],
        "env": {"DOTNET_CONTENTROOT": "/srv"},
    }),
    "plain": struct(expected = "unset", kwargs = {}),
}

def content_root_tests(name, binary, static_web_assets = [], **kwargs):
    """Checks that a binary with content files or static web assets finds them beside its assembly unless env names another place."""
    cases = dict(_CASES)
    if static_web_assets:
        cases["web_assets"] = struct(expected = ".", kwargs = {"static_web_assets": static_web_assets})
    tests = []
    for case, spec in cases.items():
        subject = "_".join([name, case, "subject"])
        binary(name = subject, tags = ["manual"], **(kwargs | spec.kwargs))
        tests.append("_".join([name, case]))
        _content_root_test(
            name = tests[-1],
            size = "small",
            expected = spec.expected,
            target_under_test = ":" + subject,
        )
    native.test_suite(name = name, tests = tests)
