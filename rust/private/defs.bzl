"""Minimal Rust wrappers."""

load("@rules_cc//cc:cc_library.bzl", "cc_library")
load("@rules_cc//cc/common:cc_info.bzl", "CcInfo")
load("@rules_cc//cc/common:debug_package_info.bzl", "DebugPackageInfo")
load("@rules_rust//cargo:defs.bzl", _cargo_build_script = "cargo_build_script")
load("@rules_rust//rust:defs.bzl", _rust_common = "rust_common", _rust_library = "rust_library", _rust_static_library = "rust_static_library")
load("@rules_rust//rust/private:providers.bzl", "AllocatorLibrariesImplInfo", "LintsInfo", "ProcMacroExecInfo")
load("@rules_rust//rust/private:rust.bzl", _rust_proc_macro_rule = "rust_proc_macro")
load("//core:cells.bzl", "unsupported")
load("//core:debug_symbols.bzl", "dx_debug_symbols")
load("//core:entry.bzl", "dx_rejection", "dx_require_srcs")
load("//core:fuzz.bzl", "dx_fuzz_test")
load("//core:fuzz_bench.bzl", "dx_bench_test")
load("//core:msvc_crt.bzl", "dx_msvc_crt_aspect", "dx_msvc_crt_validate")
load("//core:native_coverage.bzl", "dx_native_coverage_attrs", "dx_native_coverage_toolchains", "dx_native_coverage_tools", "dx_native_test_coverage")
load("//core:native_test.bzl", "native_test")
load("//core:no_coverage.bzl", "WASM_COVERAGE_KWARGS")
load("//core:platform.bzl", "LIBRARY_MIN_OS_SUFFIX", "msvc_crt_static_flag")
load("//core:platform_key.bzl", "on_os", "on_windows")
load("//core:wasi_test.bzl", "dx_is_wasi_test", "dx_wasi_test_rule", "dx_wrap_wasi_test")
load("//core:wrapper.bzl", "dx_append_flags", "dx_data_coverage_aspect", "dx_declare_checked", "dx_executable_forward_rule", "dx_forward_spec", "dx_language_spec", "dx_lcov_merger_attr", "dx_library_forward_rule", "dx_prepend_flags", "dx_runtime_dlls", "dx_runtime_dlls_attr", "dx_upstream_tags", "dx_warnings_as_errors", "dx_with_tag", "dx_wrap", "dx_wrap_binary", "dx_wrap_test")
load("//core/exec:binary_check.bzl", "binary_check_toolchains")
load("//core/modules:versions.bzl", "RUST_EDITION")
load("//core/quality:sources.bzl", "QualitySourcesInfo", "single_target")
load("//rust/private/quality:checks.bzl", "RUST_CHECKS", "RUST_SOURCE_SPECS")
load("//rust/private/quality:rust_clippy.bzl", "UNSAFE_CODE_ALLOWED")
load("//rust/private/quality:target_lint.bzl", "cross_lint_compile_only", "rust_lint_tests", "rust_target_lint", "with_lint_hosts")
load("//tools/docs/rust:aspect.bzl", "RUST_DOCS_ATTRS", "rust_library_docs")
load(":upstream.bzl", "RUST_LIBSTDCXX_ATTRS", "cpp_runtime_transition", "rust_upstream", _rust_binary_rule = "rust_binary", _rust_cdylib_library = "rust_cdylib_library", _rust_fuzz_binary_rule = "rust_fuzz_binary", _rust_test_rule = "rust_test")

visibility(["//qt/private", "//rust", "//rust/private/tools/msvc_paths", "//rust/tests"])

_DX_FORWARD_PROVIDES = [
    _rust_common.crate_info,
    _rust_common.dep_info,
    DefaultInfo,
    InstrumentedFilesInfo,
    QualitySourcesInfo,
]

_LIBSTDCXX = Label("//core/platforms:libstdcxx")
_LIBSTDCXX_READY = Label("//core/platforms:libstdcxx_dynamic_runtime")

# Why: a label used in select() keys and values, not a restriction of its own.
_INCOMPATIBLE = Label("@platforms//:incompatible")
_UNWIND = Label("//rust/private:unwind")
_LIBCXX_MSVC = Label("//rust/private:libcxx_msvc")
_NO_COVERAGE_FEATURES = ["-coverage", "-gcc_coverage_map_format", "-llvm_coverage_map_format"]

