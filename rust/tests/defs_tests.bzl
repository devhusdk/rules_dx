"""Wrapper conformance tests."""

load("@bazel_skylib//lib:unittest.bzl", "analysistest", "asserts")
load("@rules_rust//rust:defs.bzl", "rust_common")
load("@rules_rust//rust/private:providers.bzl", "LintsInfo")
load("@rules_rust_wasm_bindgen//:providers.bzl", "RustWasmBindgenInfo")
load("//core:conformance.bzl", "dx_wrapper_contract_tests")
load("//core:platform_key.bzl", "strip_exe")
load("//core/private/testing:defs.bzl", "expect_equal", "starlark_test", "target_test")
load("//core/quality:sources.bzl", "KNOWN_SEMANTIC_FILE_CLASSES", "RUST")

def rust_wrapper_registry_tests(name, size):
    """Instantiates Rust wrapper registry tests."""
    dx_wrapper_contract_tests(
        name,
        include_forwarder_checks = True,
        size = size,
        wrappers = {
            "binary": "//rust/tests/fixtures/hello:hello",
            "library": "//rust/tests/fixtures/hello:hello_lib",
            "test": "//rust/tests/fixtures/hello:default-name-test",
        },
        extra_checks = [
            expect_equal("rust is a known class", RUST in KNOWN_SEMANTIC_FILE_CLASSES, True),
        ],
    )

