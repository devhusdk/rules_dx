"""Runs a test built for WASI preview 1 under the pinned Wasmtime."""

load("//core/quality:sources.bzl", "single_target")
load(":no_coverage.bzl", "COVERAGE_SETTINGS", "coverage_settings", "no_coverage_transition")
load(":platform.bzl", "PLATFORM_LABELS", "platforms_transition")
load(":wrapper.bzl", "dx_executable_forward_rule", "dx_forward_spec", "dx_wrap_test")

visibility(["//cc/private", "//core/tests", "//go/private", "//rust/private", "//zig/private"])

_WASI = ["wasip1", "wasip1_wasm32"]

_WEB = ["web", "web_wasm32"]

def wasi_test_error(platforms, web_rule = ""):
    """Returns why no test can run for a platforms list, or "" when one can."""
    web = [entry for entry in platforms if entry in _WEB]
    if web:
        return "nothing runs a test built for " + web[0] + ("; use " + web_rule if web_rule else "")
    wasi = [entry for entry in platforms if entry in _WASI]
    if wasi and len(wasi) < len(platforms):
        return "write one test for {} and one for the other platforms".format(wasi[0])
    return ""

def dx_is_wasi_test(rule, name, platforms, web_rule = ""):
    """Returns whether the platforms list of a test macro asks for WASI; fails when no test can run for it. web_rule names the rule that runs tests in a browser."""
    error = wasi_test_error(platforms or [], web_rule)
    if error:
        fail("{} //{}:{}: {}".format(rule, native.package_name(), name, error))
    return bool(platforms) and platforms[0] in _WASI

def _without_coverage(settings, _attr, _platforms):
    return coverage_settings(settings)

_wasi_transition = platforms_transition(
    _without_coverage,
    inputs = COVERAGE_SETTINGS,
    outputs = COVERAGE_SETTINGS,
    platforms = lambda _attr, _current: [str(PLATFORM_LABELS["wasip1_wasm32"])],
)

def _wasi_launcher(ctx):
    runner = single_target(ctx.attr._runner)[DefaultInfo]
    return struct(
        files_to_run = runner.files_to_run,
        default_runfiles = ctx.runfiles(files = [ctx.file._wasmtime]).merge_all([
            runner.default_runfiles,
            ctx.attr._wasmtime[DefaultInfo].default_runfiles,
        ]),
    )

_FILTER = "TESTBRIDGE_TEST_ONLY"

_TARGET = "TEST_TARGET"

def _wasi_run_environment(filter_argument):
    """Returns the extra_providers function with the wiring the runner reads; the guest gets the variables DX_WASI_ENV names, among them the test's label, and the files DX_WASI_DATA names, nothing else."""

    def _environment(ctx, _upstream):
        return [RunEnvironmentInfo(environment = {
            "DX_WASI_DATA": json.encode([file.short_path for file in ctx.files.data]),
            "DX_WASI_ENV": json.encode(ctx.attr.env.keys() + ctx.attr.env_inherit + [_TARGET] + ([] if filter_argument else [_FILTER])),
            "DX_WASI_FILTER_ARGUMENT": _FILTER if filter_argument else "",
            "DX_WASI_RUNTIME": ctx.file._wasmtime.short_path,
        })]

    return _environment

def dx_wasi_test_rule(language, filter_argument = False, extra_attrs = {}, **spec):
    """Creates the test forwarding rule that builds its upstream for WASI and runs the module under Wasmtime, from dx_forward_spec fields. The test harness reads --test_filter from TESTBRIDGE_TEST_ONLY, or as its last argument with filter_argument."""
    return dx_executable_forward_rule(language, "test", dx_forward_spec(
        extra_attrs = {
            "_runner": attr.label(default = Label("//tools/testing/wasi:wasi_test_runner"), executable = True, cfg = no_coverage_transition),
            "_wasmtime": attr.label(default = Label("//rust:wasmtime"), allow_single_file = True),
        } | extra_attrs,
        upstream_cfg = _wasi_transition,
        launcher = _wasi_launcher,
        extra_providers = _wasi_run_environment(filter_argument),
        **spec,
    ))

def dx_wrap_wasi_test(name, upstream_rule, forward_rule, srcs, visibility = None, upstream_kwargs = None, extra_forward_kwargs = {}, **kwargs):
    """Instantiates one upstream test plus its forwarder from dx_wasi_test_rule, which runs on the host."""
    dx_wrap_test(
        name,
        upstream_rule,
        forward_rule,
        srcs,
        visibility = visibility,
        upstream_kwargs = upstream_kwargs,
        extra_forward_kwargs = {"data": kwargs.get("data") or []} | extra_forward_kwargs,
        coverage_collector = False,
        **{key: value for key, value in kwargs.items() if key != "platforms"},
    )
