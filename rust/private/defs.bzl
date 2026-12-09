"""Minimal Rust wrappers."""

load("@bazel_skylib//rules:native_binary.bzl", "native_test")
load("@rules_cc//cc/common:cc_info.bzl", "CcInfo")
load("@rules_rust//cargo:defs.bzl", _cargo_build_script = "cargo_build_script")
load("@rules_rust//rust:defs.bzl", _rust_binary = "rust_binary", _rust_common = "rust_common", _rust_library = "rust_library", _rust_proc_macro = "rust_proc_macro", _rust_shared_library = "rust_shared_library", _rust_static_library = "rust_static_library", _rust_test = "rust_test")
load("@rules_rust//rust/private:providers.bzl", "LintsInfo")
load("@rules_rust_wasm_bindgen//:defs.bzl", "RustWasmBindgenInfo", _rust_wasm_bindgen = "rust_wasm_bindgen", _rust_wasm_bindgen_test = "rust_wasm_bindgen_test")
load("//core:fuzz.bzl", "dx_fuzz_test")
load("//core:fuzz_bench.bzl", "dx_bench_test")
load("//core:msvc_crt.bzl", "MSVC_CRT_FROM_RUST", "dx_msvc_crt_aspect", "dx_msvc_crt_validate", "msvc_crt_static_settings")
load("//core:native_coverage.bzl", "dx_native_coverage_attrs", "dx_native_coverage_toolchains", "dx_native_test_coverage")
load("//core:no_coverage.bzl", "no_coverage_transition")
load("//core:platform.bzl", "msvc_crt_static_flag", "platforms_transition")
load("//core:resources.bzl", "dx_test_resource_tags")
load("//core:wrapper.bzl", "dx_data_coverage_aspect", "dx_executable_forward_rule", "dx_forward_spec", "dx_forwarded_test_kwargs", "dx_language_spec", "dx_lcov_merger_attr", "dx_library_forward_rule", "dx_quality_sources", "dx_run_env_attrs", "dx_run_environment", "dx_symlink_default_info", "dx_symlink_executable", "dx_upstream", "dx_upstream_tags", "dx_warnings_flags", "dx_without_warnings_attr", "dx_wrap", "dx_wrap_binary", "dx_wrap_forward_kwargs", "dx_wrap_test", "dx_wrap_upstream_kwargs")
load("//core/quality:sources.bzl", "QualitySourcesInfo", "RUST")
load("//rust/private/quality:rust_clippy.bzl", "UNSAFE_CODE_ALLOWED")
load("//rust/private/quality:target_lint.bzl", "cross_lint_compile_only", "rust_target_lint")
load(":build_script_cc_env.bzl", "BUILD_SCRIPT_CC_ENV")
load(":edition.bzl", "RUST_EDITION")

_DX_FORWARD_PROVIDES = [
    _rust_common.crate_info,
    _rust_common.dep_info,
    DefaultInfo,
    InstrumentedFilesInfo,
    QualitySourcesInfo,
]

_LIBSTDCXX = Label("//core/platforms:libstdcxx")
_LIBSTDCXX_READY = Label("//core/platforms:libstdcxx_dynamic_runtime")
_INCOMPATIBLE = Label("@platforms//:incompatible")
_UNWIND = Label("//rust/private:unwind")
_BUILD_SCRIPT_CC_ENV = Label("//rust:build_script_cc_env")
_NO_COVERAGE_FEATURES = ["-coverage", "-gcc_coverage_map_format", "-llvm_coverage_map_format"]
_MSVC = Label("//core/platforms:msvc")
MSVC_LINK_FLAGS = ["-Clink-arg=kernel32.lib", "-Clink-arg=ntdll.lib", "-Clink-arg=/ignore:4099"]
_CLANG_CL = Label("//core/platforms:clang_cl")
CLANG_CL_LINK_FLAGS = ["-Clink-arg=-DEFAULTLIB:libc++.lib"]
_MSVC_OPT = Label("//core/platforms:msvc_opt")

_MSVC_LINK = Label("//rust/private/tools/msvc_paths:msvc_link_exec")

MSVC_OPT_LINK_FLAGS = [
    "-Clinker=$(execpath {})".format(_MSVC_LINK),
    "-Clinker-flavor=lld-link",
]
_NO_STATIC_CPP_RUNTIMES = "-static_link_cpp_runtimes"
_EXTRA_RUSTC_FLAG = str(Label("@rules_rust//rust/settings:extra_rustc_flag"))

_COVERAGE = "//command_line_option:collect_code_coverage"

_WASIP1_PLATFORM = Label("@rules_rust//rust/platform:wasip1")

_WASM32_PLATFORM = Label("@rules_rust//rust/platform:wasm32")

