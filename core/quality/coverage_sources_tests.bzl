"""Golden tests for the coverage source manifest aspect."""

load("@bazel_skylib//lib:new_sets.bzl", "sets")
load("@bazel_skylib//lib:unittest.bzl", "asserts")
load("@bazel_skylib//rules:diff_test.bzl", "diff_test")
load("//core:platform_key.bzl", "only_on")
load("//core/testing:defs.bzl", "target_test")
load("//elixir/private:defs.bzl", "ELIXIR_COMPATIBLE_WITH")
load("//erlang/private:defs.bzl", "ERLANG_COMPATIBLE_WITH")
load(":coverage_sources.bzl", "DX_BUILT_OUTPUT_GROUP", "DX_COVERAGE_SOURCES_OUTPUT_GROUP", "DxCoverageSourcesInfo", "dx_coverage_sources_aspect")

visibility(["//core/..."])

_PACKAGE = "core/quality/testdata/coverage_sources/"
_FIXTURES = "//core/quality/testdata/coverage_sources:"

_ZIG_COVERAGE_COMPATIBLE_WITH = only_on([Label("@platforms//os:linux"), Label("@platforms//os:macos")])

_KCOV_COVERAGE_COMPATIBLE_WITH = only_on([Label("@platforms//os:linux")])

_VUE_TEST_ROWS = ["test source vue/tests/fixtures/hello/" + name for name in [
    "helper.js",
    "Hello.test.js",
    "HelloGreeting.vue",
    "OptionsGreeting.vue",
    "StaticGreeting.vue",
    "TypedGreeting.vue",
]]

_FLUTTER_ROWS = ["%s source flutter/tests/fixtures/flutter_app/app/lib/%s" % (kind, name) for kind in ["prod", "test"] for name in [
    "app.dart",
    "main.dart",
    "src/count_label.dart",
    "src/home_page.dart",
    "src/parts_list.dart",
    "src/parts_model.dart",
    "src/tip_banner.dart",
]]

_PYTHON_TEST_ROWS = ["test source python/private/coverage/" + name for name in [
    "dx_script_tests.py",
    "dx_pytest_exit.py",
    "dx_runfiles_paths.py",
    "sitecustomize.py",
]]

def _coverage_fixture_impl(ctx):
    """Reports its srcs as instrumented files."""
    return [coverage_common.instrumented_files_info(ctx, source_attributes = ["srcs"], dependency_attributes = ["deps"])]

coverage_fixture = rule(
    implementation = _coverage_fixture_impl,
    doc = "Toolchain-free target that reports its srcs as instrumented files.",
    attrs = {
        "srcs": attr.label_list(allow_files = True, doc = "Instrumented files."),
        "deps": attr.label_list(doc = "Targets whose instrumented files are also reported."),
    },
)

def _executable_fixture_impl(ctx):
    """Writes an executable that needs its data to run."""
    out = ctx.actions.declare_file(ctx.label.name)
    ctx.actions.write(out, "", is_executable = True)
    return [DefaultInfo(executable = out, runfiles = ctx.runfiles(files = ctx.files.data))]

executable_fixture = rule(
    implementation = _executable_fixture_impl,
    doc = "Toolchain-free executable without instrumented files.",
    attrs = {"data": attr.label_list(allow_files = True, doc = "Runfiles.")},
    executable = True,
)

def _coverage_transition_impl(settings, attr):
    """Turns on coverage with the case's instrumentation options and platform."""
    return {
        "//command_line_option:collect_code_coverage": True,
        "//command_line_option:instrument_test_targets": attr.instrument_test_targets,
        "//command_line_option:instrumentation_filter": "^//",
        "//command_line_option:platforms": attr.platform or settings["//command_line_option:platforms"],
    }

_coverage_transition = transition(
    implementation = _coverage_transition_impl,
    inputs = ["//command_line_option:platforms"],
    outputs = [
        "//command_line_option:collect_code_coverage",
        "//command_line_option:instrument_test_targets",
        "//command_line_option:instrumentation_filter",
        "//command_line_option:platforms",
    ],
)

