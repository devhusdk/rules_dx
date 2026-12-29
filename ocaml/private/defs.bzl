"""The OCaml macros: the build rules plus coverage, quality sources and launchers."""

load("@bazel_skylib//rules:common_settings.bzl", "BuildSettingInfo")
load("@rules_cc//cc/common:cc_info.bzl", "CcInfo")
load("//cc/private:defs.bzl", "CC_COVERAGE_INPUTS", "cc_coverage_settings")
load("//cli/launcher:defs.bzl", "DxLaunchInfo", "NATIVE_LAUNCHER_ATTRS", "write_native_launcher")
load("//core:coverage_tools.bzl", "coverage_tool", "coverage_tool_attrs", "coverage_tools_initializer")
load("//core:entry.bzl", "dx_infer_main", "dx_main_candidates", "dx_rejection")
load("//core:fuzz.bzl", "dx_fuzz_attr_rejection", "dx_fuzz_runner")
load("//core:fuzz_bench.bzl", "merge_tags", "with_default_size")
load("//core:native_coverage.bzl", "dx_native_coverage_attrs", "dx_native_coverage_tool_env", "dx_native_coverage_toolchains", "dx_native_coverage_tools", "dx_native_test_coverage")
load("//core:no_coverage.bzl", "no_coverage_transition")
load("//core:platform.bzl", "PLATFORMS_ATTRS", "moved_platform_transition")
load("//core:platform_key.bzl", "exe_name", "target_is_windows")
load("//core:rlocation.bzl", "runfiles_path")
load("//core:wrapper.bzl", "dx_binary_forward_kwargs", "dx_binary_upstream_kwargs", "dx_declare_checked", "dx_declare_library", "dx_forward_attrs", "dx_forward_data_attr", "dx_forward_spec", "dx_language_spec", "dx_lcov_merger_attr", "dx_library_forward_rule", "dx_private_dep_rule", "dx_quality_sources", "dx_run_env_attrs", "dx_run_environment", "dx_split_output_kwargs", "dx_test_cpu_attr", "dx_test_cpu_execution_info", "dx_test_forward_kwargs", "dx_test_upstream_kwargs", "dx_testonly_rejection", "dx_upstream", "dx_upstream_tags", "dx_warnings_as_errors", "dx_without_platform_kwargs", "dx_wrap_forward_kwargs")
load("//core/quality:sources.bzl", "QualitySourcesInfo", "single_target")
load("//deploy/private:sbom.bzl", "dx_sbom")
load("//ocaml/private/quality:checks.bzl", "OCAML_CHECKS", "OCAML_SOURCE_SPECS")
load("//ocaml/private/rules:binary.bzl", _ocaml_binary = "ocaml_binary")
load("//ocaml/private/rules:lex.bzl", _ocaml_lex = "ocaml_lex")
load("//ocaml/private/rules:library.bzl", _ocaml_library = "ocaml_library")
load("//ocaml/private/rules:module.bzl", _ocaml_module = "ocaml_module")
load(
    "//ocaml/private/rules:providers.bzl",
    _OCamlArchiveInfo = "OCamlArchiveInfo",
    _OCamlDepsInfo = "OCamlDepsInfo",
    _OCamlExecutableInfo = "OCamlExecutableInfo",
    _OCamlLibraryInfo = "OCamlLibraryInfo",
    _OCamlMemberInfo = "OCamlMemberInfo",
    _OCamlModuleInfo = "OCamlModuleInfo",
    _OCamlSignatureInfo = "OCamlSignatureInfo",
)
load("//ocaml/private/rules:signature.bzl", _ocaml_signature = "ocaml_signature")
load("//tools/docs/ocaml:aspect.bzl", "OCAML_DOCS_ATTRS", "ocaml_library_docs")
load(":kwargs.bzl", "ocaml_coverage_kwargs", "ocaml_default_module_name", "ocaml_test_upstream_kwargs", "ocaml_with_defaults", _OCAML_COMPATIBLE_WITH = "OCAML_COMPATIBLE_WITH")
load(":providers.bzl", "OCamlCmtInfo", "WARNINGS_AS_ERRORS_OPTS", "bin_annot_opts", "cmt_entries", "own_warning_flags", "warning_opts")