EXPECTED_OBSERVATIONS = """subject //rust/tests/fixtures/hello:hello_cdylib_subject
file hello_cdylib_subject.txt
field cargo_tool=cargo
field cc_linker_inputs=2
field clippy_tool=clippy-driver
field crate_edition=2024
field crate_is_test=False
field crate_name=hello_cdylib
field crate_owner=//rust/tests/fixtures/hello:hello_cdylib_upstream
field crate_root=cdylib.rs
field crate_srcs=cdylib.rs
field crate_type=cdylib
field direct_sources=rust:cdylib.rs
field preserved_cc_inputs=True
field preserved_deps=True
field preserved_edition=True
field preserved_name=True
field preserved_root=True
field preserved_srcs=True
field preserved_type=True
field rustc_tool=rustc
field rustfmt_tool=rustfmt
field tools_pinned=True
field upstream=//rust/tests/fixtures/hello:hello_cdylib_upstream
field upstream_has_instrumented_files=True
field upstream_has_quality_sources=False
field wrapper=//rust/tests/fixtures/hello:hello_cdylib
field wrapper_has_instrumented_files=True
field wrapper_has_quality_sources=True
aspect_field aspect_seen=True
aspect_field field_count=27
aspect_field has_subject=True
aspect_field subject_label=//rust/tests/fixtures/hello:hello_cdylib_subject
aspect_field transitive_count=0
subject //rust/tests/fixtures/hello:hello_derive_subject
file hello_derive_subject.txt
field cargo_tool=cargo
field clippy_tool=clippy-driver
field crate_edition=2024
field crate_is_test=False
field crate_name=hello_derive
field crate_owner=//rust/tests/fixtures/hello:hello_derive_upstream
field crate_root=derive.rs
field crate_srcs=derive.rs
field crate_type=proc-macro
field direct_sources=rust:derive.rs
field preserved_deps=True
field preserved_edition=True
field preserved_name=True
field preserved_root=True
field preserved_srcs=True
field preserved_type=True
field rustc_tool=rustc
field rustfmt_tool=rustfmt
field tools_pinned=True
field upstream=//rust/tests/fixtures/hello:hello_derive_upstream
field upstream_has_instrumented_files=True
field upstream_has_quality_sources=False
field wrapper=//rust/tests/fixtures/hello:hello_derive
field wrapper_has_instrumented_files=True
field wrapper_has_quality_sources=True
aspect_field aspect_seen=True
aspect_field field_count=25
aspect_field has_subject=True
aspect_field subject_label=//rust/tests/fixtures/hello:hello_derive_subject
aspect_field transitive_count=0
subject //rust/tests/fixtures/hello:hello_lib_subject
file hello_lib_subject.txt
field cargo_tool=cargo
field clippy_tool=clippy-driver
field crate_edition=2021
field crate_is_test=False
field crate_name=hello
field crate_owner=//rust/tests/fixtures/hello:hello_lib_upstream
field crate_root=lib.rs
field crate_srcs=lib.rs
field crate_type=rlib
field direct_sources=rust:lib.rs
field preserved_deps=True
field preserved_edition=True
field preserved_name=True
field preserved_root=True
field preserved_srcs=True
field preserved_type=True
field rustc_tool=rustc
field rustfmt_tool=rustfmt
field tools_pinned=True
field upstream=//rust/tests/fixtures/hello:hello_lib_upstream
field upstream_has_instrumented_files=True
field upstream_has_quality_sources=False
field wrapper=//rust/tests/fixtures/hello:hello_lib
field wrapper_has_instrumented_files=True
field wrapper_has_quality_sources=True
aspect_field aspect_seen=True
aspect_field field_count=25
aspect_field has_subject=True
aspect_field subject_label=//rust/tests/fixtures/hello:hello_lib_subject
aspect_field transitive_count=0
subject //rust/tests/fixtures/hello:hello_staticlib_subject
file hello_staticlib_subject.txt
field cargo_tool=cargo
field cc_linker_inputs=2
field clippy_tool=clippy-driver
field crate_edition=2024
field crate_is_test=False
field crate_name=hello_staticlib
field crate_owner=//rust/tests/fixtures/hello:hello_staticlib_upstream
field crate_root=staticlib.rs
field crate_srcs=staticlib.rs
field crate_type=staticlib
field direct_sources=rust:staticlib.rs
field preserved_cc_inputs=True
field preserved_deps=True
field preserved_edition=True
field preserved_name=True
field preserved_root=True
field preserved_srcs=True
field preserved_type=True
field rustc_tool=rustc
field rustfmt_tool=rustfmt
field tools_pinned=True
field upstream=//rust/tests/fixtures/hello:hello_staticlib_upstream
field upstream_has_instrumented_files=True
field upstream_has_quality_sources=False
field wrapper=//rust/tests/fixtures/hello:hello_staticlib
field wrapper_has_instrumented_files=True
field wrapper_has_quality_sources=True
aspect_field aspect_seen=True
aspect_field field_count=27
aspect_field has_subject=True
aspect_field subject_label=//rust/tests/fixtures/hello:hello_staticlib_subject
aspect_field transitive_count=0
subject //rust/tests/fixtures/hello:hello_subject
file hello_subject.txt
field cargo_tool=cargo
field clippy_tool=clippy-driver
field crate_edition=2021
field crate_is_test=False
field crate_name=hello
field crate_owner=//rust/tests/fixtures/hello:hello_upstream
field crate_root=main.rs
field crate_srcs=main.rs
field crate_type=bin
field direct_sources=rust:main.rs
field preserved_deps=True
field preserved_edition=True
field preserved_name=True
field preserved_root=True
field preserved_srcs=True
field preserved_type=True
field rustc_tool=rustc
field rustfmt_tool=rustfmt
field tools_pinned=True
field upstream=//rust/tests/fixtures/hello:hello_upstream
field upstream_has_instrumented_files=True
field upstream_has_quality_sources=False
field wrapper=//rust/tests/fixtures/hello:hello
field wrapper_has_instrumented_files=True
field wrapper_has_quality_sources=True
aspect_field aspect_seen=True
aspect_field field_count=25
aspect_field has_subject=True
aspect_field subject_label=//rust/tests/fixtures/hello:hello_subject
aspect_field transitive_count=0
subject //rust/tests/fixtures/hello:hello_test_subject
file hello_test_subject.txt
field cargo_tool=cargo
field clippy_tool=clippy-driver
field crate_edition=2021
field crate_is_test=True
field crate_name=hello
field crate_owner=//rust/tests/fixtures/hello:hello_test_upstream
field crate_root=lib.rs
field crate_srcs=lib.rs
field crate_type=bin
field direct_sources=(none)
field preserved_deps=True
field preserved_edition=True
field preserved_name=True
field preserved_root=True
field preserved_srcs=True
field preserved_type=True
field rustc_tool=rustc
field rustfmt_tool=rustfmt
field tools_pinned=True
field upstream=//rust/tests/fixtures/hello:hello_test_upstream
field upstream_has_instrumented_files=True
field upstream_has_quality_sources=False
field wrapper=//rust/tests/fixtures/hello:hello_test
field wrapper_has_instrumented_files=True
field wrapper_has_quality_sources=True
aspect_field aspect_seen=True
aspect_field field_count=25
aspect_field has_subject=True
aspect_field subject_label=//rust/tests/fixtures/hello:hello_test_subject
aspect_field transitive_count=0"""

