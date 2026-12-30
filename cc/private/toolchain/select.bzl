"""Run a test or build a binary under an explicitly selected C++ toolchain."""

load("@rules_cc//cc:find_cc_toolchain.bzl", "find_cc_toolchain", "use_cc_toolchain")
load("//cc/private/toolchain/msvc:exec.bzl", "MSVC_EXEC_ONLY")
load("//cli/launcher:defs.bzl", "native_launch_descriptor_path")
load("//core:native_coverage.bzl", "dx_gcov_tool")
load("//core:no_coverage.bzl", "COVERAGE_SETTINGS", "coverage_settings")
load("//core:platform.bzl", "platforms_transition")
load("//core:target_toolchain.bzl", "TARGET_TOOLCHAINS", "target_toolchains")
load("//core:wrapper.bzl", "dx_lcov_merger_attr", "dx_symlink_executable", "dx_symlink_executable_name")
load(":bindings.bzl", "CC_COMPILERS", "cc_compiler_identity")

visibility(["//cc/tests", "//cc/tests/fixtures/foreign_cmake", "//cc/tests/fixtures/gcc_coverage", "//cc/tests/fixtures/llvm_windows_cross", "//cc/tests/gcc_cross", "//cc/tests/gcc_linux_arm64", "//cc/tests/gcc_linux_x86_64", "//cc/tests/msvc_cross", "//cc/tests/msvc_x86_64", "//cc/tests/windows_resources", "//cuda/tests", "//fortran/tests", "//go/tests/fixtures/cgo", "//haskell/tests", "//julia/private/runtime", "//python/tests", "//python/tests/fixtures/native_ext", "//python/tests/sdist_native", "//qt/tests", "//rust/tests/fixtures/native_call", "//tools/testing/hermetic"])

_COMPILER = str(Label("//cc:compiler"))

_TARGET_COMPILER = str(Label("//cc:target_compiler"))

_FEATURES = "//command_line_option:features"

_MODE = "//command_line_option:compilation_mode"

_COVERAGE = "//command_line_option:collect_code_coverage"

_LLVM_SANITIZERS = {
    "asan": str(Label("@llvm//config:asan")),
    "ubsan": str(Label("@llvm//config:ubsan")),
    "tsan": str(Label("@llvm//config:tsan")),
}

_LLVM_NO_CXX_LIBRARY = [
    str(Label("@llvm//config:nostdincxx")),
    str(Label("@llvm//config:nostdlibxx")),
]

def _features(inherited, extra):
    features = list(inherited)
    for f in extra:
        if f not in features:
            features.append(f)
    return features

def _target_compiler(settings, compiler):
    """Returns the //cc:target_compiler that selects compiler, empty when //cc:compiler already does, so both build in one configuration."""
    return "" if compiler == settings[_COMPILER] else compiler

def _impl(settings, attr, _platforms):
    features = _features(settings[_FEATURES], getattr(attr, "extra_features", []))
    compiler = attr.compiler or settings[_TARGET_COMPILER] or settings[_COMPILER]
    out = coverage_settings(settings, cc_compiler_identity(CC_COMPILERS[compiler], "").coverage != "") | {
        _TARGET_COMPILER: _target_compiler(settings, compiler),
        _FEATURES: features,
        _MODE: getattr(attr, "compilation_mode", "") or settings[_MODE],
        TARGET_TOOLCHAINS: target_toolchains(getattr(attr, "target_toolchains", []), settings[TARGET_TOOLCHAINS]),
    }
    for name, label in _LLVM_SANITIZERS.items():
        out[label] = settings[label] or name in getattr(attr, "llvm_sanitizers", [])
    return out

toolchain_transition = platforms_transition(
    _impl,
    inputs = [_COMPILER, _TARGET_COMPILER, _FEATURES, _MODE, TARGET_TOOLCHAINS] + COVERAGE_SETTINGS + _LLVM_SANITIZERS.values(),
    outputs = [_TARGET_COMPILER, _FEATURES, _MODE, TARGET_TOOLCHAINS] + COVERAGE_SETTINGS + _LLVM_SANITIZERS.values(),
)

