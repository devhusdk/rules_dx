"""Minimal C, C++ and Objective-C wrappers."""

load("@rules_cc//cc:defs.bzl", _cc_binary = "cc_binary", _cc_library = "cc_library", _cc_shared_library = "cc_shared_library", _cc_test = "cc_test")
load("@rules_cc//cc:objc_library.bzl", _objc_library = "objc_library")
load("@rules_cc//cc/common:cc_info.bzl", "CcInfo")
load("@rules_cc//cc/common:cc_shared_library_hint_info.bzl", "CcSharedLibraryHintInfo")
load("@rules_cc//cc/common:cc_shared_library_info.bzl", "CcSharedLibraryInfo")
load("@rules_cc//cc/common:debug_package_info.bzl", "DebugPackageInfo")
load("@rules_dx//core:platform_key.bzl", "on_os")
load("//cc/private/quality:checks.bzl", "CC_CHECKS", "CC_SOURCE_SPECS")
load("//cc/private/toolchain:bindings.bzl", "cc_compiler_identity")
load("//config:optional_cc.bzl", "MISSING_CC_LANGUAGE")
load("//core:cc_driver.bzl", "CL_PATH_MAP_FEATURE", "on_cl")
load("//core:debug_symbols.bzl", "dx_debug_symbols")
load("//core:fuzz.bzl", "DX_LLVM_ASAN_DYLIB", "dx_fuzz_test", "dx_libfuzzer_inputs")
load("//core:fuzz_bench.bzl", "dx_bench_test")
load("//core:msvc_crt.bzl", "dx_msvc_crt_aspect", "dx_msvc_crt_reset_transition", "dx_msvc_crt_validate")
load("//core:native_coverage.bzl", "dx_native_coverage_attrs", "dx_native_coverage_toolchains", "dx_native_coverage_tools", "dx_native_test_coverage", "dx_optional_cc_toolchain")
load("//core:native_test.bzl", "native_test")
load("//core:no_coverage.bzl", "WASM_COVERAGE_ATTRS", "WASM_COVERAGE_KWARGS", "wasm_coverage_transition")
load("//core:platform_key.bzl", "on_windows")
load("//core:wasi_test.bzl", "dx_is_wasi_test", "dx_wasi_test_rule", "dx_wrap_wasi_test")
load("//core:wrapper.bzl", "dx_append_flags", "dx_declare_library", "dx_executable_forward_rule", "dx_forward_spec", "dx_language_spec", "dx_lcov_merger_attr", "dx_library_forward_rule", "dx_prepend_flags", "dx_private_dep_rule", "dx_runtime_dlls", "dx_runtime_dlls_attr", "dx_upstream_tags", "dx_warnings_as_errors", "dx_wrap", "dx_wrap_binary", "dx_wrap_test")
load("//core/exec:binary_check.bzl", "binary_check_toolchains")
load("//core/quality:sources.bzl", "QualitySourcesInfo")
load("//tools/docs/cc:aspect.bzl", "CC_DOCS_ATTRS", "cc_library_docs")

visibility(["//apple/private/bundle", "//cc", "//cc/tests", "//cuda/private", "//cuda/private/toolchain", "//cuda/tests", "//erlang/private", "//fortran/private", "//javascript/private", "//ocaml/private", "//python/private", "//qt/private"])

_DX_CC_LIBRARY_PROVIDES = [
    CcInfo,
    DefaultInfo,
    InstrumentedFilesInfo,
    QualitySourcesInfo,
]

def _validate_cc_language(ctx):
    if MISSING_CC_LANGUAGE and not ctx.label.repo_name:
        fail(str(ctx.label) + ": " + MISSING_CC_LANGUAGE)

_CC = dx_language_spec(what = "cc_*", quality_specs = CC_SOURCE_SPECS, allow_files = True, validate = _validate_cc_language, wasm = True)

_COMPILER_INPUTS = {"additional_compiler_inputs": attr.label_list(
    doc = "Files the compile actions read, such as a file that a source includes.",
    allow_files = True,
)}