def rust_wrapper_conformance_tests(name, subjects):
    """Instantiates Rust wrapper conformance tests."""
    starlark_test(
        name = name,
        size = "small",
        mode = "analysis",
        subjects = subjects,
        expected_observations = EXPECTED_OBSERVATIONS,
    )

def _native_coverage_impl(ctx):
    env = analysistest.begin(ctx)
    target = analysistest.target_under_test(env)
    metadata = [f.short_path for f in target[InstrumentedFilesInfo].metadata_files.to_list()]
    asserts.true(
        env,
        ctx.attr.objects_list in metadata,
        "missing " + ctx.attr.objects_list + " in " + str(metadata),
    )
    run_env = target[RunEnvironmentInfo].environment
    script = run_env.get("CC_CODE_COVERAGE_SCRIPT", "")
    asserts.true(env, strip_exe(script).endswith("/tools/coverage/collect/collect_native"), "CC_CODE_COVERAGE_SCRIPT=" + script)
    asserts.true(env, strip_exe(run_env.get("LLVM_COV", "")).endswith("llvm-cov"), "LLVM_COV=" + run_env.get("LLVM_COV", ""))
    asserts.true(env, strip_exe(run_env.get("LLVM_PROFDATA", "")).endswith("llvm-profdata"), "LLVM_PROFDATA=" + run_env.get("LLVM_PROFDATA", ""))
    return analysistest.end(env)

_native_coverage_test = analysistest.make(
    _native_coverage_impl,
    attrs = {"objects_list": attr.string(mandatory = True)},
    config_settings = {
        "//command_line_option:collect_code_coverage": True,
        "//command_line_option:experimental_generate_llvm_lcov": True,
        "//command_line_option:features": ["-coverage", "-gcc_coverage_map_format"],
    },
)

def rust_native_coverage_tests(name, target, objects_list, **kwargs):
    """Asserts a Rust test exposes its native data binary to the dx coverage collector."""
    _native_coverage_test(
        name = name,
        size = "small",
        target_under_test = target,
        objects_list = objects_list,
        **kwargs
    )

def _default_crate_name_impl(ctx):
    env = analysistest.begin(ctx)
    target = analysistest.target_under_test(env)
    if rust_common.test_crate_info in target:
        name = target[rust_common.test_crate_info].crate.name
    else:
        name = target[rust_common.crate_info].name
    asserts.equals(env, ctx.attr.expected, name)
    return analysistest.end(env)

_default_crate_name_test = analysistest.make(
    _default_crate_name_impl,
    attrs = {"expected": attr.string(mandatory = True)},
)

def rust_default_crate_name_tests(name, target, expected):
    """Asserts a Rust target defaults its crate name to the rewritten target name."""
    _default_crate_name_test(
        name = name,
        size = "small",
        target_under_test = target,
        expected = expected,
    )

def _lints_forward_impl(ctx):
    env = analysistest.begin(ctx)
    target = analysistest.target_under_test(env)
    asserts.equals(env, ctx.attr.expected, LintsInfo in target)
    return analysistest.end(env)

_lints_forward_test = analysistest.make(
    _lints_forward_impl,
    attrs = {"expected": attr.bool(mandatory = True)},
)

def rust_lints_forward_tests(name, target, expected):
    """Asserts a dx Rust library exposes LintsInfo exactly when it sets lint_config."""
    _lints_forward_test(
        name = name,
        size = "small",
        target_under_test = target,
        expected = expected,
    )

def _crate_srcs(target):
    if rust_common.test_crate_info in target:
        crate = target[rust_common.test_crate_info].crate
    else:
        crate = target[rust_common.crate_info]
    return crate.name, [src.short_path for src in crate.srcs.to_list()]

def _test_srcs_split_impl(ctx):
    env = analysistest.begin(ctx)
    test_name, test_srcs = _crate_srcs(analysistest.target_under_test(env))
    lib_name, lib_srcs = _crate_srcs(ctx.attr.lib)
    asserts.equals(env, lib_name, test_name)
    asserts.false(env, ctx.attr.test_src in lib_srcs, "{} is in the library srcs".format(ctx.attr.test_src))
    asserts.true(env, ctx.attr.test_src in test_srcs, "{} is missing from the test srcs".format(ctx.attr.test_src))
    for src in lib_srcs:
        asserts.true(env, src in test_srcs, "{} is missing from the test srcs".format(src))
    return analysistest.end(env)

