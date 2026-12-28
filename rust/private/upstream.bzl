"""Rust upstream rules that pick the C++ runtime and MSVC CRT of their Rust subtree themselves."""

load("@rules_rust//rust/private:rust.bzl", _rust_binary = "rust_binary", _rust_binary_without_process_wrapper = "rust_binary_without_process_wrapper", _rust_cdylib_library = "rust_cdylib_library", _rust_test = "rust_test")
load("//core:msvc_crt.bzl", "MSVC_CRT_FROM_RUST", "msvc_coverage_copts", "msvc_crt_reset_settings", "msvc_crt_static_settings")
load("//core:no_coverage.bzl", "COVERAGE_SETTINGS", "WASM_COVERAGE_ATTRS", "wasm_coverage_settings")
load("//core:platform.bzl", "msvc_crt_static_flag")

visibility(["//rust/private/tools/msvc_paths", "//rust/tests"])

_NO_STATIC_CPP_RUNTIMES = "-static_link_cpp_runtimes"
_EXTRA_RUSTC_FLAG = str(Label("@rules_rust//rust/settings:extra_rustc_flag"))
_EXTRA_EXEC_RUSTC_FLAG = str(Label("@rules_rust//rust/settings:extra_exec_rustc_flag"))
_IS_EXEC = "//command_line_option:is exec configuration"
_COVERAGE = "//command_line_option:collect_code_coverage"
_COPT = "//command_line_option:copt"
_INPUTS = ["//command_line_option:features", _EXTRA_RUSTC_FLAG, _EXTRA_EXEC_RUSTC_FLAG, _IS_EXEC, MSVC_CRT_FROM_RUST, _COPT] + COVERAGE_SETTINGS
_OUTPUTS = ["//command_line_option:features", MSVC_CRT_FROM_RUST, _COPT] + COVERAGE_SETTINGS
_LINKED_OUTPUTS = _OUTPUTS + [_EXTRA_RUSTC_FLAG]
_FUZZ_COVERAGE_FLAGS = [
    "-Cpasses=sancov-module",
    "-Cllvm-args=-sanitizer-coverage-level=4",
    "-Cllvm-args=-sanitizer-coverage-inline-8bit-counters",
    "-Cllvm-args=-sanitizer-coverage-pc-table",
]

def _cpp_runtime_settings(settings, attr):
    """Returns the C++ runtime, MSVC CRT, coverage and MSVC coverage stdio settings of a Rust subtree."""
    coverage = wasm_coverage_settings(settings, attr)
    features = settings["//command_line_option:features"]
    from_rust = settings[MSVC_CRT_FROM_RUST]
    if attr.libstdcxx and _NO_STATIC_CPP_RUNTIMES not in features:
        features = features + [_NO_STATIC_CPP_RUNTIMES]
    extra = settings[_EXTRA_EXEC_RUSTC_FLAG] if settings[_IS_EXEC] else settings[_EXTRA_RUSTC_FLAG]
    if attr.msvc and (attr.crt_static or any([msvc_crt_static_flag(flag) for flag in extra])):
        out = msvc_crt_static_settings(features)
    else:
        out = {"//command_line_option:features": features, MSVC_CRT_FROM_RUST: from_rust}
    out[_COPT] = msvc_coverage_copts(settings[_COPT], attr.msvc, coverage[_COVERAGE])
    return out | coverage

cpp_runtime_transition = transition(
    implementation = _cpp_runtime_settings,
    inputs = _INPUTS,
    outputs = _OUTPUTS,
)

RUST_LIBSTDCXX_ATTRS = WASM_COVERAGE_ATTRS | {
    "libstdcxx": attr.bool(doc = "Whether the target platform uses libstdc++."),
    "msvc": attr.bool(doc = "Whether the target uses the MSVC ABI (cl.exe or clang-cl)."),
    "crt_static": attr.bool(doc = "Whether the target's own rustc_flags set +crt-static."),
}

def _linked_crate_transition_impl(settings, attr):
    """Returns the settings of a linked crate, without the coverage counters of a fuzz program that has it as data: only libFuzzer defines their symbols."""
    out = msvc_crt_reset_settings(settings["//command_line_option:features"], settings[MSVC_CRT_FROM_RUST])
    flags = [flag for flag in settings[_EXTRA_RUSTC_FLAG] if flag not in _FUZZ_COVERAGE_FLAGS]
    return _cpp_runtime_settings(settings | out, attr) | {_EXTRA_RUSTC_FLAG: flags}

_linked_crate_transition = transition(
    implementation = _linked_crate_transition_impl,
    inputs = _INPUTS,
    outputs = _LINKED_OUTPUTS,
)

def _fuzz_crate_transition_impl(settings, attr):
    """Returns the settings of a linked crate that gives libFuzzer the coverage of the crate and of the crates it depends on."""
    out = _linked_crate_transition_impl(settings, attr)
    return out | {_EXTRA_RUSTC_FLAG: out[_EXTRA_RUSTC_FLAG] + _FUZZ_COVERAGE_FLAGS}

_fuzz_crate_transition = transition(
    implementation = _fuzz_crate_transition_impl,
    inputs = _INPUTS,
    outputs = _LINKED_OUTPUTS,
)

def _super_impl(ctx):
    return ctx.super()

def _linking(parent, cfg = _linked_crate_transition):
    """Returns parent with a transition that links the CRT of the crate's own flags, also below a target with another CRT."""
    return rule(
        implementation = _super_impl,
        parent = parent,
        cfg = cfg,
        attrs = RUST_LIBSTDCXX_ATTRS,
    )

rust_binary = _linking(_rust_binary)
rust_fuzz_binary = _linking(_rust_binary, cfg = _fuzz_crate_transition)
rust_binary_without_process_wrapper = _linking(_rust_binary_without_process_wrapper)
rust_test = _linking(_rust_test)
rust_cdylib_library = _linking(_rust_cdylib_library)

def rust_upstream(rule):
    """Returns a macro that declares rule with deps and proc_macro_deps as the rules_rust macros pass them."""

    def _wrapped(name, deps = None, proc_macro_deps = None, **kwargs):
        rule(
            name = name,
            deps = (deps or []) + (proc_macro_deps or []),
            proc_macro_deps = proc_macro_deps,
            **kwargs,
        )

    return _wrapped
