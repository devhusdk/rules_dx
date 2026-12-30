"""Coverage analysis tests for OCaml wrappers."""

load("@bazel_skylib//lib:unittest.bzl", "analysistest", "asserts")
load("//cc/private/quality:cc.bzl", "real_cc_lint_aspect")
load("//cc/tests:resource_dir.bzl", "assert_resource_dir_declared")
load("//config:cross_tests.bzl", "cross_tests_compatible_with")
load("//core:platform_analysistest.bzl", "platform_actions_test")
load("//core/quality:compile_check.bzl", "CompileCheckInfo", "compile_check_aspect")
load("//core/testing:defs.bzl", "coverage_subject_settings")
load("//ocaml/private:defs.bzl", "OCAML_EMITTER_FLAG")
load("//ocaml/private:providers.bzl", "OCamlCmtInfo")

visibility(["//ocaml/tests/fixtures/bench", "//ocaml/tests/fixtures/dune_cc_libs", "//ocaml/tests/fixtures/dune_lib", "//ocaml/tests/fixtures/native", "//ocaml/tests/fixtures/ocaml_app/lexer", "//ocaml/tests/fixtures/runtime"])

_OUTPUT_ROOT = "bazel-out/"

def _coverage_files_impl(ctx):
    env = analysistest.begin(ctx)
    target = analysistest.target_under_test(env)
    files = target[InstrumentedFilesInfo].instrumented_files.to_list()
    asserts.true(env, [f for f in files if f.path.endswith(ctx.attr.source)], "no instrumented file ends with " + ctx.attr.source)
    runtime = [f.short_path for f in files if f.short_path.startswith("ocaml/coverage/")]
    asserts.equals(env, [], runtime)
    return analysistest.end(env)

_coverage_files_test = analysistest.make(
    _coverage_files_impl,
    attrs = {"source": attr.string()},
    config_settings = coverage_subject_settings(),
)

def ocaml_coverage_files_test(name, target_under_test, source):
    """Asserts coverage lists the OCaml source and none of the bisect runtime sources."""
    _coverage_files_test(name = name, size = "small", target_under_test = target_under_test, source = source)

def _coverage_checks_source_impl(ctx):
    env = analysistest.begin(ctx)
    target = analysistest.target_under_test(env)
    asserts.true(env, CompileCheckInfo in target, "no typecheck of the target under coverage")
    instrumented = target[DefaultInfo].files.to_list()[0].root.path
    read = [entry.cmt for entry in target[OCamlCmtInfo].owned] + (target[CompileCheckInfo].diagnostics if CompileCheckInfo in target else [])
    asserts.equals(env, [], [f.path for f in read if f.root.path == instrumented], "a quality tool reads code that bisect_ppx rewrote")
    return analysistest.end(env)

_coverage_checks_source_test = analysistest.make(
    _coverage_checks_source_impl,
    config_settings = coverage_subject_settings(),
    extra_target_under_test_aspects = [compile_check_aspect],
)

def ocaml_coverage_checks_source_test(name, target_under_test):
    """Asserts the quality tools check a target's source as written, not as bisect_ppx rewrites it, in a build with coverage."""
    _coverage_checks_source_test(name = name, size = "small", target_under_test = target_under_test)

def _manifest_impl(ctx):
    env = analysistest.begin(ctx)
    content = [a.content for a in analysistest.target_actions(env) if a.mnemonic == "FileWrite" and a.outputs.to_list()[0].basename.endswith(".bisect_sources")]
    asserts.equals(env, [ctx.attr.expected], content)
    return analysistest.end(env)

_manifest_test = analysistest.make(
    _manifest_impl,
    attrs = {"expected": attr.string()},
    config_settings = {
        "//command_line_option:collect_code_coverage": True,
        "//command_line_option:instrumentation_filter": "-//ocaml/tests/fixtures/runtime",
    },
)

def ocaml_coverage_manifest_test(name, target_under_test, expected = ""):
    """Asserts the bisect source manifest of a test is the expected text under the instrumentation filter."""
    _manifest_test(name = name, size = "small", target_under_test = target_under_test, expected = expected)

