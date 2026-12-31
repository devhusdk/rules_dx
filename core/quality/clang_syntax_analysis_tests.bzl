"""Analysis tests for the clang syntax aspect."""

load("@bazel_skylib//lib:unittest.bzl", "analysistest", "asserts")
load("@rules_cc//cc/common:cc_info.bzl", "CcInfo")
load("//cc/private:clang_syntax.bzl", "ClangSyntaxInfo", "clang_syntax_aspect")
load("//cc/private/quality:cc.bzl", "real_cc_format_aspect", "real_cc_lint_aspect", "real_cc_typecheck_aspect", CC_TOOLS = "TOOLS")
load("//config:config_flags.bzl", "CONFIG_FLAG_DEFAULTS")
load("//core:failure_test.bzl", "failure_test")
load("//core:platform_analysistest.bzl", "platform_analysistest", "platform_target_test")
load("//core:target_toolchain.bzl", "TARGET_TOOLCHAINS", "target_toolchains")
load("//core/quality/testdata:platform_subject.bzl", "platform_subject_rule")
load("//core/testing:config_subject.bzl", "config_subject_rule")
load("//core/testing:defs.bzl", "output_group_contents", "skip_notes_test", "target_test")

visibility(["//core/quality/tests"])

_syntax_subject = config_subject_rule([clang_syntax_aspect], [ClangSyntaxInfo])
_lint_subject = config_subject_rule([real_cc_lint_aspect])

def _windows_argv_impl(env, target):
    """Checks a Windows target gets a full command line even with compiler_param_file on."""
    info = target[ClangSyntaxInfo]
    asserts.true(env, len(info.compiles) > 0, "want one replay")
    for argv in [compile.argv for compile in info.compiles]:
        for arg in argv:
            asserts.false(env, arg.startswith("@"), "response file in " + str(argv))
        asserts.true(env, "clean.c" in " ".join(argv), "source missing in " + str(argv))
    for source in info.sources:
        asserts.true(env, source != "", "empty source")

_platform_subject = platform_subject_rule([clang_syntax_aspect], [ClangSyntaxInfo])

_windows_argv_test = target_test(_windows_argv_impl)

def _macos_objc_env_impl(env, target):
    """Checks an Objective-C replay for macOS gets the Apple SDK environment of its target platform."""
    info = target[ClangSyntaxInfo]
    asserts.true(env, len(info.envs) > 0, "want one replay")
    for action_env in info.envs:
        asserts.equals(env, "MacOSX", action_env.get("APPLE_SDK_PLATFORM"))

_macos_objc_env_test = target_test(_macos_objc_env_impl)

def _objc_header_tidy_impl(env, target):
    """Checks clang_tidy on an Objective-C target whose sources do not run it drops its header-only stage and says so."""
    groups = target[OutputGroupInfo]
    asserts.equals(env, [], groups.dx_results.to_list(), "a header-only clang_tidy stage has no diagnostics to plan")
    asserts.equals(
        env,
        ["clang_tidy on core/quality/testdata/clang_syntax/dep.h: skipped, no source of the target runs clang_tidy; set lint = [\"+clang_tidy\"] for the language of the sources, such as objc, in a dx.tools tag to check them\n"],
        output_group_contents(target, "dx_skips"),
    )

_objc_header_tidy_test = platform_target_test(
    _objc_header_tidy_impl,
    config_settings = {
        "//command_line_option:platforms": str(Label("//tools/platforms:macos_arm64")),
        str(Label("//config:workspace")): str(Label("//core/quality/testdata/clang_syntax:objc_without_tidy_policy")),
    },
    extra_target_under_test_aspects = [real_cc_lint_aspect],
)

def _no_tidy_config_impl(env, target):
    """Checks a policy without a clang_tidy config still replays the syntax check, without clang-tidy."""
    info = target[ClangSyntaxInfo]
    asserts.true(env, len(info.diagnostics) > 0, "want one syntax replay")
    asserts.equals(env, [], info.tidy_diagnostics)
    asserts.true(env, "has no clang_tidy config" in info.tidy_error, info.tidy_error)

_no_tidy_config_test = platform_target_test(
    _no_tidy_config_impl,
)