visibility("public")

OCAML_COMPATIBLE_WITH = _OCAML_COMPATIBLE_WITH

ocaml_lex = _ocaml_lex

OCAML_EMITTER_FLAG = str(Label("//ocaml/private/toolchain:emitter"))

_FEATURES = "//command_line_option:features"

_SOURCE_EXTS = [".ml", ".mli"]

_FORWARDED = [
    CcInfo,
    _OCamlArchiveInfo,
    _OCamlLibraryInfo,
    _OCamlMemberInfo,
    _OCamlModuleInfo,
    _OCamlSignatureInfo,
]

def _coverage_settings(settings, emitter):
    """Returns the features to build with: LLVM coverage only for the C stubs a native link takes in."""
    return cc_coverage_settings(settings) if emitter == "sys" else {_FEATURES: settings[_FEATURES]}

def _coverage_impl(settings, _attr):
    return _coverage_settings(settings, settings[OCAML_EMITTER_FLAG])

_coverage = transition(
    implementation = _coverage_impl,
    inputs = [OCAML_EMITTER_FLAG] + CC_COVERAGE_INPUTS,
    outputs = [_FEATURES],
)

def _native_impl(settings, _attr, _platforms):
    return _coverage_settings(settings, "sys") | {OCAML_EMITTER_FLAG: "sys"}

_native = moved_platform_transition(
    _native_impl,
    inputs = [OCAML_EMITTER_FLAG] + CC_COVERAGE_INPUTS,
    outputs = [OCAML_EMITTER_FLAG, _FEATURES],
)

def _cmt_providers(ctx, upstream):
    checked = single_target(getattr(ctx.attr, "checked_upstream", None)) or upstream
    groups = checked[OutputGroupInfo]
    cmts = groups.cmt.to_list() if hasattr(groups, "cmt") else []
    cmtis = groups.cmti.to_list() if hasattr(groups, "cmti") else []
    rewritten = groups.ppx_rewritten.to_list() if hasattr(groups, "ppx_rewritten") else []
    return [OCamlCmtInfo(owned = cmt_entries(ctx.files.srcs, cmts, cmtis, rewritten))]

def _library_cmt_providers(ctx, _upstream):
    owned = []
    for member in ctx.attr.manifest:
        if OCamlCmtInfo in member:
            owned += member[OCamlCmtInfo].owned
    return [OCamlCmtInfo(owned = owned)]

def _source_attrs(provider):
    """Returns the attrs of a wrapper that compiles its own source."""
    return {
        "checked_upstream": attr.label(
            cfg = no_coverage_transition,
            doc = "The upstream built without coverage, for the quality tools: bisect_ppx rewrites the code they read.",
            mandatory = True,
            providers = [provider],
        ),
        "instrument_coverage": attr.bool(doc = "Whether to instrument the source for coverage.", default = True),
    }

_OCAML_LANGUAGE = dx_language_spec(what = "ocaml_*", quality_specs = OCAML_SOURCE_SPECS, allow_files = _SOURCE_EXTS)

def _library_forward_rule(provider, name, extra_providers = None, extra_attrs = None):
    return dx_library_forward_rule(
        _OCAML_LANGUAGE,
        dx_forward_spec(
            extra_attrs = OCAML_DOCS_ATTRS | (extra_attrs or {}),
            extra_providers = extra_providers,
            provides = [provider, DefaultInfo, InstrumentedFilesInfo, QualitySourcesInfo] + ([OCamlCmtInfo] if extra_providers else []),
            required_providers = [(provider, name), (_OCamlDepsInfo, "OCamlDepsInfo")],
            upstream_providers = [[provider]],
            runtime = "besteffort",
            instrument_srcs = True,
            quiet_providers = [p for p in _FORWARDED if p != provider],
            upstream_cfg = _coverage,
        ),
    )