def _compiler_inputs(kwargs):
    return {"additional_compiler_inputs": kwargs.get("additional_compiler_inputs")}

def _exported_upstream(_ctx, upstream):
    return [CcSharedLibraryHintInfo(exports = [upstream.label])]

_cc_library_forward = dx_library_forward_rule(
    _CC,
    dx_forward_spec(
        provides = _DX_CC_LIBRARY_PROVIDES,
        required_providers = [(CcInfo, "CcInfo")],
        upstream_providers = [[CcInfo]],
        extra_attrs = CC_DOCS_ATTRS | _COMPILER_INPUTS | {
            "hdrs": attr.label_list(
                doc = "Header files exported to dependent targets.",
                allow_files = True,
            ),
            "linkstamp": attr.label(
                doc = "The C++ source that compiles when a binary with this library is linked.",
                allow_single_file = True,
            ),
            "textual_hdrs": attr.label_list(
                doc = "Files that other sources include as text and that do not compile by themselves.",
                allow_files = True,
            ),
        },
        extra_quality_attrs = ["additional_compiler_inputs", "hdrs", "linkstamp", "textual_hdrs"],
        extra_providers = _exported_upstream,
    ),
)

_cc_shared_library_forward = dx_library_forward_rule(
    _CC,
    dx_forward_spec(
        provides = [CcSharedLibraryInfo, DefaultInfo],
        required_providers = [(CcSharedLibraryInfo, "CcSharedLibraryInfo")],
        upstream_providers = [[CcSharedLibraryInfo]],
        runtime = "besteffort",
    ),
)

_cc_binary_forward = dx_executable_forward_rule(
    _CC,
    "executable",
    dx_forward_spec(
        upstream_providers = [[CcInfo]],
        quiet_providers = [CcInfo, DebugPackageInfo],
        extra_attrs = WASM_COVERAGE_ATTRS | _COMPILER_INPUTS | dx_runtime_dlls_attr(),
        extra_quality_attrs = ["additional_compiler_inputs"],
        upstream_cfg = wasm_coverage_transition,
        upstream_aspects = [dx_msvc_crt_aspect],
        validate = dx_msvc_crt_validate,
        cfg = dx_msvc_crt_reset_transition,
        toolchains = binary_check_toolchains(),
        sibling_files = dx_runtime_dlls,
    ),
)

_LLVM_COVERAGE_FEATURES = ["llvm_coverage_map_format", "-gcc_coverage_map_format"]

_COMPILER_FLAG = str(Label("//cc:compiler"))

_TARGET_COMPILER_FLAG = str(Label("//cc:target_compiler"))

def cc_coverage_features(features, collect_code_coverage, compiler = ""):
    """Returns the features a cc_test builds with: LLVM coverage maps only under coverage."""
    if not collect_code_coverage:
        return features
    if "-coverage" in features or "-llvm_coverage_map_format" in features:
        return features
    if compiler and cc_compiler_identity(compiler, "").coverage != "llvm":
        return features
    return features + [f for f in _LLVM_COVERAGE_FEATURES if f not in features]

CC_COVERAGE_INPUTS = ["//command_line_option:features", "//command_line_option:collect_code_coverage", "//command_line_option:compiler", _COMPILER_FLAG, _TARGET_COMPILER_FLAG]

def cc_coverage_settings(settings):
    """Returns the features setting a transition over CC_COVERAGE_INPUTS gives C and C++ code built for coverage."""
    features = cc_coverage_features(
        settings["//command_line_option:features"],
        settings["//command_line_option:collect_code_coverage"],
        "gcc" if (settings[_TARGET_COMPILER_FLAG] or settings[_COMPILER_FLAG]) == "gcc" else settings["//command_line_option:compiler"] or "",
    )
    return {"//command_line_option:features": features}

def _cc_coverage_transition_impl(settings, _attr):
    return cc_coverage_settings(settings)

_cc_coverage_transition = transition(
    implementation = _cc_coverage_transition_impl,
    inputs = CC_COVERAGE_INPUTS,
    outputs = ["//command_line_option:features"],
)

