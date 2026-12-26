"""Wrapper conformance tests for Erlang."""

load("@bazel_skylib//lib:unittest.bzl", "analysistest", "asserts")
load("//cli/launcher:defs.bzl", "native_launch_descriptor_path")
load("//core:cells.bzl", "cell_cases")
load("//core:conformance.bzl", "dx_wrapper_contract_tests")
load("//core:failure_test.bzl", "failure_test", "failure_test_rule")
load("//core:platform_analysistest.bzl", "platform_target_test")
load("//core:platform_key.bzl", "strip_exe")
load("//core/testing:check_targets.bzl", "declared_check_kinds")
load("//core/testing:defs.bzl", "coverage_subject_settings", "expect_contains", "expect_equal", "starlark_test")
load("//erlang/private:app.bzl", "erlang_app_rejection")
load("//erlang/private:defs.bzl", "ERLANG_COMPATIBLE_WITH", "ERLANG_SOURCE_GLOBS", "LOCAL_NODE_ARGS", "app_sources", "ct_run_args", "erlang_bytecode_rejection", "erlang_nif", "erlang_nif_rejection", "escript_nif_message", "lcov_apps_dirs", "native_priv_files", "nif_linkopts", "nif_priv_path", "split_test_sources", "test_app_label")
load("//erlang/private:kwargs.bzl", "beam_app_forward_kwargs", "erlang_bytecode_kwargs", "erlang_erlc_kwargs", "erlang_kwargs", "nif_priv", "release_priv_path")
load("//erlang/private:launch.bzl", "otp_launch_descriptor")
load("//erlang/private:providers.bzl", "BeamInfo")
load("//tools/testing:analysis_actions.bzl", "actions_with_mnemonic", "launch_descriptor_lines")

visibility(["//elixir/tests/fixtures/runtime", "//erlang/tests/fixtures/empty", "//erlang/tests/fixtures/negative/declared_dep", "//erlang/tests/fixtures/nif_cpp", "//erlang/tests/fixtures/nif_escript", "//erlang/tests/fixtures/runtime"])

_macos_failure_test = failure_test_rule({"//command_line_option:platforms": str(Label("//tools/platforms:macos_arm64"))})

def erlang_nif_min_os_test(name, size):
    """Checks that //... builds the targets of an erlang_nif with min_os only where they are built for that min_os, and that <name>_too_old fails at the erlang_nif."""
    nif = name + "_nif"
    c_name = "_" + nif + "_c"
    public = "dx-public-" + nif
    erlang_nif(name = nif, srcs = [], min_os = {"macos": "99.0"}, target_compatible_with = ["@platforms//:incompatible"])
    built = [target for target, rule in native.existing_rules().items() if nif in target and "manual" not in rule["tags"]]
    starlark_test(
        name = name,
        size = size,
        checks = [
            expect_equal("//... builds the nif and its C library for min_os", sorted(built), ["_" + nif + "_c_min_os", nif + "_min_os"]),
            expect_equal("dx finds the C library by the name of the nif", public in native.existing_rule(c_name)["tags"], True),
            expect_equal("the C library has every check target", declared_check_kinds(c_name), ["format", "lint", "typecheck"]),
            expect_equal(
                "dx finds the check targets of the C library by the name of the nif",
                [kind for kind in declared_check_kinds(c_name) if public not in native.existing_rule(c_name + "." + kind)["tags"]],
                [],
            ),
        ],
        mode = "unit",
    )
    needs_newer = name + "_needs_newer"
    erlang_nif(name = needs_newer, srcs = [], min_os = {"macos": "99.0"}, tags = ["manual"])
    _macos_failure_test(
        name = name + "_too_old",
        size = size,
        expected_failure_substring = "//erlang/tests:" + needs_newer + " needs macos 99.0",
        target_compatible_with = ERLANG_COMPATIBLE_WITH,
        target_under_test = ":" + needs_newer,
    )

def _glob(patterns, exclude = [], **_kwargs):
    return [",".join(patterns) + "!" + ",".join(exclude)]