_module_forward = _library_forward_rule(_OCamlModuleInfo, "OCamlModuleInfo", _cmt_providers, _source_attrs(_OCamlModuleInfo))

_signature_forward = _library_forward_rule(_OCamlSignatureInfo, "OCamlSignatureInfo", _cmt_providers)

_library_forward = _library_forward_rule(_OCamlLibraryInfo, "OCamlLibraryInfo", _library_cmt_providers, {"manifest": attr.label_list(cfg = _coverage, doc = "The modules and libraries the library bundles; their typed trees are forwarded in OCamlCmtInfo.")})

def launcher_descriptor(ocamlrun, bytecode, dllibs = []):
    """Returns the native launcher descriptor that runs one bytecode file, which loads dllibs from one directory, on the runfiles ocamlrun."""
    return "program={}\npath={}\n".format(ocamlrun, bytecode) + "".join(["env_dir=CAML_LD_LIBRARY_PATH\t{}\n".format(dllib) for dllib in dllibs[:1]])

def _bytecode_descriptor(ctx, upstream, ocamlrun, bytecode):
    path = lambda file: runfiles_path(ctx.workspace_name, file.short_path)
    return launcher_descriptor(path(ocamlrun), path(bytecode), [path(file) for file in upstream[_OCamlExecutableInfo].dllibs])

def _instrumented_files(ctx, metadata_files = []):
    return coverage_common.instrumented_files_info(
        ctx,
        source_attributes = ["srcs"] if ctx.attr.instrument_coverage else [],
        dependency_attributes = ["upstream"],
        metadata_files = metadata_files,
    )

def _launcher_providers(ctx, launcher, runfiles, run_environment, instrumented = None):
    return [
        DefaultInfo(executable = launcher, files = depset([launcher]), runfiles = runfiles),
        instrumented or _instrumented_files(ctx),
        dx_quality_sources(ctx.files.srcs, OCAML_SOURCE_SPECS, str(ctx.label)),
        run_environment,
    ] + _cmt_providers(ctx, dx_upstream(ctx))

def _run_environment_info(ctx, upstream):
    return dx_run_environment(ctx, upstream[RunEnvironmentInfo] if RunEnvironmentInfo in upstream else None)

def _native_coverage(ctx, upstream, exe):
    native = dx_native_test_coverage(ctx, upstream)
    metadata = native.instrumented.metadata_files.to_list()
    if exe != None and not ctx.target_platform_has_constraint(ctx.attr._macos[platform_common.ConstraintValueInfo]):
        objects = ctx.actions.declare_file(ctx.label.name + "_runtime_objects_list.txt")
        ctx.actions.write(objects, exe.short_path + "\n")
        metadata.append(objects)
    return struct(
        env = dx_native_coverage_tool_env(native.env.environment),
        metadata = metadata,
    )

