"""Swift wrappers that build for Linux and macOS."""

load("@bazel_skylib//rules:common_settings.bzl", "BuildSettingInfo")
load("@rules_cc//cc/common:cc_common.bzl", "cc_common")
load("@rules_cc//cc/common:cc_info.bzl", "CcInfo")
load("@rules_swift//swift:providers.bzl", "SwiftBinaryInfo", "SwiftInfo", "SwiftSymbolGraphInfo")
load("@rules_swift//swift:swift_binary.bzl", _swift_binary = "swift_binary")
load("@rules_swift//swift:swift_interop_hint.bzl", _swift_interop_hint = "swift_interop_hint")
load("@rules_swift//swift:swift_library.bzl", _swift_library = "swift_library")
load("@rules_swift//swift:swift_library_group.bzl", _swift_library_group = "swift_library_group")
load("@rules_swift//swift:swift_symbol_graph_aspect.bzl", "swift_symbol_graph_aspect")
load("@rules_swift//swift:swift_test.bzl", _swift_test = "swift_test")
load("//core:fuzz.bzl", "dx_fuzz_test", "dx_msvc_libfuzzer_linkopts")
load("//core:fuzz_bench.bzl", "dx_bench_lib", "dx_bench_test")
load("//core:msvc_crt.bzl", "dx_msvc_crt_reset_transition")
load("//core:native_coverage.bzl", "dx_native_coverage_attrs", "dx_native_coverage_toolchains", "dx_native_coverage_tools", "dx_native_test_coverage")
load("//core:native_test.bzl", "native_test", "native_test_rule")
load("//core:platform.bzl", "platforms_transition")
load("//core:wrapper.bzl", "DX_EXEC_PROVIDES", "DxProfileToolsInfo", "dx_append_flags", "dx_declare_checked", "dx_executable_forward_rule", "dx_forward_spec", "dx_language_kwargs", "dx_language_spec", "dx_lcov_merger_attr", "dx_library_forward_rule", "dx_private_dep_rule", "dx_runtime_dlls", "dx_runtime_dlls_attr", "dx_upstream", "dx_warnings_as_errors", "dx_wrap", "dx_wrap_binary", "dx_wrap_test")
load("//core/exec:binary_check.bzl", "binary_check_toolchains")
load("//core/quality:sources.bzl", "QualitySourcesInfo")
load("//swift/private:library.bzl", _swift_source_library = "swift_source_library")
load("//swift/private:module_name.bzl", "check_swift_module_names", "swift_module_name", "swift_modules_aspect")
load("//swift/private:providers.bzl", "SwiftDocsInfo")
load("//swift/private:resources.bzl", "swift_resource_kwargs")
load("//swift/private:source_specs.bzl", "SWIFT_AND_C_SOURCE_SPECS", "SWIFT_SOURCE_SPECS")
load("//swift/private/platforms:settings.bzl", "SWIFT_PLATFORM_ATTRS", "swift_linux_platforms")
load("//swift/private/platforms:support.bzl", "SWIFT_COMPATIBLE_WITH", "SWIFT_FUZZ_COMPATIBLE_WITH")
load("//swift/private/quality:checks.bzl", "SWIFT_CHECKS", "swift_library_checks")
load("//tools/docs/swift:aspect.bzl", "SWIFT_DOCS_ATTRS", "swift_library_docs")

visibility(["//swift", "//swift/private/lock", "//swift/tests"])

swift_interop_hint = _swift_interop_hint
swift_library_group = _swift_library_group

def _swift_upstream_platforms(attr, current):
    """Returns the current platform when the user listed it by label, else the Swift one for its cpu."""
    return [str(p) for p in current if str(p) in getattr(attr, "platforms", [])] or attr.swift_platforms

_FUZZ = str(Label("//swift/private:fuzz_flag"))

_SWIFT_BUILD = str(Label("//swift/private:swift_build_flag"))

def _swift_build(_settings, _attr, _platforms):
    return {_SWIFT_BUILD: True}

