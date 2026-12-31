"""Minimal Zig wrappers."""

load("@bazel_skylib//rules:write_file.bzl", "write_file")
load("@rules_zig//zig:defs.bzl", _zig_binary = "zig_binary", _zig_configure_binary = "zig_configure_binary", _zig_library = "zig_library", _zig_test = "zig_test")
load("@rules_zig//zig/private/providers:zig_module_info.bzl", _ZigModuleInfo = "ZigModuleInfo")
load("//core:entry.bzl", "dx_entry_quality_srcs", "dx_infer_main", "dx_main_candidates", "dx_rejection")
load("//core:fuzz_bench.bzl", "dx_bench_test")
load("//core:native_test.bzl", "native_test")
load("//core:no_coverage.bzl", "no_coverage_transition")
load("//core:outputs.bzl", "dx_pick_kwargs")
load("//core:wasi_test.bzl", "dx_is_wasi_test", "dx_wasi_test_rule", "dx_wrap_wasi_test")
load("//core:wrapper.bzl", "DX_EXEC_PROVIDES", "dx_executable_forward_rule", "dx_forward_spec", "dx_language_spec", "dx_lcov_merger_attr", "dx_library_forward_rule", "dx_upstream_tags", "dx_wrap", "dx_wrap_binary", "dx_wrap_test")
load("//core/quality:sources.bzl", "QualitySourcesInfo", "single_target")
load("//tools/coverage/kcov:kcov.bzl", "KCOV_UPSTREAM_SETTINGS", "dx_kcov_attrs", "dx_kcov_test_coverage", "dx_kcov_tools", "kcov_upstream_settings")
load("//tools/coverage/sancov:sancov.bzl", "dx_sancov_attrs", "dx_sancov_test_coverage", "dx_sancov_tools")
load("//tools/docs/zig:aspect.bzl", "ZIG_DOCS_ATTRS", "zig_library_docs")
load("//zig/private/quality:checks.bzl", "ZIG_AND_C_SOURCE_SPECS", "zig_checks")
load(":mode.bzl", "ZigOptsInfo", "ZigReleaseFastInfo", "zig_opts_aspect")

visibility(["//zig", "//zig/tests"])

_DX_ZIG_LIBRARY_PROVIDES = [
    _ZigModuleInfo,
    DefaultInfo,
    InstrumentedFilesInfo,
    QualitySourcesInfo,
]

_ZIG = dx_language_spec(what = "zig_*", quality_specs = ZIG_AND_C_SOURCE_SPECS, allow_files = True, wasm = True)

_EXTRA_SRCS = {"extra_srcs": attr.label_list(
    doc = "Files the compile reads, such as one that a source embeds.",
    allow_files = True,
)}

_TEST_FILES = _EXTRA_SRCS | {"test_runner": attr.label(
    doc = "The Zig file that runs the tests, when it is not the one of dx.",
    allow_single_file = True,
)}

def _extra_srcs(kwargs):
    return {"extra_srcs": kwargs.get("extra_srcs")}

def _test_files(kwargs):
    return _extra_srcs(kwargs) | {"test_runner": kwargs.get("test_runner")}

_zig_library_forward = dx_library_forward_rule(
    _ZIG,
    dx_forward_spec(
        provides = _DX_ZIG_LIBRARY_PROVIDES,
        required_providers = [(_ZigModuleInfo, "ZigModuleInfo")],
        upstream_providers = [[_ZigModuleInfo]],
        extra_attrs = ZIG_DOCS_ATTRS | _EXTRA_SRCS,
        extra_quality_attrs = _EXTRA_SRCS.keys(),
        runtime = "besteffort",
        instrument_srcs = True,
    ),
)

_ZIG_MODE = str(Label("//zig/private/toolchain:mode"))

def _upstream_mode(settings, coverage):
    """Returns the set Zig mode, or Debug for auto under coverage so the collectors keep line data."""
    mode = settings[_ZIG_MODE]
    return "debug" if coverage and mode == "auto" else mode