def _coverage_launcher(ctx, upstream, inner, files, native, runtime_runfiles = []):
    info = upstream[DefaultInfo]
    launcher, descriptor, launcher_runfiles = write_native_launcher(ctx, "program={}\n".format(runfiles_path(ctx.workspace_name, ctx.executable._bisect_collect.short_path)))
    runfiles = ctx.runfiles(files + [ctx.executable._bisect_collect]).merge_all(
        [launcher_runfiles, info.default_runfiles] + runtime_runfiles + [dep[DefaultInfo].default_runfiles for dep in ctx.attr.data],
    )
    instrumented = _instrumented_files(ctx, native.metadata)
    sources = [f for f in instrumented.instrumented_files.to_list() if f.extension == "ml" and not f.short_path.startswith("../")]
    manifest = ctx.actions.declare_file(ctx.label.name + ".bisect_sources")
    ctx.actions.write(manifest, "".join([f.short_path + "\n" for f in sources]))
    report = ctx.attr._bisect_report[DefaultInfo]
    to_lcov = ctx.attr.bisect_to_lcov[0][DefaultInfo]
    env = dict(_run_environment_info(ctx, upstream).environment)
    env.update(native.env)
    env.update({
        "DX_BISECT_REPORT": runfiles_path(ctx.workspace_name, report.files_to_run.executable.short_path),
        "DX_BISECT_SOURCES": runfiles_path(ctx.workspace_name, manifest.short_path),
        "DX_BISECT_UPSTREAM": runfiles_path(ctx.workspace_name, inner.short_path),
        "DX_BISECT_WORKSPACE": ctx.workspace_name,
        "DX_TO_LCOV": runfiles_path(ctx.workspace_name, to_lcov.files_to_run.executable.short_path),
    })
    runfiles = runfiles.merge(ctx.runfiles([manifest, report.files_to_run.executable] + sources)).merge_all([
        report.default_runfiles,
        to_lcov.default_runfiles,
        ctx.attr._bisect_collect[DefaultInfo].default_runfiles,
    ])
    run_environment = RunEnvironmentInfo(environment = env, inherited_environment = _run_environment_info(ctx, upstream).inherited_environment)
    return _launcher_providers(ctx, launcher, runfiles, run_environment, instrumented) + [DxLaunchInfo(descriptor = descriptor)]

def _bytecode_coverage_launcher(ctx, upstream, bytecode):
    runtime = ctx.attr._ocamlrun[DefaultInfo]
    ocamlrun = runtime.files.to_list()[0]
    inner = ctx.actions.declare_file(exe_name(ctx.label.name + ".run", target_is_windows(ctx)))
    descriptor = ctx.actions.declare_file(ctx.label.name + ".run.launch")
    ctx.actions.write(descriptor, _bytecode_descriptor(ctx, upstream, ocamlrun, bytecode))
    ctx.actions.symlink(output = inner, target_file = ctx.executable._exec_launcher, is_executable = True)
    return _coverage_launcher(ctx, upstream, inner, [inner, descriptor, bytecode, ocamlrun], _native_coverage(ctx, upstream, None), [runtime.default_runfiles, ctx.attr._exec_launcher[0][DefaultInfo].default_runfiles])

def _launcher_impl(ctx):
    upstream = dx_upstream(ctx)
    info = upstream[DefaultInfo]
    bytecode = info.files_to_run.executable
    if bytecode == None:
        fail("ocaml_*: upstream target has no executable: " + str(upstream.label))
    sys = ctx.attr._emitter[BuildSettingInfo].value == "sys"
    if ctx.configuration.coverage_enabled and hasattr(ctx.attr, "_bisect_collect") and ctx.attr._bisect_report[DefaultInfo].files_to_run.executable != None:
        if sys:
            return _coverage_launcher(ctx, upstream, bytecode, [bytecode], _native_coverage(ctx, upstream, bytecode))
        return _bytecode_coverage_launcher(ctx, upstream, bytecode)
    if sys:
        launcher = ctx.actions.declare_file(exe_name(ctx.label.name, target_is_windows(ctx)))
        ctx.actions.symlink(output = launcher, target_file = bytecode, is_executable = True)
        runfiles = ctx.runfiles([launcher, bytecode]).merge_all(
            [info.default_runfiles] + [dep[DefaultInfo].default_runfiles for dep in ctx.attr.data],
        )
        return _launcher_providers(ctx, launcher, runfiles, _run_environment_info(ctx, upstream))
    runtime = ctx.attr._ocamlrun[DefaultInfo]
    ocamlrun = runtime.files.to_list()[0]
    launcher, descriptor, launcher_runfiles = write_native_launcher(ctx, _bytecode_descriptor(ctx, upstream, ocamlrun, bytecode))
    runfiles = ctx.runfiles([bytecode, ocamlrun]).merge_all(
        [launcher_runfiles, info.default_runfiles, runtime.default_runfiles] + [dep[DefaultInfo].default_runfiles for dep in ctx.attr.data],
    )
    return _launcher_providers(ctx, launcher, runfiles, _run_environment_info(ctx, upstream)) + [DxLaunchInfo(descriptor = descriptor)]