# Why: a label used in select() keys and values, not a restriction of its own.
_LINUX = Label("@platforms//os:linux")

# Why: a label used in select() keys and values, not a restriction of its own.
_WINDOWS = Label("@platforms//os:windows")
_MSVC = Label("//core/platforms:msvc")
MSVC_LINK_FLAGS = ["-Clink-arg=kernel32.lib", "-Clink-arg=ntdll.lib"]
_CLANG_CL_LIBCXX = Label("//core/platforms:clang_cl_libcxx")
CLANG_CL_LINK_FLAGS = ["-Clink-arg=-DEFAULTLIB:libc++.lib"]
_MSVC_OPT = Label("//core/platforms:msvc_opt")

_MSVC_LINK = Label("//rust/private/tools/msvc_paths:msvc_link_exec")

_MSVC_OPT_LINK_FLAGS = [
    "-Clinker=$(execpath {})".format(_MSVC_LINK),
    "-Clinker-flavor=lld-link",
]

def _libstdcxx_forward(rustc_flags = None):
    """Returns the forwarder kwargs that mark libstdc++ platforms, WebAssembly and static CRT targets."""
    crt_static = type(rustc_flags) == "list" and any([msvc_crt_static_flag(flag) for flag in rustc_flags])
    return WASM_COVERAGE_KWARGS | {
        "libstdcxx": select({_LIBSTDCXX: True, "//conditions:default": False}),
        "linux": select({_LINUX: True, "//conditions:default": False}),
        "msvc": select({_MSVC: True, "//conditions:default": False}),
        "crt_static": crt_static,
    }

def _rust_warnings_as_errors(kwargs):
    """Returns kwargs with -Dwarnings and the cc treat_warnings_as_errors link feature unless warnings_as_errors is off."""
    rest, rustc_flags = dx_warnings_as_errors(kwargs, ["-Dwarnings"])
    _, features = dx_warnings_as_errors(kwargs, ["treat_warnings_as_errors"])
    return dx_append_flags(dx_prepend_flags(rest, "rustc_flags", rustc_flags), "features", features)

def rust_libstdcxx_upstream(kwargs, link):
    """Returns upstream kwargs that build only below the forwarder on libstdc++ platforms, and that link one C runtime."""
    out = _rust_warnings_as_errors(kwargs)
    out["target_compatible_with"] = (out.get("target_compatible_with") or []) + select({
        _LIBSTDCXX_READY: [],
        _LIBSTDCXX: [_INCOMPATIBLE],
        "//conditions:default": [],
    })
    if link:
        out.update(_libstdcxx_forward(kwargs.get("rustc_flags")))
        out["rustc_flags"] = (out.get("rustc_flags") or []) + select({
            _MSVC: MSVC_LINK_FLAGS,
            "//conditions:default": [],
        }) + select({
            _CLANG_CL_LIBCXX: CLANG_CL_LINK_FLAGS,
            "//conditions:default": [],
        }) + select({
            _MSVC_OPT: _MSVC_OPT_LINK_FLAGS,
            "//conditions:default": [],
        })
        out["compile_data"] = (out.get("compile_data") or []) + select({
            _MSVC_OPT: [_MSVC_LINK],
            "//conditions:default": [],
        })
        out["link_deps"] = (out.get("link_deps") or []) + select({
            _LIBSTDCXX: [_UNWIND],
            "//conditions:default": [],
        }) + select({
            _CLANG_CL_LIBCXX: [_LIBCXX_MSVC],
            "//conditions:default": [],
        })
    return out

def rust_package_name_env(name, rustc_env):
    """Returns rustc_env with CARGO_PKG_NAME set to the target name, in place of the <name>_upstream that rules_rust reads, unless rustc_env sets it."""
    return {"CARGO_PKG_NAME": name} | (rustc_env or {})

def rust_crate_name(name, crate_name):
    """Returns crate_name, or the target name with - and / replaced by _."""
    if crate_name != None:
        return crate_name
    return name.replace("-", "_").replace("/", "_")

RUST_SOURCE_EXTS = [".rs"]
_DX_RUST_CRATE_PROVIDERS = [(_rust_common.crate_info, "CrateInfo"), (_rust_common.dep_info, "DepInfo")]

_RUST = dx_language_spec(what = "rust_*", quality_specs = RUST_SOURCE_SPECS, allow_files = RUST_SOURCE_EXTS, wasm = True)