def _validate_release_fast(ctx):
    """Fails on ReleaseFast, from the mode or the zigopts of the target or its zig_library deps, unless the target sets allow_release_fast."""
    if ctx.attr.allow_release_fast:
        return
    if single_target(ctx.attr._release_fast)[ZigReleaseFastInfo].value:
        fail("{}: Zig mode release_fast drops safety checks; set allow_release_fast = True on the target to use it".format(ctx.label))
    if single_target(ctx.attr.upstream)[ZigOptsInfo].release_fast:
        fail("{}: zigopts set ReleaseFast or read an @file, on the target or a zig_library it depends on, which can drop safety checks; set allow_release_fast = True on the target to use it".format(ctx.label))

def _zig_test_upstream_impl(settings, _attr):
    """Builds the Zig test upstream in ReleaseSafe, and for kcov or sancov under coverage: Debug, LLVM DWARF, unstripped."""
    coverage = settings["//command_line_option:collect_code_coverage"]
    return kcov_upstream_settings(settings, "//zig:kcov") | {_ZIG_MODE: _upstream_mode(settings, coverage)}

_zig_test_upstream = transition(
    implementation = _zig_test_upstream_impl,
    inputs = [_ZIG_MODE] + KCOV_UPSTREAM_SETTINGS,
    outputs = ["//zig:kcov", _ZIG_MODE] + KCOV_UPSTREAM_SETTINGS,
)

def _release_mode_attrs(upstream_cfg):
    """Returns the ReleaseFast opt-in attr and the mode probe, built in the upstream configuration."""
    return {
        "allow_release_fast": attr.bool(doc = "Allow ReleaseFast, which drops the safety checks that ReleaseSafe keeps."),
        "_release_fast": attr.label(default = Label("//zig/private:release_fast"), cfg = upstream_cfg, providers = [ZigReleaseFastInfo]),
    }

_COVERED_DEPS_ATTRS = {"deps": attr.label_list(doc = "Dependencies of the wrapped target, whose sources count for coverage.")}

_zig_forward_binary = dx_executable_forward_rule(
    _ZIG,
    "executable",
    dx_forward_spec(
        provides = DX_EXEC_PROVIDES + [_ZigModuleInfo],
        required_providers = [(_ZigModuleInfo, "ZigModuleInfo")],
        extra_attrs = _release_mode_attrs(no_coverage_transition) | _COVERED_DEPS_ATTRS | _EXTRA_SRCS,
        extra_quality_attrs = _EXTRA_SRCS.keys(),
        upstream_cfg = no_coverage_transition,
        upstream_aspects = [zig_opts_aspect],
        validate = _validate_release_fast,
    ),
)

def _zig_test_coverage(ctx, upstream):
    """Runs the upstream Zig test under kcov on Linux, or reads its sancov PCs on macOS and Windows."""
    deps = [dep[_ZigModuleInfo].transitive_inputs for dep in ctx.attr.deps if _ZigModuleInfo in dep]
    sources = [f for f in depset(ctx.files.srcs, transitive = deps).to_list() if f.extension == "zig"]
    kcov = dx_kcov_test_coverage(ctx, upstream, sources, ["upstream", "deps"])
    if kcov:
        return kcov
    return dx_sancov_test_coverage(ctx, upstream, sources, ["upstream", "deps"])

_zig_forward_test = dx_executable_forward_rule(
    _ZIG,
    "test",
    dx_forward_spec(
        provides = DX_EXEC_PROVIDES,
        extra_attrs = dx_lcov_merger_attr() | dx_kcov_attrs() | dx_sancov_attrs() | _release_mode_attrs(_zig_test_upstream) | _COVERED_DEPS_ATTRS | _TEST_FILES,
        extra_quality_attrs = _TEST_FILES.keys(),
        upstream_cfg = _zig_test_upstream,
        upstream_aspects = [zig_opts_aspect],
        validate = _validate_release_fast,
        coverage_providers = _zig_test_coverage,
        coverage_tools = dx_kcov_tools() | dx_sancov_tools(),
    ),
)

_zig_wasi_forward_test = dx_wasi_test_rule(
    _ZIG,
    provides = DX_EXEC_PROVIDES,
    extra_attrs = _release_mode_attrs(no_coverage_transition) | _TEST_FILES,
    extra_quality_attrs = _TEST_FILES.keys(),
    upstream_aspects = [zig_opts_aspect],
    validate = _validate_release_fast,
)