swift_platforms_transition = platforms_transition(
    _swift_build,
    outputs = [_SWIFT_BUILD],
    platforms = _swift_upstream_platforms,
)

def _swift_program_transition(fuzz):
    """Returns the transition of a program, which sets whether libFuzzer reads the coverage of the Swift modules it links."""

    def _fuzz(_settings, _attr, _platforms):
        return {_FUZZ: fuzz, _SWIFT_BUILD: True}

    return platforms_transition(
        _fuzz,
        outputs = [_FUZZ, _SWIFT_BUILD],
        platforms = _swift_upstream_platforms,
    )

_swift_program_platforms_transition = _swift_program_transition(fuzz = False)
_swift_fuzz_platforms_transition = _swift_program_transition(fuzz = True)
SWIFT_WINDOWS_RUNTIME_DLLS = select({
    Label("//swift/private/platforms:is_windows_aarch64"): [Label("@dx_swift_windows_aarch64//:runtime_dlls")],
    Label("//swift/private/platforms:is_windows_x86_64"): [Label("@dx_swift_windows_x86_64//:runtime_dlls")],
    "//conditions:default": [],
})
_STATIC = ["swift.static_stdlib", "-static_link_cpp_runtimes"]
_INDEX = ["swift.disable_system_index", "-swift.index_store_compress"]
_LANGUAGE = ["swift.enable_v6"] + ["swift.upcoming." + name for name in [
    "ExistentialAny",
    "ImmutableWeakCaptures",
    "InferIsolatedConformances",
    "InternalImportsByDefault",
    "MemberImportVisibility",
    "NonisolatedNonsendingByDefault",
]]

_WARNINGS = ["-strict-memory-safety", "-Wwarning", "ExplicitSendable"]

def _swift_library_providers(ctx, upstream):
    check_swift_module_names(ctx, upstream)
    graphs = upstream[SwiftSymbolGraphInfo].direct_symbol_graphs if SwiftSymbolGraphInfo in upstream else []

    # Why: a Swift rule links the runtime through its toolchain, and a second copy of it crashes the program.
    runtime = [] if ctx.attr._swift_build[BuildSettingInfo].value else [ctx.attr._swift_runtime[0][CcInfo]]
    return [
        cc_common.merge_cc_infos(cc_infos = [upstream[CcInfo]] + runtime),
        SwiftDocsInfo(graphs = graphs, srcs = [f for f in ctx.files.srcs if f.extension == "swift"]),
    ]

_SWIFT = dx_language_spec(what = "swift_*", quality_specs = SWIFT_SOURCE_SPECS, allow_files = True)

_swift_library_forward = dx_library_forward_rule(
    dx_language_spec(what = "swift_*", quality_specs = SWIFT_AND_C_SOURCE_SPECS, allow_files = True),
    dx_forward_spec(
        provides = [SwiftInfo, CcInfo, DefaultInfo, QualitySourcesInfo, SwiftDocsInfo],
        extra_providers = _swift_library_providers,
        upstream_aspects = [swift_modules_aspect, swift_symbol_graph_aspect],
        required_providers = [(SwiftInfo, "SwiftInfo")],
        upstream_providers = [[SwiftInfo]],
        extra_attrs = SWIFT_PLATFORM_ATTRS | SWIFT_DOCS_ATTRS | {
            "_swift_build": attr.label(default = Label("//swift/private:swift_build_flag")),
            "_swift_runtime": attr.label(default = Label("//swift/private:static_runtime"), cfg = swift_platforms_transition),
            "hdrs": attr.label_list(
                doc = "C and Objective-C headers of the module.",
                allow_files = True,
            ),
        },
        extra_quality_attrs = ["hdrs"],
        runtime = "besteffort",
        upstream_cfg = swift_platforms_transition,
    ),
)

def _swift_profile_tool_attrs(cfg):
    return {
        "_swift_llvm_" + tool: attr.label(default = Label("//swift/private/tools:llvm_" + tool), executable = True, allow_files = True, cfg = cfg)
        for tool in ["cov", "profdata"]
    }