_rust_forward = dx_library_forward_rule(
    _RUST,
    dx_forward_spec(
        provides = _DX_FORWARD_PROVIDES,
        required_providers = _DX_RUST_CRATE_PROVIDERS,
        upstream_providers = [
            [_rust_common.crate_info],
            [_rust_common.test_crate_info],
        ],
        extra_attrs = RUST_DOCS_ATTRS | RUST_LIBSTDCXX_ATTRS,
        quiet_providers = [AllocatorLibrariesImplInfo, CcInfo, LintsInfo],
        upstream_cfg = cpp_runtime_transition,
    ),
)

_rust_proc_macro_upstream = rust_upstream(_rust_proc_macro_rule)
_rust_binary = rust_upstream(_rust_binary_rule)
_rust_fuzz_binary_upstream = rust_upstream(_rust_fuzz_binary_rule)
_rust_test = rust_upstream(_rust_test_rule)
_rust_shared_library = rust_upstream(_rust_cdylib_library)

def _rust_proc_macro_exec_impl(ctx):
    actual = single_target(ctx.attr.actual)
    return [actual[_rust_common.crate_info], actual[_rust_common.dep_info], actual[DefaultInfo], ProcMacroExecInfo()]

_rust_proc_macro_exec = rule(
    implementation = _rust_proc_macro_exec_impl,
    doc = "Forwards a rust_proc_macro upstream through the C++ runtime transition.",
    provides = [_rust_common.crate_info, _rust_common.dep_info, ProcMacroExecInfo],
    attrs = dict(RUST_LIBSTDCXX_ATTRS, actual = attr.label(
        doc = "The rust_proc_macro upstream.",
        cfg = cpp_runtime_transition,
        mandatory = True,
        providers = [_rust_common.crate_info],
    )),
)

def _rust_proc_macro_exec_providers(ctx, upstream):
    """Returns the crate built in the exec configuration, marked so filter_deps takes it from deps and crate takes upstream."""
    built = ctx.attr.actual
    return [built[_rust_common.crate_info], built[_rust_common.dep_info], ProcMacroExecInfo(target_crate = upstream)]

_rust_proc_macro_forward = dx_library_forward_rule(
    _RUST,
    dx_forward_spec(
        provides = _DX_FORWARD_PROVIDES + [ProcMacroExecInfo],
        upstream_providers = [[_rust_common.crate_info]],
        extra_attrs = dict(RUST_LIBSTDCXX_ATTRS, actual = attr.label(
            doc = "The proc macro built in the exec configuration.",
            cfg = "exec",
            mandatory = True,
            providers = [_rust_common.crate_info],
        )),
        quiet_providers = [LintsInfo],
        upstream_cfg = cpp_runtime_transition,
        extra_providers = _rust_proc_macro_exec_providers,
        toolchains = ["@rules_rust//rust:toolchain_type"],
    ),
)

_DX_CC_FORWARD_PROVIDES = [
    _rust_common.test_crate_info,
    _rust_common.dep_info,
    CcInfo,
    DefaultInfo,
    InstrumentedFilesInfo,
    QualitySourcesInfo,
]

_rust_forward_cc = dx_library_forward_rule(
    _RUST,
    dx_forward_spec(
        provides = _DX_CC_FORWARD_PROVIDES,
        required_providers = [(_rust_common.test_crate_info, "TestCrateInfo"), (_rust_common.dep_info, "DepInfo"), (CcInfo, "CcInfo")],
        upstream_providers = [[_rust_common.test_crate_info]],
        extra_attrs = RUST_DOCS_ATTRS | RUST_LIBSTDCXX_ATTRS,
        quiet_providers = [LintsInfo],
        upstream_cfg = cpp_runtime_transition,
        upstream_aspects = [dx_msvc_crt_aspect],
        validate = dx_msvc_crt_validate,
    ),
)

_rust_forward_binary = dx_executable_forward_rule(
    _RUST,
    "executable",
    dx_forward_spec(
        provides = _DX_FORWARD_PROVIDES,
        required_providers = _DX_RUST_CRATE_PROVIDERS,
        upstream_providers = [
            [_rust_common.crate_info],
            [_rust_common.test_crate_info],
        ],
        extra_attrs = RUST_LIBSTDCXX_ATTRS | dx_runtime_dlls_attr(),
        quiet_providers = [DebugPackageInfo],
        upstream_cfg = cpp_runtime_transition,
        upstream_aspects = [dx_msvc_crt_aspect],
        validate = dx_msvc_crt_validate,
        toolchains = binary_check_toolchains(),
        runtime = "mandatory",
        sibling_files = dx_runtime_dlls,
    ),
)

