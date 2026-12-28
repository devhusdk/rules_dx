"""Wrapper conformance tests."""

load("@bazel_skylib//lib:unittest.bzl", "analysistest", "asserts")
load("@rules_rust//rust:defs.bzl", "rust_common")
load("@rules_rust//rust/private:providers.bzl", "LintsInfo")
load("@rules_rust_wasm_bindgen//:providers.bzl", "RustWasmBindgenInfo")
load("//core:conformance.bzl", "dx_wrapper_contract_tests")
load("//core:platform_key.bzl", "strip_exe")
load("//core/quality:sources.bzl", "KNOWN_SEMANTIC_FILE_CLASSES", "RUST")
load("//core/testing:defs.bzl", "coverage_subject_settings", "expect_equal", "starlark_test", "target_test")
load("//rust/private:defs.bzl", "rust_wasi_test_rejection")
load("//rust/private:wasm_bindgen.bzl", "rust_wasm_bindgen_test_rejection")
load("//rust/private/quality:target_lint.bzl", "compile_data")

visibility(["//rust/..."])

def rust_wrapper_registry_tests(name, size):
    """Instantiates Rust wrapper registry tests."""
    dx_wrapper_contract_tests(
        name,
        size = size,
        wrappers = {
            "binary": "//rust/tests/fixtures/hello:hello",
            "library": "//rust/tests/fixtures/hello:hello_lib",
            "test": "//rust/tests/fixtures/hello:default-name-test",
        },
        extra_checks = [
            expect_equal("rust is a known class", RUST in KNOWN_SEMANTIC_FILE_CLASSES, True),
        ] + [
            expect_equal(case, rust_wasm_bindgen_test_rejection("t", srcs, crate, kwargs), rejection)
            for case, srcs, crate, kwargs, rejection in [
                ("browser test srcs are accepted", ["a.rs"], None, {"lint_config": ":l"}, None),
                ("a browser test crate is accepted", None, ":a", {}, None),
                ("lint settings beside a crate are rejected", None, ":a", {"lint_config": ":l"}, "rust_wasm_bindgen_test //rust/tests:t has a crate; set allow_unsafe_code or lint_config on the crate."),
                ("empty browser test srcs name the test", [], None, {}, "rust_wasm_bindgen_test //rust/tests:t needs srcs."),
                ("a browser test without inputs is rejected", None, None, {}, "rust_wasm_bindgen_test //rust/tests:t needs exactly one of srcs or crate."),
                ("a browser test with both inputs is rejected", ["a.rs"], ":a", {}, "rust_wasm_bindgen_test //rust/tests:t needs exactly one of srcs or crate."),
            ]
        ] + [
            expect_equal(case, rust_wasi_test_rejection("t", coverage_lib, runtime_dlls), rejection)
            for case, coverage_lib, runtime_dlls, rejection in [
                ("a WASI test needs neither attribute", None, None, None),
                ("a WASI test takes no coverage_lib", ":lib", None, "rust_test t: a WASI test cannot use coverage_lib; remove it"),
                ("a WASI test takes no runtime_dlls", None, [":dll"], "rust_test t: a WASI test cannot use runtime_dlls; remove it"),
            ]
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
field wrapper_has_quality_sources=True"""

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
    collector, _, subcommand = script.partition(" ")
    asserts.true(env, strip_exe(collector).endswith("/tools/coverage/collect/collect_native"), "CC_CODE_COVERAGE_SCRIPT=" + script)
    asserts.equals(env, "collect_native", subcommand)
    asserts.true(env, strip_exe(run_env.get("LLVM_COV", "")).endswith("llvm-cov"), "LLVM_COV=" + run_env.get("LLVM_COV", ""))
    asserts.true(env, strip_exe(run_env.get("LLVM_PROFDATA", "")).endswith("llvm-profdata"), "LLVM_PROFDATA=" + run_env.get("LLVM_PROFDATA", ""))
    return analysistest.end(env)

_native_coverage_test = analysistest.make(
    _native_coverage_impl,
    attrs = {"objects_list": attr.string(mandatory = True)},
    config_settings = coverage_subject_settings() | {"//command_line_option:generate_llvm_lcov": True},
)

def rust_native_coverage_tests(name, target, objects_list, **kwargs):
    """Asserts a Rust test exposes its native data binary to the dx coverage collector."""
    _native_coverage_test(
        name = name,
        size = "small",
        target_under_test = target,
        objects_list = objects_list,
        **kwargs,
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

def _package_name_impl(ctx):
    env = analysistest.begin(ctx)
    names = [action.env.get("CARGO_PKG_NAME") for action in analysistest.target_actions(env) if action.mnemonic == "Rustc"]
    asserts.equals(env, [ctx.attr.expected], names)
    return analysistest.end(env)

_package_name_test = analysistest.make(
    _package_name_impl,
    attrs = {"expected": attr.string(mandatory = True)},
)

def rust_package_name_tests(name, expected):
    """Asserts the CARGO_PKG_NAME that each Rust target in expected, a dict from target to name, compiles with."""
    for target, package in expected.items():
        _package_name_test(
            name = name + "_" + target.removeprefix(":"),
            size = "small",
            target_under_test = target + "_upstream",
            expected = package,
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
    """Asserts a WASI rust_binary outputs one .wasm file."""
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
    asserts.true(env, run_env.get("DX_TEST_BINARY", "").endswith(".wasm"), "DX_TEST_BINARY is not a .wasm file")
    asserts.true(env, "DX_WASI_RUNTIME" in run_env, "DX_WASI_RUNTIME is not set")
    asserts.equals(env, "TESTBRIDGE_TEST_ONLY", run_env.get("DX_WASI_FILTER_ARGUMENT"))

_wasi_test_test = target_test(_wasi_test_impl)

def rust_wasi_test_tests(name, target, size = "small", tags = []):
    """Asserts a WASI rust_test runs one .wasm module through the shared runner."""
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

_WASM_BINDGEN_TOOLCHAIN = Label("//rust/private/toolchain/types:wasm_bindgen")

_BROWSER_REPOS = Label("@dx_firefox").repo_name.removesuffix("dx_firefox")

_ReachedReposInfo = provider(
    doc = "The repositories of the targets that a target reaches.",
    fields = {"repos": "The canonical repository names."},
)

def _reached_repos_impl(target, ctx):
    values = [getattr(ctx.rule.attr, name) for name in dir(ctx.rule.attr)]
    deps = [dep for value in values for dep in (value if type(value) == "list" else [value]) if type(dep) == "Target" and _ReachedReposInfo in dep]
    toolchains = ctx.rule.toolchains
    if toolchains and _WASM_BINDGEN_TOOLCHAIN in toolchains:
        deps.append(toolchains[_WASM_BINDGEN_TOOLCHAIN])
    return [_ReachedReposInfo(repos = depset([target.label.repo_name], transitive = [dep[_ReachedReposInfo].repos for dep in deps]))]

_reached_repos_aspect = aspect(
    implementation = _reached_repos_impl,
    doc = "Collects the repositories that a target reaches through its attributes and its wasm-bindgen toolchain.",
    attr_aspects = ["*"],
    toolchains_aspects = [str(_WASM_BINDGEN_TOOLCHAIN)],
)

def _browser_fetch_impl(env, target):
    browsers = [repo for repo in target[_ReachedReposInfo].repos.to_list() if repo.startswith(_BROWSER_REPOS)]
    asserts.equals(env, env.ctx.attr.fetches_browser, browsers != [], "browser repositories: {}".format(browsers))

_browser_fetch_test = target_test(
    _browser_fetch_impl,
    attrs = {"fetches_browser": attr.bool(mandatory = True)},
    extra_target_under_test_aspects = [_reached_repos_aspect],
)

def rust_browser_fetch_tests(name, target, fetches_browser):
    """Asserts a target reaches the repository of a browser exactly when it runs one."""
    _browser_fetch_test(
        name = name,
        size = "small",
        target_under_test = target,
        fetches_browser = fetches_browser,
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

_OWN_BINDGEN_CLI = Label("//rust/private/tools/cargo")

def _browser_own_cli_impl(ctx):
    env = analysistest.begin(ctx)
    tools = [
        file.basename
        for action in analysistest.target_actions(env)
        if action.mnemonic == "RustWasmBindgen"
        for file in action.inputs.to_list()
    ]
    asserts.true(env, _OWN_BINDGEN_CLI.name in [strip_exe(tool) for tool in tools], "the own wasm-bindgen program is not in {}".format(tools))
    return analysistest.end(env)

_browser_own_cli_test = analysistest.make(
    _browser_own_cli_impl,
    config_settings = {str(Label("//rust:wasm_bindgen_cli")): str(_OWN_BINDGEN_CLI)},
)

def rust_browser_own_cli_tests(name, target):
    """Asserts the bundle is made by the program that //rust:wasm_bindgen_cli names."""
    _browser_own_cli_test(
        name = name,
        size = "small",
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

def rust_compile_data_tests(name):
    """Asserts the cross-host lint build keeps the data whose location rustc_env expands, however either side spells the label."""
    here = "//" + native.package_name()
    starlark_test(
        name = name,
        size = "small",
        mode = "unit",
        checks = [
            expect_equal(case, compile_data(data, rustc_env), kept)
            for case, data, rustc_env, kept in [
                ("a file named with a colon", ["data.txt"], {"A": "$(rlocationpath :data.txt)"}, ["data.txt"]),
                ("a target named with its package", [":x"], {"A": "$(execpath %s:x)" % here}, [":x"]),
                ("a target named with its package's short form", ["//a:a"], {"A": "$(rootpaths //a)"}, ["//a:a"]),
                ("two locations in one value", [":x", ":y"], {"A": "$(rootpath :x) $(execpaths y)"}, [":x", ":y"]),
                ("a select, which cannot be read", [":x"], select({"//conditions:default": {}}), [":x"]),
                ("a label no value names", [":x", ":y"], {"A": "$(rlocationpath :y)", "B": ":x $(X)"}, [":y"]),
                ("no rustc_env", [":x"], None, []),
            ]
        ],
    )