_test_srcs_split_test = analysistest.make(
    _test_srcs_split_impl,
    attrs = {
        "lib": attr.label(mandatory = True),
        "test_src": attr.string(mandatory = True),
    },
)

def rust_test_srcs_split_tests(name, lib, test, test_src, size = "small"):
    """Asserts a test_srcs-only file builds only into the unit test."""
    _test_srcs_split_test(
        name = name,
        size = size,
        target_under_test = test,
        lib = lib,
        test_src = test_src,
    )

def _browser_cell_impl(env, target):
    run_env = target[RunEnvironmentInfo].environment
    asserts.equals(env, "firefox", run_env.get("BROWSER_TYPE", ""))
    asserts.true(env, rust_common.crate_info in target, "no crate providers for fmt and lint")

_browser_cell_test = target_test(
    _browser_cell_impl,
    config_settings = {
        str(Label("//rust/private/toolchain:test_browser")): "chrome",
    },
)

def _wasi_binary_impl(env, target):
    files = target[DefaultInfo].files.to_list()
    asserts.equals(env, 1, len(files))
    asserts.true(env, files[0].path.endswith(".wasm"), "{} is not a .wasm file".format(files[0].path))

_wasi_binary_test = target_test(_wasi_binary_impl)

def rust_wasi_binary_tests(name, target):
    """Asserts a wasm = "wasi" rust_binary outputs one .wasm file."""
    _wasi_binary_test(
        name = name,
        size = "small",
        target_under_test = target,
    )

def _wasi_test_impl(env, target):
    executable = target[DefaultInfo].files_to_run.executable
    asserts.true(env, executable.basename.startswith(target.label.name), "{} is not the test's own executable".format(executable.path))
    asserts.true(env, rust_common.crate_info in target or rust_common.test_crate_info in target, "no crate providers for fmt and lint")
    run_env = target[RunEnvironmentInfo].environment
    asserts.true(env, run_env.get("DX_WASI_MODULE", "").endswith(".wasm"), "DX_WASI_MODULE is not a .wasm file")
    asserts.true(env, "DX_WASI_RUNTIME" in run_env, "DX_WASI_RUNTIME is not set")

_wasi_test_test = target_test(_wasi_test_impl)

def rust_wasi_test_tests(name, target, size = "small", tags = []):
    """Asserts a wasm = "wasi" rust_test runs one .wasm module through the shared runner."""
    _wasi_test_test(
        name = name,
        size = size,
        tags = tags,
        target_under_test = target,
    )

def rust_browser_cell_tests(name, target):
    """Asserts a browser test runs the qualified cell's browser over the command line flag."""
    _browser_cell_test(
        name = name,
        size = "small",
        target_under_test = target,
        target_compatible_with = [
            "@platforms//cpu:x86_64",
            "@platforms//os:linux",
        ],
    )

def _browser_binary_impl(env, target):
    asserts.true(env, RustWasmBindgenInfo in target, "RustWasmBindgenInfo is missing")
    names = [file.basename for file in target[DefaultInfo].files.to_list()]
    asserts.true(env, target.label.name + ".js" in names, "{}.js is not an output".format(target.label.name))
    asserts.true(env, target.label.name + "_bg.wasm" in names, "{}_bg.wasm is not an output".format(target.label.name))

_browser_binary_test = target_test(_browser_binary_impl)

def rust_browser_binary_tests(name, target):
    """Asserts a rust_wasm_bindgen_binary provides the bindgen bundle."""
    _browser_binary_test(
        name = name,
        size = "small",
        target_under_test = target,
    )

def _browser_wasm_bindgen_impl(ctx):
    env = analysistest.begin(ctx)
    target = analysistest.target_under_test(env)
    names = [dep.dep.name for dep in target[rust_common.dep_info].direct_crates.to_list()]
    asserts.equals(env, ctx.attr.direct, "wasm_bindgen" in names, "wasm_bindgen in the direct crates {}".format(names))
    return analysistest.end(env)

_browser_wasm_bindgen_test = analysistest.make(
    _browser_wasm_bindgen_impl,
    attrs = {"direct": attr.bool()},
)

def rust_browser_wasm_bindgen_tests(name, target, direct):
    """Asserts a rust_wasm_bindgen_binary gets wasm_bindgen as a direct crate only when no dep brings it."""
    _browser_wasm_bindgen_test(
        name = name,
        size = "small",
        direct = direct,
        target_under_test = target,
    )