def _coverage_manifest_impl(ctx):
    """Returns the manifest the aspect writes for the target, or the expected manifest."""
    target = ctx.attr.target[0]
    if not ctx.attr.expect:
        return [DefaultInfo(files = target[OutputGroupInfo][DX_COVERAGE_SOURCES_OUTPUT_GROUP])]
    expected = ctx.actions.declare_file(ctx.label.name + ".txt")
    header = "v2 cell " + (ctx.attr.cell or target[DxCoverageSourcesInfo].cell)
    ctx.actions.write(expected, "".join([line + "\n" for line in [header] + ctx.attr.rows]))
    return [DefaultInfo(files = depset([expected]))]

_coverage_manifest = rule(
    implementation = _coverage_manifest_impl,
    doc = "The coverage source manifest of one target under coverage, or the expected manifest.",
    attrs = {
        "cell": attr.string(doc = "Expected cell, or empty for the target's cell."),
        "expect": attr.bool(doc = "Write the expected manifest instead."),
        "instrument_test_targets": attr.bool(doc = "Instrument test targets."),
        "platform": attr.string(doc = "Target platform, or empty for the host platform."),
        "rows": attr.string_list(doc = "Expected rows after the header, in manifest order."),
        "target": attr.label(aspects = [dx_coverage_sources_aspect], cfg = _coverage_transition, mandatory = True),
    },
)

def _generated_impl(env, target):
    """Checks that the target's manifest inputs hold its generated file."""
    asserts.equals(env, 1, len(target[OutputGroupInfo][DX_COVERAGE_SOURCES_OUTPUT_GROUP].to_list()), "want one manifest")
    files = [(file.is_source, file.short_path) for file in target[DxCoverageSourcesInfo].files.to_list()]
    asserts.equals(env, [(False, _PACKAGE + "gen.cc")], files)

_generated_test = target_test(
    _generated_impl,
    config_settings = {
        "//command_line_option:collect_code_coverage": True,
        "//command_line_option:experimental_collect_code_coverage_for_generated_files": True,
        "//command_line_option:instrumentation_filter": "^//",
    },
    extra_target_under_test_aspects = [dx_coverage_sources_aspect],
)

def _built_impl(env, target):
    """Checks which files the group of a build by output groups holds for the target."""
    groups = target[OutputGroupInfo] if OutputGroupInfo in target else {}
    built = groups[DX_BUILT_OUTPUT_GROUP].to_list() if DX_BUILT_OUTPUT_GROUP in groups else []
    asserts.set_equals(env, sets.make(env.ctx.attr.built), sets.make([file.basename for file in built]))

_built_test = target_test(
    _built_impl,
    attrs = {"built": attr.string_list(doc = "Expected file names.")},
    extra_target_under_test_aspects = [dx_coverage_sources_aspect],
)

def _rows(kind, names):
    """Returns the expected rows for fixture source files."""
    return ["%s source %s%s" % (kind, _PACKAGE, name) for name in names]

def _owned(names):
    """Returns the expected rows for fixture source files a production target owns."""
    return _rows("prod", names) + _rows("test", names)

def _js_rows(test, support = []):
    """Returns the expected rows of a JavaScript test that lists js_probe."""
    return _rows("prod", ["js_probe.cjs"]) + _rows("test", ["js_part.cjs", "js_probe.cjs"] + support + [test])