def _cpp_runtime_transition_impl(settings, attr):
    """Turns off static C++ runtime linking on libstdc++ platforms."""
    features = settings["//command_line_option:features"]
    from_rust = settings[MSVC_CRT_FROM_RUST]
    if attr.libstdcxx and _NO_STATIC_CPP_RUNTIMES not in features:
        features = features + [_NO_STATIC_CPP_RUNTIMES]
    if attr.msvc and (attr.crt_static or any([msvc_crt_static_flag(flag) for flag in settings[_EXTRA_RUSTC_FLAG]])):
        return msvc_crt_static_settings(features)
    return {"//command_line_option:features": features, MSVC_CRT_FROM_RUST: from_rust}

_cpp_runtime_transition = transition(
    implementation = _cpp_runtime_transition_impl,
    inputs = ["//command_line_option:features", _EXTRA_RUSTC_FLAG, MSVC_CRT_FROM_RUST],
    outputs = ["//command_line_option:features", MSVC_CRT_FROM_RUST],
)

def _rust_binary_settings(settings, attr, _platforms):
    """Turns off static C++ runtime linking, and coverage when targeting WASI."""
    out = _cpp_runtime_transition_impl(settings, attr)
    out[_COVERAGE] = settings[_COVERAGE] and attr.wasm != "wasi"
    return out

rust_binary_transition = platforms_transition(
    _rust_binary_settings,
    inputs = ["//command_line_option:features", _EXTRA_RUSTC_FLAG, MSVC_CRT_FROM_RUST, _COVERAGE],
    outputs = ["//command_line_option:features", MSVC_CRT_FROM_RUST, _COVERAGE],
    platforms = lambda attr, _current: [str(_WASIP1_PLATFORM)] if attr.wasm == "wasi" else [],
)

RUST_LIBSTDCXX_ATTRS = {
    "libstdcxx": attr.bool(doc = "Whether the target platform uses libstdc++."),
    "msvc": attr.bool(doc = "Whether the target uses the MSVC ABI (cl.exe or clang-cl)."),
    "crt_static": attr.bool(doc = "Whether the target's own rustc_flags set +crt-static."),
}

def _libstdcxx_forward(rustc_flags = None):
    """Returns the forwarder kwargs that mark libstdc++ platforms and static CRT targets."""
    crt_static = type(rustc_flags) == "list" and any([msvc_crt_static_flag(flag) for flag in rustc_flags])
    return {
        "libstdcxx": select({_LIBSTDCXX: True, "//conditions:default": False}),
        "msvc": select({_MSVC: True, "//conditions:default": False}),
        "crt_static": crt_static,
    }

def _libstdcxx_upstream(kwargs, link):
    """Returns upstream kwargs that build only below the forwarder on libstdc++ platforms."""
    out = dx_warnings_flags(kwargs, "rustc_flags", ["-Dwarnings"])
    out["target_compatible_with"] = (out.get("target_compatible_with") or []) + select({
        _LIBSTDCXX_READY: [],
        _LIBSTDCXX: [_INCOMPATIBLE],
        "//conditions:default": [],
    })
    if link:
        out["rustc_flags"] = (out.get("rustc_flags") or []) + select({
            _MSVC: MSVC_LINK_FLAGS,
            "//conditions:default": [],
        }) + select({
            _CLANG_CL: CLANG_CL_LINK_FLAGS,
            "//conditions:default": [],
        }) + select({
            _MSVC_OPT: MSVC_OPT_LINK_FLAGS,
            "//conditions:default": [],
        })
        out["compile_data"] = (out.get("compile_data") or []) + select({
            _MSVC_OPT: [_MSVC_LINK],
            "//conditions:default": [],
        })
        out["link_deps"] = (out.get("link_deps") or []) + select({
            _LIBSTDCXX: [_UNWIND],
            "//conditions:default": [],
        })
    return out

def _crate_name(name, crate_name):
    """Returns crate_name, or the target name with - and / replaced by _."""
    if crate_name != None:
        return crate_name
    return name.replace("-", "_").replace("/", "_")

_DX_RUST_SOURCE_SPECS = [(RUST, "rs")]
_DX_RUST_SOURCE_EXTS = [".rs"]
_DX_RUST_CRATE_PROVIDERS = [(_rust_common.crate_info, "CrateInfo"), (_rust_common.dep_info, "DepInfo")]

_RUST = dx_language_spec(what = "rust_*", quality_specs = _DX_RUST_SOURCE_SPECS, allow_files = _DX_RUST_SOURCE_EXTS)

_rust_forward = dx_library_forward_rule(
    _RUST,
    dx_forward_spec(
        provides = _DX_FORWARD_PROVIDES,
        required_providers = _DX_RUST_CRATE_PROVIDERS,
        upstream_providers = [
            [_rust_common.crate_info],
            [_rust_common.test_crate_info],
        ],
        extra_attrs = RUST_LIBSTDCXX_ATTRS,
        quiet_providers = [LintsInfo],
        upstream_cfg = _cpp_runtime_transition,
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
        extra_attrs = RUST_LIBSTDCXX_ATTRS,
        upstream_cfg = _cpp_runtime_transition,
        upstream_aspects = [dx_msvc_crt_aspect],
        validate = dx_msvc_crt_validate,
    ),
)