def _shard_launcher(ctx):
    return ctx.attr.shard_runner[DefaultInfo] if ctx.attr.shard_runner else None

_rust_forward_test = dx_executable_forward_rule(
    _RUST,
    "test",
    dx_forward_spec(
        provides = _DX_FORWARD_PROVIDES,
        required_providers = _DX_RUST_CRATE_PROVIDERS,
        upstream_providers = [
            [_rust_common.crate_info],
            [_rust_common.test_crate_info],
        ],
        extra_attrs = dx_lcov_merger_attr() | RUST_LIBSTDCXX_ATTRS | dx_runtime_dlls_attr() | dx_native_coverage_attrs() | {
            "crate": attr.label(
                doc = "The crate under test, so format checks reach its files.",
                providers = [[_rust_common.crate_info], [_rust_common.test_crate_info]],
            ),
            "coverage_lib": attr.label(
                doc = "The library whose sources the test compiles itself, so coverage counts them as production code.",
            ),
            "shard_runner": attr.label(
                doc = "The dx-runtime binary that runs the test as one Bazel test shard, or None to run it directly.",
                executable = True,
                cfg = "target",
            ),
        },
        upstream_cfg = cpp_runtime_transition,
        upstream_aspects = [dx_data_coverage_aspect, dx_msvc_crt_aspect],
        validate = dx_msvc_crt_validate,
        coverage_providers = dx_native_test_coverage,
        coverage_tools = dx_native_coverage_tools(),
        toolchains = dx_native_coverage_toolchains() + binary_check_toolchains(),
        runtime = "mandatory",
        sibling_files = dx_runtime_dlls,
        launcher = _shard_launcher,
    ),
)

_rust_wasi_forward_test = dx_wasi_test_rule(
    _RUST,
    filter_argument = True,
    provides = _DX_FORWARD_PROVIDES,
    required_providers = _DX_RUST_CRATE_PROVIDERS,
    upstream_providers = [
        [_rust_common.crate_info],
        [_rust_common.test_crate_info],
    ],
    quiet_providers = [_rust_common.test_crate_info],
)

def rust_allow_unsafe_code(rule, name, kwargs, allow_unsafe_code):
    """Returns kwargs with lint_config set to the unsafe_code allowance when allow_unsafe_code is True."""
    if not allow_unsafe_code:
        return kwargs
    if kwargs.get("lint_config") != None:
        fail(dx_rejection(rule, name, "has both allow_unsafe_code and lint_config; set one of them."))
    return dict(kwargs, lint_config = UNSAFE_CODE_ALLOWED)

def rust_build_script(name, crate_name = None, allow_unsafe_code = False, **kwargs):
    """`rust_build_script`, a `cargo_build_script` that rules_dx lints and keeps out of coverage. The script can read the files of its package, as under Cargo. allow_unsafe_code = True lets the build script use unsafe code."""
    kwargs = rust_allow_unsafe_code("rust_build_script", name, kwargs, allow_unsafe_code)
    native.filegroup(
        name = name + "_package_files",
        srcs = native.glob(["**"], allow_empty = True, exclude = ["BUILD", "BUILD.bazel", "bazel-*/**", "node_modules/**", "target/**"]),
        tags = ["manual"],
        testonly = kwargs.get("testonly"),
        visibility = ["//visibility:private"],
    )
    kwargs["data"] = [name + "_package_files"] + kwargs.get("data", [])
    features = list(kwargs.pop("features", []))
    features += [f for f in _NO_COVERAGE_FEATURES if f not in features]
    compatible_with = kwargs.get("target_compatible_with")
    rust_lint_tests(name + "_", kwargs, compatible_with = compatible_with)
    kwargs, rustc_flags = dx_warnings_as_errors(with_lint_hosts(name, kwargs), ["-Dwarnings"])
    dx_declare_checked(
        _cargo_build_script,
        name = name,
        checks = RUST_CHECKS,
        checked_target = name + "_",
        checks_compatible_with = compatible_with,
        crate_name = rust_crate_name(name, crate_name),
        features = features,
        **dx_prepend_flags(kwargs, "rustc_flags", rustc_flags),
    )