def erlang_wrapper_contract_tests(name, size):
    """Instantiates Erlang wrapper contract tests."""
    dx_wrapper_contract_tests(
        name,
        size = size,
        file_classes = ["erlang"],
        extra_checks = [
            expect_equal("erlang guard is a select by default", type(erlang_kwargs({})["target_compatible_with"]), "select"),
            expect_equal("erlang guard stays with a user list", type(erlang_kwargs({"target_compatible_with": ["//x:y"]})["target_compatible_with"]), "select"),
            expect_equal("rules that compile nothing do not hide warnings_as_errors", erlang_kwargs({"warnings_as_errors": False}).get("warnings_as_errors"), False),
            expect_equal("warnings_as_errors adds -Werror once with the strict app warnings", erlang_erlc_kwargs({"warnings_as_errors": True, "erlc_opts": ["-Werror", "+debug_info"]}, [])["erlc_opts"], ["+debug_info", "-Werror", "+warn_untyped_record", "+warn_unused_import", "+warn_export_vars", "+warn_export_all", "+warn_missing_spec"]),
            expect_equal("test code may export_all and leave out specs", erlang_erlc_kwargs({"warnings_as_errors": True, "erlc_opts": ["+debug_info"]}, [], test = True)["erlc_opts"], ["+debug_info", "-Werror", "+warn_untyped_record", "+warn_unused_import", "+warn_export_vars", "+nowarn_export_all"]),
            expect_equal("warnings_as_errors False drops -Werror", erlang_erlc_kwargs({"warnings_as_errors": False, "erlc_opts": ["-Werror", "+debug_info"]}, [])["erlc_opts"], ["+debug_info"]),
            expect_equal("unset erlc_opts follow the flag", type(erlang_erlc_kwargs({}, ["+debug_info"])["erlc_opts"]), "select"),
            expect_equal("erlc kwargs drop the attribute", "warnings_as_errors" in erlang_erlc_kwargs({"warnings_as_errors": True}, []), False),
            expect_equal("apps with listed sources get the strict erlc flags", erlang_erlc_kwargs({"warnings_as_errors": True, "srcs": ["src/a.erl"], "hdrs": ["include/a.hrl"]}, ["+debug_info"])["erlc_opts"], ["+debug_info", "-Werror", "+warn_untyped_record", "+warn_unused_import", "+warn_export_vars", "+warn_export_all", "+warn_missing_spec"]),
            expect_equal("apps with prebuilt beams keep erlc_opts unset", "erlc_opts" in erlang_erlc_kwargs({"warnings_as_errors": True, "beam_files": [":beams"]}, []), False),
            expect_equal("bytecode hands back its erlc_opts target", erlang_bytecode_kwargs({"warnings_as_errors": True, "erlc_opts": ":opts"})[1:], (":opts", ["-Werror", "+warn_untyped_record", "+warn_unused_import", "+warn_export_vars", "+warn_export_all", "+warn_missing_spec"])),
            expect_equal("testonly bytecode may export_all and leave out specs", erlang_bytecode_kwargs({"warnings_as_errors": True, "testonly": True})[2], ["-Werror", "+warn_untyped_record", "+warn_unused_import", "+warn_export_vars", "+nowarn_export_all"]),
            expect_equal("bytecode kwargs drop erlc_opts", "erlc_opts" in erlang_bytecode_kwargs({"erlc_opts": ":opts"})[0], False),
            expect_equal(
                "bad attributes are rejected with the target",
                [
                    erlang_app_rejection("erlang_app", "a", [":beams"], ["+debug_info"], {}),
                    erlang_app_rejection("erlang_test_app", "a", None, None, {"extra_hdrs": [], "extra_srcs": [":gen"]}),
                    erlang_bytecode_rejection("b", None, None),
                    erlang_bytecode_rejection("b", ["b.beam"], "ebin"),
                    erlang_nif_rejection("c/d"),
                ],
                [
                    "erlang_app //erlang/tests:a cannot combine erlc_opts with beam_files.",
                    "erlang_test_app //erlang/tests:a cannot combine extra_srcs with beam_files, hdrs, srcs, priv or license_files.",
                    "erlang_bytecode //erlang/tests:b needs exactly one of outs and dest.",
                    "erlang_bytecode //erlang/tests:b needs exactly one of outs and dest.",
                    "erlang_nif //erlang/tests:c/d needs a file name as its name, not a path.",
                ],
            ),
            expect_equal(
                "good attributes are accepted",
                [
                    erlang_app_rejection("erlang_app", "a", [":beams"], None, {"extra_srcs": []}),
                    erlang_bytecode_rejection("b", None, "ebin"),
                    erlang_nif_rejection("c"),
                ],
                [None, None, None],
            ),
            expect_equal("erlang keeps user tags", erlang_kwargs({"tags": ["t"]})["tags"], ["t"]),
            expect_equal("native priv keeps libraries", native_priv_files(["priv/a.so", "priv/b.dylib", "priv/c.dll", "priv/d.txt", "priv/e.so.1"]), ["priv/a.so", "priv/b.dylib", "priv/c.dll"]),
            expect_contains("nif refusal names label", escript_nif_message("//x:cli", [("app", "x/priv/a.so")]), "//x:cli"),
            expect_contains("nif refusal names app and file", escript_nif_message("//x:cli", [("app", "x/priv/a.so")]), "app: x/priv/a.so"),
            expect_contains("nif refusal says how to fix", escript_nif_message("//x:cli", []), "ship the app in a release or run it with erlang_app"),
            expect_equal("lcov finds example apps", lcov_apps_dirs(["erlang/tests/fixtures/erlang_app/store/src/kv_store.erl", "erlang/tests/fixtures/erlang_app/proto/src/p.erl"]), "erlang/tests/fixtures/erlang_app"),
            expect_equal("lcov joins sorted roots", lcov_apps_dirs(["erlang/tests/fixtures/erlang_app/store/src/kv_store.erl", "erlang/tests/runtime/src/dx_runtime_probe.erl"]), "erlang/tests:erlang/tests/fixtures/erlang_app"),
            expect_equal("lcov skips non app sources", lcov_apps_dirs(["a/src/x.erl", "a/b/src/x.hrl", "lib/a.erl", "x/y/lib/z.erl"]), ""),
            expect_equal("apps forward target_compatible_with", beam_app_forward_kwargs(False, [], None, {"target_compatible_with": ["@platforms//:incompatible"]}), {"target_compatible_with": ["@platforms//:incompatible"]}),
            expect_equal("test apps forward target_compatible_with", beam_app_forward_kwargs(True, [], None, {"target_compatible_with": ["@platforms//:incompatible"]}), {"testonly": True, "target_compatible_with": ["@platforms//:incompatible"]}),
            expect_equal("apps omit unset target_compatible_with", beam_app_forward_kwargs(False, [], None, {}), {}),
            expect_equal("headers in a test's srcs are not compiled", split_test_sources(["test/a_tests.erl", "test/a.hrl"]), (["test/a_tests.erl"], ["test/a.hrl"])),
            expect_equal("a test runs the test variant of its app", str(test_app_label("//apps/web")), str(Label("//apps/web:web_test_app"))),
            expect_equal("nifs land in the app priv directory", nif_priv_path("kv_checksum_nif"), "priv/kv_checksum_nif.so"),
            expect_equal("nifs land in priv after globbed and extra files", nif_priv({"extra_priv": ["x.txt"]}, ["//n:nif"], _glob), ["priv/**/*!x.txt", "x.txt", "//n:nif"]),
            expect_equal("label extra_priv is not excluded from the glob", nif_priv({"extra_priv": ["//p:f"]}, [], lambda patterns, exclude = [], **_k: exclude), ["//p:f"]),
            expect_equal("release priv keeps subdirectories", release_priv_path("apps/web", "apps/web/priv/static/app.js"), "static/app.js"),
            expect_equal("release priv keeps top-level files", release_priv_path("apps/web", "apps/web/priv/schema.sql"), "schema.sql"),
            expect_equal("root package priv keeps subdirectories", release_priv_path("", "priv/static/app.js"), "static/app.js"),
            expect_equal("external app priv keeps subdirectories", release_priv_path("../+hex+cowboy", "../+hex+cowboy/priv/a/b.txt"), "a/b.txt"),
            expect_equal("priv files of other packages land by name", release_priv_path("apps/web", "nifs/priv/web_nif.so"), "web_nif.so"),
            expect_equal("windows nifs are dlls", nif_priv_path("kv_checksum_nif", True), "priv/kv_checksum_nif.dll"),
            expect_equal("nifs link per os and add nothing elsewhere", str(nif_linkopts("//x:s")), str(select({
                "//conditions:default": [],
                Label("@platforms//os:linux"): ["-Wl,--version-script=$(execpath //x:s)"],
                Label("@platforms//os:macos"): ["-Wl,-undefined,dynamic_lookup", "-Wl,-exported_symbol,_nif_init"],
            }))),
            expect_equal("suites start no epmd", ct_run_args([]), ["-sname", "undefined", "-start_epmd", "false"]),
            expect_equal("suite args follow the local node", ct_run_args(["-ct_hooks cth_surefire"]), LOCAL_NODE_ARGS + ["-ct_hooks cth_surefire"]),
            expect_equal("named suites keep their node", ct_run_args(["-sname peer_host"]), ["-sname peer_host"]),
            expect_equal("long names keep their node", ct_run_args(["-name", "a@b"]), ["-name", "a@b"]),
            expect_equal("other cells are incompatible", [str(c) for c in cell_cases("//erlang/private/toolchain", ["linux_x86_64"], "erlang")["//conditions:default"]], [str(Label("@platforms//:incompatible")), str(Label("//core/platforms:erlang_unsupported"))]),
            expect_equal("tools run from the real exe path", otp_launch_descriptor("+otp+root", "erl", None, True), "program=+otp+root/bin/erl.exe\nenv_default=PATH\t/dx_no_path\n"),
            expect_equal("a native launcher reads the descriptor beside it", native_launch_descriptor_path("bin/dialyzer.exe"), "bin/dialyzer.launch"),
            expect_equal("escripts pass the archive as the path", otp_launch_descriptor("+otp+root", "escript", "_main/x.escript", True), "program=+otp+root/bin/escript.exe\npath=_main/x.escript\nenv_default=PATH\t/dx_no_path\n"),
            expect_equal("the test runner gets its mode and flags after the archive", otp_launch_descriptor("+otp+root", "escript", "_main/r", False, "+otp+root/OTP_VERSION", ["ct", "--suite=s"]), "program=+otp+root/bin/escript\npath=_main/r\narg=ct\narg=--suite=s\nenv_dir=ERL_ROOTDIR\t+otp+root/OTP_VERSION\nenv_default=HOME\t/tmp\n"),
            expect_equal("unix tools get the OTP root and a HOME default", otp_launch_descriptor("+otp+root", "erl", None, False, "+otp+root/OTP_VERSION"), "program=+otp+root/bin/erl\nenv_dir=ERL_ROOTDIR\t+otp+root/OTP_VERSION\nenv_default=HOME\t/tmp\n"),
            expect_equal("default apps own the globs", app_sources({}, _glob), [",".join(ERLANG_SOURCE_GLOBS) + "!"]),
            expect_equal("explicit srcs are the owned files", app_sources({"srcs": ["lib/a.erl"], "hdrs": ["lib/a.hrl"]}, _glob), ["lib/a.erl", "lib/a.hrl"]),
            expect_equal("prebuilt beams own no sources", app_sources({"beam_files": [":beams"]}, _glob), []),
            expect_equal("extra sources leave the globs", app_sources({"extra_srcs": ["src/gen.erl", ":gen"]}, _glob), [",".join(ERLANG_SOURCE_GLOBS) + "!src/gen.erl"]),
        ],
    )