_RUNTIME_DLLS_ATTR = {
    "runtime_dlls": attr.label_list(
        doc = "Shared libraries symlinked next to the executable, such as the Swift runtime DLLs of a linked swift_library.",
        allow_files = [".dll"],
    ),
}

def _runtime_dlls(ctx):
    seen = {}
    for dll in ctx.files.runtime_dlls:
        if dll.basename in seen:
            fail("runtime_dlls: {} and {} share the basename {}".format(seen[dll.basename].path, dll.path, dll.basename))
        seen[dll.basename] = dll
    return seen.values()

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
        extra_attrs = RUST_LIBSTDCXX_ATTRS | _RUNTIME_DLLS_ATTR | {"wasm": attr.string(doc = "Wasm target, or empty.")},
        upstream_cfg = rust_binary_transition,
        upstream_aspects = [dx_msvc_crt_aspect],
        validate = dx_msvc_crt_validate,
        runtime = "mandatory",
        sibling_files = _runtime_dlls,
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
        extra_attrs = dx_lcov_merger_attr() | RUST_LIBSTDCXX_ATTRS | _RUNTIME_DLLS_ATTR | dx_native_coverage_attrs() | {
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
        upstream_cfg = _cpp_runtime_transition,
        upstream_aspects = [dx_data_coverage_aspect, dx_msvc_crt_aspect],
        validate = dx_msvc_crt_validate,
        coverage_providers = dx_native_test_coverage,
        toolchains = dx_native_coverage_toolchains(),
        runtime = "mandatory",
        sibling_files = _runtime_dlls,
        launcher = _shard_launcher,
    ),
)

def _allow_unsafe_code(rule, name, kwargs, allow_unsafe_code):
    """Returns kwargs with lint_config set to the unsafe_code allowance when allow_unsafe_code is True."""
    if not allow_unsafe_code:
        return kwargs
    if kwargs.get("lint_config") != None:
        fail(rule + " //" + native.package_name() + ":" + name + ": set allow_unsafe_code or lint_config, not both")
    return dict(kwargs, lint_config = UNSAFE_CODE_ALLOWED)