def _with_linkopts(name, kwargs, testonly = None):
    """Returns kwargs with linkopts and additional_linker_inputs moved to a cc_library in link_deps, so linkopts can be a select and also reaches every Rust target that links the crate."""
    out = dict(kwargs)
    linkopts = out.pop("linkopts", None)
    additional_linker_inputs = out.pop("additional_linker_inputs", None)
    if not linkopts and not additional_linker_inputs:
        return out
    cc_library(
        name = name + "_linkopts",
        testonly = testonly or kwargs.get("testonly"),
        additional_linker_inputs = additional_linker_inputs,
        linkopts = linkopts,
        tags = dx_upstream_tags(kwargs.get("tags")),
        visibility = ["//visibility:private"],
    )
    out["link_deps"] = (out.get("link_deps") or []) + [":" + name + "_linkopts"]
    return out

def _wrap_crate(wrap, what, upstream_rule, forward_rule, name, srcs, crate_name, edition, visibility, allow_unsafe_code, kwargs, link = False, extra_forward_kwargs = {}, checked_target = None, outputs = None, checks = RUST_CHECKS):
    """Declares one crate through wrap with the lint, crate name, libstdc++ and warning settings every crate macro shares. checked_target names the target the checks read when that is not name. The lint tests of a library with min_os read <name>_min_os, as its check targets do, because name fails in a build for an older OS."""
    kwargs = cross_lint_compile_only(rust_allow_unsafe_code(what, name, kwargs, allow_unsafe_code))
    built = name + LIBRARY_MIN_OS_SUFFIX if wrap == dx_wrap and "min_os" in kwargs else None
    kwargs = rust_target_lint(name, kwargs, checked_target = checked_target or built)
    wrap(
        name,
        upstream_rule,
        forward_rule,
        srcs,
        visibility = visibility,
        upstream_kwargs = rust_libstdcxx_upstream(dict(kwargs, crate_name = rust_crate_name(name, crate_name), edition = edition, rustc_env = rust_package_name_env(name, kwargs.get("rustc_env"))), link = link),
        extra_forward_kwargs = _libstdcxx_forward(kwargs.get("rustc_flags")) | extra_forward_kwargs,
        checks = checks,
        **(kwargs | ({"checked_target": checked_target} if checked_target else {}) | ({"outputs": outputs} if outputs else {})),
    )

def rust_library(
        name,
        srcs,
        crate_name = None,
        edition = RUST_EDITION,
        visibility = None,
        allow_unsafe_code = False,
        **kwargs):
    """Minimal wrapper over rust_library. allow_unsafe_code = True lets the crate use unsafe code."""
    _wrap_crate(dx_wrap, "rust_library", _rust_library, _rust_forward, name, srcs, crate_name, edition, visibility, allow_unsafe_code, _with_linkopts(name, kwargs), outputs = {"docs": rust_library_docs})

def _declare_binary(name, *, srcs, crate_name = None, edition = RUST_EDITION, visibility = None, runtime_dlls = None, allow_unsafe_code = False, upstream_rule = _rust_binary, forward_rule = _rust_forward_binary, checked_target = None, **kwargs):
    dx_require_srcs("rust_binary", name, srcs)
    _wrap_crate(dx_wrap_binary, "rust_binary", upstream_rule, forward_rule, name, srcs, crate_name, edition, visibility, allow_unsafe_code, _with_linkopts(name, kwargs), link = True, extra_forward_kwargs = {"runtime_dlls": runtime_dlls} if runtime_dlls != None else {}, checked_target = checked_target)

def rust_binary(
        name,
        *,
        srcs = None,
        crate_name = None,
        edition = RUST_EDITION,
        visibility = None,
        runtime_dlls = None,
        allow_unsafe_code = False,
        **kwargs):
    """Minimal wrapper over rust_binary. runtime_dlls are symlinked next to the executable. edition defaults to 2024; crate_name defaults to the target name with - and / as _. srcs is required. allow_unsafe_code = True lets the crate use unsafe code."""
    _declare_binary(name, srcs = srcs, crate_name = crate_name, edition = edition, visibility = visibility, runtime_dlls = runtime_dlls, allow_unsafe_code = allow_unsafe_code, **kwargs)
    dx_debug_symbols(name, kwargs, visibility = visibility)

_TEST_HARNESS = Label("//rust/private/tools/test_harness")

def _with_test_harness(kwargs):
    """Returns the upstream test kwargs with a crate in place of libtest that fails when the crate registers no test."""
    if kwargs.get("use_libtest_harness") == False:
        return kwargs
    out = dx_append_flags(kwargs, "deps", [_TEST_HARNESS])
    out["aliases"] = (out.get("aliases") or {}) | {_TEST_HARNESS: "noprelude:test"}
    return out

