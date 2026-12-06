"""Analysis proofs for the consumer-selected workspace policy."""

load("@bazel_skylib//lib:unittest.bzl", "analysistest", "asserts")
load("//cc/private:clang_syntax.bzl", "ClangSyntaxInfo", "clang_syntax_aspect")
load("//core:failure_test.bzl", "failure_test_rule")
load("//core/quality:sources.bzl", "single_target")
load(
    "//core/quality/testdata:all_languages.bzl",
    "real_python_lint_aspect",
    "real_python_typecheck_aspect",
    _ASPECTS_BY_RESULT = "REAL_ASPECTS_BY_RESULT",
)
load("//core/quality/testdata:config_subject.bzl", "config_attr", "config_subject_rule", "config_transition")

visibility(["//core/..."])

CONSUMER_POLICY_CONFIGS = ["consumer_cc_clang_tidy", "consumer_format_off", "default", "generated", "shared"]

POLICY_CONFIG_TEST_CONFIGS = ["consumer_generated", "consumer_python_ruff", "default"]

_ExecOsInfo = provider(
    doc = "The operating system of the execution platform.",
    fields = {
        "windows": "Whether the execution platform runs Windows.",
        "windows_arm64": "Whether the execution platform runs Windows on arm64.",
        "macos_x86_64": "Whether the execution platform runs macOS on x86_64.",
    },
)

def _exec_os_impl(ctx):
    windows = ctx.target_platform_has_constraint(ctx.attr._windows_os[platform_common.ConstraintValueInfo])
    arm64 = ctx.target_platform_has_constraint(ctx.attr._arm64_cpu[platform_common.ConstraintValueInfo])
    macos = ctx.target_platform_has_constraint(ctx.attr._macos_os[platform_common.ConstraintValueInfo])
    x86_64 = ctx.target_platform_has_constraint(ctx.attr._x86_64_cpu[platform_common.ConstraintValueInfo])
    return [_ExecOsInfo(windows = windows, windows_arm64 = windows and arm64, macos_x86_64 = macos and x86_64)]

_exec_os = rule(
    implementation = _exec_os_impl,
    doc = "Reports the operating system of the platform it is built for.",
    attrs = {
        "_windows_os": attr.label(default = "@platforms//os:windows"),
        "_arm64_cpu": attr.label(default = "@platforms//cpu:arm64"),
        "_macos_os": attr.label(default = "@platforms//os:macos"),
        "_x86_64_cpu": attr.label(default = "@platforms//cpu:x86_64"),
    },
)

def _output_group_names(target, group):
    """Returns the sorted basenames in one output group of a target."""
    if OutputGroupInfo not in target:
        return []
    groups = target[OutputGroupInfo]
    if group not in groups:
        return []
    return sorted([f.basename for f in groups[group].to_list()])

def _subject_attr(key):
    """Returns the subject attribute name carrying one aspect key."""
    return "subject_" + key.replace("-", "_")

def _consumer_policy_impl(ctx):
    results = {}
    skips = {}
    subjects = []
    for key in _ASPECTS_BY_RESULT:
        dep = getattr(ctx.attr, _subject_attr(key))
        if not dep:
            continue
        subject = single_target(dep)
        subjects.append(str(subject.label))
        for name in _output_group_names(subject, "dx_results"):
            results[name] = True
        for name in _output_group_names(subject, "dx_skips"):
            skips[name] = True
    results = sorted(results)
    exec_os = ctx.attr.exec_os[_ExecOsInfo]
    skipped = ctx.attr.windows_exec_skipped if exec_os.windows else []
    if exec_os.windows_arm64:
        skipped = skipped + ctx.attr.windows_arm64_exec_skipped
    if exec_os.macos_x86_64:
        skipped = skipped + ctx.attr.macos_x86_64_exec_skipped
    expected = [name for name in ctx.attr.expected_dx_results if name not in skipped]
    if results != expected:
        fail("consumer policy config " + ctx.attr.config + " publishes " +
             str(results) + " real result(s) for " + str(subjects) +
             ", want " + str(expected))
    unnoted = [name for name in skipped if name.removesuffix(".pb") + "-skips.txt" not in skips]
    if unnoted:
        fail("consumer policy config " + ctx.attr.config + " drops " + str(unnoted) +
             " on this execution platform without a skip note for " + str(subjects))
    windows = ctx.target_platform_has_constraint(ctx.attr._windows_os[platform_common.ConstraintValueInfo])
    out = ctx.actions.declare_file(ctx.label.name + (".bat" if windows else ".sh"))
    ctx.actions.write(
        output = out,
        content = "@exit /b 0\r\n" if windows else "#!/bin/sh\nexit 0\n",
        is_executable = True,
    )
    return [DefaultInfo(executable = out)]

