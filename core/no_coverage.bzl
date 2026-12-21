"""Transition that builds one dependency edge without coverage instrumentation, with the coverage-only options at their defaults so the edge shares the uninstrumented configuration."""

visibility(["//android/...", "//apple/...", "//cc/...", "//cli/...", "//core/...", "//d/...", "//dotnet/...", "//fortran/...", "//haskell/...", "//java/...", "//ocaml/...", "//php/...", "//qt/...", "//rego/...", "//rust/...", "//swift/...", "//tools/...", "//zig/..."])

_COVERAGE = "//command_line_option:collect_code_coverage"

_FILTER = "//command_line_option:instrumentation_filter"

_TEST_TARGETS = "//command_line_option:instrument_test_targets"

_DEFAULT_FILTER = "-/javatests[/:],-/test/java[/:]"

COVERAGE_SETTINGS = [_COVERAGE, _FILTER, _TEST_TARGETS]

def coverage_settings(settings, keep = False):
    """Returns the COVERAGE_SETTINGS values that keep coverage on only when keep is true, resetting the coverage-only options to their defaults when they turn it off."""
    if keep or not settings[_COVERAGE]:
        return {name: settings[name] for name in COVERAGE_SETTINGS}
    return {_COVERAGE: False, _FILTER: _DEFAULT_FILTER, _TEST_TARGETS: False}

def _no_coverage_transition_impl(settings, _attr):
    return coverage_settings(settings)

no_coverage_transition = transition(
    implementation = _no_coverage_transition_impl,
    inputs = COVERAGE_SETTINGS,
    outputs = COVERAGE_SETTINGS,
)
