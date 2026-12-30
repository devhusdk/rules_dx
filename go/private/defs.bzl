"""Minimal Go wrappers."""

load("@bazel_skylib//rules:common_settings.bzl", "BuildSettingInfo")
load("@rules_cc//cc/common:cc_common.bzl", "cc_common")
load("@rules_cc//cc/common:cc_info.bzl", "CcInfo")
load("@rules_go//go:def.bzl", _GoArchive = "GoArchive", _GoInfo = "GoInfo", _go_binary = "go_binary", _go_library = "go_library", _go_test = "go_test")
load("//cc/private/toolchain:bindings.bzl", "cc_toolchain_info")
load("//config:optional_cc.bzl", "MISSING_CC_LANGUAGE", "OPTIONAL_CC_TOOLCHAINS")
load("//core:entry.bzl", "dx_require_srcs")
load("//core:fuzz.bzl", "dx_fuzz_test")
load("//core:fuzz_bench.bzl", "dx_bench_test")
load("//core:no_coverage.bzl", "WASM_COVERAGE_ATTRS", "WASM_COVERAGE_KWARGS", "no_coverage_transition", "wasm_coverage_transition")
load("//core:platform.bzl", "moved_platform_transition", "platforms_transition")
load("//core:platform_key.bzl", "target_has", "target_is_windows", "windows_os_attr")
load("//core:wasi_test.bzl", "dx_is_wasi_test", "dx_wasi_test_rule", "dx_wrap_wasi_test")
load("//core:wrapper.bzl", "dx_executable_forward_rule", "dx_forward_spec", "dx_language_spec", "dx_lcov_merger_attr", "dx_library_forward_rule", "dx_test_forward_kwargs", "dx_warnings_flags", "dx_without_warnings_attr", "dx_wrap", "dx_wrap_binary", "dx_wrap_test")
load("//core/quality:sources.bzl", "QualitySourcesInfo", "single_target")
load("//go/private:source_specs.bzl", "GO_AND_C_SOURCE_SPECS")
load("//go/private/quality:checks.bzl", "go_checks")
load("//tools/docs/go:aspect.bzl", "GO_DOCS_ATTRS", "go_library_docs")
load(":cgo.bzl", "WINDOWS_CGO_FLAG", "cgo_toolchain_error", "missing_cgo_toolchain_error", "windows_cgo_retarget")

visibility(["//go"])

_DX_GO_LIBRARY_PROVIDES = [
    _GoInfo,
    _GoArchive,
    DefaultInfo,
    InstrumentedFilesInfo,
    QualitySourcesInfo,
]

_CGO_ATTRS = {
    "cgo": attr.bool(doc = "Whether the target uses cgo."),
    "warnings_error": attr.string(doc = "Why warnings_as_errors cannot be set on the target, or empty."),
    "_wasm32": attr.label(default = Label("@platforms//cpu:wasm32")),
    "_windows_os": windows_os_attr(),
}

def _fail_cgo_on_wasm(ctx):
    fail(str(ctx.label) + ": Go cannot use cgo on WebAssembly; remove cgo = True or build for another platform")

def _validate_warnings(ctx):
    if ctx.attr.warnings_error:
        fail(str(ctx.label) + ": " + ctx.attr.warnings_error)

def _validate_wasi_cgo(ctx):
    _validate_warnings(ctx)
    if ctx.attr.cgo:
        _fail_cgo_on_wasm(ctx)

def _validate_cgo(ctx):
    _validate_warnings(ctx)
    if not ctx.attr.cgo:
        return
    if target_has(ctx, ctx.attr._wasm32):
        _fail_cgo_on_wasm(ctx)
    info = cc_toolchain_info(ctx)
    if info == None:
        fail(str(ctx.label) + ": " + missing_cgo_toolchain_error(target_is_windows(ctx), MISSING_CC_LANGUAGE))
    err = cgo_toolchain_error(info.compiler, info.target_gnu_system_name)
    if err:
        fail(str(ctx.label) + ": " + err)

def _validate_c_archive(ctx):
    if target_is_windows(ctx) and ctx.attr._windows_cgo[BuildSettingInfo].value:
        _validate_warnings(ctx)
    else:
        _validate_cgo(ctx)

_GO = dx_language_spec(what = "go_*", quality_specs = GO_AND_C_SOURCE_SPECS, allow_files = True, toolchains = OPTIONAL_CC_TOOLCHAINS, validate = _validate_cgo, wasm = True)

_GO_C_ARCHIVE = dx_language_spec(what = "go_*", quality_specs = GO_AND_C_SOURCE_SPECS, allow_files = True, toolchains = OPTIONAL_CC_TOOLCHAINS, validate = _validate_c_archive, wasm = True)