_consumer_policy_test = rule(
    implementation = _consumer_policy_impl,
    test = True,
    attrs = dict(
        {
            "expected_dx_results": attr.string_list(
                mandatory = True,
            ),
            "config": config_attr(),
            "exec_os": attr.label(
                cfg = "exec",
                mandatory = True,
                providers = [_ExecOsInfo],
            ),
            "windows_exec_skipped": attr.string_list(
                doc = "Expected results a Windows execution platform reports as skipped instead.",
            ),
            "windows_arm64_exec_skipped": attr.string_list(
                doc = "Further expected results a Windows arm64 execution platform reports as skipped because a tool has no windows_arm64 build.",
            ),
            "macos_x86_64_exec_skipped": attr.string_list(
                doc = "Further expected results a macOS x86_64 execution platform reports as skipped because a tool has no macos_x86_64 build.",
            ),
            "_windows_os": attr.label(
                default = "@platforms//os:windows",
            ),
        },
        **{
            _subject_attr(key): attr.label(
                aspects = [aspect],
                cfg = config_transition,
            )
            for key, aspect in _ASPECTS_BY_RESULT.items()
        }
    ),
)

def _result_keys(expected_dx_results, absent_keys):
    """Returns the sorted aspect keys named by expected results plus the keys that must stay absent."""
    keys = {}
    for key in absent_keys:
        if key not in _ASPECTS_BY_RESULT:
            fail("no real aspect for absent key " + key)
        keys[key] = True
    for result in expected_dx_results:
        key = result.rsplit("-real-", 1)[1].removesuffix(".pb")
        if key not in _ASPECTS_BY_RESULT:
            fail("no real aspect for expected result " + result)
        keys[key] = True
    return sorted(keys) or ["lint-text"]

def _ruff_config_inputs(env):
    inputs = analysistest.target_under_test(env)[OutputGroupInfo].dx_inputs.to_list()
    return sorted([f.short_path for f in inputs if f.basename == "ruff.toml"])

_ruff_subject = config_subject_rule([real_python_lint_aspect], [OutputGroupInfo])

def _policy_config_impl(ctx):
    env = analysistest.begin(ctx)
    asserts.equals(env, [ctx.attr.expected_config], _ruff_config_inputs(env))
    return analysistest.end(env)

_policy_config_test = analysistest.make(
    _policy_config_impl,
    attrs = {"expected_config": attr.string(mandatory = True)},
)

_tidy_subject = config_subject_rule([clang_syntax_aspect], [ClangSyntaxInfo])

def _policy_clang_tidy_impl(ctx):
    env = analysistest.begin(ctx)
    tidy_inputs = []
    for inputs in analysistest.target_under_test(env)[ClangSyntaxInfo].tidy_inputs:
        tidy_inputs += [f.basename for f in inputs.to_list()]
    asserts.true(env, ".clang-tidy" in tidy_inputs, "want .clang-tidy in the clang-tidy inputs, got " + str(tidy_inputs))
    return analysistest.end(env)

_policy_clang_tidy_test = analysistest.make(
    _policy_clang_tidy_impl,
)

def _shipped_base_inputs(env):
    paths = {}
    for f in analysistest.target_under_test(env)[OutputGroupInfo].dx_inputs.to_list():
        if f.short_path.startswith("core/quality/configs/ruff/") or f.short_path.startswith("core/quality/configs/ty/"):
            paths[f.short_path] = True
    return sorted(paths.keys())

def _shipped_base_impl(ctx):
    env = analysistest.begin(ctx)
    want = ["core/quality/configs/ruff/config.toml", "core/quality/configs/ty/config.toml"]
    asserts.equals(env, want, _shipped_base_inputs(env))
    return analysistest.end(env)

_shipped_base_subject = config_subject_rule([real_python_lint_aspect, real_python_typecheck_aspect], [OutputGroupInfo])
_shipped_base_test = analysistest.make(_shipped_base_impl)

_UNKNOWN_TYPECHECK_SETTINGS = {
    str(Label("//config:workspace")): str(Label("//core/quality/tests/fixtures/consumer_policy:python_unknown_typecheck_policy")),
}

