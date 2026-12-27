"""Unit tests that a tool a hook drops from a target gives a note with its files and the reason."""

load("//core/testing:defs.bzl", "expect_equal", "starlark_test")
load("//erlang/private/quality:beam.bzl", BEAM_HOOKS = "HOOKS")
load(":compile_check.bzl", "CompileCheckInfo", "compile_check_hook")
load(":family_hooks.bzl", "LISTED_ONLY")

visibility(["//core/quality/tests"])

_KEPT = {"sources": ["app/a"], "tool": "typos"}

_HOOKS = {
    "ghc": compile_check_hook("ghc"),
    "zig": compile_check_hook("zig", unchecked = "no binary uses it"),
} | BEAM_HOOKS

_REASONS = {"ghc": LISTED_ONLY, "zig": "no binary uses it"}

_CTX = struct(rule = struct(kind = "other_library"))

def _dropped(hook, tool, target = {}):
    return hook(target, _CTX, [{"sources": ["app/a"], "tool": tool}, _KEPT], "typecheck", "what", None)

def _replay(skipped):
    return {CompileCheckInfo: CompileCheckInfo(diagnostics = [], hidden_modules = [], main_function = "", scratch = [], skipped = skipped, sources = [], statuses = [], tool = "ocaml")}

def skip_notes_unit_tests(name):
    """Declares the test that each hook drops its tool from a target it cannot check and names the files and the reason."""
    checks = []
    for tool, hook in _HOOKS.items():
        dropped = _dropped(hook, tool)
        checks.append(expect_equal(tool + " leaves a target without its provider", dropped.resolved, [_KEPT]))
        checks.append(expect_equal(tool + " gives one note", len(dropped.notes), 1))
        if tool in _REASONS:
            checks.append(expect_equal(tool + " names the files and the reason", dropped.notes, ["%s on app/a: skipped, %s" % (tool, _REASONS[tool])]))
    ocaml = compile_check_hook("ocaml")
    skipped = _dropped(ocaml, "ocaml", _replay("it needs a rewriter"))
    checks.append(expect_equal("a replay that was not possible drops the tool", skipped.resolved, [_KEPT]))
    checks.append(expect_equal("a replay that was not possible gives its own reason", skipped.notes, ["ocaml on app/a: skipped, it needs a rewriter"]))
    checks.append(expect_equal("a replayed target gives no note", getattr(_dropped(ocaml, "ocaml", _replay("")), "notes", []), []))
    starlark_test(name = name, checks = checks, mode = "unit")