def _binary_impl(ctx):
    """Runs _launcher_impl and forwards the provider that lets a module name the binary in ppx."""
    return _launcher_impl(ctx) + [dx_upstream(ctx)[_OCamlExecutableInfo]]

def _test_impl(ctx):
    """Runs _launcher_impl and reserves test_cpu CPUs for the test action."""
    return _launcher_impl(ctx) + dx_test_cpu_execution_info(ctx)

def _launcher_attrs(extra = None, upstream_aspects = None):
    attrs = dx_forward_attrs(allow_files = _SOURCE_EXTS, upstream_providers = None, extra_attrs = extra, upstream_cfg = _coverage, upstream_aspects = upstream_aspects)
    attrs.update(dx_forward_data_attr())
    attrs.update(dx_run_env_attrs())
    attrs.update(NATIVE_LAUNCHER_ATTRS)
    attrs.update(PLATFORMS_ATTRS)
    attrs.update(_source_attrs(_OCamlExecutableInfo))
    attrs["_emitter"] = attr.label(default = OCAML_EMITTER_FLAG, providers = [BuildSettingInfo], doc = "The emitter flag: sys links native executables, vm bytecode.")
    attrs["_ocamlrun"] = attr.label(default = "@dx_ocaml_toolchains//:ocamlrun", allow_files = True)
    return attrs

_ocaml_forward_binary = rule(
    implementation = _binary_impl,
    doc = "Runs one OCaml executable, bytecode on the pinned ocamlrun.",
    executable = True,
    cfg = moved_platform_transition(),
    provides = [DefaultInfo, InstrumentedFilesInfo, QualitySourcesInfo, OCamlCmtInfo, _OCamlExecutableInfo],
    attrs = _launcher_attrs(),
)

_COVERAGE_TOOLS = dx_native_coverage_tools() | {
    "bisect_to_lcov": coverage_tool(Label("@dx_prebuilt//:runtime"), cfg = no_coverage_transition),
}

_COVERAGE_INITIALIZER = coverage_tools_initializer(_COVERAGE_TOOLS)

def _test_attrs():
    return _launcher_attrs(dx_lcov_merger_attr() | dx_native_coverage_attrs() | dx_test_cpu_attr() | coverage_tool_attrs(_COVERAGE_TOOLS) | {
        "_bisect_collect": attr.label(default = "//ocaml/private/coverage:collect", executable = True, cfg = "target"),
        "_bisect_report": attr.label(default = "//ocaml/private/coverage:report_or_none", cfg = "target"),
    })

_ocaml_forward_test = rule(
    implementation = _test_impl,
    doc = "Runs one OCaml test, bytecode on the pinned ocamlrun.",
    test = True,
    initializer = _COVERAGE_INITIALIZER,
    cfg = moved_platform_transition(),
    provides = [DefaultInfo, InstrumentedFilesInfo, QualitySourcesInfo, OCamlCmtInfo],
    toolchains = dx_native_coverage_toolchains(),
    attrs = _test_attrs(),
)

_ocaml_forward_bench_test = rule(
    implementation = _test_impl,
    doc = "Runs one native OCaml benchmark: the target and everything below it build with the sys emitter.",
    test = True,
    initializer = _COVERAGE_INITIALIZER,
    cfg = _native,
    provides = [DefaultInfo, InstrumentedFilesInfo, QualitySourcesInfo, OCamlCmtInfo],
    toolchains = dx_native_coverage_toolchains(),
    attrs = _test_attrs(),
)

def owned_sources(*files):
    """Returns the hand-written .ml and .mli files among the given labels."""
    return [f for f in files if type(f) == "string" and (f.endswith(".ml") or f.endswith(".mli"))]

_OUTPUTS = {"docs": ocaml_library_docs}

