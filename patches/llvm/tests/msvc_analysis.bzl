"""Analysis tests for the MSVC patches to hermetic-llvm."""

load("@bazel_skylib//lib:unittest.bzl", "analysistest", "asserts")
load("@rules_cc//cc:find_cc_toolchain.bzl", "CC_TOOLCHAIN_ATTRS", "find_cc_toolchain", "use_cc_toolchain")
load("@rules_cc//cc/common:cc_common.bzl", "cc_common")
load("//core:platform_analysistest.bzl", "platform_actions_test", "platform_analysistest")

visibility("private")

FactsInfo = provider(
    doc = "Facts gathered from a target and its dependencies.",
    fields = {
        "compile_flags": "Depset of the arguments of the C++ compile actions seen.",
        "compile_settings": "Depset of the stack cookie and exception flag in effect in each of those actions, the last one given.",
        "kinds": "Depset of the rule kinds seen.",
        "labels": "Depset of the label strings seen.",
        "staged": "Depset of the targets staged into resource directories.",
    },
)
FeaturesInfo = provider(
    doc = "Which of the requested features the C++ toolchain enables.",
    fields = {"enabled": "List of the requested features that are enabled."},
)

def _settings_in_effect(argv):
    return ["%s: %s" % (prefix, ([None] + [flag for flag in argv if flag.startswith(prefix)])[-1]) for prefix in ["/EH", "/GS"]]

def _facts_impl(target, ctx):
    staged = []
    srcs = getattr(ctx.rule.attr, "srcs", None)
    if type(srcs) == "dict":
        staged = srcs.values()
    children = []
    for name in ["actual", "deps", "exports", "implementation_deps", "src"]:
        value = getattr(ctx.rule.attr, name, None)
        if value == None:
            continue
        children += value if type(value) == "list" else [value]
    infos = [child[FactsInfo] for child in children if FactsInfo in child]
    compiles = [action for action in target.actions if action.mnemonic == "CppCompile"]
    return [FactsInfo(
        compile_flags = depset([flag for action in compiles for flag in action.argv], transitive = [info.compile_flags for info in infos]),
        compile_settings = depset([setting for action in compiles for setting in _settings_in_effect(action.argv)], transitive = [info.compile_settings for info in infos]),
        labels = depset([str(target.label)], transitive = [info.labels for info in infos]),
        kinds = depset([ctx.rule.kind], transitive = [info.kinds for info in infos]),
        staged = depset(staged, transitive = [info.staged for info in infos]),
    )]

facts = aspect(implementation = _facts_impl, attr_aspects = ["actual", "deps", "exports", "implementation_deps", "src"])

def _features_impl(ctx):
    toolchain = find_cc_toolchain(ctx)
    configuration = cc_common.configure_features(
        ctx = ctx,
        cc_toolchain = toolchain,
        requested_features = ctx.attr.requested + ctx.features,
        unsupported_features = ctx.disabled_features,
    )
    enabled = [name for name in ctx.attr.requested if cc_common.is_enabled(feature_configuration = configuration, feature_name = name)]
    return [FeaturesInfo(enabled = enabled)]

features_probe = rule(
    implementation = _features_impl,
    attrs = dict(CC_TOOLCHAIN_ATTRS, requested = attr.string_list()),
    fragments = ["cpp"],
    toolchains = use_cc_toolchain(),
)

_MSVC = str(Label("//tools/platforms:windows_x86_64"))
_PLATFORM = {"//command_line_option:platforms": [_MSVC]}
_FUZZER = str(Label("@llvm//config:fuzzer"))
_ASAN = str(Label("@llvm//config:asan"))
_COVERAGE = {"//command_line_option:collect_code_coverage": True, "//command_line_option:experimental_use_llvm_covmap": True}
_NO_COVERAGE = {"//command_line_option:collect_code_coverage": False}

_NOT_IN_CLANG_CL = [
    "-fno-exceptions",
    "-fno-omit-frame-pointer",
    "-fno-stack-protector",
    "-funwind-tables",
    "-fvisibility=hidden",
    "-nostdinc++",
]

def _facts_of(ctx):
    return ctx.attr.target_under_test[0][FactsInfo]

def _staged_impl(ctx):
    env = analysistest.begin(ctx)
    staged = _facts_of(ctx).staged.to_list()
    for name in ctx.attr.present:
        asserts.true(env, name in staged, "%s is not staged: %s" % (name, staged))
    for name in ctx.attr.absent:
        asserts.false(env, name in staged, "%s is staged: %s" % (name, staged))
    return analysistest.end(env)