def _test_impl(ctx):
    src = ctx.attr.test[0]
    inner = src[DefaultInfo].files_to_run.executable
    upstream_runfiles = src[DefaultInfo].default_runfiles
    descriptor_path = native_launch_descriptor_path(inner.path)
    dll_srcs = []
    descriptor = None
    for f in upstream_runfiles.files.to_list():
        if f.extension == "dll":
            dll_srcs.append(f)
        elif f.path == descriptor_path:
            descriptor = f
    pad = inner.short_path.count("/") - (ctx.label.package.count("/") + 1 if ctx.label.package else 0)
    if dll_srcs or pad > 0:
        exe = ctx.actions.declare_file(ctx.label.name + "_bin/" + "_/" * (pad - 1) + dx_symlink_executable_name(ctx.label.name, inner))
        ctx.actions.symlink(output = exe, target_file = inner, is_executable = True)
    else:
        exe = dx_symlink_executable(ctx, inner)
    siblings = []
    if descriptor != None:
        link = ctx.actions.declare_file(native_launch_descriptor_path(exe.basename), sibling = exe)
        ctx.actions.symlink(output = link, target_file = descriptor)
        siblings.append(link)
    seen = {}
    for f in dll_srcs:
        if f.basename in seen:
            continue
        seen[f.basename] = True
        dll = ctx.actions.declare_file(f.basename, sibling = exe)
        ctx.actions.symlink(output = dll, target_file = f)
        siblings.append(dll)
    runfiles = ctx.runfiles(files = [inner] + siblings).merge(upstream_runfiles)
    providers = [DefaultInfo(executable = exe, runfiles = runfiles)]
    if RunEnvironmentInfo in src:
        providers.append(src[RunEnvironmentInfo])
    providers.append(coverage_common.instrumented_files_info(ctx, dependency_attributes = ["test"]))
    return providers

_cc_toolchain_test = rule(
    implementation = _test_impl,
    doc = "Runs a test built with the selected C++ toolchain.",
    attrs = {
        "compiler": attr.string(doc = "Compiler flag value to build with.", mandatory = True),
        "target_toolchains": attr.string_list(doc = "Labels of target_toolchain toolchains to resolve for the test only.", default = []),
        "compilation_mode": attr.string(doc = "Compilation mode to build with, or empty to keep the command line value.", values = ["", "dbg", "fastbuild", "opt"]),
        "extra_features": attr.string_list(doc = "Features to enable on top of the command line features, such as asan.", default = []),
        "llvm_sanitizers": attr.string_list(doc = "Sanitizers to enable in the llvm toolchain: asan, ubsan or tsan.", default = [], allow_empty = True),
        "test": attr.label(doc = "Test to rebuild.", executable = True, cfg = toolchain_transition, mandatory = True),
    } | dx_lcov_merger_attr(),
    test = True,
)

def _files_transition_impl(settings, attr, _platforms):
    features = _features(settings[_FEATURES], getattr(attr, "extra_features", []))
    return coverage_settings(settings) | {
        _TARGET_COMPILER: _target_compiler(settings, attr.compiler),
        _FEATURES: features,
        _MODE: getattr(attr, "compilation_mode", "") or settings[_MODE],
    } | {
        label: settings[label] or getattr(attr, "own_cxx_library", False)
        for label in _LLVM_NO_CXX_LIBRARY
    }

_files_transition = platforms_transition(
    _files_transition_impl,
    inputs = [_COMPILER, _FEATURES, _MODE] + COVERAGE_SETTINGS + _LLVM_NO_CXX_LIBRARY,
    outputs = [_TARGET_COMPILER, _FEATURES, _MODE] + COVERAGE_SETTINGS + _LLVM_NO_CXX_LIBRARY,
)

def _files_impl(ctx):
    files = depset(transitive = [src[DefaultInfo].files for src in ctx.attr.srcs])
    return [DefaultInfo(files = files, runfiles = ctx.runfiles(transitive_files = files))]

_cc_toolchain_files = rule(
    implementation = _files_impl,
    doc = "Exposes the outputs of targets built with the selected compiler for the given platforms.",
    attrs = {
        "compiler": attr.string(doc = "Compiler flag value to build with.", mandatory = True),
        "extra_features": attr.string_list(doc = "Features to enable on top of the command line features, such as dynamic_libstdcxx.", default = []),
        "own_cxx_library": attr.bool(doc = "The targets bring their own C++ standard library, so the llvm toolchain adds neither its headers nor its library."),
        "platforms": attr.string_list(doc = "Target platform labels.", mandatory = True),
        "srcs": attr.label_list(doc = "Targets to build.", cfg = _files_transition),
    },
)

def _binary_impl(ctx):
    inner = ctx.attr.binary[0][DefaultInfo].files_to_run.executable
    exe = dx_symlink_executable(ctx, inner)
    return [DefaultInfo(executable = exe, files = depset([exe]), runfiles = ctx.runfiles(files = [inner]))]