def _library_shape(name, upstream_rule, forward_rule, srcs, visibility, kwargs, forward_extra = {}):
    options, kwargs = dx_split_output_kwargs(_OUTPUTS, kwargs)
    kwargs = ocaml_with_defaults(kwargs)
    upstream = dx_without_platform_kwargs(kwargs)
    upstream["tags"] = dx_upstream_tags(kwargs.get("tags"))
    upstream_rule(name = name + "_upstream", visibility = ["//visibility:private"], **upstream)
    dx_declare_library(forward_rule, name = name, upstream = ":" + name + "_upstream", srcs = srcs, visibility = visibility, checks = OCAML_CHECKS, outputs = _OUTPUTS, **(dx_wrap_forward_kwargs(kwargs) | options | forward_extra))

def ocaml_warnings_rejection(kind, name, opts, warnings_as_errors):
    """Returns the rejection for opts that change the warnings without warnings_as_errors = False, or None."""
    own = own_warning_flags(opts) if type(opts) == "list" and warnings_as_errors != False else []
    if not own:
        return None
    return dx_rejection(kind, name, "sets {} in opts, but rules_dx sets the OCaml warnings. Fix the warning in the source, or set warnings_as_errors = False to use your own warning flags.".format(", ".join(own)))

def _strict_kwargs(kind, name, kwargs):
    rejection = ocaml_warnings_rejection(kind, name, kwargs.get("opts"), kwargs.get("warnings_as_errors"))
    if rejection != None:
        fail(rejection)
    opts = warning_opts(bin_annot_opts(kwargs.get("opts")), kwargs.get("warnings_as_errors"))
    kwargs, warning_flags = dx_warnings_as_errors(kwargs, WARNINGS_AS_ERRORS_OPTS)
    return dict(kwargs, opts = opts + warning_flags)

def _compile_kwargs(kind, name, kwargs, src, sig, instrument_coverage, coverage_ppx):
    """Returns the kwargs a rule that compiles src needs: sig, the warning set and coverage."""
    if sig != None:
        kwargs = dict(kwargs, sig = sig)
    kwargs = _strict_kwargs(kind, name, kwargs)
    return ocaml_coverage_kwargs(kwargs, src, native.package_name(), coverage_ppx) if instrument_coverage else kwargs

def ocaml_module(name, src, sig = None, visibility = None, instrument_coverage = True, coverage_ppx = False, **kwargs):
    """One OCaml module, with bisect_ppx coverage unless instrument_coverage is False."""
    if kwargs.get("module_name") == None:
        module_name = ocaml_default_module_name(name, sig)
        if module_name != None:
            kwargs["module_name"] = module_name
    kwargs = _compile_kwargs("ocaml_module", name, kwargs, src, sig, instrument_coverage, coverage_ppx)
    _library_shape(name, _ocaml_module, _module_forward, owned_sources(src, sig), visibility, dict(kwargs, src = src), {"checked_upstream": ":" + name + "_upstream", "instrument_coverage": instrument_coverage})

def ocaml_signature(name, src, visibility = None, **kwargs):
    """One OCaml interface that modules name in sig."""
    kwargs = _strict_kwargs("ocaml_signature", name, kwargs)
    _library_shape(name, _ocaml_signature, _signature_forward, owned_sources(src), visibility, dict(kwargs, src = src))

def ocaml_library(name, visibility = None, **kwargs):
    """A group of OCaml modules and libraries, archived."""
    _library_shape(name, _ocaml_library, _library_forward, [], visibility, kwargs, {"manifest": kwargs.get("manifest", [])})

def ocaml_binary(name, *, main = None, sig = None, visibility = None, instrument_coverage = True, coverage_ppx = False, **kwargs):
    """A program built from `main`, by default `<name>.ml`; bytecode on the pinned ocamlrun."""
    _binary_shape("ocaml_binary", name, main, sig, visibility, instrument_coverage, coverage_ppx, **kwargs)