def rust_build_script(name, build_script_env = None, toolchains = None, use_cc_toolchain = None, allow_unsafe_code = False, **kwargs):
    """`rust_build_script`, a `cargo_build_script` whose build script gets `HOST_*` and `TARGET_*` cc tools and flags from rules_dx. allow_unsafe_code = True lets the build script use unsafe code."""
    kwargs = _allow_unsafe_code("rust_build_script", name, kwargs, allow_unsafe_code)
    env = dict(build_script_env or {})
    toolchains = list(toolchains or [])
    if use_cc_toolchain not in [0, False]:
        user = env
        env = dict(BUILD_SCRIPT_CC_ENV)
        env.update(user)
        for flags in ["CFLAGS", "CXXFLAGS"]:
            if flags in user:
                env[flags] = BUILD_SCRIPT_CC_ENV[flags] + " " + user[flags]
        toolchains.append(_BUILD_SCRIPT_CC_ENV)
    features = list(kwargs.pop("features", []))
    features += [f for f in _NO_COVERAGE_FEATURES if f not in features]
    rust_target_lint(name + "_", kwargs.get("tags"))
    _cargo_build_script(
        name = name,
        build_script_env = env,
        features = features,
        toolchains = toolchains,
        use_cc_toolchain = use_cc_toolchain,
        **kwargs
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
    kwargs = cross_lint_compile_only(_allow_unsafe_code("rust_library", name, kwargs, allow_unsafe_code))
    rust_target_lint(name, kwargs.get("tags"))
    dx_wrap(
        name,
        _rust_library,
        _rust_forward,
        srcs,
        visibility = visibility,
        upstream_kwargs = _libstdcxx_upstream(dict(kwargs, crate_name = _crate_name(name, crate_name), edition = edition), link = False),
        extra_forward_kwargs = _libstdcxx_forward(kwargs.get("rustc_flags")),
        **kwargs
    )

def rust_binary(
        name,
        *,
        srcs = None,
        crate_name = None,
        edition = RUST_EDITION,
        visibility = None,
        wasm = None,
        runtime_dlls = None,
        allow_unsafe_code = False,
        **kwargs):
    """Minimal wrapper over rust_binary. runtime_dlls are symlinked next to the executable. edition defaults to 2024; crate_name defaults to the target name with - and / as _. srcs is required. allow_unsafe_code = True lets the crate use unsafe code."""
    if srcs == None:
        fail("rust_binary //" + native.package_name() + ":" + name + " needs srcs")
    if wasm not in (None, "wasi", "browser"):
        fail("rust_binary: wasm must be \"wasi\" or \"browser\", got " + repr(wasm))
    kwargs = cross_lint_compile_only(_allow_unsafe_code("rust_binary", name, kwargs, allow_unsafe_code))
    rust_target_lint(name, kwargs.get("tags"))
    if wasm == "browser":
        _rust_browser_binary(name, srcs, crate_name, edition, visibility, **kwargs)
        return
    dx_wrap_binary(
        name,
        _rust_binary,
        _rust_forward_binary,
        srcs,
        visibility = visibility,
        upstream_kwargs = _libstdcxx_upstream(dict(kwargs, crate_name = _crate_name(name, crate_name), edition = edition), link = True),
        extra_forward_kwargs = _libstdcxx_forward(kwargs.get("rustc_flags")) | {"wasm": wasm or ""} | ({"runtime_dlls": runtime_dlls} if runtime_dlls != None else {}),
        **kwargs
    )

_WASM_BINDGEN_CRATE = Label("@rules_rust_wasm_bindgen//3rdparty:wasm_bindgen")

def _with_wasm_bindgen(deps):
    """deps plus the wasm_bindgen crate."""
    if deps == None:
        return [_WASM_BINDGEN_CRATE]
    if type(deps) != "list":
        return deps + [_WASM_BINDGEN_CRATE]
    if _WASM_BINDGEN_CRATE in [native.package_relative_label(dep) for dep in deps]:
        return deps
    return deps + [_WASM_BINDGEN_CRATE]

def _rust_browser_binary(name, srcs, crate_name, edition, visibility, **kwargs):
    """Builds the binary for the browser and bundles it with wasm-bindgen."""
    upstream = name + "_upstream"
    wasm_input = name + "_wasm_input"
    bindgen = name + "_bindgen"
    kwargs["deps"] = _with_wasm_bindgen(kwargs.get("deps"))
    _rust_binary(
        name = upstream,
        **dx_wrap_upstream_kwargs(_libstdcxx_upstream(dict(kwargs, crate_name = _crate_name(name, crate_name), edition = edition), link = True), srcs)
    )
    private = {
        "tags": dx_upstream_tags(None),
        "testonly": kwargs.get("testonly"),
        "target_compatible_with": kwargs.get("target_compatible_with"),
        "visibility": ["//visibility:private"],
    }
    _rust_wasm_input(name = wasm_input, wasm_file = upstream, **private)
    _rust_wasm_bindgen(name = bindgen, wasm_file = wasm_input, target = "web", out_name = name, **private)
    _rust_browser_forward(
        name = name,
        srcs = srcs,
        upstream = bindgen,
        wasm_file = wasm_input,
        visibility = visibility,
        **dx_wrap_forward_kwargs(kwargs)
    )

def _manifest_dir_env(name):
    """CARGO_MANIFEST_DIR as the package path, so env!("CARGO_MANIFEST_DIR") does not embed the sandbox path."""
    label = native.package_relative_label(name)
    return {"CARGO_MANIFEST_DIR": "/".join([part for part in [label.workspace_root, label.package] if part])}

def rust_test(
        name,
        *,
        srcs = None,
        crate = None,
        edition = RUST_EDITION,
        visibility = None,
        wasm = None,
        preopens = None,
        runtime = None,
        coverage_lib = None,
        runtime_dlls = None,
        allow_unsafe_code = False,
        **kwargs):
    """Minimal wrapper over rust_test. runtime_dlls are symlinked next to the executable. edition defaults to 2024. With shard_count above 1, a shard runner splits the libtest tests over the shards. allow_unsafe_code = True lets the crate use unsafe code."""
    kwargs = _allow_unsafe_code("rust_test", name, kwargs, allow_unsafe_code)
    if wasm not in (None, "wasi", "browser"):
        fail("rust_test: wasm must be \"wasi\" or \"browser\", got " + repr(wasm))
    if wasm != "wasi" and (preopens != None or runtime != None):
        fail("rust_test: preopens and runtime need wasm = \"wasi\"")
    if wasm == "browser":
        if (crate == None) == (srcs == None):
            fail("rust_test: wasm = \"browser\" needs exactly one of srcs or crate")
        if srcs != None:
            crate_root = kwargs.pop("crate_root", None)
            if crate_root == None and type(srcs) == "list" and len(srcs) == 1:
                crate_root = srcs[0]
            binary = {key: kwargs.pop(key) for key in ("deps", "proc_macro_deps", "crate_name", "compile_data", "rustc_env", "rustc_env_files", "aliases", "warnings_as_errors", "lint_config") if key in kwargs}
            binary |= {key: kwargs[key] for key in ("crate_features", "rustc_flags") if key in kwargs}
            if crate_root != None:
                binary["crate_root"] = crate_root
            rust_binary(
                name = name + "_crate",
                srcs = srcs,
                edition = edition,
                wasm = "browser",
                testonly = True,
                tags = dx_upstream_tags(None),
                visibility = ["//visibility:private"],
                target_compatible_with = kwargs.get("target_compatible_with"),
                **binary
            )
            crate = ":" + name + "_crate"
        elif "lint_config" in kwargs:
            fail("rust_test //" + native.package_name() + ":" + name + ": with wasm = \"browser\" and crate, set allow_unsafe_code or lint_config on the crate")
        _rust_browser_test(name, crate, visibility = visibility, **dx_without_warnings_attr(kwargs))
        return
    if wasm == "wasi":
        rust_target_lint(name, kwargs.get("tags"))
        _rust_wasi_test(name, srcs, crate, edition, visibility, preopens, runtime, **kwargs)
        return
    shard_count = kwargs.get("shard_count")
    sharded = type(shard_count) == "int" and shard_count > 1
    if sharded:
        kwargs["env"] = (kwargs.get("env") or {}) | {"DX_RUNTIME_TOOL": "shard_runner"}
    kwargs = cross_lint_compile_only(kwargs)
    upstream_kwargs = _libstdcxx_upstream(kwargs, link = True)
    upstream_kwargs["crate"] = crate
    upstream_kwargs["edition"] = edition
    upstream_kwargs["crate_name"] = _crate_name(name, kwargs.get("crate_name"))
    upstream_kwargs["rustc_env"] = _manifest_dir_env(name) | (kwargs.get("rustc_env") or {})
    forward_kwargs = _libstdcxx_forward(kwargs.get("rustc_flags"))
    if crate != None:
        forward_kwargs["crate"] = crate
    if coverage_lib != None:
        forward_kwargs["coverage_lib"] = coverage_lib
    if runtime_dlls != None:
        forward_kwargs["runtime_dlls"] = runtime_dlls
    if sharded:
        forward_kwargs["shard_runner"] = Label("@dx_prebuilt//:runtime")
    rust_target_lint(name, kwargs.get("tags"))
    dx_wrap_test(name, _rust_test, _rust_forward_test, srcs, visibility = visibility, upstream_kwargs = upstream_kwargs, extra_forward_kwargs = forward_kwargs, upstream_env = True, **kwargs)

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
        binary_kwargs = {"srcs": srcs, "crate": crate, "crate_features": (crate_features or []) + ["dx_bench"]},
        build_defaults = {"use_libtest_harness": False},
        runner_kwargs = {"src": Label("@dx_prebuilt//:runtime")},
        pass_binary = True,
        argv = ["--bench", "--output-format", "bencher"],
    )

