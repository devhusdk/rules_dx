"""Transition that builds one dependency edge without coverage instrumentation, with the coverage-only options at their defaults so the edge shares the uninstrumented configuration."""

visibility(["//android/...", "//apple/...", "//cli/...", "//core/...", "//d/...", "//dotnet/...", "//haskell/...", "//ocaml/...", "//php/...", "//qt/...", "//rego/...", "//rust/...", "//swift/...", "//tools/...", "//zig/..."])

_COVERAGE = "//command_line_option:collect_code_coverage"

_FILTER = "//command_line_option:instrumentation_filter"

_TEST_TARGETS = "//command_line_option:instrument_test_targets"

_DEFAULT_FILTER = "-/javatests[/:],-/test/java[/:]"

_SETTINGS = [_COVERAGE, _FILTER, _TEST_TARGETS]

def _no_coverage_transition_impl(settings, _attr):
    if not settings[_COVERAGE]:
        return {name: settings[name] for name in _SETTINGS}
    return {_COVERAGE: False, _FILTER: _DEFAULT_FILTER, _TEST_TARGETS: False}

no_coverage_transition = transition(
    implementation = _no_coverage_transition_impl,
    inputs = _SETTINGS,
    outputs = _SETTINGS,
)