def _swift_profile_tool_runfiles(ctx):
    return ctx.runfiles().merge_all([
        ctx.attr._swift_llvm_cov[DefaultInfo].default_runfiles,
        ctx.attr._swift_llvm_profdata[DefaultInfo].default_runfiles,
    ])

def _swift_executable_providers(ctx, upstream):
    check_swift_module_names(ctx, upstream)
    return [DxProfileToolsInfo(
        executable = upstream[DefaultInfo].files_to_run.executable,
        llvm_cov = ctx.executable._swift_llvm_cov,
        llvm_profdata = ctx.executable._swift_llvm_profdata,
        runfiles = _swift_profile_tool_runfiles(ctx),
    )]

def _swift_binary_forward_rule(upstream_cfg):
    return dx_executable_forward_rule(
        _SWIFT,
        "executable",
        dx_forward_spec(
            provides = DX_EXEC_PROVIDES,
            quiet_providers = [SwiftBinaryInfo, SwiftInfo],
            extra_attrs = SWIFT_PLATFORM_ATTRS | dx_runtime_dlls_attr() | _swift_profile_tool_attrs("exec"),
            extra_providers = _swift_executable_providers,
            upstream_aspects = [swift_modules_aspect],
            upstream_cfg = upstream_cfg,
            toolchains = binary_check_toolchains(),
            cfg = dx_msvc_crt_reset_transition,
            sibling_files = dx_runtime_dlls,
        ),
    )

_swift_binary_forward = _swift_binary_forward_rule(_swift_program_platforms_transition)
_swift_fuzz_binary_forward = _swift_binary_forward_rule(_swift_fuzz_platforms_transition)

def _swift_test_coverage(ctx, upstream):
    return dx_native_test_coverage(
        ctx,
        upstream,
        llvm_cov = ctx.executable._swift_llvm_cov,
        llvm_profdata = ctx.executable._swift_llvm_profdata,
        tool_runfiles = _swift_profile_tool_runfiles(ctx),
    )

def _swift_test_siblings(ctx):
    programs = {}
    for program in ctx.attr.programs:
        executable = program[DefaultInfo].files_to_run.executable
        if executable.basename in programs:
            fail("programs: {} and {} are both named {}".format(programs[executable.basename].path, executable.path, executable.basename))
        programs[executable.basename] = executable
    siblings = dx_runtime_dlls(ctx) + programs.values()
    if not siblings or not programs:
        return siblings
    upstream = dx_upstream(ctx)[DefaultInfo]
    runfiles = upstream.files_to_run.executable.basename + ".runfiles/" + ctx.workspace_name + "/"

    # Why: the copy sits one folder below the binary, so its libraries are found only through the runfiles rpath.
    return siblings + [
        (runfiles + library.short_path, library)
        for library in upstream.default_runfiles.files.to_list()
        if library.short_path.startswith("_solib_")
    ]

_SWIFT_PROGRAMS_ATTR = {
    "programs": attr.label_list(
        cfg = _swift_program_platforms_transition,
        doc = "Executables placed beside the test binary, as SwiftPM lays them out, so a test can start them.",
    ),
}

_swift_forward_test = dx_executable_forward_rule(
    _SWIFT,
    "test",
    dx_forward_spec(
        provides = DX_EXEC_PROVIDES,
        quiet_providers = [SwiftInfo],
        extra_attrs = SWIFT_PLATFORM_ATTRS | _SWIFT_PROGRAMS_ATTR | dx_runtime_dlls_attr() | dx_lcov_merger_attr() | dx_native_coverage_attrs() | _swift_profile_tool_attrs(config.exec(exec_group = "test")),
        extra_providers = _swift_executable_providers,
        upstream_aspects = [swift_modules_aspect],
        upstream_cfg = _swift_program_platforms_transition,
        coverage_providers = _swift_test_coverage,
        coverage_tools = dx_native_coverage_tools(),
        toolchains = dx_native_coverage_toolchains() + binary_check_toolchains(),
        cfg = dx_msvc_crt_reset_transition,
        sibling_files = _swift_test_siblings,
    ),
)