def _folder_tidy_impl(env, target):
    """Checks clang-tidy reads only the closest config above each source, so an edit of one reruns no other folder."""
    package = "core/quality/testdata/folder_configs/"
    folders = {}
    for inputs in target[ClangSyntaxInfo].tidy_inputs:
        paths = [file.short_path.removeprefix(package) for file in inputs.to_list()]
        source = [path for path in paths if path.endswith("/dirty.c")][0]
        folders[source] = [path for path in paths if path.endswith("/.clang-tidy")]
    asserts.equals(env, {
        "outside/dirty.c": [],
        "relaxed/below/dirty.c": ["relaxed/.clang-tidy"],
        "relaxed/dirty.c": ["relaxed/.clang-tidy"],
        "relaxed/strict/dirty.c": ["relaxed/strict/.clang-tidy"],
    }, folders)

_folder_tidy_test = platform_target_test(
    _folder_tidy_impl,
    config_settings = {
        str(Label("//config:workspace")): str(Label("//core/quality/testdata/folder_configs:policy")),
    },
    extra_target_under_test_aspects = [clang_syntax_aspect],
)

def _sourceless_compile_impl(ctx):
    """Registers a compile action while holding no source file."""
    tool = ctx.actions.declare_file(ctx.label.name + ".tool")
    ctx.actions.write(tool, "", is_executable = True)
    obj = ctx.actions.declare_file(ctx.label.name + ".o")
    ctx.actions.run(executable = tool, outputs = [obj], arguments = ["/MD"], mnemonic = "CppCompile")
    return [CcInfo(), DefaultInfo(files = depset([obj]))]

_sourceless_compile = rule(
    implementation = _sourceless_compile_impl,
    doc = "A C/C++ target whose compile action names no source.",
)

def _sourceless_impl(ctx):
    """Checks a target that holds no workspace source gets no replay."""
    env = analysistest.begin(ctx)
    asserts.false(env, ClangSyntaxInfo in analysistest.target_under_test(env), "want no replay")
    return analysistest.end(env)

_sourceless_test = platform_analysistest(
    _sourceless_impl,
    extra_target_under_test_aspects = [clang_syntax_aspect],
)

_quality_platform_subject = platform_subject_rule(
    [clang_syntax_aspect, real_cc_format_aspect, real_cc_lint_aspect, real_cc_typecheck_aspect],
    [ClangSyntaxInfo, OutputGroupInfo],
)

def _windows_resources_impl(env, target):
    """Checks the checked-in header a Windows resource script includes parses and gets results, unlike a generated one."""
    asserts.equals(env, ["core/quality/testdata/clang_syntax/dep.h"], target[ClangSyntaxInfo].sources)
    asserts.true(env, len(target[OutputGroupInfo].dx_results.to_list()) > 0, "want results for the header")

_windows_resources_test = target_test(_windows_resources_impl)

def _header_only_impl(env, target):
    """Checks a header-only C library parses and clang-tidies each source header as a C header, skipping generated ones."""
    info = target[ClangSyntaxInfo]
    argv = info.compiles[0].argv
    asserts.equals(env, ["core/quality/testdata/clang_syntax/dep.h"], info.sources)
    asserts.true(env, ("-xc-header" in argv or "/TC" in argv), "want a C header parse in " + str(argv))
    asserts.equals(env, "", info.tidy_error)
    asserts.true(env, len(info.tidy_diagnostics) > 0, "want a clang-tidy replay")

_header_only_test = platform_target_test(
    _header_only_impl,
    extra_target_under_test_aspects = [clang_syntax_aspect],
)

def _header_only_cpp_impl(env, target):
    """Checks a header-only library with a C++ context parses its .h header as a C++ header."""
    info = target[ClangSyntaxInfo]
    argv = info.compiles[0].argv
    asserts.equals(env, ["core/quality/testdata/clang_syntax/widget.h"], info.sources)
    asserts.true(env, ("-xc++-header" in argv or "/TP" in argv), "want a C++ header parse in " + str(argv))
    asserts.false(env, ("-xc-header" in argv or "/TC" in argv), "want no C header parse in " + str(argv))

_header_only_cpp_test = platform_target_test(
    _header_only_cpp_impl,
    extra_target_under_test_aspects = [clang_syntax_aspect],
)