def _rust_wasi_test(name, srcs, crate, edition, visibility, preopens, runtime, **kwargs):
    """Builds the test crate for WASI preview 1 and runs it under Wasmtime."""
    upstream_kwargs = dx_warnings_flags({key: value for key, value in kwargs.items() if key not in ("args", "env", "data")}, "rustc_flags", ["-Dwarnings"])
    upstream_kwargs["crate"] = crate
    upstream_kwargs["edition"] = edition
    upstream_kwargs["crate_name"] = _crate_name(name, kwargs.get("crate_name"))
    forward_kwargs = {
        "data": kwargs.get("data", []),
        "guest_env": kwargs.get("env", {}),
        "preopens": preopens or {},
    }
    if runtime != None:
        forward_kwargs["runtime"] = runtime
    dx_wrap_test(name, _rust_test, _rust_wasi_run_test, srcs, visibility = visibility, upstream_kwargs = upstream_kwargs, extra_forward_kwargs = forward_kwargs, coverage_collector = False, **{key: value for key, value in kwargs.items() if key != "env"})

def rust_proc_macro(
        name,
        srcs,
        crate_name = None,
        edition = RUST_EDITION,
        visibility = None,
        allow_unsafe_code = False,
        **kwargs):
    """Minimal wrapper over rust_proc_macro. allow_unsafe_code = True lets the crate use unsafe code."""
    kwargs = cross_lint_compile_only(_allow_unsafe_code("rust_proc_macro", name, kwargs, allow_unsafe_code))
    rust_target_lint(name, kwargs.get("tags"))
    dx_wrap(
        name,
        _rust_proc_macro,
        _rust_forward,
        srcs,
        visibility = visibility,
        upstream_kwargs = _libstdcxx_upstream(dict(kwargs, crate_name = _crate_name(name, crate_name), edition = edition), link = False),
        extra_forward_kwargs = _libstdcxx_forward(kwargs.get("rustc_flags")),
        **kwargs
    )