def cc_collects_coverage(compiler):
    """Returns whether a compiler can build for coverage; MSVC cannot, so its tests run without it."""
    if not compiler:
        return True
    identity = cc_compiler_identity(compiler, "")
    return identity.family == "unknown" or identity.coverage != ""

def cc_coverage_mismatch(compiler, llvm_maps, rule = "cc_test"):
    """Returns why a known non-LLVM compiler cannot use the LLVM coverage features the transition added."""
    if not llvm_maps or not compiler:
        return ""
    identity = cc_compiler_identity(compiler, "")
    if identity.family == "unknown" or identity.coverage == "llvm":
        return ""
    hint = "Pass --compiler=%s" % compiler
    if compiler == "gcc":
        hint += " or --@rules_dx//cc:compiler=gcc"
    return "%s coverage under the '%s' toolchain needs %s coverage maps, but LLVM coverage features were added. %s." % (rule, compiler, identity.coverage, hint)

CcCoverageProbeInfo = provider(doc = "Whether LLVM coverage maps are enabled in the cc_test configuration.", fields = {"llvm": "True when llvm_coverage_map_format is a feature."})

def _cc_coverage_probe_impl(ctx):
    return [CcCoverageProbeInfo(llvm = "llvm_coverage_map_format" in ctx.features)]

cc_coverage_probe = rule(implementation = _cc_coverage_probe_impl, doc = "Reports whether LLVM coverage maps are enabled in the test configuration.")

def _cc_test_coverage(ctx, upstream):
    toolchain = dx_optional_cc_toolchain(ctx)
    compiler = toolchain.compiler if toolchain else ""
    if not cc_collects_coverage(compiler):
        return None
    mismatch = cc_coverage_mismatch(compiler, ctx.attr._coverage_probe[0][CcCoverageProbeInfo].llvm)
    if mismatch:
        fail(mismatch)
    gcov = bool(toolchain) and cc_compiler_identity(compiler, "").coverage == "gcov"
    return dx_native_test_coverage(ctx, upstream, gcov = gcov)

CC_COVERAGE_TRANSITION = _cc_coverage_transition

CC_TEST_COVERAGE_ATTRS = dx_lcov_merger_attr() | dx_native_coverage_attrs()
CC_TEST_COVERAGE_TOOLCHAINS = dx_native_coverage_toolchains()

_cc_forward_test = dx_executable_forward_rule(
    _CC,
    "test",
    dx_forward_spec(
        upstream_providers = [[CcInfo]],
        extra_attrs = CC_TEST_COVERAGE_ATTRS | _COMPILER_INPUTS | dx_runtime_dlls_attr() | {
            "_coverage_probe": attr.label(default = "//cc/private:coverage_probe", cfg = _cc_coverage_transition),
        },
        extra_quality_attrs = ["additional_compiler_inputs"],
        quiet_providers = [CcInfo, DebugPackageInfo],
        upstream_cfg = _cc_coverage_transition,
        coverage_providers = _cc_test_coverage,
        coverage_tools = dx_native_coverage_tools(),
        toolchains = CC_TEST_COVERAGE_TOOLCHAINS + binary_check_toolchains(),
        runtime = "mandatory",
        sibling_files = dx_runtime_dlls,
    ),
)

_cc_wasi_forward_test = dx_wasi_test_rule(
    _CC,
    extra_attrs = _COMPILER_INPUTS,
    extra_quality_attrs = ["additional_compiler_inputs"],
    upstream_providers = [[CcInfo]],
    quiet_providers = [CcInfo, DebugPackageInfo],
)

_CC_WARNINGS = on_cl(["/W4"], ["-Wall", "-Wextra"])

_GNU_COMMON_WARNINGS = [
    "-Wpedantic",
    "-Wshadow",
    "-Wconversion",
    "-Wsign-conversion",
    "-Wcast-align",
    "-Wcast-qual",
    "-Wdouble-promotion",
    "-Wfloat-equal",
    "-Wformat=2",
    "-Wimplicit-fallthrough",
    "-Wmissing-declarations",
    "-Wpointer-arith",
    "-Wredundant-decls",
    "-Wundef",
    "-Wvla",
    "-Wwrite-strings",
]