def _msvc_opt_pdb_impl(ctx):
    env = analysistest.begin(ctx)
    target = analysistest.target_under_test(env)
    pdbs = [f.basename for f in target[OutputGroupInfo].pdb_file.to_list()]
    asserts.equals(env, [ctx.attr.expected], pdbs)
    return analysistest.end(env)

_msvc_opt_pdb_test = analysistest.make(
    _msvc_opt_pdb_impl,
    attrs = {"expected": attr.string()},
    config_settings = {"//command_line_option:compilation_mode": "opt"},
)

def rust_msvc_opt_pdb_tests(name, target, expected):
    """Asserts an MSVC opt rust_binary declares exactly its own PDB."""
    _msvc_opt_pdb_test(
        name = name,
        size = "small",
        expected = expected,
        target_compatible_with = ["@platforms//os:windows"],
        target_under_test = target,
    )

def _shard_runner_impl(ctx):
    env = analysistest.begin(ctx)
    target = analysistest.target_under_test(env)
    info = target[DefaultInfo]
    run_env = target[RunEnvironmentInfo].environment
    if ctx.attr.sharded:
        executable = info.files_to_run.executable
        asserts.true(env, executable.dirname.endswith(".launcher"), "executable " + executable.path)
        binary = [f for f in info.files.to_list() if f != executable]
        asserts.equals(env, 1, len(binary))
        asserts.true(env, run_env.get("DX_TEST_BINARY", "").endswith("/" + binary[0].short_path), "DX_TEST_BINARY=" + run_env.get("DX_TEST_BINARY", ""))
        asserts.equals(env, binary[0].short_path, run_env.get("DX_COVERAGE_TEST_BINARY"))
        runfiles = [f.short_path for f in info.default_runfiles.files.to_list()]
        asserts.true(env, binary[0].short_path in runfiles, "binary not in runfiles")
        asserts.true(env, [p for p in runfiles if strip_exe(p).endswith("/dx_runtime")] != [], "dx_runtime not in runfiles")
        asserts.equals(env, "shard_runner", run_env.get("DX_RUNTIME_TOOL"))
    else:
        asserts.false(env, "DX_TEST_BINARY" in run_env, "unsharded test sets DX_TEST_BINARY")
        asserts.false(env, "DX_RUNTIME_TOOL" in run_env, "unsharded test sets DX_RUNTIME_TOOL")
        asserts.false(env, info.files_to_run.executable.dirname.endswith(".launcher"), "unsharded test uses a launcher")
    return analysistest.end(env)

_shard_runner_test = analysistest.make(
    _shard_runner_impl,
    attrs = {"sharded": attr.bool(mandatory = True)},
)

def rust_shard_runner_tests(name, sharded, unsharded, size):
    """Asserts a sharded rust_test runs through the shard runner and an unsharded one does not."""
    _shard_runner_test(name = name + "_sharded", size = size, target_under_test = sharded, sharded = True)
    _shard_runner_test(name = name + "_unsharded", size = size, target_under_test = unsharded, sharded = False)
    native.test_suite(name = name, tests = [name + "_sharded", name + "_unsharded"])

def _rustc_out_dir(env, target):
    rustc = [a for a in target.actions if a.mnemonic == "Rustc"]
    asserts.equals(env, 1, len(rustc), "want one Rustc action in %s" % target.label)
    out_dirs = [arg[len("--out-dir="):] for a in rustc for arg in a.argv if arg.startswith("--out-dir=")]
    asserts.equals(env, 1, len(out_dirs), "want one --out-dir in %s" % target.label)
    return out_dirs[0] if out_dirs else None

def _private_out_dir_impl(ctx):
    env = analysistest.begin(ctx)
    out_dirs = [_rustc_out_dir(env, crate) for crate in ctx.attr.crates]
    asserts.equals(env, len(out_dirs), len({out_dir: None for out_dir in out_dirs}), "Rustc actions share an --out-dir: %s" % out_dirs)
    return analysistest.end(env)

_private_out_dir_test = analysistest.make(
    _private_out_dir_impl,
    attrs = {"crates": attr.label_list(doc = "Crates whose Rustc actions must each have their own --out-dir.")},
)

def rust_private_out_dir_tests(name, crates):
    """Asserts the Rustc actions of crates, which share a crate_name, write to distinct --out-dir directories."""
    _private_out_dir_test(
        name = name,
        size = "small",
        crates = crates,
        target_under_test = crates[0],
    )