def _manifest_dir_env(name):
    """CARGO_MANIFEST_DIR as the package path, and "." in the root package, so env!("CARGO_MANIFEST_DIR") does not embed the sandbox path."""
    label = native.package_relative_label(name)
    return {"CARGO_MANIFEST_DIR": "/".join([part for part in [label.repo_root, label.package] if part]) or "."}

def _test_package_name_env(name, crate, rustc_env):
    """Returns the rustc_env of a test: its own package name for srcs, and the one it inherits for crate."""
    return rust_package_name_env(name, rustc_env) if crate == None else rustc_env or {}

def _with_cargo_binaries(kwargs, cargo_binaries):
    """Returns kwargs with the programs of cargo_binaries as data, and their paths in the CARGO_BIN_EXE_<name> variables of the compiler and the test."""
    if not cargo_binaries:
        return kwargs
    paths = {"CARGO_BIN_EXE_" + name: "./$(rootpath %s)" % binary for name, binary in cargo_binaries.items()}
    given = kwargs.get("data") or []
    listed = [native.package_relative_label(label) for label in given] if type(given) == "list" else []
    binaries = {native.package_relative_label(binary): None for binary in cargo_binaries.values()}
    return kwargs | {
        "data": given + [str(binary) for binary in binaries if binary not in listed],
        "env": paths | (kwargs.get("env") or {}),
        "rustc_env": paths | (kwargs.get("rustc_env") or {}),
    }

def rust_test(
        name,
        *,
        srcs = None,
        crate = None,
        edition = RUST_EDITION,
        visibility = None,
        cargo_binaries = None,
        coverage_lib = None,
        runtime_dlls = None,
        allow_unsafe_code = False,
        allow_empty = False,
        **kwargs):
    """Minimal wrapper over rust_test. cargo_binaries maps the name of a Cargo binary to its rust_binary, whose path the test finds in CARGO_BIN_EXE_<name>. coverage_lib is the library whose sources the test compiles itself, so coverage counts them as production code. runtime_dlls are symlinked next to the executable. edition defaults to 2024. With shard_count above 1, a shard runner splits the libtest tests over the shards. allow_unsafe_code = True lets the crate use unsafe code. allow_empty = True passes a test that registers no test case."""
    if allow_empty:
        kwargs["env"] = (kwargs.get("env") or {}) | {"DX_ALLOW_EMPTY_TESTS": "1"}
    kwargs = _with_cargo_binaries(kwargs, cargo_binaries)
    kwargs = _with_linkopts(name, rust_allow_unsafe_code("rust_test", name, kwargs, allow_unsafe_code), testonly = True)
    if dx_is_wasi_test("rust_test", name, kwargs.get("platforms"), web_rule = "rust_wasm_bindgen_test"):
        rejection = rust_wasi_test_rejection(name, coverage_lib, runtime_dlls)
        if rejection != None:
            fail(rejection)
        kwargs = rust_target_lint(name, kwargs)
        _rust_wasi_test(name, srcs, crate, edition, visibility, **kwargs)
        return
    shard_count = kwargs.get("shard_count")
    sharded = type(shard_count) == "int" and shard_count > 1
    absolute_binaries = bool(cargo_binaries) and kwargs.get("use_libtest_harness") == False and "DX_RUNTIME_TOOL" not in (kwargs.get("env") or {})
    launched = sharded or absolute_binaries
    if launched:
        kwargs["env"] = (kwargs.get("env") or {}) | {"DX_RUNTIME_TOOL": "shard_runner"}
    kwargs = rust_target_lint(name, cross_lint_compile_only(kwargs))
    upstream_kwargs = _with_test_harness(rust_libstdcxx_upstream(kwargs, link = True))
    upstream_kwargs["crate"] = crate
    upstream_kwargs["edition"] = edition
    upstream_kwargs["crate_name"] = rust_crate_name(name, kwargs.get("crate_name"))
    upstream_kwargs["rustc_env"] = _manifest_dir_env(name) | _test_package_name_env(name, crate, kwargs.get("rustc_env"))
    forward_kwargs = _libstdcxx_forward(kwargs.get("rustc_flags"))
    if crate != None:
        forward_kwargs["crate"] = crate
    if coverage_lib != None:
        forward_kwargs["coverage_lib"] = coverage_lib
    if runtime_dlls != None:
        forward_kwargs["runtime_dlls"] = runtime_dlls
    if launched:
        forward_kwargs["shard_runner"] = Label("@dx_prebuilt//:runtime")
    dx_wrap_test(name, _rust_test, _rust_forward_test, srcs, visibility = visibility, upstream_kwargs = upstream_kwargs, extra_forward_kwargs = forward_kwargs, upstream_env = True, checks = RUST_CHECKS, **kwargs)