_CLANG_WARNINGS = _GNU_COMMON_WARNINGS + [
    "-Wcomma",
    "-Wconditional-uninitialized",
    "-Wextra-semi",
    "-Wmissing-variable-declarations",
    "-Wnewline-eof",
    "-Wnull-dereference",
    "-Wthread-safety",
    "-Wunreachable-code",
    "-Wunused-exception-parameter",
]

_GCC_WARNINGS = _GNU_COMMON_WARNINGS + [
    "-Wduplicated-branches",
    "-Wduplicated-cond",
    "-Wlogical-op",
    "-Wnull-dereference",
]

_GNU_CXX_WARNINGS = [
    "-Wnon-virtual-dtor",
    "-Wold-style-cast",
    "-Woverloaded-virtual",
    "-Wsuggest-override",
    "-Wzero-as-null-pointer-constant",
]

_GCC_CXX_WARNINGS = _GNU_CXX_WARNINGS + [
    "-Wextra-semi",
    "-Wuseless-cast",
]

_GNU_C_WARNINGS = [
    "-Wbad-function-cast",
    "-Wmissing-prototypes",
    "-Wnested-externs",
    "-Wold-style-definition",
    "-Wstrict-prototypes",
]

_MSVC_WARNINGS = [
    "/permissive-",
    "/Wall",
    "/external:W0",
    "/external:anglebrackets",
    "/external:env:INCLUDE",
    "/wd4514",
    "/wd4668",
    "/wd4710",
    "/wd4711",
    "/wd4820",
    "/wd5045",
]

def _clang_cl(flags):
    return ["/clang:" + flag for flag in flags]

CC_STRICT_WARNINGS = {
    "clang": struct(both = _CLANG_WARNINGS, cxx = _GNU_CXX_WARNINGS, c = _GNU_C_WARNINGS),
    "clang-cl": struct(both = _clang_cl(_CLANG_WARNINGS), cxx = _clang_cl(_GNU_CXX_WARNINGS), c = _clang_cl(_GNU_C_WARNINGS)),
    "gcc": struct(both = _GCC_WARNINGS, cxx = _GCC_CXX_WARNINGS, c = _GNU_C_WARNINGS),
    "mingw-gcc": struct(both = _GCC_WARNINGS, cxx = _GCC_CXX_WARNINGS, c = _GNU_C_WARNINGS),
    "msvc-cl": struct(both = _MSVC_WARNINGS, cxx = [], c = []),
}

def _strict_select(language):
    conditions = {Label("@rules_cc//cc/compiler:" + compiler): getattr(flags, language) for compiler, flags in CC_STRICT_WARNINGS.items()}
    return select(conditions | {"//conditions:default": []})

_STRICT_EXTRA_WARNINGS = _strict_select("both")
_STRICT_CXX_WARNINGS = _strict_select("cxx")
_STRICT_C_WARNINGS = _strict_select("c")

_MSVC_CL = Label("@rules_cc//cc/compiler:msvc-cl")

def _werror(kwargs):
    """Returns -Werror for the compilers whose toolchain has no treat_warnings_as_errors feature: LLVM and GCC."""
    if kwargs.get("warnings_as_errors") == False:
        return []
    return select({_MSVC_CL: [], "//conditions:default": ["-Werror"]})

_WARNING_PREFIXES = ("-W", "/clang:-W")

_FORWARDING_PREFIXES = ("-Wa,", "-Wl,", "-Wp,")

def cc_repeated_warnings(copts):
    """Returns the warning flags of the user's copts to repeat in cxxopts and conlyopts, or the whole value when it is a select()."""

    # Why: rules_cc puts cxxopts and conlyopts after copts, so the warnings dx adds for one language would undo the copts of the user.
    if type(copts) == "select":
        return copts
    return [flag for flag in copts or [] if flag.startswith(_WARNING_PREFIXES) and not flag.startswith(_FORWARDING_PREFIXES)]