def _beam_info_impl(ctx):
    env = analysistest.begin(ctx)
    target = analysistest.target_under_test(env)
    asserts.true(env, BeamInfo in target, "erlang_app must carry BeamInfo")
    info = target[BeamInfo]
    owned = sorted([f.basename for f in info.owned.to_list()])
    asserts.equals(env, ctx.attr.owned, owned)
    asserts.equals(env, ctx.attr.app_name, info.app_name)
    asserts.equals(env, ctx.attr.plts, sorted([f.basename for f in info.plts]))
    return analysistest.end(env)

_beam_info_test = analysistest.make(
    _beam_info_impl,
    attrs = {"app_name": attr.string(), "owned": attr.string_list(), "plts": attr.string_list()},
)

def erlang_beam_info_test(name, target, app_name, owned, plts = [], **kwargs):
    """Asserts an app rule exports its compiled beams (or ebin directories) and PLTs in BeamInfo."""
    _beam_info_test(name = name, size = "small", target_under_test = target, app_name = app_name, owned = owned, plts = plts, **kwargs)

def erlang_escript_nif_refusal_test(name, target, message, **kwargs):
    """Asserts an erlang_escript_archive that bundles a NIF app fails analysis with `message`."""
    failure_test(name = name, target = target, expected_failure_substring = message, **kwargs)