def _lint_results_impl(ctx):
    env = analysistest.begin(ctx)
    asserts.true(env, len(_output_group_names(analysistest.target_under_test(env), "dx_results")) > 0, "want lint results under a policy whose typecheck tool is unknown")
    return analysistest.end(env)

_unknown_typecheck_lint_test = analysistest.make(
    _lint_results_impl,
    config_settings = _UNKNOWN_TYPECHECK_SETTINGS,
    extra_target_under_test_aspects = [real_python_lint_aspect],
)

_unknown_typecheck_shard_test = failure_test_rule(_UNKNOWN_TYPECHECK_SETTINGS, [real_python_typecheck_aspect])

def policy_config_tests(name):
    """Proves policy configs bind a target, aspect_hints override them, unbound tools run on the shipped config, a rendered policy analyzes and an unknown typecheck tool fails typecheck only."""
    pkg = "core/quality/tests/fixtures/consumer_policy/"
    fixtures = "//core/quality/tests/fixtures/consumer_policy:"
    for suffix, target, expected in [
        ("_policy", "policy_bound_py", pkg + "ruff.toml"),
        ("_hint", "hinted_py", pkg + "override/ruff.toml"),
    ]:
        _ruff_subject(
            name = name + suffix + "_subject",
            config = "consumer_python_ruff",
            tags = ["manual"],
            target = fixtures + target,
        )
        _policy_config_test(
            name = name + suffix,
            size = "small",
            expected_config = expected,
            target_under_test = name + suffix + "_subject",
        )
    _tidy_subject(
        name = name + "_clang_tidy_subject",
        config = "consumer_cc_clang_tidy",
        tags = ["manual"],
        target = fixtures + "policy_bound_c",
    )
    _policy_clang_tidy_test(
        name = name + "_clang_tidy",
        size = "small",
        target_under_test = name + "_clang_tidy_subject",
    )
    for suffix, config in [
        ("_shipped_base_default", "default"),
        ("_shipped_base_generated", "consumer_generated"),
    ]:
        _shipped_base_subject(
            name = name + suffix + "_subject",
            config = config,
            tags = ["manual"],
            target = fixtures + "policy_bound_py",
        )
        _shipped_base_test(
            name = name + suffix,
            size = "small",
            target_under_test = name + suffix + "_subject",
        )
    fixture = fixtures + "policy_bound_py"
    _unknown_typecheck_lint_test(
        name = name + "_unknown_typecheck_lint",
        size = "small",
        target_under_test = fixture,
    )
    _unknown_typecheck_shard_test(
        name = name + "_unknown_typecheck_shard",
        size = "small",
        expected_failure_substring = "pipeline: unknown tool 'nope': not in the ruleset adapter registry",
        target_under_test = fixture,
    )
    native.test_suite(name = name, tests = [
        name + "_policy",
        name + "_hint",
        name + "_clang_tidy",
        name + "_shipped_base_default",
        name + "_shipped_base_generated",
        name + "_unknown_typecheck_lint",
        name + "_unknown_typecheck_shard",
    ])

def consumer_policy_tests(name, cases, **kwargs):
    """Instantiates one proof per consumer policy selection."""
    kwargs.setdefault("size", "small")
    configs = sorted({case["config"]: True for case in cases}.keys())
    if configs != CONSUMER_POLICY_CONFIGS:
        fail("%s: cases use configs %s, want %s" % (name, configs, CONSUMER_POLICY_CONFIGS))
    exec_os = name + "_exec_os"
    _exec_os(name = exec_os, testonly = True)
    for case in cases:
        skipped = case.get("windows_exec_skipped", [])
        arm64_skipped = case.get("windows_arm64_exec_skipped", [])
        macos_skipped = case.get("macos_x86_64_exec_skipped", [])
        unexpected = [result for result in skipped + arm64_skipped + macos_skipped if result not in case["expected_dx_results"]]
        if unexpected:
            fail("%s: case %s skips %s on some execution platform, which are not in its expected_dx_results" % (name, case["case"], unexpected))
        subjects = {_subject_attr(key): case["subject"] for key in _result_keys(case["expected_dx_results"], case.get("absent_keys", []))}
        _consumer_policy_test(
            name = name + "_" + case["case"] + "_test",
            expected_dx_results = case["expected_dx_results"],
            windows_exec_skipped = skipped,
            windows_arm64_exec_skipped = arm64_skipped,
            macos_x86_64_exec_skipped = macos_skipped,
            config = case["config"],
            exec_os = ":" + exec_os,
            **dict(kwargs, **subjects)
        )