def _cc_compile_kwargs(kwargs):
    rest, flag = dx_warnings_as_errors(kwargs, ["treat_warnings_as_errors"])
    repeated = cc_repeated_warnings(rest.get("copts"))
    rest = dx_prepend_flags(rest, "copts", _CC_WARNINGS + _STRICT_EXTRA_WARNINGS + _werror(kwargs))
    rest = dx_prepend_flags(rest, "cxxopts", _STRICT_CXX_WARNINGS + repeated)
    rest = dx_prepend_flags(rest, "conlyopts", _STRICT_C_WARNINGS + repeated)
    return dx_append_flags(rest, "features", [CL_PATH_MAP_FEATURE] + flag)

def _runtime_dlls(runtime_dlls):
    return {"runtime_dlls": runtime_dlls} if runtime_dlls != None else {}

def declare_cc_library(name, srcs = None, hdrs = None, textual_hdrs = None, visibility = None, checks = None, outputs = None, **kwargs):
    """Declares a cc_library, with check targets when checks maps each kind to its check rule."""
    kwargs = _cc_compile_kwargs(kwargs)
    effective_srcs = srcs if srcs != None else []
    headers = {
        "hdrs": hdrs if hdrs != None else [],
        "textual_hdrs": textual_hdrs if textual_hdrs != None else [],
    }
    dx_wrap(name, _cc_library, _cc_library_forward, effective_srcs, visibility = visibility, upstream_kwargs = kwargs | headers, extra_forward_kwargs = headers | _compiler_inputs(kwargs) | {"linkstamp": kwargs.get("linkstamp")}, checks = checks, outputs = outputs, **kwargs)

def cc_library(name, srcs = None, hdrs = None, visibility = None, **kwargs):
    """Minimal wrapper over cc_library."""
    declare_cc_library(name, srcs = srcs, hdrs = hdrs, visibility = visibility, checks = CC_CHECKS, outputs = {"docs": cc_library_docs}, **kwargs)

def _exports_filter_with_upstream(entries):
    wrapped = []
    for entry in entries:
        if not entry.endswith((":__pkg__", ":__subpackages__")):
            label = native.package_relative_label(entry)
            wrapped.append(str(label.same_package_label(label.name + "_upstream")))
    return entries + wrapped

def cc_shared_library(name, *, visibility = None, exports_filter = None, shared_lib_name = None, **kwargs):
    """Minimal wrapper over cc_shared_library."""
    dx_wrap(
        name,
        _cc_shared_library,
        _cc_shared_library_forward,
        visibility = visibility,
        exports_filter = _exports_filter_with_upstream(exports_filter or []),
        shared_lib_name = shared_lib_name or on_os("lib" + name + ".so", windows = name + ".dll", macos = "lib" + name + ".dylib"),
        **kwargs,
    )

def declare_cc_objc_library(name, checks = None, outputs = None, **kwargs):
    """Declares a cc_objc_library, with check targets when checks maps each kind to its check rule and the targets of outputs."""
    rest, flag = dx_warnings_as_errors(kwargs, ["treat_warnings_as_errors"])
    dx_declare_library(_objc_library, name = name, checks = checks, outputs = outputs, **dx_append_flags(rest, "features", flag))

def cc_objc_library(name, visibility = None, **kwargs):
    """The upstream objc_library under the caller's name, so rules_apple and rules_swift see it unchanged."""
    declare_cc_objc_library(name, checks = CC_CHECKS, outputs = {"docs": cc_library_docs}, visibility = visibility, **kwargs)

def declare_cc_binary(name, srcs = None, visibility = None, checks = None, runtime_dlls = None, **kwargs):
    """Declares a cc_binary, with check targets when checks maps each kind to its check rule."""
    kwargs = _cc_compile_kwargs(kwargs)
    linkopts = kwargs.pop("linkopts", None) or []
    build_id = on_os([], linux = ["-Wl,--build-id=sha1"])
    dx_wrap_binary(name, _cc_binary, _cc_binary_forward, srcs, visibility = visibility, extra_forward_kwargs = WASM_COVERAGE_KWARGS | _compiler_inputs(kwargs) | _runtime_dlls(runtime_dlls), linkopts = build_id + linkopts, checks = checks, keep_filename = bool(kwargs.get("linkshared")), **kwargs)