def rust_shared_library(
        name,
        srcs,
        crate_name = None,
        edition = RUST_EDITION,
        visibility = None,
        allow_unsafe_code = False,
        **kwargs):
    """Minimal wrapper over rust_shared_library. allow_unsafe_code = True lets the crate use unsafe code."""
    kwargs = cross_lint_compile_only(_allow_unsafe_code("rust_shared_library", name, kwargs, allow_unsafe_code))
    rust_target_lint(name, kwargs.get("tags"))
    dx_wrap(
        name,
        _rust_shared_library,
        _rust_forward_cc,
        srcs,
        visibility = visibility,
        upstream_kwargs = _libstdcxx_upstream(dict(kwargs, crate_name = _crate_name(name, crate_name), edition = edition), link = True),
        extra_forward_kwargs = _libstdcxx_forward(kwargs.get("rustc_flags")),
        **kwargs
    )

def rust_static_library(
        name,
        srcs,
        crate_name = None,
        edition = RUST_EDITION,
        visibility = None,
        allow_unsafe_code = False,
        **kwargs):
    """Minimal wrapper over rust_static_library. allow_unsafe_code = True lets the crate use unsafe code."""
    kwargs = cross_lint_compile_only(_allow_unsafe_code("rust_static_library", name, kwargs, allow_unsafe_code))
    rust_target_lint(name, kwargs.get("tags"))
    dx_wrap(
        name,
        _rust_static_library,
        _rust_forward_cc,
        srcs,
        visibility = visibility,
        upstream_kwargs = _libstdcxx_upstream(dict(kwargs, crate_name = _crate_name(name, crate_name), edition = edition), link = False),
        extra_forward_kwargs = _libstdcxx_forward(kwargs.get("rustc_flags")),
        **kwargs
    )

def _rust_wasm_input_impl(ctx):
    """Forwards one Wasm module built without coverage instrumentation."""
    target = ctx.attr.wasm_file[0]
    return [
        DefaultInfo(
            files = target[DefaultInfo].files,
            runfiles = target[DefaultInfo].default_runfiles,
        ),
        target[_rust_common.crate_info],
        target[_rust_common.dep_info],
    ]

_rust_wasm_input = rule(
    implementation = _rust_wasm_input_impl,
    doc = "Builds one Wasm module without coverage instrumentation.",
    attrs = {
        "wasm_file": attr.label(
            doc = "The Rust binary to forward.",
            mandatory = True,
            cfg = no_coverage_transition,
            providers = [_rust_common.crate_info, _rust_common.dep_info],
        ),
    },
    provides = [_rust_common.crate_info, _rust_common.dep_info],
)

def _no_coverage_settings(_settings, _attr, _platforms):
    return {_COVERAGE: False}

_wasm32_transition = platforms_transition(
    _no_coverage_settings,
    outputs = [_COVERAGE],
    platforms = lambda _attr, _current: [str(_WASM32_PLATFORM)],
)

def _rust_browser_forward_impl(ctx):
    """Forwards the bindgen bundle with the crate the browser test reads."""
    upstream = ctx.attr.upstream
    crate = ctx.attr.wasm_file[0]
    providers = [
        upstream[DefaultInfo],
        upstream[RustWasmBindgenInfo],
        crate[_rust_common.crate_info],
        crate[_rust_common.dep_info],
        dx_quality_sources(ctx.files.srcs, _DX_RUST_SOURCE_SPECS, str(ctx.label)),
    ]
    if OutputGroupInfo in upstream:
        providers.append(upstream[OutputGroupInfo])
    return providers

_rust_browser_forward = rule(
    implementation = _rust_browser_forward_impl,
    doc = "Forwards one wasm-bindgen bundle of a rust_binary.",
    attrs = {
        "srcs": attr.label_list(doc = "The binary sources.", allow_files = _DX_RUST_SOURCE_EXTS),
        "upstream": attr.label(doc = "The wasm-bindgen bundle.", mandatory = True, providers = [RustWasmBindgenInfo]),
        "wasm_file": attr.label(doc = "The Wasm binary.", mandatory = True, cfg = _wasm32_transition),
    },
    provides = [_rust_common.crate_info, _rust_common.dep_info],
)

_TEST_BROWSER = str(Label("//rust/private/toolchain:test_browser"))

_BROWSER_CELLS = {
    Label("//core/platforms:linux_x86_64"): "firefox",
}

def _browser_compatible_with(kwargs):
    """Returns the caller's constraints limited to the qualified browser cells."""
    return (kwargs.get("target_compatible_with") or []) + select(
        {cell: [] for cell in _BROWSER_CELLS.keys()} | {"//conditions:default": [_INCOMPATIBLE]},
    )

_RustBrowserCrateInfo = provider(doc = "Marks a crate accepted for a browser test.", fields = [])