def rust_bench(
        name,
        *,
        srcs = None,
        crate = None,
        crate_features = None,
        tags = None,
        visibility = None,
        **kwargs):
    """A rust_test run by `dx bench`; it reports its bencher output as dx-bench.json."""
    dx_bench_test(
        name,
        rust_test,
        native_test,
        kwargs | {"env": {"DX_RUNTIME_TOOL": "bench_report"} | (kwargs.get("env") or {})},
        tags = tags,
        visibility = visibility,
        binary_kwargs = {"srcs": srcs, "crate": crate, "crate_name": rust_crate_name(name, kwargs.get("crate_name")), "crate_features": (crate_features or []) + ["dx_bench"]},
        build_defaults = {"use_libtest_harness": False},
        runner_kwargs = {"src": Label("@dx_prebuilt//:runtime")},
        pass_binary = True,
        argv = ["--bench", "--output-format", "bencher"],
    )

def rust_wasi_test_rejection(name, coverage_lib, runtime_dlls):
    """Returns the rejection for a WASI rust_test with an attribute that only a native test uses, or None."""
    unused = [attribute for attribute, value in {"coverage_lib": coverage_lib, "runtime_dlls": runtime_dlls}.items() if value != None]
    return "rust_test {}: a WASI test cannot use {}; remove it".format(name, " or ".join(unused)) if unused else None

def _rust_wasi_test(name, srcs, crate, edition, visibility, **kwargs):
    """Builds the test crate for WASI preview 1 and runs it under Wasmtime."""
    upstream_kwargs = _with_test_harness(_rust_warnings_as_errors(kwargs))
    upstream_kwargs["crate"] = crate
    upstream_kwargs["edition"] = edition
    upstream_kwargs["crate_name"] = rust_crate_name(name, kwargs.get("crate_name"))
    upstream_kwargs["rustc_env"] = _test_package_name_env(name, crate, kwargs.get("rustc_env"))
    dx_wrap_wasi_test(name, _rust_test, _rust_wasi_forward_test, srcs, visibility = visibility, upstream_kwargs = upstream_kwargs, checks = RUST_CHECKS, **kwargs)

def rust_proc_macro(
        name,
        srcs,
        crate_name = None,
        edition = RUST_EDITION,
        visibility = None,
        allow_unsafe_code = False,
        **kwargs):
    """Minimal wrapper over rust_proc_macro. allow_unsafe_code = True lets the crate use unsafe code."""
    _rust_proc_macro_exec(
        name = name + "_exec",
        actual = name + "_upstream",
        tags = dx_upstream_tags(kwargs.get("tags")),
        testonly = kwargs.get("testonly"),
        visibility = ["//visibility:private"],
        **_libstdcxx_forward(kwargs.get("rustc_flags")),
    )
    _wrap_crate(dx_wrap, "rust_proc_macro", _rust_proc_macro_upstream, _rust_proc_macro_forward, name, srcs, crate_name, edition, visibility, allow_unsafe_code, kwargs, extra_forward_kwargs = {"actual": name + "_exec"})

def rust_shared_library(
        name,
        srcs,
        crate_name = None,
        edition = RUST_EDITION,
        visibility = None,
        allow_unsafe_code = False,
        **kwargs):
    """Minimal wrapper over rust_shared_library that links the C++ runtime into the library, so whatever loads it needs none. allow_unsafe_code = True lets the crate use unsafe code."""
    kwargs.setdefault("cc_runtime_linkage", select({
        _WINDOWS: "dynamic",
        "//conditions:default": "static",
    }))
    _wrap_crate(dx_wrap, "rust_shared_library", _rust_shared_library, _rust_forward_cc, name, srcs, crate_name, edition, visibility, allow_unsafe_code, _with_linkopts(name, kwargs), link = True, outputs = {"docs": rust_library_docs})