def _sys_coverage_impl(ctx):
    env = analysistest.begin(ctx)
    target = analysistest.target_under_test(env)
    writes = {a.outputs.to_list()[0].basename: a.content for a in analysistest.target_actions(env) if a.mnemonic == "FileWrite"}
    manifests = [content for name, content in writes.items() if name.endswith(".bisect_sources")]
    asserts.equals(env, [ctx.attr.sources], manifests)
    linux = not ctx.target_platform_has_constraint(ctx.attr._macos[platform_common.ConstraintValueInfo])
    metadata = [f.short_path for f in target[InstrumentedFilesInfo].metadata_files.to_list()]
    asserts.equals(env, linux, len([m for m in metadata if m.endswith("runtime_objects_list.txt")]) == 1, str(metadata))
    asserts.true(env, "LLVM_PROFDATA" in target[RunEnvironmentInfo].environment)
    for tool, key in [("llvm-cov", "DX_CC_LLVM_COV"), ("llvm-profdata", "DX_CC_LLVM_PROFDATA")]:
        shipped = len([m for m in metadata if m.split("/")[-1] == tool])
        asserts.equals(env, shipped > 1, key in target[RunEnvironmentInfo].environment, str(metadata))
    asserts.false(env, "DX_COVERAGE_CLANG_OBJECTS" in target[RunEnvironmentInfo].environment)
    return analysistest.end(env)

_sys_coverage_test = analysistest.make(
    _sys_coverage_impl,
    attrs = {
        "sources": attr.string(),
        "_macos": attr.label(default = "@platforms//os:macos"),
    },
    config_settings = {
        "//command_line_option:collect_code_coverage": True,
        "//command_line_option:instrument_test_targets": True,
        "//command_line_option:instrumentation_filter": "^//",
        str(Label("//ocaml/private/toolchain:emitter")): "sys",
    },
)

def ocaml_sys_coverage_test(name, target_under_test, sources):
    """Asserts a native test collects bisect and C stub coverage."""
    _sys_coverage_test(name = name, size = "small", target_under_test = target_under_test, sources = sources)

def _native_launcher_impl(ctx):
    env = analysistest.begin(ctx)
    actions = analysistest.target_actions(env)
    asserts.equals(env, ["ExecutableSymlink"], [a.mnemonic for a in actions if a.outputs.to_list()[0].basename == ctx.attr.launcher])
    return analysistest.end(env)

_native_launcher_test = analysistest.make(
    _native_launcher_impl,
    attrs = {"launcher": attr.string()},
)

def ocaml_native_launcher_test(name, target_under_test, launcher):
    """Asserts the launcher links to the native executable."""
    _native_launcher_test(name = name, size = "small", target_under_test = target_under_test, launcher = launcher)

def _compile_runtime_libs_impl(ctx):
    env = analysistest.begin(ctx)
    compiles = [a for a in analysistest.target_actions(env) if a.mnemonic == "CompileOCamlModule"]
    asserts.true(env, len(compiles) > 0, "no CompileOCamlModule action")
    for action in compiles:
        libs = [f.path for f in action.inputs.to_list() if "/lib/libzstd" in f.path or f.path.endswith("/bin/zstd.dll")]
        asserts.true(env, len(libs) > 0, "%s does not stage the zstd library" % action.outputs.to_list()[0].short_path)
    return analysistest.end(env)

_compile_runtime_libs_test = analysistest.make(_compile_runtime_libs_impl)

def ocaml_compile_stages_runtime_libs_test(name, target_under_test):
    """Asserts every compile action of the target stages the shared libraries the compiler loads."""
    _compile_runtime_libs_test(name = name, size = "small", target_under_test = target_under_test)