def _rust_browser_crate_impl(ctx):
    """Rejects a crate that is not a wasm-bindgen bundle."""
    if RustWasmBindgenInfo not in ctx.attr.crate:
        fail("rust_test: wasm = \"browser\" needs crate '{}' to be a rust_binary with wasm = \"browser\"".format(ctx.attr.crate.label))
    return [_RustBrowserCrateInfo()]

rust_browser_crate = rule(
    implementation = _rust_browser_crate_impl,
    doc = "Accepts the crate of one rust_test with wasm = \"browser\".",
    attrs = {
        "crate": attr.label(doc = "The crate under test.", mandatory = True),
    },
)

def _browser_transition_impl(settings, attr):
    """Pins the managed test browser for the qualified platform cell."""
    browser = attr.browser or settings[_TEST_BROWSER]
    return {_TEST_BROWSER: browser, _COVERAGE: False}

_browser_transition = transition(
    implementation = _browser_transition_impl,
    inputs = [_TEST_BROWSER],
    outputs = [_TEST_BROWSER, _COVERAGE],
)

def _rust_wasm_bindgen_browser_test_impl(ctx):
    """Runs the upstream browser test under the qualified cell's browser."""
    upstream = dx_upstream(ctx)
    providers = [
        dx_symlink_default_info(ctx, "rust_wasm_bindgen_test"),
        dx_run_environment(ctx, upstream[RunEnvironmentInfo] if RunEnvironmentInfo in upstream else None),
    ]
    crate = ctx.attr.crate
    providers.append(crate[_rust_common.crate_info])
    if _rust_common.dep_info in crate:
        providers.append(crate[_rust_common.dep_info])
    return providers

_rust_wasm_bindgen_browser_test = rule(
    implementation = _rust_wasm_bindgen_browser_test_impl,
    doc = "Forwards one upstream rust_wasm_bindgen_test built for the qualified browser.",
    test = True,
    attrs = {
        "browser": attr.string(doc = "The managed browser of this platform cell, or empty."),
        "browser_crate": attr.label(doc = "The rust_browser_crate of this test.", mandatory = True, providers = [_RustBrowserCrateInfo]),
        "crate": attr.label(
            doc = "The Rust crate whose providers format and lint checks read.",
            mandatory = True,
            providers = [[_rust_common.crate_info]],
        ),
        "data": attr.label_list(doc = "Runtime files for forwarded args.", allow_files = True),
        "upstream": attr.label(
            doc = "The upstream rust_wasm_bindgen_test.",
            mandatory = True,
            cfg = _browser_transition,
        ),
    } | dx_run_env_attrs(),
)

_FORWARDER_ONLY_KWARGS = ("tags", "timeout", "shard_count", "size", "local", "flaky", "args", "env", "env_inherit")

def _rust_browser_test(name, wasm, **kwargs):
    """Runs the bundle under a managed, platform-qualified browser."""
    forward = dx_forwarded_test_kwargs(kwargs)
    forward.setdefault("size", "large")
    upstream = {k: v for k, v in kwargs.items() if k not in _FORWARDER_ONLY_KWARGS}
    user_tags = forward.pop("tags", [])
    _rust_wasm_bindgen_test(
        name = name + "_upstream",
        wasm = wasm,
        tags = dx_upstream_tags(user_tags),
        visibility = ["//visibility:private"],
        **{k: v for k, v in upstream.items() if k != "visibility"}
    )
    compatible_with = _browser_compatible_with(kwargs)
    rust_browser_crate(
        name = name + "_browser_crate",
        crate = wasm,
        target_compatible_with = compatible_with,
        testonly = True,
        visibility = ["//visibility:private"],
    )
    cells = {cell: browser for cell, browser in _BROWSER_CELLS.items()}
    _rust_wasm_bindgen_browser_test(
        name = name,
        crate = wasm,
        browser_crate = name + "_browser_crate",
        upstream = name + "_upstream",
        browser = select(cells | {"//conditions:default": ""}),
        tags = dx_test_resource_tags(forward["size"], user_tags),
        target_compatible_with = compatible_with,
        visibility = kwargs.get("visibility"),
        **forward
    )

_WASMTIME = Label("//rust:wasmtime")

_EXTRA_EXEC = "//command_line_option:extra_execution_platforms"

_HOST_PLATFORM = Label("@platforms//host")

def _wasi_test_settings(settings, _attr, _platforms):
    """Turns off coverage and adds the host and WASI execution platforms."""
    return {
        _COVERAGE: False,
        _EXTRA_EXEC: settings[_EXTRA_EXEC] + [str(_HOST_PLATFORM), str(_WASIP1_PLATFORM)],
    }

_wasi_test_transition = platforms_transition(
    _wasi_test_settings,
    inputs = [_EXTRA_EXEC],
    outputs = [_COVERAGE, _EXTRA_EXEC],
    platforms = lambda _attr, _current: [str(_WASIP1_PLATFORM)],
)

