"""Unit tests that a dropped tool gives a note only when the user can act on it."""

load("//core/testing:defs.bzl", "expect_equal", "starlark_test")
load("//erlang/private/quality:beam.bzl", BEAM_HOOKS = "HOOKS")
load(":compile_check.bzl", "compile_check_hook")
load(":family_hooks.bzl", "LISTED_ONLY")

visibility(["//core/quality/tests"])

_KEPT = {"sources": ["app/a"], "tool": "typos"}

_HOOKS = {
    "ghc": compile_check_hook("ghc"),
    "zig": compile_check_hook("zig", compiled_elsewhere = True),
} | BEAM_HOOKS

_NOTES = {"ghc": ["ghc on app/a: skipped, " + LISTED_ONLY]}

def _dropped(tool):
    return _HOOKS[tool]({}, None, [{"sources": ["app/a"], "tool": tool}, _KEPT], "typecheck", "what", None)

def skip_notes_unit_tests(name):
    """Declares the test that each hook drops its tool and gives a note only where the user can act on it."""
    checks = []
    for tool in _HOOKS:
        checks.append(expect_equal(tool + " leaves a target without its provider", _dropped(tool).resolved, [_KEPT]))
        checks.append(expect_equal(tool + " notes", _dropped(tool).notes, _NOTES.get(tool, [])))
    starlark_test(name = name, checks = checks, mode = "unit")