def _dune_runs_dx_impl(ctx):
    env = analysistest.begin(ctx)
    actions = analysistest.target_actions(env)
    dune = [a for a in actions if a.mnemonic == "DxDuneLibrary"]
    asserts.equals(env, 1, len(dune))
    argv = dune[0].argv
    asserts.equals(env, "ocaml_dune", argv[0].rpartition("/")[2].partition(".")[0])
    asserts.equals(env, "ocaml_dune", argv[1])
    links = [a for a in actions if a.outputs.to_list()[0].path.rpartition("/")[0].endswith("_cc")]
    asserts.true(env, len(links) > 0, "no symlink action for the C tools dune calls")
    descriptors = [a for a in links if a.outputs.to_list()[0].extension == "launch"]
    for action in descriptors:
        program = action.content.strip().rpartition("/")[2].partition(".")[0]
        asserts.equals(env, "ocaml_dune", program, action.outputs.to_list()[0].basename)
    linked = "exec_launcher" if descriptors else "ocaml_dune"
    for action in links:
        if action not in descriptors:
            inputs = [f.basename.partition(".")[0] for f in action.inputs.to_list()]
            asserts.equals(env, [linked], inputs, action.outputs.to_list()[0].basename)
    return analysistest.end(env)

_dune_runs_dx_test = analysistest.make(_dune_runs_dx_impl)

def ocaml_dune_runs_dx_test(name, target_under_test):
    """Asserts the dune step runs the ocaml_dune hub binary."""
    _dune_runs_dx_test(name = name, size = "small", target_under_test = target_under_test)

def _dune_compiler_headers_impl(ctx):
    env = analysistest.begin(ctx)
    dune = [a for a in analysistest.target_actions(env) if a.mnemonic == "DxDuneLibrary"]
    asserts.equals(env, 1, len(dune))
    words = [word.replace("$ROOT/", "") for word in dune[0].env["CONDA_OCAML_CC"].split(" ")]
    assert_resource_dir_declared(env, words, dune[0].inputs)
    return analysistest.end(env)

_dune_compiler_headers_test = analysistest.make(_dune_compiler_headers_impl)

def ocaml_dune_compiler_headers_test(name, target_under_test, **kwargs):
    """Asserts the C compiler dune calls reads its own headers from the inputs of the dune step."""
    _dune_compiler_headers_test(name = name, size = "small", target_under_test = target_under_test, **kwargs)

def _without_configuration(value):
    """Returns the value with the configuration directory of every output path in it dropped."""
    head, _, rest = value.partition(_OUTPUT_ROOT)
    return _OUTPUT_ROOT.join([head] + [part.partition("/")[2] for part in rest.split(_OUTPUT_ROOT) if part])

def _dune_commands(target):
    """Returns the command line and environment of each dune action of the target, the same for every configuration that runs the same command."""
    return [
        struct(
            argv = [_without_configuration(arg) for arg in action.argv],
            env = {name: _without_configuration(value) for name, value in action.env.items()},
        )
        for action in target.actions
        if action.mnemonic.startswith("DxDune")
    ]

def _dune_ignores_coverage_impl(ctx):
    env = analysistest.begin(ctx)
    plain = _dune_commands(ctx.attr.plain[0])
    asserts.equals(env, 1, len(plain))
    asserts.equals(env, plain, _dune_commands(analysistest.target_under_test(env)))
    return analysistest.end(env)

_dune_ignores_coverage_test = analysistest.make(
    _dune_ignores_coverage_impl,
    attrs = {"plain": attr.label(mandatory = True, cfg = analysis_test_transition(settings = {"//command_line_option:collect_code_coverage": False}), doc = "The target under test, built without coverage.")},
    config_settings = coverage_subject_settings(),
)

def ocaml_dune_ignores_coverage_test(name, target_under_test, **kwargs):
    """Asserts the dune step of a target runs the same command with coverage as without."""
    _dune_ignores_coverage_test(name = name, size = "small", target_under_test = target_under_test, plain = target_under_test, **kwargs)

def _dune_not_cc_impl(ctx):
    env = analysistest.begin(ctx)
    lint = [a for a in analysistest.target_under_test(env).actions if a.mnemonic in ["DxQualityParse", "DxRealQualityLint"]]
    asserts.equals(env, [], lint)
    return analysistest.end(env)