def zig_import_name(name, import_name):
    """Returns the module import name, defaulting to the public target name."""
    return import_name if import_name else name

def _with_libc(kwargs, link_libc):
    """Returns kwargs with the dep that makes Zig link libc, when link_libc is set."""
    if not link_libc:
        return kwargs
    return dict(kwargs, deps = kwargs.get("deps", []) + [Label("@rules_zig//zig/lib:libc")])

def _with_build_options(name, kwargs, build_options):
    """Returns kwargs with one dep per entry of build_options, a module of `pub const` declarations written at build time."""
    deps = []
    for import_name, declarations in (build_options or {}).items():
        module = "{}_{}_options".format(name, import_name)
        write_file(
            name = module + "_source",
            out = module + ".zig",
            content = ["pub const {};".format(declaration) for declaration in declarations] + [""],
            newline = "unix",
            tags = ["manual"],
            visibility = ["//visibility:private"],
            **dx_pick_kwargs(kwargs, ("target_compatible_with", "testonly")),
        )
        _zig_library(
            name = module,
            main = module + ".zig",
            import_name = import_name,
            tags = dx_upstream_tags(kwargs.get("tags", None)),
            visibility = ["//visibility:private"],
            **dx_pick_kwargs(kwargs, ("target_compatible_with", "testonly")),
        )
        deps.append(":" + module)
    if not deps:
        return kwargs
    return dict(kwargs, deps = kwargs.get("deps", []) + deps)

def zig_library(name, *, srcs = None, main = None, import_name = None, visibility = None, link_libc = False, build_options = None, **kwargs):
    """Minimal wrapper over zig_library; @import uses the public name. main is name.zig, else the single src. link_libc links libc into what depends on it. build_options maps an import name to the declarations of a module, like `{"build": ["debug: bool = false"]}`."""
    kwargs = _with_build_options(name, _with_libc(kwargs, link_libc), build_options)
    main = dx_infer_main("zig_library", name, main, srcs, dx_main_candidates(name, ".zig"))
    dx_wrap(name, _zig_library, _zig_library_forward, srcs, visibility = visibility, checks = zig_checks(kwargs.get("extra_srcs")), extra_forward_kwargs = _extra_srcs(kwargs), outputs = {"docs": zig_library_docs}, quality_srcs = dx_entry_quality_srcs(main, srcs), main = main, import_name = zig_import_name(name, import_name), **kwargs)

def _zigopts(kwargs):
    """Returns the zigopts of a binary or test after the default it can override."""
    return ["-j1"] + kwargs.get("zigopts", [])

def zig_binary(name, *, srcs = None, main = None, visibility = None, allow_release_fast = False, link_libc = False, build_options = None, **kwargs):
    """Minimal wrapper over zig_binary in ReleaseSafe. main is name.zig, else the single src. build_options is as for zig_library."""
    kwargs = _with_build_options(name, _with_libc(kwargs, link_libc), build_options)
    main = dx_infer_main("zig_binary", name, main, srcs, dx_main_candidates(name, ".zig"))
    upstream = dict(kwargs, main = main, tags = dx_upstream_tags(kwargs.get("tags", None)), zigopts = _zigopts(kwargs))
    dx_wrap_binary(name, _zig_binary, _zig_forward_binary, srcs, visibility = visibility, checks = zig_checks(kwargs.get("csrcs") or kwargs.get("extra_srcs")), upstream_kwargs = upstream, extra_forward_kwargs = {"allow_release_fast": allow_release_fast, "deps": kwargs.get("deps", [])} | _extra_srcs(kwargs), quality_srcs = dx_entry_quality_srcs(main, srcs, kwargs.get("csrcs")), main = main, **kwargs)

_TEST_RUNNER = Label("//zig/private:test_runner.zig")

def zig_test_module_rejection(name, root_attrs):
    """Returns the rejection for the attributes set next to module, or None."""
    unread = [attr for attr, value in root_attrs.items() if value]
    if unread:
        return dx_rejection("zig_test", name, "takes its sources and deps from module; remove " + ", ".join(unread) + ".")
    return None

_ROOT_ATTRS = ["csrcs", "deps", "extra_srcs", "import_names"]