_LIBRARY_TRANSITION = moved_platform_transition(library = True, inputs = [WINDOWS_CGO_FLAG], retarget = windows_cgo_retarget)

_EXECUTABLE_TRANSITION = moved_platform_transition(inputs = [WINDOWS_CGO_FLAG], retarget = windows_cgo_retarget)

_CGO_ARCHIVE_TRANSITION = platforms_transition(inputs = [WINDOWS_CGO_FLAG], platforms = lambda _attr, _current: [], retarget = windows_cgo_retarget)

_go_library_forward = dx_library_forward_rule(
    _GO,
    dx_forward_spec(
        provides = _DX_GO_LIBRARY_PROVIDES,
        required_providers = [(_GoInfo, "GoInfo"), (_GoArchive, "GoArchive")],
        upstream_providers = [[_GoInfo]],
        extra_attrs = _CGO_ATTRS | GO_DOCS_ATTRS,
        cfg = _LIBRARY_TRANSITION,
    ),
)

_go_binary_forward = dx_executable_forward_rule(
    _GO,
    "executable",
    dx_forward_spec(
        upstream_providers = [[_GoArchive]],
        quiet_providers = [_GoArchive],
        extra_attrs = _CGO_ATTRS | WASM_COVERAGE_ATTRS,
        upstream_cfg = wasm_coverage_transition,
        cfg = _EXECUTABLE_TRANSITION,
    ),
)

_go_linked_library_forward = dx_library_forward_rule(
    _GO,
    dx_forward_spec(
        upstream_providers = [[_GoArchive]],
        quiet_providers = [_GoArchive, CcInfo],
        runtime = "besteffort",
        extra_attrs = _CGO_ATTRS,
        cfg = _LIBRARY_TRANSITION,
    ),
)

def _c_archive_cc_info(ctx, upstream):
    infos = [upstream[CcInfo], ctx.attr._msvc_init[CcInfo]]
    return [cc_common.merge_cc_infos(cc_infos = infos)]

_go_c_archive_forward = dx_library_forward_rule(
    _GO_C_ARCHIVE,
    dx_forward_spec(
        upstream_providers = [[_GoArchive]],
        quiet_providers = [_GoArchive],
        extra_providers = _c_archive_cc_info,
        runtime = "besteffort",
        extra_attrs = _CGO_ATTRS | {
            "_msvc_init": attr.label(default = Label("//go/private:msvc_c_archive_init"), providers = [CcInfo]),
            "_windows_cgo": attr.label(default = Label("//go:windows_cgo"), providers = [BuildSettingInfo]),
        },
        upstream_cfg = _CGO_ARCHIVE_TRANSITION,
    ),
)

_LINKED_LIBRARY_MODES = ["c-archive", "c-shared", "plugin"]

def _go_test_forward_rule(kind, extra_attrs, launcher = None):
    return dx_executable_forward_rule(
        _GO,
        kind,
        dx_forward_spec(
            upstream_providers = [[_GoArchive]],
            extra_attrs = _CGO_ATTRS | extra_attrs,
            quiet_providers = [_GoArchive],
            runtime = "mandatory",
            launcher = launcher,
            cfg = _EXECUTABLE_TRANSITION,
        ),
    )

_go_forward_test = _go_test_forward_rule("test", dx_lcov_merger_attr())

_go_test_program_forward = _go_test_forward_rule("executable", {})

def _bench_launcher(ctx):
    return single_target(ctx.attr._runner)[DefaultInfo]

_go_bench_forward_test = _go_test_forward_rule(
    "test",
    extra_attrs = dx_lcov_merger_attr() | {"_runner": attr.label(default = Label("//go/private/bench:bench_run"), executable = True, cfg = no_coverage_transition)},
    launcher = _bench_launcher,
)

_go_wasi_forward_test = dx_wasi_test_rule(
    _GO,
    upstream_providers = [[_GoArchive]],
    extra_attrs = _CGO_ATTRS,
    quiet_providers = [_GoArchive],
    runtime = "mandatory",
    validate = _validate_wasi_cgo,
)

def _warn(kwargs):
    if kwargs.get("cgo", False) == True:
        return dx_warnings_flags(kwargs, "copts", ["-Werror"])
    return dx_without_warnings_attr(kwargs)

def _warnings_error(cgo, warnings_as_errors):
    if type(cgo) == "select":
        return "warnings_as_errors = True does not work when cgo is a select. Remove it and add -Werror to copts in a select with the same conditions" if warnings_as_errors else ""
    if not cgo and warnings_as_errors != None:
        return "warnings_as_errors works only with cgo = True: the Go compiler has no warnings. Remove warnings_as_errors"
    return ""