def _header_only_cpp_std_impl(ctx):
    """Checks a header-only library whose copts select a C++ standard parses its .h header as C++ under that standard."""
    env = analysistest.begin(ctx)
    info = analysistest.target_under_test(env)[ClangSyntaxInfo]
    argv = info.compiles[0].argv
    asserts.equals(env, ["core/quality/testdata/clang_syntax/widget.h"], info.sources)
    asserts.true(env, ("-xc++-header" in argv or "/TP" in argv), "want a C++ header parse in " + str(argv))
    asserts.true(env, ("-std=c++17" in argv or "/std:c++17" in argv), "want the target's C++ standard in " + str(argv))
    return analysistest.end(env)

_header_only_cpp_std_test = platform_analysistest(
    _header_only_cpp_std_impl,
    extra_target_under_test_aspects = [clang_syntax_aspect],
)

def _header_only_c_api_impl(env, target):
    """Checks a C++ implementation_deps of a dep does not turn a header-only C library into C++."""
    info = target[ClangSyntaxInfo]
    argv = info.compiles[0].argv
    asserts.equals(env, ["core/quality/testdata/clang_syntax/dep.h"], info.sources)
    asserts.true(env, ("-xc-header" in argv or "/TC" in argv), "want a C header parse in " + str(argv))
    asserts.false(env, ("-xc++-header" in argv or "/TP" in argv), "want no C++ header parse in " + str(argv))

_header_only_c_api_test = platform_target_test(
    _header_only_c_api_impl,
    extra_target_under_test_aspects = [clang_syntax_aspect],
)

def _forwarded_impl(env, target):
    """Checks a forwarding cc_library replays its upstream's compiles, not a parse of each of its headers."""
    info = target[ClangSyntaxInfo]
    asserts.true(env, "core/quality/testdata/clang_syntax/clean.c" in info.sources, "want the upstream compile in " + str(info.sources))
    for source in info.sources:
        asserts.false(env, source.endswith("generated.h"), "generated header replayed in " + str(info.sources))

_forwarded_test = platform_target_test(
    _forwarded_impl,
    extra_target_under_test_aspects = [clang_syntax_aspect],
)

def _imported_impl(env, target):
    """Checks a cc_import's workspace headers get a syntax replay under the cc typecheck bundle."""
    info = target[ClangSyntaxInfo]
    asserts.equals(env, ["core/quality/testdata/clang_syntax/dep.h"], info.sources)

_imported_test = platform_target_test(
    _imported_impl,
    extra_target_under_test_aspects = [clang_syntax_aspect, real_cc_typecheck_aspect],
)

def _consumer_forwarded_impl(env, target):
    """Checks a forwarder of a rule kind rules_dx does not know reports its upstream's compiles."""
    info = target[ClangSyntaxInfo]
    asserts.equals(env, ["core/quality/testdata/clang_syntax/clean.c"], info.sources)

_consumer_forwarded_test = platform_target_test(
    _consumer_forwarded_impl,
    extra_target_under_test_aspects = [clang_syntax_aspect, real_cc_typecheck_aspect],
)

def _without_cuda_impl(env, target):
    """Checks plain C/C++ lint never resolves the CUDA toolchain."""
    info = target[ClangSyntaxInfo]
    asserts.equals(env, ["core/quality/testdata/clang_syntax/dep.h"], info.sources)
    asserts.true(env, len(info.tidy_diagnostics) > 0, "want a clang-tidy replay")

_without_cuda_test = platform_target_test(
    _without_cuda_impl,
    config_settings = {TARGET_TOOLCHAINS: target_toolchains(["//core/tests/target_toolchains:clang_syntax_analysis_cuda_unavailable"])},
    extra_target_under_test_aspects = [clang_syntax_aspect],
)

def _shared_header_tool_impl(env, target):
    """Checks only header parses move to the C++ compiler when the tool that parses headers also compiles C."""
    tools = {}
    for action in target.actions:
        if action.mnemonic == "ClangSyntax":
            argv = action.argv[action.argv.index("--") + 1:]
            source = [arg for arg in argv if arg.endswith(("/c_only.c", "/dep.h"))][0]
            tools[source.rpartition("/")[2]] = argv[0].rpartition("/")[2]
    asserts.equals(env, {"c_only.c": "generated_cc_tool.sh", "dep.h": "generated_cpp_tool.sh"}, tools)

