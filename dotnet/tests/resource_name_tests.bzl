"""Checks the name under which a .NET assembly embeds a compiled .resx file."""

load("@bazel_skylib//lib:unittest.bzl", "asserts")
load("//core/testing:defs.bzl", "actions_test")

visibility(["//csharp/tests/conformance", "//fsharp/tests/conformance"])

def _resource_name_impl(env, actions):
    names = [
        arg.rpartition(",")[2].strip("\"")
        for action in actions
        if action.mnemonic in ["CSharpCompile", "FSharpCompile"]
        for arg in action.argv
        if "resource:" in arg and "Texts.resources" in arg
    ]
    asserts.equals(env, [env.ctx.attr.expected], names)

_resource_name_test = actions_test(_resource_name_impl, attrs = {
    "expected": attr.string(doc = "Name of the only compiled resource."),
})

_CASES = {
    "default": struct(prefix = None, kwargs = {}),
    "own": struct(prefix = "Own.Space", kwargs = {"root_namespace": "Own.Space"}),
}

def resource_name_tests(name, rules, **kwargs):
    """Checks that each rule names a .resx file after the target the user wrote, or after root_namespace."""
    tests = []
    for kind, rule in rules.items():
        for case, spec in _CASES.items():
            tests.append("_".join([name, kind, case]))
            subject = tests[-1] + "_subject"
            rule(name = subject, resources = ["Texts.resx"], tags = ["manual"], **(kwargs | spec.kwargs))
            _resource_name_test(
                name = tests[-1],
                size = "small",
                expected = (spec.prefix or subject) + ".Texts.resources",
                target_under_test = ":" + subject + "_upstream",
            )
    native.test_suite(name = name, tests = tests)