_cc_toolchain_binary = rule(
    implementation = _binary_impl,
    doc = "Exposes one executable built with the selected compiler for the given platforms, so consumer_archive can package it.",
    attrs = {
        "binary": attr.label(doc = "Executable to build.", executable = True, cfg = _files_transition, mandatory = True),
        "compilation_mode": attr.string(doc = "Compilation mode to build with, or empty to keep the command line value.", values = ["", "dbg", "fastbuild", "opt"]),
        "compiler": attr.string(doc = "Compiler flag value to build with.", mandatory = True),
        "extra_features": attr.string_list(doc = "Features to enable on top of the command line features, such as dynamic_libstdcxx.", default = []),
        "platforms": attr.string_list(doc = "Target platform labels.", mandatory = True),
    },
    executable = True,
)

def _msvc_needs_exec(kwargs):
    """Returns kwargs that also need an MSVC execution platform when the compiler is msvc."""
    if kwargs.get("compiler") == "msvc":
        compatible = kwargs.get("target_compatible_with")
        kwargs["target_compatible_with"] = ([] if compatible == None else compatible) + MSVC_EXEC_ONLY
    return kwargs

def cc_toolchain_test(name, **kwargs):
    """Runs a test built with the selected C++ toolchain."""
    _cc_toolchain_test(name = name, **_msvc_needs_exec(kwargs))

def cc_toolchain_files(name, **kwargs):
    """Exposes the outputs of targets built with the selected compiler for the given platforms."""
    _cc_toolchain_files(name = name, **_msvc_needs_exec(kwargs))

def cc_toolchain_binary(name, **kwargs):
    """Exposes one executable built with the selected compiler for the given platforms."""
    _cc_toolchain_binary(name = name, **_msvc_needs_exec(kwargs))

_FILTER = "//command_line_option:instrumentation_filter"

def _gcov_transition_impl(settings, attr):
    return {
        _TARGET_COMPILER: _target_compiler(settings, "gcc"),
        _COVERAGE: True,
        _FILTER: attr.instrumentation_filter,
    }

_gcov_transition = transition(
    implementation = _gcov_transition_impl,
    inputs = [_COMPILER],
    outputs = [_TARGET_COMPILER, _COVERAGE, _FILTER],
)

def _gcov_tool_impl(ctx):
    cc_toolchain = find_cc_toolchain(ctx)
    gcov = dx_gcov_tool(cc_toolchain)
    return [DefaultInfo(
        files = depset([gcov]),
        runfiles = ctx.runfiles(transitive_files = cc_toolchain.all_files),
    )]

gcov_tool = rule(
    implementation = _gcov_tool_impl,
    doc = "Exposes the gcov that ships with the selected C++ toolchain.",
    attrs = {"_cc_toolchain": attr.label(default = Label("@rules_cc//cc:current_cc_toolchain"))},
    toolchains = use_cc_toolchain(),
    fragments = ["cpp"],
)

def _gcov_fixture_impl(ctx):
    binaries = [t[DefaultInfo].files_to_run.executable for t in ctx.attr.tests]
    notes = [
        f
        for t in ctx.attr.tests + ctx.attr.libraries
        for f in t[InstrumentedFilesInfo].metadata_files.to_list()
        if f.extension == "gcno"
    ]
    gcov = ctx.attr._gcov[0][DefaultInfo].files.to_list()[0]
    lines = (
        ["test=" + b.short_path for b in binaries] +
        ["gcno=" + f.path + "=" + f.short_path for f in notes] +
        ["gcov=" + gcov.short_path]
    )
    paths = ctx.actions.declare_file(ctx.label.name + ".paths")
    ctx.actions.write(paths, "\n".join(lines) + "\n")
    runfiles = ctx.runfiles(files = binaries + notes + [gcov, paths])
    runfiles = runfiles.merge(ctx.attr._gcov[0][DefaultInfo].default_runfiles)
    for t in ctx.attr.tests:
        runfiles = runfiles.merge(t[DefaultInfo].default_runfiles)
    return [DefaultInfo(files = depset([paths]), runfiles = runfiles)]

cc_gcov_fixture = rule(
    implementation = _gcov_fixture_impl,
    doc = "Builds tests with GCC coverage instrumentation and hands over the binaries, their .gcno files and the toolchain gcov.",
    attrs = {
        "instrumentation_filter": attr.string(doc = "Regex of the labels to instrument.", default = "^//cc/tests/fixtures/(gcc_coverage|shared)[/:]"),
        "libraries": attr.label_list(doc = "Libraries a test loads dynamically, so their .gcno files are handed over too.", cfg = _gcov_transition),
        "tests": attr.label_list(doc = "Tests to instrument.", cfg = _gcov_transition, mandatory = True),
        "_gcov": attr.label(default = Label(":gcov_tool"), cfg = _gcov_transition),
    },
)