def _cgo_kwargs(kwargs):
    cgo = kwargs.get("cgo", False)
    return {
        "cgo": cgo,
        "warnings_error": _warnings_error(cgo, kwargs.get("warnings_as_errors")),
    }

def go_library(name, srcs, importpath, visibility = None, **kwargs):
    """Minimal wrapper over go_library."""
    forward_kwargs = _cgo_kwargs(kwargs)
    kwargs = _warn(kwargs)
    dx_wrap(name, _go_library, _go_library_forward, srcs, checks = go_checks(srcs), outputs = {"docs": go_library_docs}, visibility = visibility, importpath = importpath, extra_forward_kwargs = forward_kwargs, **kwargs)

def go_binary(name, *, srcs = None, visibility = None, **kwargs):
    """Minimal wrapper over go_binary. cgo is off unless set. The c-archive, c-shared and plugin link modes build a library target."""
    forward_kwargs = _cgo_kwargs(kwargs)
    kwargs = _warn(kwargs)
    if kwargs.get("linkmode") in _LINKED_LIBRARY_MODES:
        forward = _go_c_archive_forward if kwargs["linkmode"] == "c-archive" else _go_linked_library_forward
        kwargs = {"basename": name} | kwargs
    else:
        forward = _go_binary_forward
        forward_kwargs = forward_kwargs | WASM_COVERAGE_KWARGS
    dx_wrap_binary(name, _go_binary, forward, srcs, checks = go_checks(srcs), visibility = visibility, extra_forward_kwargs = forward_kwargs, **kwargs)

def go_test(name, *, srcs = None, visibility = None, **kwargs):
    """Minimal wrapper over go_test. cgo is off unless set; passing cases are reported."""
    dx_require_srcs("go_test", name, srcs or kwargs.get("embed"))
    forward_kwargs = _cgo_kwargs(kwargs)
    kwargs = _warn(kwargs)
    if dx_is_wasi_test("go_test", name, kwargs.get("platforms")):
        dx_wrap_wasi_test(name, _go_test, _go_wasi_forward_test, srcs, checks = go_checks(srcs), visibility = visibility, extra_forward_kwargs = forward_kwargs, **kwargs)
        return
    kwargs["env"] = {"GO_TEST_WRAP_TESTV": "1"} | kwargs.get("env", {})
    dx_wrap_test(name, _go_test, _go_forward_test, srcs, checks = go_checks(srcs), visibility = visibility, extra_forward_kwargs = forward_kwargs, **kwargs)

def _go_test_program(name, srcs, visibility, **kwargs):
    forward_kwargs = _cgo_kwargs(kwargs)
    dx_wrap_binary(name, _go_test, _go_test_program_forward, srcs, checks = go_checks(srcs), visibility = visibility, extra_forward_kwargs = forward_kwargs, **_warn(kwargs))

def _fuzz_program(name, **kwargs):
    _go_test_program_forward(name = name, upstream = name + "_bin_upstream", **kwargs)

def go_fuzz_test(name, *, srcs = None, target_function = "", visibility = None, tags = None, **kwargs):
    """A test program plus a `<name>_run` runner that fuzzes `target_function`, or the only fuzz function, for `dx fuzz`. `bazel test` does not run it."""
    dx_require_srcs("go_fuzz_test", name, srcs or kwargs.get("embed"))
    gc_goopts = (kwargs.pop("gc_goopts", None) or []) + ["-d=libfuzzer"]
    dx_fuzz_test(
        name,
        _go_test_program,
        {"gc_goopts": gc_goopts, "srcs": srcs},
        tags = tags,
        visibility = visibility,
        fuzz_rule = _fuzz_program,
        engine = "go",
        target = target_function,
        **kwargs,
    )

def _bench_runner(name, data, visibility, testonly, **kwargs):
    _go_bench_forward_test(
        name = name,
        data = data,
        testonly = testonly,
        upstream = name + "_bin_upstream",
        visibility = visibility,
        **dx_test_forward_kwargs(kwargs),
    )

def go_bench(name, *, srcs = None, visibility = None, tags = None, **kwargs):
    """A `<name>` test that runs only the Benchmark functions and writes dx-bench.json for `dx bench`."""
    dx_require_srcs("go_bench", name, srcs or kwargs.get("embed"))
    dx_bench_test(
        name,
        _go_test_program,
        _bench_runner,
        kwargs,
        tags = tags,
        visibility = visibility,
        binary_kwargs = {"srcs": srcs},
        pass_binary = True,
        argv = ["-test.bench=.", "-test.run=^$$", "-test.benchmem", "-test.count=1"],
    )
