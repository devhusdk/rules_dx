"""Tests of the notes for the C# analyzers that `dx lint` and `dx typecheck` do not compile."""

load("//core/testing:defs.bzl", "skip_notes_test")
load("//dotnet/private/quality:dotnet.bzl", "real_dotnet_lint_aspect", "real_dotnet_typecheck_aspect")

visibility("private")

_FLAGS = {"//config:workspace": "//core/quality/tests/fixtures/consumer_policy:shared_policy"}

_lint_notes_test = skip_notes_test(real_dotnet_lint_aspect, flags = _FLAGS)
_typecheck_notes_test = skip_notes_test(real_dotnet_typecheck_aspect, flags = _FLAGS)

def csharp_skip_notes_tests(name, **kwargs):
    """Declares the tests that an analyzer is named with a reason and that another library gives no note."""
    tests = []
    for kind, tool, notes_test in [("lint", "roslyn", _lint_notes_test), ("typecheck", "csc", _typecheck_notes_test)]:
        for target, notes in [
            ("analyzer", [tool + " on csharp/tests/conformance/Greet.cs: skipped, the target is a compiler analyzer\n"]),
            ("greet", []),
        ]:
            tests.append("_".join([name, kind, target]))
            notes_test(
                name = tests[-1],
                notes = notes,
                target_under_test = "//csharp/tests/conformance:" + target,
                **kwargs,
            )
    native.test_suite(name = name, tests = tests)