def _parsed_c_header_tidy_impl(env, target):
    """Checks clang-tidy reads a header that parse_headers parses as C++ as the C header its library declares, with the copts of the library."""
    tidied = {}
    for action in target.actions:
        if action.mnemonic == "ClangTidy":
            for source in ["/clean.c", "/dep.h"]:
                if any([arg.endswith(source) for arg in action.argv]):
                    tidied[source] = action.argv
    asserts.equals(env, ["/clean.c", "/dep.h"], sorted(tidied))
    argv = tidied["/dep.h"]
    asserts.true(env, "-xc-header" in argv or "/TC" in argv, "want a C header in " + str(argv))
    asserts.false(env, "-xc++-header" in argv or "/TP" in argv, "want no C++ header in " + str(argv))
    asserts.true(env, "-DCLEAN_OFFSET=1" in argv, "want the copts in " + str(argv))

_parsed_c_header_tidy_test = platform_target_test(
    _parsed_c_header_tidy_impl,
    config_settings = {TARGET_TOOLCHAINS: target_toolchains(["//core/tests/target_toolchains:external_shared_header_tool"])},
    extra_target_under_test_aspects = [clang_syntax_aspect],
)

_shared_header_tool_test = platform_target_test(
    _shared_header_tool_impl,
    config_settings = {TARGET_TOOLCHAINS: target_toolchains(["//core/tests/target_toolchains:external_shared_header_tool"])},
    extra_target_under_test_aspects = [clang_syntax_aspect],
)

_cuda_note_test = skip_notes_test(real_cc_typecheck_aspect)

def _unread_config_impl(ctx):
    """Fails: the aspect read a config flag it must not."""
    fail("%s: a C/C++ aspect read another language's config" % ctx.label)

_unread_config = rule(
    implementation = _unread_config_impl,
    doc = "A config that fails analysis, for a config flag no C/C++ aspect may read.",
)

_UNREAD_CONFIG = "clang_syntax_analysis_unread_config"

def _other_configs_unread_impl(env, target):
    """Checks the C/C++ aspects analyze while every other tool's config flag names a config that fails analysis."""
    asserts.true(env, ClangSyntaxInfo in target, "want a clang syntax replay")

_other_configs_unread_test = platform_target_test(
    _other_configs_unread_impl,
    config_settings = {
        str(Label("//config:" + flag)): str(Label("//core/quality/tests:" + _UNREAD_CONFIG))
        for flag in CONFIG_FLAG_DEFAULTS
        if flag[len("config_"):] not in CC_TOOLS
    },
    extra_target_under_test_aspects = [clang_syntax_aspect, real_cc_format_aspect, real_cc_lint_aspect, real_cc_typecheck_aspect],
)