def zig_test(name, *, srcs = None, main = None, module = None, visibility = None, allow_release_fast = False, link_libc = False, build_options = None, **kwargs):
    """Minimal wrapper over zig_test in ReleaseSafe. main is name.zig, else the single src. With module, a zig_library or zig_binary, it runs the test blocks of that target and takes no sources. build_options is as for zig_library. A test without test blocks fails. Coverage builds add -fllvm, -ffuzz on macOS, and sancov guards with DWARF on Windows."""
    if module == None:
        main = dx_infer_main("zig_test", name, main, srcs, dx_main_candidates(name, ".zig"))
        kwargs = _with_build_options(name, _with_libc(kwargs, link_libc), build_options)
    else:
        rejection = zig_test_module_rejection(name, {"build_options": build_options, "link_libc": link_libc, "main": main, "srcs": srcs} | {attr: kwargs.get(attr) for attr in _ROOT_ATTRS})
        if rejection != None:
            fail(rejection)
        kwargs["deps"] = [module]
    test_runner = kwargs.get("test_runner") or _TEST_RUNNER
    if dx_is_wasi_test("zig_test", name, kwargs.get("platforms")):
        dx_wrap_wasi_test(
            name,
            _zig_test,
            _zig_wasi_forward_test,
            srcs,
            visibility = visibility,
            checks = zig_checks(kwargs.get("csrcs") or kwargs.get("extra_srcs")),
            upstream_kwargs = dict(kwargs, main = main, test_runner = test_runner, zigopts = _zigopts(kwargs)),
            extra_forward_kwargs = {"allow_release_fast": allow_release_fast} | _test_files(kwargs),
            quality_srcs = dx_entry_quality_srcs(main, srcs, kwargs.get("csrcs")),
            main = main,
            **kwargs,
        )
        return
    upstream = dict(
        kwargs,
        main = main,
        zigopts = _zigopts(kwargs) + select({
            Label("//zig:sancov_build"): ["-fllvm", "-ffuzz"],
            Label("//zig:sancov_windows_build"): ["-fllvm", "-fsanitize-coverage-trace-pc-guard", "-gdwarf32"],
            Label("//zig:kcov_build"): ["-fllvm"],
            "//conditions:default": [],
        }),
        test_runner = select({
            Label("//zig:sancov_build"): _TEST_RUNNER,
            Label("//zig:sancov_windows_build"): _TEST_RUNNER,
            "//conditions:default": test_runner,
        }),
        dsymutil = select({
            Label("//zig:sancov_build"): Label("@llvm//tools:dsymutil"),
            "//conditions:default": None,
        }),
    )
    dx_wrap_test(name, _zig_test, _zig_forward_test, srcs, visibility = visibility, checks = zig_checks(kwargs.get("csrcs") or kwargs.get("extra_srcs")), upstream_kwargs = upstream, quality_srcs = dx_entry_quality_srcs(main, srcs, kwargs.get("csrcs")), main = main, extra_forward_kwargs = {"allow_release_fast": allow_release_fast, "deps": kwargs.get("deps", [])} | _test_files(kwargs), **kwargs)

def _zig_bench_binary(name, tags = None, **kwargs):
    """A ReleaseFast zig_binary under `name`."""
    zig_binary(
        name = name + "_unoptimized",
        tags = tags,
        allow_release_fast = True,
        **kwargs,
    )
    _zig_configure_binary(
        name = name,
        actual = ":" + name + "_unoptimized",
        mode = "release_fast",
        visibility = ["//visibility:private"],
        testonly = True,
        tags = tags,
        **dx_pick_kwargs(kwargs, ("deprecation", "target_compatible_with")),
    )

def zig_bench(name, *, srcs = None, main = None, visibility = None, tags = None, **kwargs):
    """A ReleaseFast zig_binary plus a `<name>` runner that writes dx-bench.json for `dx bench`. main is name.zig, else the single src."""
    main = dx_infer_main("zig_bench", name, main, srcs, dx_main_candidates(name, ".zig"))
    dx_bench_test(
        name,
        _zig_bench_binary,
        native_test,
        kwargs,
        tags = tags,
        visibility = visibility,
        binary_kwargs = {"main": main, "srcs": srcs},
        runner_kwargs = {"src": Label("//zig/private/bench:bench_run")},
        pass_binary = True,
    )