def swift_kwargs(kwargs):
    """Returns kwargs with the Swift platform guard appended."""
    return dx_language_kwargs(kwargs, SWIFT_COMPATIBLE_WITH)

def _swift_upstream_kwargs(kwargs):
    """Returns the swift upstream kwargs with the static, index, language mode and warnings-as-errors settings. A declared language_mode is the mode alone, as SwiftPM builds it."""
    kwargs = dict(kwargs)
    declared = kwargs.pop("language_mode", None)
    mode = declared or "6"
    rest, copts = dx_warnings_as_errors(kwargs, ["-warnings-as-errors"])
    _, features = dx_warnings_as_errors(kwargs, ["treat_warnings_as_errors"])

    # Why: the last flag wins, so a warning group enabled after -warnings-as-errors stays a warning.
    strict = mode == "6"
    out = dx_append_flags(rest, "copts", _WARNINGS + ["-strict-concurrency=complete"] if strict else _LANGUAGE_MODES[mode].copts)
    out = dx_append_flags(out, "copts", copts)
    return dx_append_flags(dx_append_flags(out, "features", features), "features", _STATIC + _INDEX + (_LANGUAGE_MODES[mode].features if declared else _LANGUAGE))

def swift_library(name, srcs = None, visibility = None, **kwargs):
    """Wraps swift_library and builds it with the pinned Swift."""
    kwargs = swift_kwargs(kwargs)
    kwargs["module_name"] = kwargs.get("module_name") or swift_module_name(name)
    written = srcs
    srcs, kwargs = swift_resource_kwargs(name, srcs, kwargs)
    upstream_kwargs = _swift_upstream_kwargs(kwargs)
    kwargs.pop("language_mode", None)
    _wrap_library(name, srcs, visibility, upstream_kwargs, kwargs, checks = swift_library_checks(kwargs.get("hdrs")), outputs = {"docs": swift_library_docs}, quality_srcs = written)

_LANGUAGE_MODES = {
    "4": struct(copts = ["-swift-version", "4"], features = []),
    "4.2": struct(copts = ["-swift-version", "4.2"], features = []),
    "5": struct(copts = [], features = []),
    "6": struct(copts = [], features = ["swift.enable_v6"]),
}

def _package_copts(settings):
    return _LANGUAGE_MODES[settings["language_mode"]].copts + settings.get("copts", []) + ["-D" + define for define in settings.get("defines", [])]

def _package_linkopts(settings):
    return settings.get("linkopts", [])

def _package_features(settings):
    return (
        _LANGUAGE_MODES[settings["language_mode"]].features +
        ["swift.upcoming." + feature for feature in settings.get("upcoming_features", [])] +
        ["swift.experimental." + feature for feature in settings.get("experimental_features", [])]
    )

def _package_flags(settings, flags):
    variants = settings.get("variants")
    if not variants:
        return flags(settings)
    return select({
        Label("//swift/private/platforms:" + variant): flags(variant_settings)
        for variant, variant_settings in variants.items()
    })

def swift_source_library(name, **kwargs):
    """Owns Swift files that no other target compiles, such as Package.swift, for dx format and dx lint. It compiles nothing, so dx typecheck finds nothing in it."""
    dx_declare_checked(_swift_source_library, name = name, checks = SWIFT_CHECKS, **swift_kwargs(kwargs))

def swift_package_library(name, srcs, settings, visibility = None, **kwargs):
    """A target of a SwiftPM package, built with the settings its Package.swift declares, as the lock records them."""
    written = srcs
    srcs, kwargs = swift_resource_kwargs(name, srcs, swift_kwargs(kwargs), bundle = "%s_%s" % (kwargs.get("package_name"), name))
    upstream_kwargs = dx_append_flags(kwargs, "copts", _package_flags(settings, _package_copts))
    upstream_kwargs = dx_append_flags(upstream_kwargs, "copts", ["-DSWIFT_PACKAGE", "-suppress-warnings"])
    upstream_kwargs = dx_append_flags(upstream_kwargs, "linkopts", _package_flags(settings, _package_linkopts))
    upstream_kwargs = dx_append_flags(upstream_kwargs, "features", _package_flags(settings, _package_features))
    upstream_kwargs = dx_append_flags(upstream_kwargs, "features", _STATIC + _INDEX)
    _wrap_library(name, srcs, visibility, upstream_kwargs, kwargs, quality_srcs = written)