def coverage_sources_analysis_tests(name):
    """Instantiates the coverage source manifest tests as one suite."""
    split = ["lib.rs", "split.rs"]
    tests_on = {"instrument_test_targets": True}
    x86_64 = {"cell": "linux_x86_64", "platform": str(Label("//tools/platforms:linux_x86_64"))}
    arm64 = {"cell": "linux_arm64", "platform": str(Label("//tools/platforms:linux_arm64"))}
    cases = [
        ({}, "rust", "split_lib", _owned(split)),
        ({}, "rust_test", "split_lib_test", _owned(split)),
        (tests_on, "self_contained", "self_contained_test", _owned(["self_contained.rs"]) + _rows("test", ["unit.rs"])),
        ({"target_compatible_with": _ZIG_COVERAGE_COMPATIBLE_WITH}, "zig_test", "calc_test", _owned(["calc.zig"])),
        ({"target_compatible_with": _KCOV_COVERAGE_COMPATIBLE_WITH}, "fortran_test", "fcalc_test", _owned(["calc.f90"])),
        ({}, "header", "header_lib", _owned(["header.cc", "header.h"])),
        ({}, "testonly", "helper_lib", _rows("test", ["helper.cc"])),
        ({}, "dep_test", "dep_test", _owned(["dep.cc"]) + _rows("test", ["helper.cc", "dep_test.cc"])),
        ({"target_compatible_with": ELIXIR_COMPATIBLE_WITH}, "elixir_app", "elixir_probe", _owned(["elixir_probe.ex"])),
        ({"target_compatible_with": ELIXIR_COMPATIBLE_WITH}, "elixir_test", "elixir_probe_test", _owned(["elixir_probe.ex"])),
        ({"target_compatible_with": ERLANG_COMPATIBLE_WITH}, "erlang_app", "erlang_probe", _owned(["erlang_probe.erl"])),
        ({"target_compatible_with": ERLANG_COMPATIBLE_WITH}, "erlang_bytecode", "erlang_beam_probe", _owned(["erlang_beam_probe.erl"])),
        ({}, "data", "data_test", _rows("test", ["helper.cc"])),
        (tests_on, "subject", "subject_test", _owned(split) + _rows("test", ["t/perl_probe.t"])),
        ({}, "vue_library", "vue_probe", _rows("test", ["VueProbe.vue"])),
        (tests_on, "vue_test", Label("//vue/tests/fixtures/hello:hello_test"), _VUE_TEST_ROWS),
        (tests_on, "perl_test", "perl_probe_test", _rows("test", ["t/perl_probe.t"])),
        (tests_on, "d_test", "d_probe_test", _rows("test", ["d_probe.d"])),
        (tests_on, "go_test", "go_probe_test", _owned(["go_probe.go"]) + _rows("test", ["go_probe_test.go"])),
        (tests_on, "python_test", "python_probe_test", _owned(["python_probe.py"]) + _PYTHON_TEST_ROWS + _rows("test", ["python_probe_test.py"])),
        (tests_on, "typescript_test", "ts_probe_test", _owned(["ts_probe.mts"]) + _rows("test", ["ts_probe.test.mts"])),
        (tests_on, "javascript_node_test", "js_node_probe_test", _js_rows("js_node_probe.test.cjs", ["js_support.cjs"])),
        (tests_on, "javascript_jest_test", "js_jest_probe_test", _js_rows("js_jest_probe.test.cjs")),
        (tests_on, "javascript_vitest_test", "js_vitest_probe_test", _js_rows("js_vitest_probe.test.mjs", ["js_vitest.config.mjs"])),
        (tests_on, "javascript_typescript_library", "js_ts_probe_test", _owned(["ts_probe.mts"]) + _rows("test", ["js_ts_probe.test.mjs"])),
        ({}, "flutter_test", Label("//flutter/tests/fixtures/flutter_app/app:app_test"), _FLUTTER_ROWS),
        (tests_on, "haskell_test", "haskell_probe_test", _rows("test", ["haskell_probe.hs"])),
        (tests_on, "powershell_test", "pwsh_probe_test", _rows("test", ["pwsh_probe.ps1"])),
        (x86_64, "x86_64", "arm_only_lib", _owned(["common.cc"])),
        (arm64, "arm64", "arm_only_lib", _owned(["common.cc", "arm.cc"])),
    ]
    tests = []
    for options, suffix, fixture, rows in cases:
        case = name + "_" + suffix
        target = fixture if type(fixture) == "Label" else _FIXTURES + fixture
        _coverage_manifest(name = case + "_actual", target = target, testonly = True, **options)
        _coverage_manifest(name = case + "_expected", target = target, expect = True, rows = rows, testonly = True, **options)
        diff_test(name = case, size = "small", file1 = case + "_actual", file2 = case + "_expected")
        tests.append(case)
    _generated_test(name = name + "_generated", size = "small", target_under_test = _FIXTURES + "generated_lib")
    tests.append(name + "_generated")
    for fixture, built in [
        ("gen", ["gen.cc"]),
        ("tool", ["tool", "gen.cc"]),
        ("testonly_tool", ["testonly_tool", "gen.cc"]),
        ("dep_test", []),
    ]:
        case = name + "_built_" + fixture
        _built_test(name = case, size = "small", built = built, target_under_test = _FIXTURES + fixture)
        tests.append(case)
    native.test_suite(name = name, tests = tests)