def _binary_shape(kind, name, main, sig = None, visibility = None, instrument_coverage = True, coverage_ppx = False, **kwargs):
    main = dx_infer_main(kind, name, main, None, dx_main_candidates(name, ".ml"))
    kwargs = ocaml_with_defaults(kwargs)
    upstream = dx_binary_upstream_kwargs(_compile_kwargs(kind, name, kwargs, main, sig, instrument_coverage, coverage_ppx), None)
    _ocaml_binary(name = name + "_upstream", main = main, **upstream)
    dx_declare_checked(
        _ocaml_forward_binary,
        name = name,
        checks = OCAML_CHECKS,
        upstream = ":" + name + "_upstream",
        checked_upstream = ":" + name + "_upstream",
        srcs = owned_sources(main, sig),
        instrument_coverage = instrument_coverage,
        visibility = visibility,
        **dx_binary_forward_kwargs(kwargs),
    )
    dx_sbom(name, [":" + name], kwargs, visibility = visibility)

def ocaml_test(name, *, main = None, **kwargs):
    """A test program built from `main`, by default `<name>.ml`; bytecode on the pinned ocamlrun."""
    _test_shape("ocaml_test", name, _ocaml_forward_test, main, **kwargs)

def _test_shape(kind, name, forward_rule, main, sig = None, visibility = None, instrument_coverage = True, coverage_ppx = False, **kwargs):
    main = dx_infer_main(kind, name, main, None, dx_main_candidates(name, ".ml"))
    kwargs = ocaml_with_defaults(kwargs)
    upstream = ocaml_test_upstream_kwargs(dx_test_upstream_kwargs(_compile_kwargs(kind, name, kwargs, main, sig, instrument_coverage, coverage_ppx)))
    _ocaml_binary(name = name + "_upstream", testonly = True, main = main, **upstream)
    dx_declare_checked(
        forward_rule,
        name = name,
        checks = OCAML_CHECKS,
        testonly = True,
        upstream = ":" + name + "_upstream",
        checked_upstream = ":" + name + "_upstream",
        srcs = owned_sources(main, sig),
        instrument_coverage = instrument_coverage,
        visibility = visibility,
        **dx_test_forward_kwargs(kwargs),
    )

def ocaml_fuzz_test(name, *, main = None, visibility = None, tags = None, **kwargs):
    """A Crowbar program plus a `<name>_run` runner for `dx fuzz`. `bazel test` does not run it."""
    rejection = dx_fuzz_attr_rejection(name, kwargs) or dx_testonly_rejection(kwargs)
    if rejection:
        fail(rejection)
    _binary_shape("ocaml_fuzz_test", name, main, visibility = visibility, tags = merge_tags(tags, "dx-fuzz"), testonly = True, **{key: value for key, value in kwargs.items() if key != "testonly"})
    dx_fuzz_runner(name, ":" + name, engine = "crowbar", args = kwargs.get("args"), env = kwargs.get("env"), data = kwargs.get("data"), toolchains = kwargs.get("toolchains"), tags = tags, visibility = visibility)

_ocaml_benchmark_lib = dx_private_dep_rule(
    Label("//ocaml/private/bench:dx_bench"),
    _FORWARDED + [_OCamlDepsInfo, DefaultInfo, InstrumentedFilesInfo, QualitySourcesInfo, OCamlCmtInfo, OutputGroupInfo],
    "Provides the Dx_bench module ocaml_bench links.",
)

def ocaml_bench(name, *, main = None, deps = None, tags = None, **kwargs):
    """A benchmark `dx bench` runs; `main` calls `Dx_bench.run`."""
    _ocaml_benchmark_lib(
        name = name + "_dx_bench",
        testonly = True,
        tags = dx_upstream_tags(tags),
        visibility = ["//visibility:private"],
    )
    _test_shape(
        "ocaml_bench",
        name,
        _ocaml_forward_bench_test,
        main,
        deps = (deps or []) + [":" + name + "_dx_bench"],
        tags = merge_tags(tags, "dx-bench"),
        **with_default_size(kwargs),
    )