def cc_binary(name, *, srcs = None, visibility = None, **kwargs):
    """Minimal wrapper over cc_binary. runtime_dlls are symlinked next to the executable."""
    declare_cc_binary(name, srcs = srcs, visibility = visibility, checks = CC_CHECKS, **kwargs)
    dx_debug_symbols(name, kwargs, visibility = visibility)

def declare_cc_test(name, srcs = None, visibility = None, checks = None, runtime_dlls = None, **kwargs):
    """Declares a cc_test, with check targets when checks maps each kind to its check rule."""
    kwargs = _cc_compile_kwargs(kwargs)
    kwargs["env"] = {"GTEST_FAIL_IF_NO_TEST_LINKED": "1"} | (kwargs.get("env") or {})
    if dx_is_wasi_test("cc_test", name, kwargs.get("platforms")):
        if runtime_dlls != None:
            fail("cc_test %s: a WASI test cannot use runtime_dlls; remove it" % name)
        kwargs.setdefault("linkstatic", True)
        dx_wrap_wasi_test(name, _cc_test, _cc_wasi_forward_test, srcs, visibility = visibility, extra_forward_kwargs = _compiler_inputs(kwargs), checks = checks, **kwargs)
        return
    gcc_env = select({
        Label("@rules_cc//cc/compiler:gcc"): {"ASAN_OPTIONS": "verify_asan_link_order=0"},
        "//conditions:default": {},
    })
    kwargs["env"] = gcc_env | kwargs["env"]
    if "linkstatic" not in kwargs:
        kwargs["linkstatic"] = on_windows(True, False)
    dx_wrap_test(name, _cc_test, _cc_forward_test, srcs, visibility = visibility, extra_forward_kwargs = _compiler_inputs(kwargs) | _runtime_dlls(runtime_dlls), checks = checks, **kwargs)

def cc_test(name, *, srcs = None, visibility = None, **kwargs):
    """Minimal wrapper over cc_test. runtime_dlls are symlinked next to the executable."""
    declare_cc_test(name, srcs = srcs, visibility = visibility, checks = CC_CHECKS, **kwargs)

_cc_driver_lib = dx_private_dep_rule(
    Label("//cc/private:fuzz_driver"),
    _DX_CC_LIBRARY_PROVIDES + [OutputGroupInfo],
    "Provides the driver cc_fuzz_test links when libFuzzer is not linked.",
)

def cc_libfuzzer_inputs(name, tags):
    """Returns the libFuzzer flags of a fuzz test and the driver it links when libFuzzer is off."""
    return dx_libfuzzer_inputs(name, _cc_driver_lib, dx_upstream_tags(tags), msvc = True)

def cc_fuzz_test(name, *, srcs = None, deps = None, visibility = None, tags = None, copts = None, linkopts = None, **kwargs):
    """A libFuzzer binary with AddressSanitizer, which Windows leaves out."""
    fuzzer = cc_libfuzzer_inputs(name, tags)
    dx_fuzz_test(name, cc_binary, {"srcs": srcs, "deps": (deps or []) + fuzzer.driver, "copts": fuzzer.copts + (copts or []), "linkopts": fuzzer.linkopts + (linkopts or [])}, tags = tags, visibility = visibility, windows_libfuzzer = True, fuzz_kwargs = {"runtime_dlls": DX_LLVM_ASAN_DYLIB}, **kwargs)

def cc_bench(name, *, srcs = None, visibility = None, tags = None, deps = None, **kwargs):
    """A Google Benchmark binary plus a `<name>` runner that writes dx-bench.json for `dx bench`."""
    dx_bench_test(
        name,
        cc_binary,
        native_test,
        kwargs,
        tags = tags,
        visibility = visibility,
        binary_kwargs = {"srcs": srcs, "deps": (deps or []) + [Label("@google_benchmark//:benchmark_main")]},
        runner_kwargs = {"src": Label("//cc/private/bench:bench_run")},
        pass_binary = True,
    )