def clang_syntax_analysis_tests(name):
    """Instantiates the clang syntax analysis tests as one suite."""
    _platform_subject(
        name = name + "_platform_subject",
        platform = str(Label("@llvm//platforms:windows_x86_64")),
        tags = ["manual"],
        target = "//core/quality/testdata/clang_syntax:windows_param_file",
        testonly = True,
    )
    _windows_argv_test(
        name = name + "_windows",
        size = "small",
        target_under_test = name + "_platform_subject",
    )
    _platform_subject(
        name = name + "_macos_objc_subject",
        platform = str(Label("//tools/platforms:macos_arm64")),
        tags = ["manual"],
        target = "//core/quality/testdata/clang_syntax:clean_objc",
        testonly = True,
    )
    _macos_objc_env_test(
        name = name + "_macos_objc_env",
        size = "small",
        target_under_test = name + "_macos_objc_subject",
    )
    _objc_header_tidy_test(
        name = name + "_objc_header_tidy",
        size = "small",
        target_under_test = "//core/quality/testdata/clang_syntax:header_objc",
    )
    _folder_tidy_test(
        name = name + "_folder_tidy",
        size = "small",
        target_under_test = "//core/quality/testdata/folder_configs:c",
    )
    _syntax_subject(
        name = name + "_no_tidy_config_subject",
        config = "cc_tidy",
        tags = ["manual"],
        target = "//core/quality/testdata/clang_syntax:dirty",
        testonly = True,
    )
    _no_tidy_config_test(
        name = name + "_no_tidy_config",
        size = "small",
        target_under_test = name + "_no_tidy_config_subject",
    )
    _lint_subject(
        name = name + "_tidy_without_config_subject",
        config = "cc_tidy",
        tags = ["manual"],
        target = "//core/quality/testdata/clang_syntax:dirty",
    )
    failure_test(
        name = name + "_tidy_without_config",
        size = "small",
        target = name + "_tidy_without_config_subject",
        expected_failure_substring = "has no clang_tidy config",
    )
    _sourceless_compile(
        name = name + "_sourceless_target",
        tags = ["manual"],
    )
    _sourceless_test(
        name = name + "_sourceless",
        size = "small",
        target_under_test = name + "_sourceless_target",
    )
    _quality_platform_subject(
        name = name + "_windows_resources_subject",
        platform = str(Label("//tools/platforms:windows_x86_64")),
        tags = ["manual"],
        target = "//core/quality/testdata/clang_syntax:resources",
        testonly = True,
    )
    _windows_resources_test(
        name = name + "_windows_resources",
        size = "small",
        target_under_test = name + "_windows_resources_subject",
    )
    _header_only_test(
        name = name + "_header_only",
        size = "small",
        target_under_test = "//core/quality/testdata/clang_syntax:header_only",
    )
    _header_only_cpp_test(
        name = name + "_header_only_cpp_dep",
        size = "small",
        target_under_test = "//core/quality/testdata/clang_syntax:header_only_cpp_dep",
    )
    _header_only_cpp_test(
        name = name + "_header_only_cpp_tag",
        size = "small",
        target_under_test = "//core/quality/testdata/clang_syntax:header_only_cpp_tag",
    )
    _header_only_cpp_std_test(
        name = name + "_header_only_cpp_std",
        size = "small",
        target_under_test = "//core/quality/testdata/clang_syntax:header_only_cpp_std",
    )
    _header_only_c_api_test(
        name = name + "_header_only_c_api",
        size = "small",
        target_under_test = "//core/quality/testdata/clang_syntax:header_only_c_api",
    )
    _forwarded_test(
        name = name + "_forwarded",
        size = "small",
        target_under_test = "//core/quality/testdata/clang_syntax:forwarded",
    )
    _imported_test(
        name = name + "_imported",
        size = "small",
        target_under_test = "//core/quality/testdata/clang_syntax:imported",
    )
    _consumer_forwarded_test(
        name = name + "_consumer_forwarded",
        size = "small",
        target_under_test = "//core/quality/testdata/clang_syntax:consumer_forwarded",
    )
    _without_cuda_test(
        name = name + "_without_cuda",
        size = "small",
        target_under_test = "//core/quality/testdata/clang_syntax:header_only",
    )
    _shared_header_tool_test(
        name = name + "_shared_header_tool",
        size = "small",
        target_under_test = "//core/quality/testdata/clang_syntax:parse_headers_c_only",
    )
    _parsed_c_header_tidy_test(
        name = name + "_parsed_c_header_tidy",
        size = "small",
        target_under_test = "//core/quality/testdata/clang_syntax:parse_headers_clean",
    )
    _cuda_note_test(
        name = name + "_cuda_note",
        size = "small",
        notes = ["clang_syntax on core/quality/testdata/nvcc_syntax/plain.h: skipped, the target compiles only CUDA sources, which nvcc_syntax checks\n"],
        target_under_test = "//core/quality/testdata/nvcc_syntax:c_header",
    )
    _unread_config(
        name = _UNREAD_CONFIG,
        tags = ["manual"],
    )
    _other_configs_unread_test(
        name = name + "_other_configs_unread",
        size = "small",
        target_under_test = "//core/quality/testdata/clang_syntax:dirty",
    )
    native.test_suite(name = name, tests = [name + "_other_configs_unread", name + "_windows", name + "_macos_objc_env", name + "_objc_header_tidy", name + "_folder_tidy", name + "_no_tidy_config", name + "_tidy_without_config", name + "_sourceless", name + "_windows_resources", name + "_header_only", name + "_header_only_cpp_dep", name + "_header_only_cpp_tag", name + "_header_only_cpp_std", name + "_header_only_c_api", name + "_forwarded", name + "_imported", name + "_consumer_forwarded", name + "_without_cuda", name + "_shared_header_tool", name + "_parsed_c_header_tidy", name + "_cuda_note"])