def _check_macos_nif_coverage(env, target):
    environment = target[RunEnvironmentInfo].environment
    metadata = [f.path for f in target[InstrumentedFilesInfo].metadata_files.to_list()]
    collector, _, subcommand = environment.get("CC_CODE_COVERAGE_SCRIPT", "").partition(" ")
    asserts.true(env, collector in metadata, "CC_CODE_COVERAGE_SCRIPT must name a coverage tool the test ships: %s" % environment)
    asserts.equals(env, "collect_native", subcommand)
    for key in ["DX_CC_LLVM_COV", "DX_CC_LLVM_PROFDATA", "LLVM_COV", "LLVM_PROFDATA"]:
        asserts.true(env, environment.get(key) in metadata, "%s must name a coverage tool the test ships: %s" % (key, environment))
    asserts.false(env, "DX_COVERAGE_CLANG_OBJECTS" in environment, "the test executable is a launcher without coverage data")

_macos_nif_coverage_test = platform_target_test(
    _check_macos_nif_coverage,
    config_settings = coverage_subject_settings() | {"//command_line_option:platforms": str(Label("//tools/platforms:macos_arm64"))},
)

def erlang_macos_nif_coverage_test(name, target):
    """Asserts a test of a NIF app passes the macOS cc toolchain's llvm tools to the coverage collector, on hosts that have an Erlang exec toolchain."""
    _macos_nif_coverage_test(name = name, size = "small", target_under_test = target, target_compatible_with = ERLANG_COMPATIBLE_WITH)