_FUZZ_COPTS = ["-sanitize=fuzzer,address"]

_WINDOWS_FUZZ_COPTS = ["-Xfrontend", "-sanitize=fuzzer"]

def _wrap_library(name, srcs, visibility, upstream_kwargs, kwargs, checks = None, outputs = None, quality_srcs = None):
    upstream_kwargs = dx_append_flags(upstream_kwargs, "copts", select({
        Label("//swift/private:fuzz_windows_libfuzzer"): _WINDOWS_FUZZ_COPTS,
        Label("//swift/private:fuzz_windows"): [],
        Label("//swift/private:fuzz"): _FUZZ_COPTS,
        "//conditions:default": [],
    }))
    dx_wrap(name, _swift_library, _swift_library_forward, srcs, checks = checks, outputs = outputs, visibility = visibility, upstream_kwargs = upstream_kwargs, quality_srcs = (quality_srcs if quality_srcs != None else srcs) or [], extra_forward_kwargs = {"hdrs": kwargs.get("hdrs"), "swift_platforms": swift_linux_platforms()}, **kwargs)

def _declare_binary(name, forward_rule, srcs, visibility, kwargs):
    written = srcs or []
    srcs, kwargs = swift_resource_kwargs(name, srcs, swift_kwargs(kwargs))
    upstream_kwargs = _swift_coverage_kwargs(kwargs) | {"swift_platforms": []}
    kwargs.pop("language_mode", None)
    dx_wrap_binary(name, _swift_binary, forward_rule, srcs, checks = SWIFT_CHECKS, visibility = visibility, upstream_kwargs = upstream_kwargs, quality_srcs = written, extra_forward_kwargs = _swift_forward_kwargs(), **kwargs)

def swift_binary(name, *, srcs = None, visibility = None, **kwargs):
    """Wraps swift_binary and builds it with the pinned Swift."""
    _declare_binary(name, _swift_binary_forward, srcs, visibility, kwargs)

def _swift_fuzz_binary(name, *, srcs = None, visibility = None, **kwargs):
    _declare_binary(name, _swift_fuzz_binary_forward, srcs, visibility, kwargs)

def _swift_forward_kwargs():
    """Returns the forwarder kwargs naming the platform and the Swift runtime DLLs."""
    return {
        "runtime_dlls": SWIFT_WINDOWS_RUNTIME_DLLS,
        "swift_platforms": swift_linux_platforms(),
    }

def _swift_runtime_kwargs(kwargs):
    """Returns the forwarder kwargs that ship the sysroot shared libraries with a swift_test."""
    out = _swift_forward_kwargs()
    out["data"] = dx_append_flags(kwargs, "data", [Label("//swift/private/toolchain:runtime_libs")])["data"]
    return out

def _swift_coverage_kwargs(kwargs):
    """Links Swift's own profile runtime into a swift_binary or swift_test under bazel coverage."""
    out = _swift_upstream_kwargs(kwargs)
    out = dx_append_flags(out, "linkopts", select({
        Label("//core/platforms:coverage_windows_static_crt"): [],
        Label("//core/platforms:coverage_windows"): ["-NODEFAULTLIB:libcmt.lib"],
        "//conditions:default": [],
    }))
    out = dx_append_flags(out, "features", select({
        Label("//core/platforms:coverage_linux"): ["-llvm_coverage_map_format"],
        Label("//core/platforms:coverage_windows"): ["-llvm_coverage_map_format"],
        "//conditions:default": [],
    }))
    return dx_append_flags(out, "deps", select({
        Label("//core/platforms:coverage_linux"): [Label("//swift/private/toolchain:profile_runtime")],
        Label("//core/platforms:coverage_windows"): [Label("//swift/private/toolchain:profile_runtime")],
        "//conditions:default": [],
    }))