_dune_not_cc_test = analysistest.make(_dune_not_cc_impl, extra_target_under_test_aspects = [real_cc_lint_aspect])

def ocaml_dune_not_cc_test(name, target_under_test):
    """Asserts the cc lint shard leaves a dune library alone although it provides CcInfo for its stubs."""
    _dune_not_cc_test(name = name, size = "small", target_under_test = target_under_test)

def _manifest_shares_config_impl(ctx):
    env = analysistest.begin(ctx)
    archives = [a for a in analysistest.target_actions(env) if a.mnemonic == "ArchiveOCamlLibrary"]
    asserts.equals(env, 1, len(archives))
    inputs = [f.path for f in archives[0].inputs.to_list()]
    for f in ctx.files.members:
        asserts.true(env, f.path in inputs, "%s is not an archive input: %s" % (f.path, inputs))
    return analysistest.end(env)

_manifest_shares_config_test = analysistest.make(
    _manifest_shares_config_impl,
    attrs = {"members": attr.label_list()},
)

def ocaml_manifest_shares_config_test(name, target_under_test, members):
    """Asserts a library archives its manifest members as built in its own configuration."""
    _manifest_shares_config_test(name = name, size = "small", target_under_test = target_under_test, members = members)

def _exec_tools_shared_impl(ctx):
    env = analysistest.begin(ctx)
    compiles = [a for a in analysistest.target_actions(env) if a.mnemonic == "CompileOCamlModule"]
    asserts.equals(env, 1, len(compiles))
    asserts.true(env, ctx.executable._dx in compiles[0].inputs.to_list(), "the compile runs an ocaml_dune built outside the shared exec configuration")
    return analysistest.end(env)

_exec_tools_shared_test = analysistest.make(
    _exec_tools_shared_impl,
    attrs = {"_dx": attr.label(default = Label("@dx_prebuilt//dx:ocaml_dune"), executable = True, cfg = "exec")},
)

def ocaml_exec_tools_shared_test(name, target_under_test):
    """Asserts a module compiles with the exec tools every other rule in the build uses."""
    _exec_tools_shared_test(name = name, size = "small", target_under_test = target_under_test)

_WINDOWS = "//tools/platforms:windows_x86_64"

def _check_windows_clang_runtime(env, actions):
    links = [action for action in actions if action.mnemonic in ["DxDuneLibrary", "LinkOCamlExecutable"] and "LIB" in action.env]
    asserts.true(env, links, "no action links with LIB: %s" % [(action.mnemonic, sorted(action.env)) for action in actions])
    for action in links:
        trees = [f.path for f in action.inputs.to_list() if f.is_directory]
        libs = [directory.removeprefix("$ROOT/") for directory in action.env["LIB"].split(";")]
        found = [lib for lib in libs if lib.endswith("/lib/x86_64-pc-windows-msvc") and lib.removesuffix("/lib/x86_64-pc-windows-msvc") in trees]
        asserts.equals(env, 1, len(found), "%s names no declared Clang runtime directory in LIB: %s" % (action.mnemonic, libs))

_windows_clang_runtime_test = platform_actions_test(
    _check_windows_clang_runtime,
    config_settings = coverage_subject_settings() | {
        "//command_line_option:extra_execution_platforms": [str(Label(_WINDOWS))],
        "//command_line_option:host_platform": str(Label(_WINDOWS)),
        "//command_line_option:platforms": [str(Label(_WINDOWS))],
        OCAML_EMITTER_FLAG: "sys",
    },
    cross_tests = True,
)

def ocaml_windows_clang_runtime_test(name, target_under_test):
    """Asserts the actions that link a target on Windows find the Clang runtime libraries, which instrumented C objects name, among their inputs."""
    _windows_clang_runtime_test(name = name, size = "small", target_compatible_with = cross_tests_compatible_with("windows_x86_64"), target_under_test = target_under_test)