_STAGED_ATTRS = {"present": attr.string_list(), "absent": attr.string_list()}

staged_fuzzer_test = platform_analysistest(
    _staged_impl,
    attrs = _STAGED_ATTRS,
    extra_target_under_test_aspects = [facts],
    config_settings = dict(_PLATFORM, **{_FUZZER: True}),
)

staged_coverage_test = platform_analysistest(
    _staged_impl,
    attrs = _STAGED_ATTRS,
    extra_target_under_test_aspects = [facts],
    config_settings = dict(_PLATFORM, **_COVERAGE),
)

staged_plain_test = platform_analysistest(
    _staged_impl,
    attrs = _STAGED_ATTRS,
    extra_target_under_test_aspects = [facts],
    config_settings = dict(_PLATFORM, **_NO_COVERAGE),
)

def _libfuzzer_headers_impl(ctx):
    env = analysistest.begin(ctx)
    labels = _facts_of(ctx).labels.to_list()
    asserts.true(env, any([label.endswith("//libcxx:headers") for label in labels]), "no libc++ headers: %s" % labels)
    asserts.equals(env, [], [label for label in labels if "mingw" in label])
    return analysistest.end(env)

libfuzzer_headers_test = platform_analysistest(
    _libfuzzer_headers_impl,
    extra_target_under_test_aspects = [facts],
    config_settings = _PLATFORM,
)

def _clang_cl_flags_impl(ctx):
    env = analysistest.begin(ctx)
    flags = _facts_of(ctx).compile_flags.to_list()
    asserts.true(env, "/c" in flags, "no clang-cl compile: %s" % flags)
    asserts.equals(env, [], [flag for flag in _NOT_IN_CLANG_CL if flag in flags])
    asserts.equals(env, ["/EH: /EHs-c-", "/GS: /GS-"], sorted(_facts_of(ctx).compile_settings.to_list()))
    return analysistest.end(env)

clang_cl_flags_test = platform_analysistest(
    _clang_cl_flags_impl,
    extra_target_under_test_aspects = [facts],
    config_settings = _PLATFORM,
)

def _no_copy_impl(ctx):
    env = analysistest.begin(ctx)
    kinds = _facts_of(ctx).kinds.to_list()
    asserts.false(env, "copy_to_directory" in kinds, "a build action copies the MSVC subset: %s" % kinds)
    return analysistest.end(env)

no_copy_test = platform_analysistest(
    _no_copy_impl,
    extra_target_under_test_aspects = [facts],
    config_settings = _PLATFORM,
)

def _coverage_flags_impl(env, actions):
    compiles = [action for action in actions if action.mnemonic == "CppCompile"]
    asserts.true(env, len(compiles) > 0, "no compile action")
    for action in compiles:
        for flag in ["-fprofile-instr-generate", "-fcoverage-mapping"]:
            asserts.true(env, flag in action.argv, "%s missing: %s" % (flag, action.argv))

coverage_flags_test = platform_actions_test(
    _coverage_flags_impl,
    config_settings = dict(_PLATFORM, **_COVERAGE),
)

def _coverage_features_impl(ctx):
    env = analysistest.begin(ctx)
    enabled = ctx.attr.target_under_test[0][FeaturesInfo].enabled
    for name in ["coverage", "llvm_coverage_map_format"]:
        asserts.true(env, name in enabled, "%s is not enabled: %s" % (name, enabled))
    asserts.false(env, "gcc_coverage_map_format" in enabled, "gcc_coverage_map_format is enabled: %s" % enabled)
    return analysistest.end(env)

coverage_features_test = platform_analysistest(
    _coverage_features_impl,
    config_settings = dict(_PLATFORM, **_COVERAGE),
)

def _compiles_impl(env, actions):
    asserts.true(env, len([a for a in actions if a.mnemonic == "CppCompile"]) > 0, "no compile action")

fuzzer_accepted_test = platform_actions_test(
    _compiles_impl,
    config_settings = dict(_PLATFORM, **{_FUZZER: True}),
)

def _asan_rejected_impl(ctx):
    env = analysistest.begin(ctx)
    asserts.expect_failure(env, ctx.attr.message)
    return analysistest.end(env)

asan_rejected_test = platform_analysistest(
    _asan_rejected_impl,
    attrs = {"message": attr.string()},
    expect_failure = True,
    config_settings = dict(_PLATFORM, **{_ASAN: True}),
)