def swift_test(name, *, srcs = None, visibility = None, programs = None, **kwargs):
    """Wraps swift_test and builds it with the pinned Swift."""
    written = srcs or []
    srcs, kwargs = swift_resource_kwargs(name, srcs, swift_kwargs(kwargs))
    upstream_kwargs = _swift_coverage_kwargs(kwargs)
    kwargs.pop("language_mode", None)
    forward_kwargs = _swift_runtime_kwargs(kwargs)
    if programs:
        forward_kwargs["programs"] = programs
        forward_kwargs["data"] = dx_append_flags(forward_kwargs, "data", programs)["data"]
    dx_wrap_test(name, _swift_test, _swift_forward_test, srcs, checks = SWIFT_CHECKS, visibility = visibility, upstream_kwargs = upstream_kwargs, quality_srcs = written, extra_forward_kwargs = forward_kwargs, **kwargs)

def swift_fuzz_test(name, *, srcs = None, visibility = None, tags = None, copts = None, linkopts = None, **kwargs):
    """A libFuzzer binary with AddressSanitizer, which Windows leaves out, plus a `<name>_run` runner for `dx fuzz`."""
    windows = Label("@platforms//os:windows")
    windows_libfuzzer = Label("//core:windows_msvc_libfuzzer")
    binary_kwargs = {
        "srcs": srcs,
        "copts": select({windows_libfuzzer: _WINDOWS_FUZZ_COPTS, windows: [], "//conditions:default": _FUZZ_COPTS}) + (copts or []),
        "linkopts": dx_msvc_libfuzzer_linkopts() + (linkopts or []),
        "deps": (kwargs.pop("deps", None) or []) + select({
            windows: [],
            "//conditions:default": [Label("//swift/private/toolchain:libfuzzer"), Label("//swift/private/toolchain:asan_runtime")],
        }),
        "features": (kwargs.pop("features", None) or []) + ["swift.no_entry_point_rename"],
        # Why: a Windows build has libFuzzer only as the pinned one, which the fuzz transition builds for the MSVC ABI.
        "target_compatible_with": SWIFT_FUZZ_COMPATIBLE_WITH + select({
            windows_libfuzzer: [],
            windows: [Label("@platforms//:incompatible")],
            "//conditions:default": [],
        }),
    }
    dx_fuzz_test(name, _swift_fuzz_binary, binary_kwargs, tags = tags, visibility = visibility, pinned_libfuzzer = False, windows_libfuzzer = True, fuzz_kwargs = {"runtime_dlls": SWIFT_WINDOWS_RUNTIME_DLLS}, **kwargs)

_swift_benchmark_lib = dx_private_dep_rule(
    Label("//swift/private/bench"),
    [SwiftInfo, CcInfo, DefaultInfo, InstrumentedFilesInfo, QualitySourcesInfo, SwiftDocsInfo, OutputGroupInfo],
    "Provides the DxBench module swift_bench links.",
)

_swift_bench_test = native_test_rule(
    llvm_cov = Label("//swift/private/tools:llvm_cov"),
    llvm_profdata = Label("//swift/private/tools:llvm_profdata"),
)

def swift_bench(name, *, srcs = None, visibility = None, tags = None, **kwargs):
    """A swift_binary timing loop run by `dx bench`; it links the rules_dx bench harness to write dx-bench.json."""
    dx_bench_test(
        name,
        swift_binary,
        native_test,
        kwargs,
        tags = tags,
        visibility = visibility,
        binary_kwargs = {"srcs": srcs},
        extra_deps = [dx_bench_lib(name, _swift_benchmark_lib, tags)],
        runner_kwargs = {
            "src": ":" + name + "_bin",
            "test_rule": _swift_bench_test,
            "runtime_dlls": SWIFT_WINDOWS_RUNTIME_DLLS,
        },
    )