def _rust_wasi_run_test_impl(ctx):
    """Runs the upstream test module through the shared Wasmtime runner."""
    upstream = dx_upstream(ctx)
    modules = [file for file in upstream[DefaultInfo].files.to_list() if file.extension == "wasm"]
    if len(modules) != 1:
        fail("rust_test: '" + str(upstream.label) + "' built " + str(len(modules)) +
             " .wasm files for wasm32-wasip1, want exactly one; set srcs or crate to a Rust crate that builds one test module")
    runner = ctx.attr._runner[0]
    link = dx_symlink_executable(ctx, runner[DefaultInfo].files_to_run.executable)
    preopen_files = {guest: target[DefaultInfo].files.to_list()[0] for guest, target in ctx.attr.preopens.items()}
    runfiles = ctx.runfiles(files = [link] + modules + [ctx.file.runtime, ctx.file._managed] + preopen_files.values() + ctx.files.data)
    for dep in [runner, ctx.attr.runtime, ctx.attr._managed] + ctx.attr.data + ctx.attr.preopens.values():
        runfiles = runfiles.merge(dep[DefaultInfo].default_runfiles)
    environment = {
        "DX_WASI_ENV": json.encode(ctx.attr.guest_env),
        "DX_WASI_MANAGED_RUNTIME": ctx.file._managed.short_path,
        "DX_WASI_MODULE": modules[0].short_path,
        "DX_WASI_PREOPENS": json.encode({guest: file.short_path for guest, file in preopen_files.items()}),
        "DX_WASI_RUNTIME": ctx.file.runtime.short_path,
    }
    return [
        DefaultInfo(executable = link, files = depset([link]), runfiles = runfiles),
        dx_run_environment(ctx, RunEnvironmentInfo(environment = environment)),
        upstream[_rust_common.crate_info],
        upstream[_rust_common.dep_info],
    ] + ([upstream[_rust_common.test_crate_info]] if _rust_common.test_crate_info in upstream else [])

_rust_wasi_run_test = rule(
    implementation = _rust_wasi_run_test_impl,
    doc = "Runs one Rust test crate as a WASI preview 1 module under Wasmtime.",
    test = True,
    attrs = {
        "data": attr.label_list(doc = "Files the test needs at run time.", allow_files = True),
        "guest_env": attr.string_dict(doc = "Environment variables the guest sees."),
        "preopens": attr.string_keyed_label_dict(doc = "Guest directory to the file staged there.", allow_files = True),
        "runtime": attr.label(doc = "The WASI runtime. On Windows it must be a native `.exe`, `.cmd` or `.bat`.", default = _WASMTIME, allow_single_file = True),
        "srcs": attr.label_list(doc = "The test crate sources.", allow_files = True),
        "upstream": attr.label(doc = "The test crate built for wasm32-wasip1.", mandatory = True, cfg = _wasi_test_transition),
        "_managed": attr.label(default = _WASMTIME, allow_single_file = True),
        "_runner": attr.label(default = "//tools/testing/wasi:wasi_test_runner", executable = True, cfg = no_coverage_transition),
    } | dx_run_env_attrs(),
    provides = [_rust_common.crate_info, _rust_common.dep_info],
)

_FUZZ_RUSTC_FLAGS = [
    "-Cpasses=sancov-module",
    "-Cllvm-args=-sanitizer-coverage-level=4",
    "-Cllvm-args=-sanitizer-coverage-inline-8bit-counters",
    "-Cllvm-args=-sanitizer-coverage-pc-table",
    "-Zsanitizer=address",
    "-Zexternal-clangrt",
]

def rust_fuzz_test(name, *, srcs, deps = None, visibility = None, tags = None, rustc_flags = None, rustc_env = None, libfuzzer_sys, **kwargs):
    """A libFuzzer binary built with sancov and AddressSanitizer plus a `<name>_run` runner for `dx fuzz`."""
    binary_kwargs = {
        "srcs": srcs,
        "deps": (deps or []) + [libfuzzer_sys] + select({
            Label("@platforms//os:macos"): [
                Label("//rust/private:fuzz_asan_runtime_macos"),
                Label("//rust/private:fuzz_libfuzzer_macos"),
            ],
            "//conditions:default": [],
        }),
        "rustc_flags": _FUZZ_RUSTC_FLAGS + select({
            Label("@platforms//os:windows"): ["-Clink-arg=/SUBSYSTEM:CONSOLE"],
            "//conditions:default": [],
        }) + (rustc_flags or []),
        "rustc_env": dict(rustc_env or {}, RUSTC_BOOTSTRAP = "1"),
        "target_compatible_with": select({
            Label("//core/platforms:fuzz_sanitizer_runtime"): [],
            "//conditions:default": [Label("@platforms//:incompatible")],
        }),
    }
    dx_fuzz_test(name, rust_binary, binary_kwargs, tags = tags, visibility = visibility, **kwargs)