def _native_collector_impl(ctx):
    env = analysistest.begin(ctx)
    actions = actions_with_mnemonic(env, "TestRunner")
    asserts.equals(env, 1, len(actions), "expected one TestRunner action")
    collectors = [f.path for action in actions for f in action.inputs.to_list() if strip_exe(f.basename) == "collect_native"]
    asserts.equals(env, 1 if ctx.attr.native else 0, len(collectors), "only a test of a NIF runs the native coverage collector: %s" % collectors)
    return analysistest.end(env)

_native_collector_test = analysistest.make(
    _native_collector_impl,
    attrs = {"native": attr.bool(mandatory = True)},
    config_settings = coverage_subject_settings(),
)

def erlang_native_collector_test(name, target, native):
    """Asserts `bazel coverage` runs the native coverage collector for a test of a NIF only."""
    _native_collector_test(name = name, size = "small", target_under_test = target, native = native, target_compatible_with = ERLANG_COMPATIBLE_WITH)

def _release_layout_impl(ctx):
    env = analysistest.begin(ctx)
    actions = actions_with_mnemonic(env, "ErlangRelease")
    asserts.equals(env, 1, len(actions), "expected one ErlangRelease action")
    argv = actions[0].argv
    for path in ctx.attr.paths:
        asserts.true(env, path in argv, "release does not write " + path + ":\n" + "\n".join(argv))
    return analysistest.end(env)

_release_layout_test = analysistest.make(
    _release_layout_impl,
    attrs = {"paths": attr.string_list(mandatory = True)},
)

def erlang_release_layout_test(name, target, paths, **kwargs):
    """Asserts an erlang_release copies files to the given paths below its tree."""
    _release_layout_test(name = name, size = "small", target_under_test = target, paths = paths, **kwargs)

def _test_erl_libs_impl(ctx):
    env = analysistest.begin(ctx)
    target = analysistest.target_under_test(env)
    links = [a.outputs.to_list()[0].short_path for a in actions_with_mnemonic(env, "Symlink") + actions_with_mnemonic(env, "ExecutableSymlink")]
    asserts.equals(env, 1, len(links), "a test links only its launcher; each app brings the ERL_LIBS root it links once: " + str(links))
    lines = launch_descriptor_lines(env)

    roots = [line.removeprefix("arg=--erl_lib=") for line in lines if line.startswith("arg=--erl_lib=")]
    roots += [lines[i + 1].removeprefix("arg=") for i in range(len(lines) - 1) if lines[i] == "arg=--erl-lib"]
    runfiles = [f.short_path for f in target[DefaultInfo].default_runfiles.files.to_list()]
    for root in ctx.attr.roots:
        asserts.true(env, root in roots, "ERL_LIBS lacks {}: {}".format(root, roots))
        prefix = root.removeprefix(ctx.workspace_name + "/") + "/"
        asserts.true(env, [path for path in runfiles if path.startswith(prefix)] != [], "the runfiles lack the files of " + root)
    return analysistest.end(env)

_test_erl_libs_test = analysistest.make(
    _test_erl_libs_impl,
    attrs = {"roots": attr.string_list(mandatory = True, doc = "Main repository ERL_LIBS roots below the runfiles root the test must list.")},
)

def erlang_test_erl_libs_test(name, target, roots, **kwargs):
    """Asserts an eunit, ct or ExUnit test puts the apps' own ERL_LIBS roots on ERL_LIBS and in its runfiles, and links nothing but its launcher."""
    _test_erl_libs_test(name = name, size = "small", target_under_test = target, roots = roots, **kwargs)

def erlang_ct_logdir_refused_test(name, target, size):
    """Asserts an erlang_ct_test with -logdir in ct_run_extra_args fails analysis."""
    failure_test(name = name, size = size, target = target, expected_failure_substring = "sets -logdir in ct_run_extra_args")

def dialyzer_plt_needs_input_test(name, target, size):
    """Asserts a dialyzer_plt with neither apps nor beams fails analysis."""
    failure_test(name = name, size = size, target = target, expected_failure_substring = "set apps or beams")
