"""Tests of the notes for the Elixir files that `dx typecheck` does not check."""

load("//core/testing:defs.bzl", "skip_notes_test")
load("//erlang/private/quality:beam.bzl", "real_erlang_typecheck_aspect")

visibility("private")

_FLAGS = {
    "//config:tool_dialyzer": "//config:tool_dialyzer_default",
    "//config:workspace": "//core/quality/tests/fixtures/consumer_policy:shared_policy",
}

_notes_test = skip_notes_test(real_erlang_typecheck_aspect, flags = _FLAGS)

def elixir_skip_notes_tests(name, **kwargs):
    """Declares the tests that unchecked Elixir files are named with a reason and that checked ones give no note."""
    _notes_test(
        name = name + "_test",
        notes = ["dialyzer on elixir/tests/fixtures/elixir_app/stock/test/ledger_test.exs elixir/tests/fixtures/elixir_app/stock/test/test_helper.exs: skipped, it checks only the modules of an erlang_app or elixir_app; put the code to check in one\nelixirc on elixir/tests/fixtures/elixir_app/stock/test/ledger_test.exs elixir/tests/fixtures/elixir_app/stock/test/test_helper.exs: skipped, it checks only the modules of an erlang_app or elixir_app; put the code to check in one\n"],
        target_under_test = "//elixir/tests/fixtures/elixir_app/stock:ledger_test",
        **kwargs,
    )
    _notes_test(
        name = name + "_app",
        target_under_test = "//elixir/tests/fixtures/elixir_app/stock",
        **kwargs,
    )
    _notes_test(
        name = name + "_library",
        target_under_test = "//elixir/tests/conformance:loose",
        **kwargs,
    )
    native.test_suite(name = name, tests = [name + "_test", name + "_app", name + "_library"])