def rust_static_library(
        name,
        srcs,
        crate_name = None,
        edition = RUST_EDITION,
        visibility = None,
        allow_unsafe_code = False,
        **kwargs):
    """Minimal wrapper over rust_static_library. allow_unsafe_code = True lets the crate use unsafe code."""
    rust_static_library_with_checks(RUST_CHECKS, name, srcs, crate_name, edition, visibility, allow_unsafe_code, **kwargs)

def rust_static_library_with_checks(checks, name, srcs, crate_name = None, edition = RUST_EDITION, visibility = None, allow_unsafe_code = False, **kwargs):
    """rust_static_library whose check targets are those of checks, for a language that has to move the checks to its own platform."""
    _wrap_crate(dx_wrap, "rust_static_library", _rust_static_library, _rust_forward_cc, name, srcs, crate_name, edition, visibility, allow_unsafe_code, _with_linkopts(name, kwargs), outputs = {"docs": rust_library_docs}, checks = checks)

_FUZZ_RUSTC_FLAGS = [
    "-Zsanitizer=address",
    "-Zexternal-clangrt",
]

_FUZZ_WINDOWS_RUSTC_FLAGS = [
    "-Clink-arg=/SUBSYSTEM:CONSOLE",
]

# Why: libfuzzer-sys does not build for windows_arm64.
_FUZZ_CRATE_COMPATIBLE_WITH = select({
    Label("//core/env:windows_arm64"): unsupported("rust_fuzz"),
    "//conditions:default": [],
})

# Why: the fuzz binary links the ASan runtime, which these targets do not have.
_FUZZ_LINK_COMPATIBLE_WITH = select({
    Label("//core/env:windows_arm64"): [],
    Label("//core/platforms:fuzz_sanitizer_runtime"): [],
    "//conditions:default": unsupported("rust_fuzz_without_asan"),
})

FUZZ_COMPATIBLE_WITH = _FUZZ_CRATE_COMPATIBLE_WITH + _FUZZ_LINK_COMPATIBLE_WITH

def _rust_forward_fuzz_binary(name, target_compatible_with, tags, visibility, **kwargs):
    """Declares the fuzz program, which links only with AddressSanitizer, and <name>_crate, which the checks read without linking it and so also without AddressSanitizer."""
    _rust_forward_binary(
        name = name,
        tags = tags,
        target_compatible_with = target_compatible_with + _FUZZ_LINK_COMPATIBLE_WITH,
        visibility = visibility,
        **kwargs,
    )
    _rust_forward_binary(
        name = name + "_crate",
        tags = dx_with_tag(tags, "manual"),
        target_compatible_with = target_compatible_with,
        visibility = ["//visibility:private"],
        **kwargs,
    )

def _rust_fuzz_binary(name, **kwargs):
    _declare_binary(name, upstream_rule = _rust_fuzz_binary_upstream, forward_rule = _rust_forward_fuzz_binary, checked_target = name + "_crate", **kwargs)

def rust_fuzz_test(name, *, srcs, deps = None, visibility = None, tags = None, rustc_flags = None, rustc_env = None, **kwargs):
    """A libFuzzer binary built with sancov and AddressSanitizer plus a `<name>_run` runner for `dx fuzz`."""
    dx_require_srcs("rust_fuzz_test", name, srcs)
    binary_kwargs = {
        "srcs": srcs,
        "deps": (deps or []) + on_os(
            [],
            macos = [
                str(Label("//rust/private:fuzz_asan_runtime_macos")),
                str(Label("//rust/private:fuzz_libfuzzer")),
            ],
            windows = [
                str(Label("//rust/private:fuzz_asan_runtime_windows")),
                str(Label("//rust/private:fuzz_asan_runtime_thunk_windows")),
                str(Label("//rust/private:fuzz_libfuzzer")),
            ],
        ),
        "rustc_flags": _FUZZ_RUSTC_FLAGS + on_windows(_FUZZ_WINDOWS_RUSTC_FLAGS, []) + (rustc_flags or []),
        "rustc_env": dict(rustc_env or {}, RUSTC_BOOTSTRAP = "1"),
        "target_compatible_with": _FUZZ_CRATE_COMPATIBLE_WITH,
    }
    fuzz_kwargs = {"runtime_dlls": on_windows([Label("@dx_msvc_asan//:asan_dll_x64")], [])}
    dx_fuzz_test(name, _rust_fuzz_binary, binary_kwargs, tags = tags, visibility = visibility, fuzz_kwargs = fuzz_kwargs, **kwargs)
